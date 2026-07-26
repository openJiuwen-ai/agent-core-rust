//! Node session façade - mirrors Java `com.openjiuwen.core.session.NodeSessionApi`.
//!
//! A thin, user-facing wrapper over an internal `NodeSession`: exposes the
//! node's identity (workflow id / component id / type / executable id / session
//! id), delegates state read/write and stream writes to the underlying session,
//! and routes `trace` / `trace_error` through the tracer utils (bridging the
//! `BaseSession` -> `TraceSession` gap via `BaseTraceAdapter`).
//!
//! `interact` / `user_latest_input` guard against stream mode (transform /
//! collect) by raising `CompSessionInteractError` - the same guard Java uses.
//! The non-stream-mode path creates a `WorkflowInteraction`; that class is
//! ported in a later commit, so until then `interact` raises
//! `CompSessionInteractError` with a "not yet ported" reason. The stream-mode
//! rejection (the tested behavior) is fully implemented here.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::common::exception::{BaseError, StatusCode, build_error_with_kv};
use crate::session::checkpointer::CheckpointSession;
use crate::session::internal::{BaseSession, BaseTraceAdapter, NodeSession};
use crate::session::state_traits::State;
use crate::session::stream::OutputSchema;
use crate::session::tracer::workflow_utils::{TraceSession, trace, trace_error};

/// Node session façade. Mirrors Java `NodeSessionApi`.
pub struct NodeSessionApi {
    inner: NodeSession,
    stream_mode: bool,
    description: String,
}

impl NodeSessionApi {
    /// Mirrors Java `NodeSessionApi(NodeSession session, boolean streamMode)`.
    /// The description is eagerly computed from the node's workflow/component
    /// ids (`[wf_id=...,comp_id=...]`).
    pub fn new(inner: NodeSession, stream_mode: bool) -> Self {
        let description = format!(
            "[wf_id={},comp_id={}]",
            inner.workflow_id(),
            inner.node_id().unwrap_or(""),
        );
        Self {
            inner,
            stream_mode,
            description,
        }
    }

    /// `NodeSessionApi(session)` -> `new(session, false)`.
    pub fn with_session(inner: NodeSession) -> Self {
        Self::new(inner, false)
    }

    /// Java `getInner()`.
    pub fn inner(&self) -> &NodeSession {
        &self.inner
    }

    // ---- identity (Java getters) ----

    /// Java `getWorkflowId()` -> `inner.workflowId()`.
    pub fn workflow_id(&self) -> &str {
        self.inner.workflow_id()
    }

    /// Java `getComponentId()` -> `inner.nodeId()`.
    pub fn component_id(&self) -> Option<&str> {
        self.inner.node_id()
    }

    /// Java `getComponentType()` -> `inner.nodeType()`.
    pub fn component_type(&self) -> Option<&str> {
        self.inner.node_type()
    }

    /// Java `getComponentDescrip()` (note: truncated name, preserved for
    /// parity) -> the precomputed `[wf_id=...,comp_id=...]` description.
    pub fn component_descrip(&self) -> &str {
        &self.description
    }

    /// Java `getExecutableId()` -> `inner.executableId()`.
    pub fn executable_id(&self) -> &str {
        self.inner.executable_id()
    }

    /// Java `getSessionId()` -> `inner.sessionId()`.
    pub fn session_id(&self) -> &str {
        self.inner.session_id()
    }

    // ---- state (Java delegates to inner.state()) ----

