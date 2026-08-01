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
//! - duplex (`"com/openjiuwen/jni/JniReActControllerAgent"`) → 4-arg
//!   `dispatchCallback(callback, inputsJson, exceptionMsg, agent)` where
//!   `agent` is the `GlobalRef` to the Java `ReActControllerAgent` instance
//!   passed at register time (the Java `this`); the duplex helper sets
//!   `ctx.agent = agent`, so `ctx.getAgent() instanceof DuplexHostAgent` holds
//!   and delegation rails (`InFlightLocalToolInterruptRail`) reach
//!   `getDuplexController().getConfig()`.
//!
//! The Java `dispatchCallback` helper rebuilds a Java `AgentCallbackContext`
//! from the JSON inputs + exception and calls `consumer.accept(ctx)`.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use async_trait::async_trait;

use jni::objects::JValue;

use openjiuwen_core::common::exception::{BaseError, StatusCode, build_error};
use openjiuwen_core::single_agent::rail::{AgentCallbackContext, AgentCallbackEvent, AgentRail};

/// Java class path of the singleagent dispatch helper.
pub const SINGLEAGENT_DISPATCH_CLASS: &str = "com/openjiuwen/jni/JniReActAgent";
/// Java class path of the duplex dispatch helper.
pub const DUPLEX_DISPATCH_CLASS: &str = "com/openjiuwen/jni/JniReActControllerAgent";

/// Wraps a Java `Consumer<AgentCallbackContext>` so Rust can fire it as an
/// `AgentRail`. `event` selects which of the rail's event methods should
/// actually call back (others are no-ops) — this matches Java's
/// `registerCallback(event, consumer, priority)` where one consumer is bound
/// to one event.
///
/// `dispatch_class` + `agent_ref` route the dispatch (see module docs):
/// singleagent passes `(SINGLEAGENT_DISPATCH_CLASS, None)`, duplex passes
/// `(DUPLEX_DISPATCH_CLASS, Some(java ReActControllerAgent GlobalRef))`.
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
    /// `ReActControllerAgent` `this` passed at register time). `None` for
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
            // - duplex (agent_ref present): 4-arg dispatchCallback(callback,
            //   inputsJson, exceptionMsg, agent) — sets ctx.agent so
            //   delegation rails reach getDuplexController().getConfig().
            // - singleagent (agent_ref absent): 3-arg dispatchCallback(callback,
            //   inputsJson, exceptionMsg) — agent-agnostic, isolated.
            let result: jni::errors::Result<()> = (|| {
                let class = env.find_class(self.dispatch_class)?;
                if let Some(agent_arc) = &self.agent_ref {
                    // Duplex: 4-arg, agent is the Java ReActControllerAgent.
                    env.call_static_method(
                        class,
                        "dispatchCallback",
                        "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;Ljava/lang/Object;)V",
                        &[
                            JValue::Object(self.callback_ref.as_ref()),
                            JValue::Object(&inputs_jstr),
                            JValue::Object(&exc_jstr),
                            JValue::Object(agent_arc.as_ref()),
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
