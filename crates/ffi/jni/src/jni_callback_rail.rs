//! Rail/callback bridge: wraps a Java `Consumer<AgentCallbackContext>` as a
//! Rust `AgentRail` so the Rust react_loop can fire lifecycle events
//! (before_invoke / after_invoke / before_model_call / after_model_call /
//! on_model_exception / before_tool_call / after_tool_call / on_tool_exception)
//! that dispatch back into Java.
//!
//! Pattern mirrors `jni_stream_callback.rs`: store a `GlobalRef` to the Java
//! callback object, and on each fire (on a tokio worker thread) attach to the
//! JVM via `JVM_RAW` + `attach_current_thread_permanently` and invoke a static
//! `dispatchCallback` helper that rebuilds a Java `AgentCallbackContext` from
//! the JSON inputs + exception and calls `consumer.accept(ctx)`.
//!
//! # Dispatch routing (singleagent vs duplex, isolated)
//! `dispatch_class` selects which Java helper receives the call:
//! - singleagent (`"com/openjiuwen/jni/JniReActAgent"`) → 3-arg
//!   `dispatchCallback(callback, inputsJson, exceptionMsg)` — does NOT set
//!   `ctx.agent` (singleagent rails don't depend on it). Signature/logic
//!   untouched, fully isolated.
//! - duplex (`"com/openjiuwen/jni/JniDuplexReActAgent"`) → 6-arg
//!   `dispatchCallback(callback, inputsJson, exceptionMsg, agent, roundContextJson, sessionId)`
//!   where `agent` is the `GlobalRef` to the Java `DuplexReActAgent` instance
//!   passed at register time (the Java `this`); the duplex helper sets
//!   `ctx.agent = agent` and, when `sessionId` is non-blank, a forwarding
//!   session so rails can `writeStream` back into the live Rust OUTPUT stream.
//!   `roundContextJson` mirrors rust task-local round flags onto Java
//!   `DuplexRoundContext` ThreadLocals.
//!
//! The Java `dispatchCallback` helper rebuilds a Java `AgentCallbackContext`
//! from the JSON inputs + exception and calls `consumer.accept(ctx)`.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use async_trait::async_trait;

use jni::objects::JValue;

use openjiuwen_core::agents::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentRail, SessionRef,
};
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
use openjiuwen_core::duplexagent::schema::deferred_a2a_handoff_settle;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
use openjiuwen_core::duplexagent::schema::react_round_context as rrc;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
use serde_json::{json, Map, Value};

/// Java class path of the singleagent dispatch helper.
pub const SINGLEAGENT_DISPATCH_CLASS: &str = "com/openjiuwen/jni/JniReActAgent";
/// Java class path of the duplex dispatch helper.
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
pub const DUPLEX_DISPATCH_CLASS: &str = "com/openjiuwen/jni/JniDuplexReActAgent";

/// Wraps a Java `Consumer<AgentCallbackContext>` so Rust can fire it as an
/// `AgentRail`. `event` selects which of the rail's event methods should
/// actually call back (others are no-ops) — this matches Java's
/// `registerCallback(event, consumer, priority)` where one consumer is bound
/// to one event.
///
/// `dispatch_class` + `agent_ref` route the dispatch (see module docs):
/// singleagent passes `(SINGLEAGENT_DISPATCH_CLASS, None)`, duplex passes
/// `(DUPLEX_DISPATCH_CLASS, Some(java DuplexReActAgent GlobalRef))`.
pub struct JniCallbackRail {
    /// GlobalRef to the Java Consumer<AgentCallbackContext>.
    callback_ref: Arc<jni::objects::GlobalRef>,
    /// The event this rail is bound to. Only the matching event method calls
    /// back into Java; the others are no-ops.
    event: AgentCallbackEvent,
    /// Priority (higher runs first on execute) — passed through from Java and
    /// used by [`AgentCallbackManager`] ordering.
    priority: i32,
    /// Which Java static `dispatchCallback` helper to invoke. Selects
    /// singleagent (3-arg) vs duplex (6-arg) dispatch — isolated, neither
    /// helper's signature is shared with the other.
    dispatch_class: &'static str,
    /// GlobalRef to the Java agent instance (duplex only, the Java
    /// `DuplexReActAgent` `this` passed at register time). `None` for
    /// singleagent (its 3-arg dispatchCallback doesn't take an agent).
    agent_ref: Option<Arc<jni::objects::GlobalRef>>,
}

