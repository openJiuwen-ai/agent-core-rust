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
//! - duplex (`"com/openjiuwen/jni/JniDuplexReActAgent"`) → 5-arg
//!   `dispatchCallback(callback, inputsJson, exceptionMsg, agent, roundContextJson)`
//!   where `agent` is the `GlobalRef` to the Java `DuplexReActAgent` instance
//!   passed at register time (the Java `this`); the duplex helper sets
//!   `ctx.agent = agent`, so `ctx.getAgent() instanceof DuplexHostAgent` holds
//!   and delegation rails (`InFlightLocalToolInterruptRail`) reach
//!   `getDuplexController().getConfig()`. `roundContextJson` mirrors rust
//!   task-local round flags onto Java `ReactRoundContext` ThreadLocals.
//!
//! The Java `dispatchCallback` helper rebuilds a Java `AgentCallbackContext`
//! from the JSON inputs + exception and calls `consumer.accept(ctx)`.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use async_trait::async_trait;

use jni::objects::JValue;

use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
use openjiuwen_core::duplexagent::schema::react_round_context as rrc;
use openjiuwen_core::single_agent::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail};
use serde_json::{json, Map, Value};

/// Java class path of the singleagent dispatch helper.
pub const SINGLEAGENT_DISPATCH_CLASS: &str = "com/openjiuwen/jni/JniReActAgent";
/// Java class path of the duplex dispatch helper.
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
    /// Priority (lower runs first) — passed through from Java, currently
    /// unused by the Rust rail dispatcher but stored for future ordering.
    #[allow(dead_code)]
    priority: i32,
    /// Which Java static `dispatchCallback` helper to invoke. Selects
    /// singleagent (3-arg) vs duplex (4-arg) dispatch — isolated, neither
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

    /// Snapshot rust task-local round state for Java `ReactRoundContext` bind.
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
            pm.insert("sessionId".into(), Value::String(payload.sa_session_id.clone()));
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
            map.insert("mcp_progress".into(), mcp);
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
        let exception_msg = ctx.exception.clone();
        let round_context_json = if self.agent_ref.is_some() {
            Self::snapshot_round_context_json()
        } else {
            String::new()
        };

        tokio::task::block_in_place(|| {
            let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
            if vm_ptr.is_null() {
                return Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "JVM not initialized for callback rail",
                ));
            }

            let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }
                .map_err(|e| build_error(StatusCode::AgentControllerRuntimeError, format!("Failed to reconstruct JavaVM: {}", e)))?;

            let mut env = vm.attach_current_thread_permanently()
                .map_err(|e| build_error(StatusCode::AgentControllerRuntimeError, format!("Failed to attach to JVM: {}", e)))?;

            let inputs_jstr = env.new_string(&inputs_json)
                .map_err(|e| build_error(StatusCode::AgentControllerRuntimeError, format!("Failed to create inputs jstring: {}", e)))?;
            let exc_jstr = match &exception_msg {
                Some(m) => env.new_string(m)
                    .map_err(|e| build_error(StatusCode::AgentControllerRuntimeError, format!("Failed to create exception jstring: {}", e)))?
                    .into(),
                None => jni::objects::JObject::null(),
            };

            // Route by dispatch_class + agent_ref:
            // - duplex (agent_ref present): 5-arg dispatchCallback(..., roundContextJson)
            //   so Java ReactRoundContext mirrors rust task-local round flags.
            // - singleagent (agent_ref absent): 3-arg dispatchCallback — isolated.
            let result: jni::errors::Result<()> = (|| {
                let class = env.find_class(self.dispatch_class)?;
                if let Some(agent_arc) = &self.agent_ref {
                    let round_jstr = env.new_string(&round_context_json)?;
                    env.call_static_method(
                        class,
                        "dispatchCallback",
                        "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;Ljava/lang/String;)V",
                        &[
                            JValue::Object(self.callback_ref.as_ref()),
                            JValue::Object(&inputs_jstr),
                            JValue::Object(&exc_jstr),
                            JValue::Object(agent_arc.as_ref()),
                            JValue::Object(&round_jstr),
                        ],
                    )?;
                } else {
                    // Singleagent: 3-arg, no agent (isolated, unchanged).
                    env.call_static_method(
                        class,
                        "dispatchCallback",
                        "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;)V",
                        &[
                            JValue::Object(self.callback_ref.as_ref()),
                            JValue::Object(&inputs_jstr),
                            JValue::Object(&exc_jstr),
                        ],
                    )?;
                }
                Ok(())
            })();

            match result {
                Ok(_) => Ok(()),
                Err(e) => Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    format!("Java dispatchCallback failed: {}", e),
                )),
            }
        })
    }
}

#[async_trait]
impl AgentRail for JniCallbackRail {
    fn priority(&self) -> i32 {
        self.priority
    }

    async fn before_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::BeforeToolCall {
            let _ = self.dispatch(ctx);
        }
    }

    async fn after_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::AfterToolCall {
            let _ = self.dispatch(ctx);
        }
    }

    async fn on_tool_exception(&self, ctx: &AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::OnToolException {
            let _ = self.dispatch(ctx);
        }
    }

    // Model-call + invoke lifecycle hooks. Java `registerCallback(event, ...)`
    // accepts ALL 8 events; without these overrides a Java callback bound to a
    // model/invoke event would be silently dropped (the trait default is a
    // no-op). Each mirrors the tool hooks: dispatch only when this rail was
    // registered for the matching event.
    async fn before_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::BeforeModelCall {
            let _ = self.dispatch(ctx);
        }
    }

    async fn after_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::AfterModelCall {
            let _ = self.dispatch(ctx);
        }
    }

    async fn on_model_exception(&self, ctx: &AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::OnModelException {
            let _ = self.dispatch(ctx);
        }
    }

    async fn before_invoke(&self, ctx: &AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::BeforeInvoke {
            let _ = self.dispatch(ctx);
        }
    }

    async fn after_invoke(&self, ctx: &AgentCallbackContext<'_>) {
        if self.event == AgentCallbackEvent::AfterInvoke {
            let _ = self.dispatch(ctx);
        }
    }
}