    /// Java `updateState(Map)` -> `inner.state().update(data)`.
    pub fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        self.inner.state().update(data)
    }

    /// Java `getState(Object key)` -> `inner.state().get(key)`.
    pub fn get_state(&self, key: &Value) -> Option<Value> {
        self.inner.state().get(key)
    }

    /// Java `updateGlobalState(Map)` -> `inner.state().updateGlobal(data)`.
    pub fn update_global_state(&self, data: Map<String, Value>) {
        self.inner.state().update_global(data);
    }

    /// Java `getGlobalState(Object key)` -> `inner.state().getGlobal(key)`.
    pub fn get_global_state(&self, key: &Value) -> Option<Value> {
        self.inner.state().get_global(key)
    }

    /// Java `dumpState()` -> `inner.state().dump()`.
    pub fn dump_state(&self) -> Map<String, Value> {
        self.inner.state().dump()
    }

    // ---- stream (Java getStreamWriter / getCustomWriter) ----

    /// Java `writeStream(Object data)` -> output writer `write(data)`. Synchronous
    /// (mirrors Java's blocking `writeStream`); no-op when the output writer is
    /// absent.
    pub fn write_stream(&self, data: OutputSchema) -> Result<(), BaseError> {
        if let Some(mgr) = self.inner.stream_writer_manager() {
            if let Some(w) = mgr.get_output_writer() {
                w.write_sync(data)?;
            }
        }
        Ok(())
    }

    /// Java `writeCustomStream(Map)` -> custom writer if present, else the
    /// output writer tagged `"custom"`.
    pub fn write_custom_stream(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        if let Some(mgr) = self.inner.stream_writer_manager() {
            if let Some(w) = mgr.get_custom_writer() {
                w.write_sync(OutputSchema::new("custom", 0, Value::Object(data)))?;
                return Ok(());
            }
            if let Some(w) = mgr.get_output_writer() {
                w.write_sync(OutputSchema::new("custom", 0, Value::Object(data)))?;
            }
        }
        Ok(())
    }

    // ---- tracing (Java TracerWorkflowUtils.trace / traceError) ----

    /// Java `trace(Map data)` -> `if (skipTrace) return; TracerWorkflowUtils.trace(inner, data)`.
    pub fn trace(&self, data: Value) {
        if self.inner.skip_trace() {
            return;
        }
        let adapter = BaseTraceAdapter::new(&self.inner);
        trace(&adapter, data);
    }

    /// Java `traceError(Exception)` -> `if (skipTrace) return; TracerWorkflowUtils.traceError(inner, error)`.
    pub fn trace_error(&self, error: BaseError) {
        if self.inner.skip_trace() {
            return;
        }
        let adapter = BaseTraceAdapter::new(&self.inner);
        trace_error(&adapter, error);
    }

    // ---- interaction (Java interact / userLatestInput) ----

    /// Java `interact(Object value)`. Stream mode is rejected with
    /// `CompSessionInteractError`; the non-stream path would build a
    /// `WorkflowInteraction` and wait, but that is ported in a later commit, so
    /// it currently raises `CompSessionInteractError` with a "not yet ported"
    /// reason.
    pub fn interact(&self, _value: Value) -> Result<Value, BaseError> {
        let comp_id = self.inner.node_id().unwrap_or("").to_string();
        let workflow = self.inner.workflow_id().to_string();
        if self.stream_mode {
            return Err(build_error_with_kv(
                StatusCode::CompSessionInteractError,
                "",
                &[
                    (
                        "reason",
                        Value::String(
                            "Interact during streaming process (transform or collect) is not supported."
                                .to_string(),
                        ),
                    ),
                    ("comp_id", Value::String(comp_id)),
                    ("workflow", Value::String(workflow)),
                ],
            ));
        }
        // WorkflowInteraction is ported in a later commit; until then interact
        // is a stub that raises the same status with a "not yet ported" reason.
        Err(build_error_with_kv(
            StatusCode::CompSessionInteractError,
            "",
            &[
                ("reason", Value::String("WorkflowInteraction not yet ported".to_string())),
                ("comp_id", Value::String(comp_id)),
                ("workflow", Value::String(workflow)),
            ],
        ))
    }

    // ---- misc (Java getCallbackManager / getEnv) ----

    /// Java `getCallbackManager()` -> `inner.callbackManager()`.
    pub fn callback_manager(&self) -> &crate::session::callback::CallbackManager {
        self.inner.callback_manager()
    }

    /// Java `getEnv(String key)` -> `inner.config().getEnv(key)` (Java null-guards
    /// `config()`; Rust `config()` is never null).
    pub fn env(&self, key: &str) -> Option<Value> {
        self.inner.config().get_env(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::agent_session::AgentSession;
    use crate::session::internal::WorkflowSession;

    fn node_api(stream_mode: bool, node_id: &str) -> NodeSessionApi {
        let parent: Arc<dyn BaseSession> =
            Arc::new(WorkflowSession::root(Some("wf-1"))) as Arc<dyn BaseSession>;
        let node = NodeSession::with_id(parent, node_id);
        NodeSessionApi::new(node, stream_mode)
    }

    #[test]
    fn identity_delegates_to_inner() {
        let api = node_api(false, "node-A");
        assert_eq!(api.workflow_id(), "wf-1");
        assert_eq!(api.component_id(), Some("node-A"));
        assert_eq!(api.executable_id(), "node-A");
        assert_eq!(api.session_id(), api.inner().session_id());
        assert_eq!(api.component_descrip(), "[wf_id=wf-1,comp_id=node-A]");
    }

    #[test]
    fn interact_rejected_in_stream_mode() {
        let api = node_api(true, "node-S");
        let err = api.interact(Value::Null).unwrap_err();
        assert_eq!(err.status(), StatusCode::CompSessionInteractError);
        // The stream-mode reason (not the "not yet ported" reason).
        let reason = err
            .params()
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        assert!(reason.contains("streaming"), "reason was: {reason}");
        assert_eq!(err.params().get("comp_id").and_then(|v| v.as_str()), Some("node-S"));
        assert_eq!(err.params().get("workflow").and_then(|v| v.as_str()), Some("wf-1"));
    }

    #[test]
    fn interact_non_stream_mode_is_not_yet_ported_stub() {
        let api = node_api(false, "node-N");
        let err = api.interact(Value::Null).unwrap_err();
        assert_eq!(err.status(), StatusCode::CompSessionInteractError);
        let reason = err
            .params()
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        assert!(reason.contains("not yet ported"), "reason was: {reason}");
    }

    #[test]
    fn state_round_trip_through_node() {
        // Use an AgentSession parent: its `create_node_state` returns `None`, so
        // the node SHARES the agent's simple `SessionState` (non-buffered) - the
        // update/get round-trip is then immediate. (A WorkflowSession parent
        // would give the node a `WorkflowCommitState` with commit-buffered
        // updates, where `update_global` is not visible to `get_global` until
        // `commit()` - also true in Java, so not a regression.)
        let parent: Arc<dyn BaseSession> =
            Arc::new(AgentSession::with_id("agent-1")) as Arc<dyn BaseSession>;
        let node = NodeSession::with_id(parent, "node-ST");
        let api = NodeSessionApi::with_session(node);

        // Global state.
        let mut g = Map::new();
        g.insert("gk".to_string(), Value::String("gv".to_string()));
        api.update_global_state(g);
        assert_eq!(
            api.get_global_state(&Value::String("gk".to_string())),
            Some(Value::String("gv".to_string()))
        );

        // Local (comp) state update + get.
        let mut c = Map::new();
        c.insert("ck".to_string(), Value::Number(42.into()));
        api.update_state(c).unwrap();
        assert_eq!(
            api.get_state(&Value::String("ck".to_string())),
            Some(Value::Number(42.into()))
        );

        // dump wraps the global map under GLOBAL_STATE_KEY ("global_state").
        let dumped = api.dump_state();
        let global = dumped
            .get("global_state")
            .and_then(|v| v.as_object())
            .expect("global_state partition present");
        assert!(global.contains_key("gk"));
        assert!(global.contains_key("ck"));
    }
}
