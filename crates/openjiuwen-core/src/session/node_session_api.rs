//! Node session façade - mirrors Java `com.openjiuwen.core.session.NodeSessionApi`.
//!
//! A thin, user-facing wrapper over an internal `NodeSession`: exposes the
//! node's identity (workflow id / component id / type / executable id / session
//! id), delegates state read/write and stream writes to the underlying session,
//! and routes `trace` / `trace_error` / `interact` through the tracer utils +
//! interaction layer (bridging the `BaseSession` -> `TraceSession` gap via
//! `BaseTraceAdapter`).
//!
//! `interact` / `user_latest_input` guard against stream mode (transform /
//! collect) by raising `CompSessionInteractError` (the `StreamModeRejected`
//! variant) - the same guard Java uses. The non-stream path builds a
//! `WorkflowInteraction` over a clone of the inner `NodeSession` (shares the
//! same state/parent via `Arc`), calls `wait_user_inputs` / `user_latest_input`,
//! traces the returned inputs, and propagates the `GraphInterrupt` as the
//! `Interrupt` variant (Java throws `GraphInterruptRuntimeWrapper`).
//!
//! The `WorkflowInteraction` is built on first use and then **cached** on the
//! wrapper (Python `Session._interaction`, `node.py:15/45-46`) - see the
//! `interaction` field for why a per-call rebuild is not equivalent.

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::store::checkpoint::CheckpointSession;
use crate::session::interaction::{Interaction, InteractionError, WorkflowInteraction};
use crate::session::internal::{BaseSession, BaseTraceAdapter, NodeSession};
use crate::session::state_traits::State;
use crate::session::stream::OutputSchema;
use crate::session::tracer::workflow_utils::{
    trace, trace_component_interactive_inputs, trace_error, TraceSession,
};

/// Node session façade. Mirrors Java `NodeSessionApi`.
pub struct NodeSessionApi {
    inner: NodeSession,
    stream_mode: bool,
    description: String,
    /// Python `self._interaction` (`node.py:15`, lazily built at `:45-46`): the
    /// `WorkflowInteraction` is created once and **reused** for the rest of the
    /// node invocation.
    ///
    /// C42 fidelity fix: rebuilding it per call is *not* equivalent. The
    /// interaction's `idx` is what makes the second `interact` of a resumed run
    /// interrupt (Python's `InteractiveNode4Cp` calls `interact` twice), and a
    /// rebuild re-reads the node's queued inputs from state with a fresh
    /// `idx = 0` — handing out the same element again and completing the run
    /// instead of suspending it.
    interaction: Mutex<Option<Arc<WorkflowInteraction>>>,
}

/// Error surface of `NodeSessionApi::interact` / `user_latest_input`. Java
/// distinguishes two thrown kinds:
/// - `ErrorHelper.buildError(COMP_SESSION_INTERACT_ERROR, ...)` for the
///   stream-mode guard — a real error status (`StreamModeRejected`).
/// - `GraphInterruptRuntimeWrapper(GraphInterrupt(Interrupt(...)))` for the
///   no-input control-flow signal — NOT an error status, a recoverable
///   interrupt the graph engine catches (`Interrupt`). Rust keeps both
///   type-distinct so callers can `match` without downcasting.
#[derive(Debug)]
pub enum NodeSessionInteractError {
    /// Stream-mode guard (Java `CompSessionInteractError`). Carries the
    /// rendered reason + comp_id + workflow so the caller can surface them.
    StreamModeRejected {
        reason: String,
        comp_id: String,
        workflow: String,
    },
    /// Graph control-flow interrupt (Java `GraphInterrupt`). The graph engine
    /// recovers from this with the carried `Interrupt(outputData)` value.
    Interrupt(crate::session::interrupt::GraphInterrupt),
}

impl std::fmt::Display for NodeSessionInteractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StreamModeRejected { reason, .. } => write!(f, "{}", reason),
            Self::Interrupt(g) => write!(f, "{}", g),
        }
    }
}

impl std::error::Error for NodeSessionInteractError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupt(g) => Some(g),
            _ => None,
        }
    }
}

