//! 将标准 ReAct 回调转交给 Java，按既有协议写回修改。
use std::sync::atomic::Ordering;
use std::sync::Arc;

use async_trait::async_trait;

use jni::objects::JValue;

use openjiuwen_core::agents::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentRail, SessionRef,
};
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};

/// Java class path of the singleagent dispatch helper.
pub const SINGLEAGENT_DISPATCH_CLASS: &str = "com/openjiuwen/jni/JniReActAgent";
pub struct JniCallbackRail {
    /// GlobalRef to the Java Consumer<AgentCallbackContext>.
    callback_ref: Arc<jni::objects::GlobalRef>,
    /// The event this rail is bound to. Only the matching event method calls
    /// back into Java; the others are no-ops.
    event: AgentCallbackEvent,
    /// Priority (higher runs first on execute) — passed through from Java and
    /// used by [`AgentCallbackManager`] ordering.
    priority: i32,
}

impl JniCallbackRail {
    /// 保存回调的全局引用、触发事件和优先级。
    pub fn new(
        callback_ref: jni::objects::GlobalRef,
        event: AgentCallbackEvent,
        priority: i32,
    ) -> Self {
        Self {
            callback_ref: Arc::new(callback_ref),
            event,
            priority,
        }
    }

    /// Dispatch a callback invocation to Java. Called from a tokio worker
    /// thread; uses `block_in_place` so the JNI call stays off the async
    /// runtime core, mirroring `JniStreamCallback::send_chunk`.
    fn dispatch(&self, ctx: &AgentCallbackContext) -> Result<(), BaseError> {
        // Only fire for the event this rail was registered for. The Rust
        // react_loop_stream calls the matching event method directly, but we
        // double-check here in case a rail is invoked for a different event.
        if ctx.event != Some(self.event) {
            return Ok(());
        }

        let inputs_json = ctx.inputs.to_string();
        let extra_json = serde_json::to_string(&ctx.extra).unwrap_or_else(|_| "{}".to_string());
        let exception_msg = ctx.exception.clone();
        let session_id = ctx
            .session
            .and_then(SessionRef::as_agent_session_api)
            .map(|s| s.session_id().to_string())
            .unwrap_or_default();
        let context_messages_json = String::new();

        tokio::task::block_in_place(|| {
            let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
            if vm_ptr.is_null() {
                return Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "JVM not initialized for callback rail",
                ));
            }

            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.map_err(|e| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!("Failed to reconstruct JavaVM: {}", e),
                )
            })?;

            let mut env = vm.attach_current_thread_permanently().map_err(|e| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!("Failed to attach to JVM: {}", e),
                )
            })?;
            let inputs_jstr = env.new_string(&inputs_json).map_err(|e| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!("Failed to create inputs jstring: {}", e),
                )
            })?;
            let extra_jstr = env.new_string(&extra_json).map_err(|e| {
                build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!("Failed to create extra jstring: {}", e),
                )
            })?;
            let exc_jstr = match &exception_msg {
                Some(m) => env
                    .new_string(m)
                    .map_err(|e| {
                        build_error(
                            StatusCode::AgentControllerRuntimeError,
                            format!("Failed to create exception jstring: {}", e),
                        )
                    })?
                    .into(),
                None => jni::objects::JObject::null(),
            };

            let result: jni::errors::Result<Option<String>> = (|| {
                let class = crate::helpers::find_class(&mut env, SINGLEAGENT_DISPATCH_CLASS)?;
                let session_jstr = env.new_string(&session_id)?;
                let context_jstr = env.new_string(&context_messages_json)?;
                let ret = env.call_static_method(
                        class,
                        "dispatchCallbackWithWriteback",
                        "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                        &[
                            JValue::Object(self.callback_ref.as_ref()),
                            JValue::Object(&inputs_jstr),
                            JValue::Object(&exc_jstr),
                            JValue::Object(&extra_jstr),
                            JValue::Object(&session_jstr),
                            JValue::Object(&context_jstr),
                        ],
                    )?;
                let obj = ret.l()?;
                if obj.is_null() {
                    return Ok(None);
                }
                let jstr = jni::objects::JString::from(obj);
                let s: String = env.get_string(&jstr)?.into();
                Ok(Some(s))
            })();

            match result {
                Ok(writeback_json) => {
                    if let Some(json) = writeback_json {
                        stash_java_rail_writeback(&json, &inputs_json);
                    }
                    Ok(())
                }
                Err(e) => Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!("Java dispatchCallback failed: {}", e),
                )),
            }
        })
    }
}