impl JniCallbackRail {
    pub fn new(
        callback_ref: jni::objects::GlobalRef,
        event: AgentCallbackEvent,
        priority: i32,
        dispatch_class: &'static str,
        agent_ref: Option<jni::objects::GlobalRef>,
    ) -> Self {
        Self {
            callback_ref: Arc::new(callback_ref),
            event,
            priority,
            dispatch_class,
            agent_ref: agent_ref.map(Arc::new),
        }
    }

    /// 将 Duplex 的 task-local 状态序列化给 Java `DuplexRoundContext`。
    /// L0/L1 不包含 duplexagent，因此该方法仅在 L2 / Full 编译。
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    fn snapshot_round_context_json() -> String {
        let mut map = Map::new();
        map.insert(
            "background_completion".into(),
            Value::Bool(rrc::is_background_completion_round()),
        );
        if let Some(task_id) = rrc::current_task_id() {
            map.insert("task_id".into(), Value::String(task_id));
        }
        map.insert("ua_turn_seq".into(), json!(rrc::current_ua_turn_seq()));
        if let Some(stamp) = rrc::stamp_round_or_null() {
            map.insert("stamp_round".into(), json!(stamp));
        }
        if let Some(stage) = rrc::get_remote_delegation_progress_stage() {
            map.insert("progress_stage".into(), Value::String(stage));
        }
        if let Some(payload) = rrc::get_remote_delegation_progress_payload() {
            // Shape expected by Java RemoteDelegationProgressPayload.fromProgressMap.
            let mut pm = Map::new();
            pm.insert(
                "sessionId".into(),
                Value::String(payload.sa_session_id.clone()),
            );
            pm.insert("stage".into(), Value::String(payload.stage.clone()));
            if let Some(message) = payload.message.clone() {
                pm.insert("message".into(), Value::String(message));
            }
            if let Some(tool_name) = payload.tool_name.clone() {
                pm.insert("source_agent".into(), Value::String(tool_name));
            }
            if let Some(mcp_task_id) = payload.mcp_task_id.clone() {
                pm.insert("mcp_task_id".into(), Value::String(mcp_task_id));
            }
            if let Some(correlation_id) = payload.correlation_id.clone() {
                pm.insert("correlation_id".into(), Value::String(correlation_id));
            }
            if let Some(a2a_task_id) = payload.a2a_task_id.clone() {
                pm.insert("a2a_task_id".into(), Value::String(a2a_task_id));
            }
            if let Some(call_id) = payload.call_id.clone() {
                pm.insert("call_id".into(), Value::String(call_id));
            }
            map.insert("progress_payload".into(), Value::Object(pm));
        }
        if let Some(mcp) = rrc::get_mcp_async_task_progress_payload() {
            map.insert("mcp_progress".into(), Value::Object(mcp.to_notify_map()));
        }
        Value::Object(map).to_string()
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
        #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
        let round_context_json = if self.agent_ref.is_some() {
            Self::snapshot_round_context_json()
        } else {
            String::new()
        };
        #[cfg(not(any(feature = "l2", feature = "full")))]
        let round_context_json = String::new();
        // Live transcript published by the react loop right before this fire.
        // `ctx.context` is only a pre-loop clone, so it must not be used here.
        // Needed on BOTH paths: the singleagent navi rails
        // (NaviPoiSelectionRail.afterModelCall) are guarded by
        // `ctx.getContext() == null` just like the duplex ones.
        #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
        let context_messages_json = rrc::current_rail_context_messages().unwrap_or_default();
        #[cfg(not(any(feature = "l2", feature = "full")))]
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

            // Mirror Java RunnerA2aAgentHandler / ReActTaskExecutor:
            // bind DuplexAsyncDelegationHandoff ThreadLocal from rust task-local so
            // Interrupt rail resolveA2aTaskId sees currentA2aTaskId().
            #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
            {
                let a2a_for_tls = deferred_a2a_handoff_settle::current_a2a_task_id();
                bind_java_deferred_a2a_task_id(&mut env, a2a_for_tls.as_deref());
            }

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

            // Route by dispatch_class + agent_ref:
            // - duplex (agent_ref present): 7-arg dispatchCallback → String writeback JSON
            // - singleagent (agent_ref absent): 4-arg dispatchCallback with extraJson.
            let result: jni::errors::Result<Option<String>> = (|| {
                let class = crate::helpers::find_class(&mut env, &self.dispatch_class)?;
                if let Some(agent_arc) = &self.agent_ref {
                    let round_jstr = env.new_string(&round_context_json)?;
                    let session_jstr = env.new_string(&session_id)?;
                    // Live transcript snapshot -> Java `RailModelContext`, so
                    // `ctx.getContext()` is non-null. Without it every rail
                    // branch guarded by `getContext() == null` silently returns
                    // (e.g. NaviPoiSelectionRail.afterModelCall, which is what
                    // raises the navi input_required checkpoint).
                    let context_jstr = env.new_string(&context_messages_json)?;
                    let ret = env.call_static_method(
                        class,
                        "dispatchCallback",
                        "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                        &[
                            JValue::Object(self.callback_ref.as_ref()),
                            JValue::Object(&inputs_jstr),
                            JValue::Object(&exc_jstr),
                            JValue::Object(agent_arc.as_ref()),
                            JValue::Object(&round_jstr),
                            JValue::Object(&session_jstr),
                            JValue::Object(&extra_jstr),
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
                } else {
                    // Singleagent with writeback: sessionId + rail context so
                    // rails see non-null ctx.getContext() (NaviPoiSelectionRail)
                    // and mutations (CmsPoiCaptureRail's metadata on the
                    // ToolMessage, the input_required assistant appended by
                    // DemoNaviInputRequiredUtil) flow back to Rust.
                    // dispatchCallbackWithWriteback mirrors the duplex 8-arg
                    // dispatch — same writeback shape, parsed by the same
                    // stash_java_rail_writeback.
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
                }
            })();

            // Clear TLS after accept so reused worker threads do not leak the
            // prior A2A task id (re-bound on every subsequent dispatch).
            #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
            bind_java_deferred_a2a_task_id(&mut env, None);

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

/// Bind (or clear) Java `DuplexAsyncDelegationHandoff` ThreadLocal from the rust
/// task-local A2A task id. `None` / blank clears, matching
/// `DuplexAsyncDelegationHandoff.bindA2aTaskId`.
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
fn bind_java_deferred_a2a_task_id(env: &mut jni::JNIEnv, a2a_task_id: Option<&str>) {
    // The no-MCP profile does not package the A2A handoff Java facade; A2A task
    // id binding is irrelevant there. Keep the callback-rail call sites compiled
    // as a no-op.
    #[cfg(feature = "cockipt_device_no_mcp")]
    {
        let _ = env;
        let _ = a2a_task_id;
        return;
    }
    #[allow(unreachable_code)]
    let ok = (|| -> jni::errors::Result<()> {
        let class = crate::helpers::find_class(
            env,
            "com/openjiuwen/core/duplexagent/DuplexAsyncDelegationHandoff",
        )?;
        let arg = match a2a_task_id {
            Some(id) if !id.trim().is_empty() => {
                let jstr = env.new_string(id)?;
                jni::objects::JObject::from(jstr)
            }
            _ => jni::objects::JObject::null(),
        };
        env.call_static_method(
            class,
            "bindA2aTaskId",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&arg)],
        )?;
        Ok(())
    })();
    if let Err(e) = ok {
        eprintln!("DuplexAsyncDelegationHandoff.bindA2aTaskId failed: {e}");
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