impl From<&NodeSessionInteractError> for BaseError {
    /// Render the stream-mode rejection back into a `BaseError` (parity with
    /// Java's `CompSessionInteractError`). `Interrupt` is a control-flow signal,
    /// not a `BaseError` — callers match on it, not render it.
    fn from(err: &NodeSessionInteractError) -> Self {
        match err {
            NodeSessionInteractError::StreamModeRejected {
                reason,
                comp_id,
                workflow,
            } => build_error_with_kv(
                StatusCode::CompSessionInteractError,
                "",
                &[
                    ("reason", Value::String(reason.clone())),
                    ("comp_id", Value::String(comp_id.clone())),
                    ("workflow", Value::String(workflow.clone())),
                ],
            ),
            // Interrupt as a BaseError would lose the recoverable type; render
            // its message but keep the GraphInterrupt as the cause so callers
            // can downcast it back out.
            NodeSessionInteractError::Interrupt(g) => {
                crate::common::exception::build_error_with_cause(
                    StatusCode::CompSessionInteractError,
                    g.to_string(),
                    g.clone(),
                )
            }
        }
    }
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
            interaction: Mutex::new(None),
        }
    }

    /// Python `if self._interaction is None: self._interaction =
    /// WorkflowInteraction(self._inner)` (`node.py:45-46`) — build once, reuse.
    ///
    /// A poisoned lock is recovered rather than panicked on (`into_inner`): the
    /// guarded value is just a cache, so there is nothing to protect against
    /// besides the poison flag itself.
    fn workflow_interaction(&self) -> Arc<WorkflowInteraction> {
        let mut guard = self
            .interaction
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = guard.as_ref() {
            return existing.clone();
        }
        let session: Arc<dyn BaseSession> = Arc::new(self.inner.clone()) as Arc<dyn BaseSession>;
        let created = Arc::new(WorkflowInteraction::new(session));
        *guard = Some(created.clone());
        created
    }

    /// `NodeSessionApi(session)` -> `new(session, false)`.
    pub fn with_session(inner: NodeSession) -> Self {
        Self::new(inner, false)
    }

    /// The stream-in flag the wrapper was built with (Python
    /// `Session(session, stream_mode)`, node.py:14 — the interact guard reads
    /// it; the component layer's `on_*` hooks set it per ability,
    /// component.py:99/106/114/121). C26 accessor (Java `isStreamMode()`).
    pub fn stream_mode(&self) -> bool {
        self.stream_mode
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

    /// Stream-mode rejection shared by `interact` / `user_latest_input`. Java
    /// builds the `CompSessionInteractError` with `reason` + `comp_id` +
    /// `workflow`; Rust carries the same three in `StreamModeRejected`.
    fn stream_mode_rejected(&self) -> NodeSessionInteractError {
        NodeSessionInteractError::StreamModeRejected {
            reason: "Interact during streaming process (transform or collect) is not supported."
                .to_string(),
            comp_id: self.inner.node_id().unwrap_or("").to_string(),
            workflow: self.inner.workflow_id().to_string(),
        }
    }

    /// Java `interact(Object value) -> <T> userInputs`. Stream mode is rejected
    /// (`StreamModeRejected`); otherwise build a `WorkflowInteraction` over a
    /// clone of the inner `NodeSession` (shares state + parent via `Arc`), call
    /// `wait_user_inputs`, trace the returned inputs, and propagate the
    /// `GraphInterrupt` as `Interrupt`.
    ///
    /// `WorkflowInteraction` is built lazily on the first call and cached for
    /// the rest of this wrapper's life (Python `self._interaction`), so the
    /// interaction's cursor advances across calls — see the `interaction` field.
    pub fn interact(&self, value: Value) -> Result<Value, NodeSessionInteractError> {
        if self.stream_mode {
            return Err(self.stream_mode_rejected());
        }
        let interaction = self.workflow_interaction();
        let user_inputs = match interaction.wait_user_inputs(value) {
            Ok(v) => v,
            Err(InteractionError::Graph(g)) => return Err(NodeSessionInteractError::Interrupt(g)),
            // WorkflowInteraction only raises Graph; Agent can't occur here.
            Err(other) => unreachable!("WorkflowInteraction raised {other:?}, expected Graph"),
        };
        if !self.inner.skip_trace() {
            let adapter = BaseTraceAdapter::new(&self.inner);
            trace_component_interactive_inputs(&adapter, user_inputs.clone(), true);
        }
        Ok(user_inputs)
    }

    /// Java `userLatestInput(Object value) -> <T> userInputs`. Same guard + flow
    /// as `interact`, but calls `user_latest_input` (returns the last queued
    /// input without consuming the queue; raises `GraphInterrupt` when none).
    pub fn user_latest_input(&self, value: Value) -> Result<Value, NodeSessionInteractError> {
        if self.stream_mode {
            return Err(self.stream_mode_rejected());
        }
        let interaction = self.workflow_interaction();
        let user_inputs = match interaction.user_latest_input(value) {
            Ok(v) => v,
            Err(InteractionError::Graph(g)) => return Err(NodeSessionInteractError::Interrupt(g)),
            Err(other) => unreachable!("WorkflowInteraction raised {other:?}, expected Graph"),
        };
        if !self.inner.skip_trace() {
            let adapter = BaseTraceAdapter::new(&self.inner);
            trace_component_interactive_inputs(&adapter, user_inputs.clone(), true);
        }
        Ok(user_inputs)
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
    use serde_json::json;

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
        match err {
            NodeSessionInteractError::StreamModeRejected {
                reason,
                comp_id,
                workflow,
            } => {
                assert!(reason.contains("streaming"), "reason was: {reason}");
                assert_eq!(comp_id, "node-S");
                assert_eq!(workflow, "wf-1");
            }
            other => panic!("expected StreamModeRejected, got {other:?}"),
        }
        // user_latest_input shares the same guard.
        match api.user_latest_input(Value::Null).unwrap_err() {
            NodeSessionInteractError::StreamModeRejected { reason, .. } => {
                assert!(reason.contains("streaming"));
            }
            other => panic!("expected StreamModeRejected, got {other:?}"),
        }
    }

    #[test]
    fn interact_non_stream_raises_graph_interrupt_when_no_input() {
        // WorkflowSession parent -> node has a WorkflowCommitState (workflow
        // state partition). No seeded INTERACTIVE_INPUT -> getWorkflowInteractiveInput
        // returns None -> wait_user_inputs raises GraphInterrupt (propagated as
        // Interrupt). The Interrupt carries the outputData {type,index,payload}.
        let api = node_api(false, "node-N");
        let err = api.interact(json!("reply")).unwrap_err();
        match err {
            NodeSessionInteractError::Interrupt(g) => {
                let v = g.value().expect("GraphInterrupt carries Interrupt");
                assert_eq!(v.0["type"], json!(crate::common::constants::INTERACTION));
                assert_eq!(v.0["payload"]["value"], json!("reply"));
                // NodeSession -> node_executable_id is Some -> node_id branch.
                assert_eq!(v.0["payload"]["id"], json!("node-N"));
            }
            other => panic!("expected Interrupt, got {other:?}"),
        }
    }

    #[test]
    fn interact_returns_queued_workflow_input() {
        // Seed INTERACTIVE_INPUT on the parent's workflow partition BEFORE
        // building the node, then COMMIT it (update_workflow only buffers by
        // node_id; commit_workflow flushes it so getWorkflowInteractiveInput's
        // get_workflow read sees it). The node shares the parent's
        // WorkflowCommitState (create_node_state returns Some with the same
        // shared workflow_state Arc), so the seeded input is visible. interact
        // returns it (no interrupt); a second interact finds none (seed
        // consumed + cleared) -> GraphInterrupt.
        //
        // Java `getWorkflowInteractiveInput` returns the seeded value verbatim
        // (the Object under INTERACTIVE_INPUT), so a scalar seed surfaces as a
        // scalar — matches `WorkflowInteraction.wait_user_inputs` returning
        // `getNextInteractiveInput()` (the whole seeded default input).
        use crate::common::constants::INTERACTIVE_INPUT;
        use crate::session::state_traits::State;
        let parent: Arc<dyn BaseSession> =
            Arc::new(WorkflowSession::root(Some("wf-q"))) as Arc<dyn BaseSession>;
        let mut seed = Map::new();
        seed.insert(INTERACTIVE_INPUT.to_string(), json!("queued"));
        parent.shared_state().update_workflow(seed);
        parent.shared_state().commit_workflow();
        let node = NodeSession::with_id(parent, "node-Q");
        let api = NodeSessionApi::with_session(node);

        let got = api.interact(json!("_")).unwrap();
        assert_eq!(got, json!("queued"));
        // Second call: queue exhausted + seed cleared -> GraphInterrupt.
        let err = api.interact(json!("_")).unwrap_err();
        assert!(matches!(err, NodeSessionInteractError::Interrupt(_)));
    }

    #[test]
    fn interact_interrupt_renders_to_base_error_with_cause() {
        // The Interrupt is a control-flow signal, but a caller that wants a
        // single `BaseError` can convert it (carrying the GraphInterrupt as the
        // source, so it stays downcast-recoverable).
        use crate::graph::GraphInterrupt;
        let api = node_api(false, "node-R");
        let err = api.interact(json!("v")).unwrap_err();
        let base: BaseError = (&err).into();
        assert_eq!(base.status(), StatusCode::CompSessionInteractError);
        // Source is the GraphInterrupt (downcast-recoverable).
        let src = std::error::Error::source(&base).expect("cause present");
        assert!(src.downcast_ref::<GraphInterrupt>().is_some());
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