/// Parse Java {@code serializeRailWriteback} JSON into the core writeback channel.
fn stash_java_rail_writeback(json: &str, inputs_json: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return;
    };
    let suppress = value
        .get("suppress_tool_result")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let force_finish = match value.get("force_finish") {
        Some(serde_json::Value::Null) | None => None,
        Some(v) => Some(v.clone()),
    };
    let tool_result = match value.get("tool_result") {
        Some(serde_json::Value::Null) | None => None,
        Some(v) => Some(v.clone()),
    };
    let tool_msg = match value.get("tool_msg") {
        Some(serde_json::Value::Null) | None => None,
        Some(v) => Some(v.clone()),
    };
    // Full EventInputs after the Java rail mutated the ephemeral ctx
    // (ModelCallInputs.response / messages, ToolCallInputs, …).
    let inputs = match value.get("inputs") {
        Some(serde_json::Value::Null) | None => None,
        Some(v) => Some(v.clone()),
    };
    // `ctx.extra` as the Java rail left it. Java rails use it as per-invoke
    // scratch state that must outlive one dispatch — e.g.
    // DaCrossDaFirstRoundPlanRail's `_da_first_round_plan_emitted` seal, which
    // without this re-fires each round and emits a spurious
    // `【da_planned_tools】-`.
    let extra: std::collections::HashMap<String, serde_json::Value> = value
        .get("extra")
        .and_then(|v| v.as_object())
        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    // Transcript the rail mutated through `ctx.getContext()`; only present when
    // it actually wrote. ReactLoop drains this onto the live ModelContext right
    // after the fire returns.
    if let Some(messages) = value.get("context_messages").filter(|v| v.is_array()) {
        openjiuwen_core::agents::stash_context_messages(messages.clone());
    }
    if !suppress
        && force_finish.is_none()
        && tool_result.is_none()
        && tool_msg.is_none()
        && inputs.is_none()
        && extra.is_empty()
    {
        return;
    }
    let mut call_id = value
        .get("call_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if call_id.trim().is_empty() {
        if let Ok(inputs_v) = serde_json::from_str::<serde_json::Value>(inputs_json) {
            call_id = openjiuwen_core::agents::call_id_from_inputs(&inputs_v);
        }
    }
    openjiuwen_core::agents::stash_for_call(
        call_id,
        openjiuwen_core::agents::RailWriteback {
            force_finish,
            suppress_tool_result: suppress,
            extra,
            tool_result,
            tool_msg,
            inputs,
        },
    );
}

#[async_trait]
impl AgentRail for JniCallbackRail {
    fn priority(&self) -> i32 {
        self.priority
    }

    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::BeforeToolCall {
            let _ = self.dispatch(ctx);
        }
    }

    async fn after_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::AfterToolCall {
            let _ = self.dispatch(ctx);
        }
    }

    async fn on_tool_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::OnToolException {
            let _ = self.dispatch(ctx);
        }
    }

    // Model-call + invoke lifecycle hooks. Java `registerCallback(event, ...)`
    // accepts ALL 8 events; without these overrides a Java callback bound to a
    // model/invoke event would be silently dropped (the trait default is a
    // no-op). Each mirrors the tool hooks: dispatch only when this rail was
    // registered for the matching event.
    async fn before_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::BeforeModelCall {
            let _ = self.dispatch(ctx);
        }
    }

    async fn after_model_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::AfterModelCall {
            let _ = self.dispatch(ctx);
        }
    }

    async fn on_model_exception(&self, ctx: &mut AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::OnModelException {
            let _ = self.dispatch(ctx);
        }
    }

    async fn before_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::BeforeInvoke {
            let _ = self.dispatch(ctx);
        }
    }

    async fn after_invoke(&self, ctx: &mut AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::AfterInvoke {
            let _ = self.dispatch(ctx);
        }
    }
}
