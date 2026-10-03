//! Internal session types - mirrors Java `com.openjiuwen.core.session.internal`.
//!
//! Java's `internal` package has `BaseSession` (abstract class implements
//! `Session`) + `NodeSession` / `SubWorkflowSession` / `WorkflowSession`
//! (concrete). Rust translates the abstract class to a trait:
//! `BaseSession: CheckpointSession` (Java "BaseSession implements Session" -
//! the checkpoint surface IS the session surface), so one impl block per type
//! satisfies both traits. The Java `instanceof` checks become default trait
//! methods (`executable_id` / `node_executable_id` / `create_node_state` /
//! `parent` / `skip_trace` / `node_id` / ...) that subclasses override instead
//! of downcast - no `Any`, no reflection.
//!
//! `BaseTraceAdapter` bridges a `&dyn BaseSession` to `TracerWorkflowUtils`
//! (which consume `&dyn TraceSession`) without making every base session
//! double-impl `TraceSession` (which would ambiguously collide with
//! `CheckpointSession` methods of the same name).
//!
//! Deferral: `WrappedSession` / `StateSession` / `RouterSession` (the wrapper
//! hierarchy for routing/branching components) are NOT sunk here - they add a
//! second trait layer whose only consumer would be `RouterSession` (a no-op
//! router with no test coverage). `RouterSession`'s no-op stream/interact
//! semantics need the `WrappedSession` method set; tracked for a follow-up.
//! The three concrete base sessions cover the tested capability surface
//! (workflow / node / sub-workflow execution + checkpointing).

use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::graph::ActorManager;
use crate::session::callback::CallbackManager;
use crate::session::interaction::InteractiveInput;
use crate::store::checkpoint::{
    get_default_checkpointer, CheckpointSession, SharedCheckpointer,
};
use crate::session::config::Config;
use crate::common::constants::INTERACTIVE_INPUT;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::session::state_traits::{
    InMemoryState, RecoverableState, State, WorkflowCommitState,
};
use crate::session::stream_emitter::StreamWriterManager;
use crate::session::tracer::span::SpanKind;
use crate::session::tracer::tracer::Tracer;
use crate::session::tracer::workflow_utils::TraceSession;

/// Internal base session abstraction. Mirrors Java
/// `com.openjiuwen.core.session.BaseSession` (abstract class implements
/// `Session`). Extends `CheckpointSession` so a single `impl BaseSession` +
/// `impl CheckpointSession` pair per concrete type covers both the session and
/// checkpoint surfaces.
///
/// The four Java abstract accessors (`tracer` / `streamWriterManager` /
/// `callbackManager` / `checkpointer`) are required trait methods with
/// BORROWED returns (so delegation and the trace adapter work without per-call
/// Arc churn). `shared_state` gives the owned-`Arc` view that
/// `NodeSession` construction needs to branch/share the parent's state.
pub trait BaseSession: CheckpointSession {
    // ---- required accessors (Java abstract) ----
    fn tracer(&self) -> Option<&Tracer>;
    fn stream_writer_manager(&self) -> Option<&StreamWriterManager>;
    fn callback_manager(&self) -> &CallbackManager;
    fn checkpointer(&self) -> Option<&SharedCheckpointer>;
    /// Config view (tracer/agent surface). Lives here, not on
    /// `CheckpointSession`: after the checkpointer seam narrowed to a
    /// Value-only view, session-domain types (`Config`) stay on the session
    /// side of the seam.
    fn config(&self) -> &Config;
    /// State view (tracer/agent surface). Same seam reasoning as `config` -
    /// the checkpointer consumes `state_map`/`set_state_map` Values instead.
    fn state(&self) -> &dyn State;
    /// Owned-`Arc` view of the state. Distinct from the `state` accessor
    /// above (a borrow) because `NodeSession` must hold an `Arc<dyn State>` for
    /// its node-scoped (or shared) state field.
    fn shared_state(&self) -> Arc<dyn State>;

    // ---- Java concrete defaults ----
    /// Java `actorManager()` default `null`.
    fn actor_manager(&self) -> Option<Arc<dyn ActorManager>> {
        None
    }
    /// Java `close()` default no-op.
    fn close(&self) {}

    // ---- promoted from instanceof checks (defaults) ----
    /// Java `executableId()`: NodeSession -> its executable id; else session id.
    fn executable_id(&self) -> &str {
        self.session_id()
    }
    /// Main workflow id. Default `""`; WorkflowSession overrides.
    fn main_workflow_id(&self) -> &str {
        ""
    }
    /// Workflow nesting depth. Default 0 (WorkflowSession root).
    fn workflow_nesting_depth(&self) -> i32 {
        0
    }
    /// This session's executable id when it is a NodeSession (the parent-id a
    /// child node would inherit). Replaces Java's `createParentId(session)`
    /// `instanceof NodeSession` check. `None` for non-NodeSession.
    fn node_executable_id(&self) -> Option<&str> {
        None
    }
    /// Create a node-scoped child state if this session's state is
    /// workflow-scoped (`WorkflowCommitState`), else `None` (caller reuses the
    /// parent's state). Replaces Java's `state instanceof WorkflowStateCollection`.
    fn create_node_state(&self, _node_id: &str, _parent_id: &str) -> Option<Arc<dyn State>> {
        None
    }
    /// Parent session (NodeSession/WorkflowSession hold one).
    fn parent(&self) -> Option<Arc<dyn BaseSession>> {
        None
    }
    /// Whether trace ops should be skipped (NodeSession.skipTrace).
    fn skip_trace(&self) -> bool {
        false
    }
    /// Node id (NodeSession only).
    fn node_id(&self) -> Option<&str> {
        None
    }
    /// The node-scoped view of this session when it IS a `NodeSession`
    /// (Python `isinstance(session, NodeSession)` — the component layer's
    /// session type-gate, `workflow/components/component.py:96,102,110,118`).
    /// `None` for every non-node session. Promoted-probe convention (same
    /// section as `node_id`); the returned handle is cheap to clone (all
    /// `Arc`/`String` fields) — C26.
    fn as_node_session(&self) -> Option<&NodeSession> {
        None
    }
    /// The sub-workflow view of this session when it IS a
    /// `SubWorkflowSession` (Python `isinstance(session, SubWorkflowSession)`
    /// — the `Workflow.compile` nesting-depth gate, `_workflow.py:295-303`).
    /// `None` for every other session; `as_node_session()`'s sibling in the
    /// promoted-probe convention (a `SubWorkflowSession` answers BOTH, since
    /// it composes a `NodeSession`) — C28.
    fn as_sub_workflow_session(&self) -> Option<&SubWorkflowSession> {
        None
    }
    /// Node type (NodeSession only).
    fn node_type(&self) -> Option<&str> {
        None
    }
    /// Parent node id for tracing (NodeSession: its parent_id; else "").
    fn parent_id(&self) -> &str {
        ""
    }
    /// The session's current agent span (AgentSession root span) - parent for
    /// decorator-created child spans. `None` for non-AgentSession sessions.
    fn current_span(&self) -> Option<SpanKind> {
        None
    }

    /// Manual upcast to `&dyn CheckpointSession` (rust 1.75 has no trait
    /// upcasting coercion, so `&dyn BaseSession` cannot implicitly become
    /// `&dyn CheckpointSession`). Used by the interaction layer to pass the
    /// session to `Checkpointer::interrupt_agent_execute`. Required (not a
    /// default) because the `&Self -> &dyn CheckpointSession` coercion needs
    /// `Self: Sized`, which only holds in concrete impl blocks.
    fn as_checkpoint_session(&self) -> &dyn CheckpointSession;
}

/// Bridge a `&dyn BaseSession` to `&dyn TraceSession` for `TracerWorkflowUtils`.
/// Adapts the base-session accessors (which are split across `BaseSession` +
/// its `CheckpointSession` supertrait) to the single `TraceSession` surface the
/// tracer utils consume.
pub struct BaseTraceAdapter<'a>(&'a dyn BaseSession);

impl<'a> BaseTraceAdapter<'a> {
    pub fn new(session: &'a dyn BaseSession) -> Self {
        Self(session)
    }
}

impl<'a> TraceSession for BaseTraceAdapter<'a> {
    fn tracer(&self) -> Option<&Tracer> {
        self.0.tracer()
    }
    fn session_id(&self) -> &str {
        self.0.session_id()
    }
    fn config(&self) -> &Config {
        self.0.config()
    }
    fn state(&self) -> &dyn State {
        self.0.state()
    }
    fn workflow_id(&self) -> &str {
        self.0.workflow_id()
    }
    fn executable_id(&self) -> &str {
        self.0.executable_id()
    }
    fn parent_id(&self) -> &str {
        self.0.parent_id()
    }
    fn node_id(&self) -> Option<&str> {
        self.0.node_id()
    }
    fn node_type(&self) -> Option<&str> {
        self.0.node_type()
    }
    fn skip_trace(&self) -> bool {
        self.0.skip_trace()
    }
    fn current_span(&self) -> Option<SpanKind> {
        self.0.current_span()
    }
}

// ---------------------------------------------------------------------------
// Interactive-resume helper (C42)
// ---------------------------------------------------------------------------

/// Seed one node's `INTERACTIVE_INPUT` queue from a resumed `user_inputs`
/// entry (Python `WorkflowStorage.recover`, `checkpointer/inmemory.py:480-487`):
///
/// ```python
/// node_session = NodeSession(session, node_id)
/// interactive_input = node_session.state().get(INTERACTIVE_INPUT)
/// if isinstance(interactive_input, list):
///     interactive_input.append(value)
///     node_session.state().update({INTERACTIVE_INPUT: interactive_input})
/// else:
///     node_session.state().update({INTERACTIVE_INPUT: [value]})
/// ```
///
/// `NodeSession(session, node_id)` derives its scope the same way
/// [`NodeSession::new`] does (`create_parent_id`/`create_executable_id`,
/// `internal/workflow.py:96-101`): the parent id is the session's own
/// executable id when the session is a node session, else empty — so a root
/// workflow session scopes the queue under `node_id` while a sub-workflow
/// session scopes it under `"<sub executable id>.<node_id>"`. Both consumers
/// (`WorkflowSession` / `SubWorkflowSession`) reach the node state through
/// their own [`BaseSession`] surface, which keeps the `instanceof` branch in
/// `node_executable_id()`.
///
/// The write lands in the **comp** partition under the node's scope (the
/// `State::update` wrapping rule), which is exactly where
/// `WorkflowInteraction::init_interactive_inputs` reads it back from.
///
/// `commit` is deliberately *not* called here: Python commits once after the
/// whole `user_inputs` loop (`session.state().commit()`), which
/// [`route_interactive_inputs`] issues at the end.
fn append_node_interactive_input(
    session: &dyn BaseSession,
    node_id: &str,
    value: Value,
) -> Result<(), BaseError> {
    let parent_id = session.node_executable_id().unwrap_or("");
    let executable_id = if parent_id.is_empty() {
        node_id.to_string()
    } else {
        format!("{parent_id}.{node_id}")
    };
    // Python would `AttributeError` on a state without `create_node_state`;
    // the seam's `None` is the promoted-probe shape (`create_node_state` on a
    // non-workflow parent shares the parent state instead).
    let node_state = session
        .create_node_state(&executable_id, parent_id)
        .ok_or_else(|| {
            build_error(
                StatusCode::SessionError,
                "session state does not support per-node interactive input",
            )
        })?;
    let key = Value::String(INTERACTIVE_INPUT.to_string());
    let next = match node_state.get(&key) {
        Some(Value::Array(mut list)) => {
            list.push(value);
            Value::Array(list)
        }
        // `isinstance(interactive_input, list)` is False for anything else -
        // including an existing non-list value, which Python overwrites.
        _ => Value::Array(vec![value]),
    };
    let mut data = Map::new();
    data.insert(INTERACTIVE_INPUT.to_string(), next);
    node_state.update(data)
}

/// Python `WorkflowStorage.recover`'s input half
/// (`checkpointer/inmemory.py:475-488`), the session-side decode behind
/// [`CheckpointSession::seed_interactive_inputs`]:
///
/// ```python
/// if inputs.raw_inputs is not None:
///     session.state().update_and_commit_workflow_state({INTERACTIVE_INPUT: inputs.raw_inputs})
/// else:
///     for node_id, value in inputs.user_inputs.items():
///         ...append onto node_id's queue...
///     session.state().commit()
/// ```
///
/// Every step goes through the session's own `state()` / `create_node_state`,
/// so one body serves both workflow-scoped session types (their partitions are
/// the same `Arc`s the engine writes to). `inputs` is the
/// `{user_inputs, raw_inputs}` wire shape; `graph::graph` and
/// `workflow::engine` gate the resume branch on
/// [`InteractiveInput::is_serialized_shape`], so a shape that reaches here but
/// fails to deserialize is a malformed payload.
fn route_interactive_inputs(session: &dyn BaseSession, inputs: &Value) -> Result<(), BaseError> {
    let interactive = InteractiveInput::from_value(inputs.clone()).ok_or_else(|| {
        build_error(
            StatusCode::SessionError,
            "malformed interactive input on workflow resume",
        )
    })?;
    if let Some(raw) = interactive.raw_inputs() {
        let mut data = Map::new();
        data.insert(INTERACTIVE_INPUT.to_string(), raw.clone());
        session.state().update_and_commit_workflow_state(data);
        return Ok(());
    }
    // `user_inputs` iteration order is unspecified here (Python's dict order)
    // - each entry writes an independent node scope, so the order cannot
    // affect the result.
    for (node_id, value) in interactive.user_inputs() {
        append_node_interactive_input(session, node_id, value.clone())?;
    }
    session.state().commit();
    Ok(())
}

// ---------------------------------------------------------------------------
// NodeSession
// ---------------------------------------------------------------------------

/// Node-scoped session. Mirrors Java `internal.NodeSession`. Holds a node id,
/// an executable id (`parent_executable.node_id`), an inherited or node-scoped
/// state, and the workflow lineage (workflow id / depth / main workflow id).
///
/// `Clone` is cheap (all fields are `Arc`/`String`/scalar): cloning yields
/// another handle to the SAME shared state + parent session. Used by
/// `NodeSessionApi::interact` to build a short-lived `WorkflowInteraction`
/// (`Arc::new(self.inner.clone())`) without moving out of the API struct.
#[derive(Clone)]
pub struct NodeSession {
    node_id: String,
    node_type: Option<String>,
    executable_id: String,
    parent_id: String,
    state: Arc<dyn State>,
    parent_session: Arc<dyn BaseSession>,
    workflow_id: String,
    workflow_nesting_depth: i32,
    main_workflow_id: String,
    skip_trace: bool,
}

impl NodeSession {
    /// Mirrors Java `NodeSession(BaseSession session, String nodeId, String
    /// nodeType, boolean skipTrace)`.
    pub fn new(
        session: Arc<dyn BaseSession>,
        node_id: &str,
        node_type: Option<&str>,
        skip_trace: bool,
    ) -> Self {
        // Java `createParentId(session)`: NodeSession -> executableId, else "".
        let parent_id = session.node_executable_id().unwrap_or("").to_string();
        // Java `createExecutableId(nodeId, parentId)`:
        //   parentId.nonEmpty ? "parentId.nodeId" : nodeId.
        let executable_id = if !parent_id.is_empty() {
            format!("{}.{}", parent_id, node_id)
        } else {
            node_id.to_string()
        };
        // Java: `session.state() instanceof WorkflowStateCollection
        //        ? createNodeState(eId, pId) : session.state()`. Rust:
        // `create_node_state` returns `Some` when the parent's state is a
        // `WorkflowCommitState`; else share the parent's state.
        let state = session
            .create_node_state(&executable_id, &parent_id)
            .unwrap_or_else(|| session.shared_state());
        // Java lineage inheritance (instanceof NodeSession / WorkflowSession /
        // else fallback workflowId=sessionId, depth=0). Promoted to trait
        // methods with defaults: a non-workflow parent (AgentSession) has
        // `workflow_id() == session_id()` and `depth() == 0`, so the fallback
        // (workflowId=sessionId) is mirrored by taking the parent's workflow_id
        // when non-empty, else session_id.
        let workflow_id = if session.workflow_id().is_empty() {
            session.session_id().to_string()
        } else {
            session.workflow_id().to_string()
        };
        let workflow_nesting_depth = session.workflow_nesting_depth();
        let main_workflow_id = if session.main_workflow_id().is_empty() {
            workflow_id.clone()
        } else {
            session.main_workflow_id().to_string()
        };
        Self {
            node_id: node_id.to_string(),
            node_type: node_type.map(|s| s.to_string()),
            executable_id,
            parent_id,
            state,
            parent_session: session,
            workflow_id,
            workflow_nesting_depth,
            main_workflow_id,
            skip_trace,
        }
    }

    /// `NodeSession(session, nodeId, nodeType)` -> `new(session, nodeId, Some(nodeType), false)`.
    pub fn with_type(session: Arc<dyn BaseSession>, node_id: &str, node_type: &str) -> Self {
        Self::new(session, node_id, Some(node_type), false)
    }

    /// `NodeSession(session, nodeId)` -> `new(session, nodeId, None, false)`.
    pub fn with_id(session: Arc<dyn BaseSession>, node_id: &str) -> Self {
        Self::new(session, node_id, None, false)
    }

    pub fn parent_session(&self) -> &Arc<dyn BaseSession> {
        &self.parent_session
    }

    /// Java `nodeConfig()`: `config.getWorkflowConfig(workflowId).spec.compConfigs
    /// .get(nodeId)`. Java has an `instanceof WorkflowConfig` typed branch +
    /// a Map fallback; `Config::get_workflow_config` returns an opaque `Value`
    /// (never a typed `WorkflowConfig`), so only the Map fallback applies:
    /// `workflowConfig["spec"]["compConfigs" | "comp_configs"][nodeId]`.
    pub fn node_config(&self) -> Option<Value> {
        let wf_cfg = self
            .parent_session
            .config()
            .get_workflow_config(&self.workflow_id)?;
        let spec = wf_cfg.get("spec")?;
        let spec_obj = spec.as_object()?;
        let comp_configs = spec_obj
            .get("compConfigs")
            .or_else(|| spec_obj.get("comp_configs"))?;
        comp_configs
            .as_object()
            .and_then(|m| m.get(&self.node_id))
            .cloned()
    }
}

impl CheckpointSession for NodeSession {
    fn session_id(&self) -> &str {
        self.parent_session.session_id()
    }
    fn state_map(&self) -> Map<String, Value> {
        self.state.get_state()
    }
    fn set_state_map(&self, state: Map<String, Value>) {
        self.state.set_state(state)
    }
    fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        self.state.update(data)
    }
    fn force_delete_workflow_state(&self) -> bool {
        self.parent_session.config().force_delete_workflow_state()
    }
    fn workflow_id(&self) -> &str {
        &self.workflow_id
    }
}

impl BaseSession for NodeSession {
    fn tracer(&self) -> Option<&Tracer> {
        self.parent_session.tracer()
    }
    fn stream_writer_manager(&self) -> Option<&StreamWriterManager> {
        self.parent_session.stream_writer_manager()
    }
    fn callback_manager(&self) -> &CallbackManager {
        self.parent_session.callback_manager()
    }
    fn checkpointer(&self) -> Option<&SharedCheckpointer> {
        self.parent_session.checkpointer()
    }
    fn config(&self) -> &Config {
        self.parent_session.config()
    }
    fn state(&self) -> &dyn State {
        &*self.state
    }
    fn shared_state(&self) -> Arc<dyn State> {
        self.state.clone()
    }
    fn as_checkpoint_session(&self) -> &dyn CheckpointSession {
        self
    }
    fn actor_manager(&self) -> Option<Arc<dyn ActorManager>> {
        self.parent_session.actor_manager()
    }

    fn executable_id(&self) -> &str {
        &self.executable_id
    }
    fn main_workflow_id(&self) -> &str {
        &self.main_workflow_id
    }
    fn workflow_nesting_depth(&self) -> i32 {
        self.workflow_nesting_depth
    }
    fn node_executable_id(&self) -> Option<&str> {
        Some(&self.executable_id)
    }
    fn create_node_state(&self, node_id: &str, parent_id: &str) -> Option<Arc<dyn State>> {
        self.parent_session.create_node_state(node_id, parent_id)
    }
    fn parent(&self) -> Option<Arc<dyn BaseSession>> {
        Some(self.parent_session.clone())
    }
    fn skip_trace(&self) -> bool {
        self.skip_trace
    }
    fn node_id(&self) -> Option<&str> {
        Some(&self.node_id)
    }
    fn as_node_session(&self) -> Option<&NodeSession> {
        Some(self)
    }
    fn node_type(&self) -> Option<&str> {
        self.node_type.as_deref()
    }
    fn current_span(&self) -> Option<SpanKind> {
        self.parent_session.current_span()
    }
    fn parent_id(&self) -> &str {
        &self.parent_id
    }
}

// ---------------------------------------------------------------------------
// SubWorkflowSession
// ---------------------------------------------------------------------------

/// Sub-workflow session. Mirrors Java `internal.SubWorkflowSession extends
/// NodeSession`. Rust composes a `NodeSession` (no inheritance) and delegates
/// the base-session surface to it, overriding `workflow_id` /
/// `workflow_nesting_depth` / `actor_manager` / `close`.
pub struct SubWorkflowSession {
    node: NodeSession,
    sub_workflow_id: String,
    sub_workflow_nesting_depth: i32,
    actor_manager: Mutex<Option<Arc<dyn ActorManager>>>,
}

impl SubWorkflowSession {
    /// Mirrors Java `SubWorkflowSession(BaseSession session, String nodeId,
    /// String nodeType, String workflowId)`.
    pub fn new(
        session: Arc<dyn BaseSession>,
        node_id: &str,
        node_type: Option<&str>,
        workflow_id: &str,
    ) -> Self {
        // Java `resolveParentSession(session)`: NodeSession with a parent ->
        // the parent; else the session itself.
        let resolved = session.parent().unwrap_or_else(|| session.clone());
        let node = NodeSession::new(resolved, node_id, node_type, false);
        // Java: depth = WorkflowSession ? wf.depth()+1
        //                  : NodeSession ? ns.depth()+1 : 1.
        // Promoted: `workflow_nesting_depth()` defaults to 0 for the root, so
        // `session.workflow_nesting_depth() + 1` yields 1 for a root parent
        // (matching Java's fallback) and N+1 for a nested parent.
        let sub_workflow_nesting_depth = session.workflow_nesting_depth() + 1;
        Self {
            node,
            sub_workflow_id: workflow_id.to_string(),
            sub_workflow_nesting_depth,
            actor_manager: Mutex::new(None),
        }
    }

    /// `SubWorkflowSession(session, nodeId, workflowId)` ->
    /// `new(session, nodeId, None, workflowId)`.
    pub fn with_id(session: Arc<dyn BaseSession>, node_id: &str, workflow_id: &str) -> Self {
        Self::new(session, node_id, None, workflow_id)
    }

    pub fn sub_workflow_id(&self) -> &str {
        &self.sub_workflow_id
    }

    /// Java `setActorManager`.
    pub fn set_actor_manager(&self, actor_manager: Arc<dyn ActorManager>) {
        if let Ok(mut m) = self.actor_manager.lock() {
            *m = Some(actor_manager);
        }
    }

    /// Java `close()`: `if (actorManager != null) actorManager.shutdown()`.
    pub fn close_shutdown(&self) {
        if let Some(am) = self.actor_manager() {
            am.shutdown();
        }
    }
}

impl CheckpointSession for SubWorkflowSession {
    fn session_id(&self) -> &str {
        self.node.session_id()
    }
    fn state_map(&self) -> Map<String, Value> {
        self.node.state_map()
    }
    fn set_state_map(&self, state: Map<String, Value>) {
        self.node.set_state_map(state)
    }
    fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        self.node.update_state(data)
    }
    // ---- interactive-resume primitives (C42) ----
    //
    // A sub-workflow session reaches `pre_workflow_execute` too: Python
    // `_sub_invoke` forwards `kwargs.get(CONFIG_KEY)`, which is usually None,
    // and `CompiledGraph._invoke` reads `config is None` as `is_main`
    // (`workflow.py:601-603`, `graph.py:319-321`). The node state reached by
    // `self.node.state()` shares the parent's four partition `Arc`s, so every
    // primitive below lands on the same buffers the root session sees.
    fn state_updates_map(&self) -> Option<Map<String, Value>> {
        self.node.state.get_updates()
    }
    fn set_state_updates_map(&self, updates: Map<String, Value>) {
        self.node.state.set_updates(updates)
    }
    fn seed_interactive_inputs(&self, inputs: &Value) -> Result<(), BaseError> {
        route_interactive_inputs(self, inputs)
    }
    fn force_delete_workflow_state(&self) -> bool {
        self.node.force_delete_workflow_state()
    }
    fn workflow_id(&self) -> &str {
        &self.sub_workflow_id
    }
}

impl BaseSession for SubWorkflowSession {
    fn tracer(&self) -> Option<&Tracer> {
        self.node.tracer()
    }
    fn stream_writer_manager(&self) -> Option<&StreamWriterManager> {
        self.node.stream_writer_manager()
    }
    fn config(&self) -> &Config {
        self.node.config()
    }
    fn state(&self) -> &dyn State {
        self.node.state()
    }
    fn callback_manager(&self) -> &CallbackManager {
        self.node.callback_manager()
    }
    fn checkpointer(&self) -> Option<&SharedCheckpointer> {
        self.node.checkpointer()
    }
    fn shared_state(&self) -> Arc<dyn State> {
        self.node.shared_state()
    }
    fn as_checkpoint_session(&self) -> &dyn CheckpointSession {
        self
    }
    fn actor_manager(&self) -> Option<Arc<dyn ActorManager>> {
        self.actor_manager.lock().ok().and_then(|m| m.clone())
    }
    fn close(&self) {
        self.close_shutdown();
    }

    fn executable_id(&self) -> &str {
        self.node.executable_id()
    }
    fn main_workflow_id(&self) -> &str {
        self.node.main_workflow_id()
    }
    fn workflow_nesting_depth(&self) -> i32 {
        self.sub_workflow_nesting_depth
    }
    fn node_executable_id(&self) -> Option<&str> {
        self.node.node_executable_id()
    }
    fn create_node_state(&self, node_id: &str, parent_id: &str) -> Option<Arc<dyn State>> {
        self.node.create_node_state(node_id, parent_id)
    }
    fn parent(&self) -> Option<Arc<dyn BaseSession>> {
        self.node.parent()
    }
    fn skip_trace(&self) -> bool {
        self.node.skip_trace()
    }
    fn node_id(&self) -> Option<&str> {
        self.node.node_id()
    }
    /// Python `SubWorkflowSession extends NodeSession` (session/internal/
    /// workflow.py:187) — the isinstance probe for the composed node view
    /// answers `Some` here, unlike a bare node-less session (C28 fidelity fix;
    /// C26 shipped the trait default).
    fn as_node_session(&self) -> Option<&NodeSession> {
        Some(&self.node)
    }
    /// Python `isinstance(session, SubWorkflowSession)` (`_workflow.py:295`).
    fn as_sub_workflow_session(&self) -> Option<&SubWorkflowSession> {
        Some(self)
    }
    fn node_type(&self) -> Option<&str> {
        self.node.node_type()
    }
    fn current_span(&self) -> Option<SpanKind> {
        self.node.current_span()
    }
    fn parent_id(&self) -> &str {
        self.node.parent_id()
    }
}

// ---------------------------------------------------------------------------
// WorkflowSession
// ---------------------------------------------------------------------------

/// Workflow session. Mirrors Java `internal.WorkflowSession`. Owns its config
/// (fresh; `config()` delegates to the parent when one is present), a
/// `WorkflowCommitState`, callback manager, and the settable tracer /
/// stream-writer-manager / actor-manager / workflow-id.
///
/// The tracer / stream-writer-manager fields are PLAIN (not behind a
/// `Mutex`) so the borrowed `BaseSession` accessors (`tracer() ->
/// Option<&Tracer>` etc.) can return stable references; those setters take
/// `&mut self` and must run before the session is `Arc`-shared (the engine
/// constructs-then-shares, matching Java's field-mutation window).
///
/// `actor_manager` is the exception: the actor manager is built FROM the
/// session (`StreamActorManager::new(.., session: &Arc<dyn BaseSession>)`), so
/// its setter necessarily runs after the session is already `Arc`-shared —
/// and an outstanding `Weak` in the manager blocks `Arc::get_mut`. The field
/// is therefore interior-mutable with a `&self` setter, mirroring
/// [`SubWorkflowSession`] (and Java's `setActorManager`, which ignores a
/// second call).
pub struct WorkflowSession {
    session_id: String,
    parent: Option<Arc<dyn BaseSession>>,
    config: Arc<Config>,
    state: Arc<WorkflowCommitState>,
    callback_manager: Arc<CallbackManager>,
    stream_writer_manager: Option<Arc<StreamWriterManager>>,
    tracer: Option<Arc<Tracer>>,
    actor_manager: Mutex<Option<Arc<dyn ActorManager>>>,
    workflow_id: String,
    checkpointer: SharedCheckpointer,
}

impl WorkflowSession {
    /// Mirrors Java `WorkflowSession(workflowId, parent, sessionId, state,
    /// callbackManager)`. `None` args fall back: session id -> parent's or a
    /// fresh UUID; state -> `InMemoryState::create_empty()`; callback manager
    /// -> new; checkpointer -> parent's or the registered default.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workflow_id: Option<&str>,
        parent: Option<Arc<dyn BaseSession>>,
        session_id: Option<&str>,
        state: Option<Arc<WorkflowCommitState>>,
        callback_manager: Option<Arc<CallbackManager>>,
    ) -> Self {
        let wf_id = workflow_id.unwrap_or("").to_string();
        let session_id = match &parent {
            Some(p) => session_id.unwrap_or_else(|| p.session_id()).to_string(),
            None => session_id
                .map(|s| s.to_string())
                .unwrap_or_else(|| Uuid::new_v4().simple().to_string()),
        };
        // Fresh config; `config()` delegates to the parent when one is present
        // (the stored copy is only read in the no-parent branch).
        let config = Arc::new(Config::new());
        let state = state.unwrap_or_else(|| Arc::new(InMemoryState::create_empty()));
        let callback_manager = callback_manager.unwrap_or_else(|| Arc::new(CallbackManager::new()));
        let checkpointer = parent
            .as_ref()
            .and_then(|p| p.checkpointer().cloned())
            .unwrap_or_else(get_default_checkpointer);
        Self {
            session_id,
            parent,
            config,
            state,
            callback_manager,
            stream_writer_manager: None,
            tracer: None,
            actor_manager: Mutex::new(None),
            workflow_id: wf_id,
            checkpointer,
        }
    }

    /// `WorkflowSession(workflowId, parent)` -> `new(workflowId, parent, None, None, None)`.
    pub fn with_parent(workflow_id: Option<&str>, parent: Option<Arc<dyn BaseSession>>) -> Self {
        Self::new(workflow_id, parent, None, None, None)
    }

    /// `WorkflowSession(workflowId)` -> `new(workflowId, None, None, None, None)`.
    pub fn root(workflow_id: Option<&str>) -> Self {
        Self::new(workflow_id, None, None, None, None)
    }

    /// `WorkflowSession()` -> `new(None, None, None, None, None)`.
    pub fn empty() -> Self {
        Self::new(None, None, None, None, None)
    }

    /// Java `create()`.
    pub fn create() -> Self {
        Self::empty()
    }

    /// Java `create(sessionId)`.
    pub fn create_with_session_id(session_id: &str) -> Self {
        Self::new(None, None, Some(session_id), None, None)
    }

    // ---- setters (Java parity; &mut self - run before Arc-sharing) ----

    /// Java `setStreamWriterManager`.
    pub fn set_stream_writer_manager(&mut self, swm: Arc<StreamWriterManager>) {
        self.stream_writer_manager = Some(swm);
    }
    /// Java `setTracer`.
    pub fn set_tracer(&mut self, tracer: Arc<Tracer>) {
        self.tracer = Some(tracer);
    }
    /// Java `setActorManager` (Python `WorkflowSession.set_actor_manager`,
    /// session/internal/workflow.py:44-47): a second call is ignored — the
    /// `&self` shape (not `&mut`) is what lets the engine install a manager
    /// built from the already-`Arc`-shared session.
    pub fn set_actor_manager(&self, am: Arc<dyn ActorManager>) {
        if let Ok(mut m) = self.actor_manager.lock() {
            if m.is_none() {
                *m = Some(am);
            }
        }
    }
    /// Java `setWorkflowId`.
    pub fn set_workflow_id(&mut self, workflow_id: &str) {
        self.workflow_id = workflow_id.to_string();
    }

    // ---- Arc handles ----
    //
    // `BaseSession`'s borrowed accessors (`tracer() -> Option<&Tracer>`) are
    // the trait surface; the engine's session wiring needs owned `Arc`s
    // (`Tracer::init(swm: Arc<_>, cm: Arc<_>)`). These inherent accessors are
    // the Rust-native way to lend the owned handles without cloning the
    // manager itself. C28.

    /// The callback manager as an `Arc` (`Tracer::init` needs one).
    pub fn callback_manager_arc(&self) -> Arc<CallbackManager> {
        self.callback_manager.clone()
    }

    /// The stream-writer manager as an `Arc` (`None` before
    /// `set_stream_writer_manager`).
    pub fn stream_writer_manager_arc(&self) -> Option<Arc<StreamWriterManager>> {
        self.stream_writer_manager.clone()
    }

    /// The tracer as an `Arc` (`None` until `set_tracer`).
    pub fn tracer_arc(&self) -> Option<Arc<Tracer>> {
        self.tracer.clone()
    }
}

impl CheckpointSession for WorkflowSession {
    fn session_id(&self) -> &str {
        &self.session_id
    }
    fn state_map(&self) -> Map<String, Value> {
        self.state.get_state()
    }
    fn set_state_map(&self, state: Map<String, Value>) {
        self.state.set_state(state)
    }
    fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        self.state.update(data)
    }
    // ---- interactive-resume primitives (C42) ----
    //
    // `WorkflowStorage.save`/`recover` (`checkpointer/inmemory.py:456-497`)
    // round trip three things: the assembled state map (above), the per-node
    // interaction queues an `InteractiveInput` feeds, and the pending-commit
    // buffers. Every one of them rides the same `WorkflowCommitState` the
    // session owns.
    fn state_updates_map(&self) -> Option<Map<String, Value>> {
        Some(self.state.get_updates())
    }
    fn set_state_updates_map(&self, updates: Map<String, Value>) {
        self.state.set_updates(updates)
    }
    fn seed_interactive_inputs(&self, inputs: &Value) -> Result<(), BaseError> {
        route_interactive_inputs(self, inputs)
    }
    fn force_delete_workflow_state(&self) -> bool {
        match &self.parent {
            Some(p) => p.config().force_delete_workflow_state(),
            None => self.config.force_delete_workflow_state(),
        }
    }
    fn workflow_id(&self) -> &str {
        &self.workflow_id
    }
}

impl BaseSession for WorkflowSession {
    fn tracer(&self) -> Option<&Tracer> {
        self.tracer.as_deref()
    }
    fn stream_writer_manager(&self) -> Option<&StreamWriterManager> {
        self.stream_writer_manager.as_deref()
    }
    fn callback_manager(&self) -> &CallbackManager {
        &self.callback_manager
    }
    fn checkpointer(&self) -> Option<&SharedCheckpointer> {
        Some(&self.checkpointer)
    }
    fn config(&self) -> &Config {
        match &self.parent {
            Some(p) => p.config(),
            None => &self.config,
        }
    }
    fn state(&self) -> &dyn State {
        &*self.state
    }
    fn shared_state(&self) -> Arc<dyn State> {
        self.state.clone()
    }
    fn as_checkpoint_session(&self) -> &dyn CheckpointSession {
        self
    }
    fn actor_manager(&self) -> Option<Arc<dyn ActorManager>> {
        self.actor_manager.lock().ok().and_then(|m| m.clone())
    }
    fn close(&self) {
        if let Some(am) = self.actor_manager() {
            am.shutdown();
        }
    }

    fn main_workflow_id(&self) -> &str {
        &self.workflow_id
    }
    fn create_node_state(&self, node_id: &str, parent_id: &str) -> Option<Arc<dyn State>> {
        Some(Arc::new(self.state.create_node_state(node_id, parent_id)))
    }
    fn parent(&self) -> Option<Arc<dyn BaseSession>> {
        self.parent.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::callback::CallbackManager;
    use crate::session::config::Config;
    use crate::session::state_traits::InMemoryState;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Records whether `shutdown()` was called.
    struct RecordingActor {
        shutdown_called: Arc<AtomicBool>,
    }
    #[async_trait::async_trait]
    impl ActorManager for RecordingActor {
        fn shutdown(&self) {
            self.shutdown_called.store(true, Ordering::SeqCst);
        }
        fn await_completion(&self) {}
        fn sub_workflow_stream(
            &self,
        ) -> Result<crate::session::stream_emitter::AsyncStreamQueue, BaseError> {
            Err(crate::graph::stream_actor::not_sub_graph_error())
        }
        fn mark_producer_done(&self, _producer_id: &str) {}
        async fn produce(
            &self,
            _producer_id: &str,
            _content: Value,
            _ability: crate::graph::io::ComponentAbility,
            _first_frame: bool,
        ) -> Result<(), BaseError> {
            Ok(())
        }
        async fn end_message(
            &self,
            _producer_id: &str,
            _ability: crate::graph::io::ComponentAbility,
        ) -> Result<(), BaseError> {
            Ok(())
        }
        async fn consume(
            &self,
            _consumer_id: &str,
            _ability: crate::graph::io::ComponentAbility,
            _schema: Option<&Value>,
            _cb: Option<crate::graph::stream_actor::StreamCb>,
        ) -> Result<crate::graph::executable::InputValue, BaseError> {
            Ok(crate::graph::executable::InputValue::Value(Value::Null))
        }
    }

    /// Test-only base session. Replicates the AgentSession lineage defaults a
    /// NodeSession inherits: `workflow_id() == session_id()` (an agent has no
    /// workflow id of its own), `workflow_nesting_depth() == 0`, and
    /// `create_node_state() == None` (its state is not workflow-scoped, so a
    /// child node shares it). Keeps `internal.rs` tests decoupled from
    /// `agent_session.rs`.
    struct TestBaseSession {
        session_id: String,
        config: Arc<Config>,
        state: Arc<WorkflowCommitState>,
        callback_manager: Arc<CallbackManager>,
        workflow_id: String,
    }
    impl TestBaseSession {
        fn new(session_id: &str, config: Arc<Config>) -> Self {
            Self {
                session_id: session_id.to_string(),
                workflow_id: session_id.to_string(),
                config,
                state: Arc::new(InMemoryState::create_empty()),
                callback_manager: Arc::new(CallbackManager::new()),
            }
        }
        fn arc(self) -> Arc<dyn BaseSession> {
            Arc::new(self) as Arc<dyn BaseSession>
        }
    }
    impl CheckpointSession for TestBaseSession {
        fn session_id(&self) -> &str {
            &self.session_id
        }
        fn state_map(&self) -> Map<String, Value> {
            self.state.get_state()
        }
        fn set_state_map(&self, state: Map<String, Value>) {
            self.state.set_state(state)
        }
        fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
            self.state.update(data)
        }
        fn force_delete_workflow_state(&self) -> bool {
            self.config.force_delete_workflow_state()
        }
        fn workflow_id(&self) -> &str {
            &self.workflow_id
        }
    }
    impl BaseSession for TestBaseSession {
        fn tracer(&self) -> Option<&Tracer> {
            None
        }
        fn stream_writer_manager(&self) -> Option<&StreamWriterManager> {
            None
        }
        fn callback_manager(&self) -> &CallbackManager {
            &self.callback_manager
        }
        fn checkpointer(&self) -> Option<&SharedCheckpointer> {
            None
        }
        fn config(&self) -> &Config {
            &self.config
        }
        fn state(&self) -> &dyn State {
            &*self.state
        }
        fn shared_state(&self) -> Arc<dyn State> {
            self.state.clone()
        }
        fn as_checkpoint_session(&self) -> &dyn CheckpointSession {
            self
        }
    }

    fn agent_like_parent(session_id: &str, config: Arc<Config>) -> Arc<dyn BaseSession> {
        TestBaseSession::new(session_id, config).arc()
    }

    // ---- NodeSession.nodeConfig resolution ----

    #[test]
    fn node_session_node_config_resolution() {
        let config = Arc::new(Config::new());
        config
            .add_workflow_config(
                "wf-1",
                json!({"spec": {"compConfigs": {"node-A": {"type": "llm"}}}}),
            )
            .unwrap();
        // Parent's workflow_id == session_id == "wf-1" (agent-like), so the
        // node's inherited workflow_id matches the config key.
        let parent = agent_like_parent("wf-1", config);
        let node = NodeSession::with_type(parent, "node-A", "llm");
        assert_eq!(node.node_config(), Some(json!({"type": "llm"})));

        // snake_case fallback key.
        let config2 = Arc::new(Config::new());
        config2
            .add_workflow_config(
                "wf-2",
                json!({"spec": {"comp_configs": {"node-B": {"kind": "tool"}}}}),
            )
            .unwrap();
        let parent2 = agent_like_parent("wf-2", config2);
        let node2 = NodeSession::with_type(parent2, "node-B", "tool");
        assert_eq!(node2.node_config(), Some(json!({"kind": "tool"})));

        // missing node -> None.
        let config3 = Arc::new(Config::new());
        config3
            .add_workflow_config(
                "wf-3",
                json!({"spec": {"compConfigs": {"node-A": {"type": "llm"}}}}),
            )
            .unwrap();
        let parent3 = agent_like_parent("wf-3", config3);
        let node3 = NodeSession::with_type(parent3, "missing-node", "llm");
        assert_eq!(node3.node_config(), None);

        // no workflow config at all -> None.
        let parent4 = agent_like_parent("wf-4", Arc::new(Config::new()));
        let node4 = NodeSession::with_type(parent4, "node-X", "llm");
        assert_eq!(node4.node_config(), None);
    }

    // ---- NodeSession executable id / lineage inheritance ----

    #[test]
    fn node_session_executable_id_and_lineage() {
        let parent = agent_like_parent("agent-1", Arc::new(Config::new()));
        let node = NodeSession::with_type(parent, "node-A", "llm");
        // Parent has no node_executable_id -> parent_id "", executable_id = nodeId.
        assert_eq!(node.parent_id(), "");
        assert_eq!(node.executable_id(), "node-A");
        assert_eq!(node.node_id(), Some("node-A"));
        assert_eq!(node.node_type(), Some("llm"));
        assert_eq!(node.workflow_id(), "agent-1");
        assert_eq!(node.workflow_nesting_depth(), 0);

        // A NodeSession-as-parent contributes its executable_id as the child's
        // parent_id, and the child's executable_id becomes "parent.node".
        let node_arc: Arc<dyn BaseSession> = Arc::new(node) as Arc<dyn BaseSession>;
        let child = NodeSession::with_id(node_arc, "child");
        assert_eq!(child.parent_id(), "node-A");
        assert_eq!(child.executable_id(), "node-A.child");
        assert_eq!(child.node_executable_id(), Some("node-A.child"));
    }

    // ---- SubWorkflowSession depth + actor ----

    #[test]
    fn sub_workflow_session_depth_and_actor() {
        let wf: Arc<dyn BaseSession> =
            Arc::new(WorkflowSession::root(Some("wf-1"))) as Arc<dyn BaseSession>;
        let sub = SubWorkflowSession::with_id(wf.clone(), "sub-1", "sub-wf");
        assert_eq!(sub.workflow_nesting_depth(), 1);
        assert_eq!(sub.workflow_id(), "sub-wf");

        // Deeper nesting: wf(0) -> sub1(1) -> node(inherits 1) -> sub2(2).
        let sub1: Arc<dyn BaseSession> = Arc::new(sub) as Arc<dyn BaseSession>;
        let node = NodeSession::with_id(sub1, "n-deep");
        assert_eq!(node.workflow_nesting_depth(), 1);
        let node_arc: Arc<dyn BaseSession> = Arc::new(node) as Arc<dyn BaseSession>;
        let sub2 = SubWorkflowSession::with_id(node_arc, "sub-2", "sub-wf-2");
        assert_eq!(sub2.workflow_nesting_depth(), 2);

        // actor_manager set + close shuts it down.
        let flag = Arc::new(AtomicBool::new(false));
        let sub3 = SubWorkflowSession::with_id(wf, "sub-3", "sub-wf-3");
        sub3.set_actor_manager(Arc::new(RecordingActor {
            shutdown_called: flag.clone(),
        }));
        assert!(sub3.actor_manager().is_some());
        sub3.close();
        assert!(flag.load(Ordering::SeqCst), "close() should shutdown actor");
    }

    // ---- WorkflowSession create + close ----

    #[test]
    fn workflow_session_create_and_close() {
        let created = WorkflowSession::create();
        assert!(!created.session_id().is_empty());
        assert_eq!(created.workflow_id(), "");
        assert_eq!(created.workflow_nesting_depth(), 0);

        let with_id = WorkflowSession::create_with_session_id("wf-sess");
        assert_eq!(with_id.session_id(), "wf-sess");

        let root = WorkflowSession::root(Some("wf-1"));
        assert_eq!(root.workflow_id(), "wf-1");
        assert_eq!(root.main_workflow_id(), "wf-1");

        // close() with an actor -> shutdown called.
        let flag = Arc::new(AtomicBool::new(false));
        let mut wf = WorkflowSession::root(Some("wf-close"));
        wf.set_actor_manager(Arc::new(RecordingActor {
            shutdown_called: flag.clone(),
        }));
        wf.close();
        assert!(flag.load(Ordering::SeqCst), "close() should shutdown actor");

        // close() without an actor -> no-op (no panic).
        let no_actor = WorkflowSession::root(Some("wf-noop"));
        no_actor.close();
    }

    // ---- WorkflowSession config delegation to parent ----

    #[test]
    fn workflow_session_config_delegates_to_parent() {
        let parent_cfg = Arc::new(Config::new());
        parent_cfg
            .add_workflow_config("wf-1", json!({"spec": {"compConfigs": {"n": {}}}}))
            .unwrap();
        let parent = TestBaseSession::new("parent-1", parent_cfg).arc();
        let wf = WorkflowSession::with_parent(Some("wf-1"), Some(parent));
        // config() delegates to the parent (which has the workflow config).
        assert!(wf.config().get_workflow_config("wf-1").is_some());
        // create_node_state yields a node-scoped state (WorkflowCommitState).
        let node_state = wf
            .create_node_state("node-A", "")
            .expect("WorkflowSession should create node state");
        assert!(Arc::strong_count(&node_state) >= 1);
    }

    // ---- BaseTraceAdapter routes trace ops through a base session ----

    #[test]
    fn base_trace_adapter_delegates_identity() {
        let wf: Arc<dyn BaseSession> =
            Arc::new(WorkflowSession::root(Some("wf-tr"))) as Arc<dyn BaseSession>;
        let adapter = BaseTraceAdapter::new(wf.as_ref());
        assert_eq!(adapter.session_id(), wf.session_id());
        assert_eq!(adapter.workflow_id(), "wf-tr");
        assert_eq!(adapter.executable_id(), wf.session_id());
        assert!(adapter.tracer().is_none());
        assert_eq!(adapter.skip_trace(), wf.skip_trace());
    }

    // ---- C42: the interactive-resume seam on workflow-scoped sessions ----

    /// `state_updates_map` / `set_state_updates_map` round-trip the pending
    /// commit buffers Python's `WorkflowStorage.save`/`recover` dump and load
    /// (`session/checkpointer/inmemory.py:456-497`).
    #[test]
    fn workflow_session_pending_updates_round_trip() {
        let wf = WorkflowSession::root(Some("wf-upd"));
        let cp = wf.as_checkpoint_session();
        // A fresh workflow state exposes the four (empty) update channels -
        // `WorkflowCommitState.get_updates` always returns all four keys.
        let initial = cp.state_updates_map().expect("workflow state has updates");
        assert_eq!(initial.len(), 4);

        let mut updates = Map::new();
        updates.insert(
            crate::session::state_traits::GLOBAL_STATE_UPDATES_KEY.to_string(),
            json!({"n": [{"x": 1}]}),
        );
        cp.set_state_updates_map(updates);
        let restored = cp.state_updates_map().expect("updates");
        assert_eq!(
            restored.get(crate::session::state_traits::GLOBAL_STATE_UPDATES_KEY),
            Some(&json!({"n": [{"x": 1}]}))
        );
    }

    /// A resumed `user_inputs` entry appends to that node's `INTERACTIVE_INPUT`
    /// queue — Python `recover`'s `isinstance(interactive_input, list)` branch
    /// (`inmemory.py:481-487`) — and a second entry appends rather than
    /// replaces.
    #[test]
    fn workflow_session_seed_user_inputs_appends_to_node_queue() {
        let wf = WorkflowSession::root(Some("wf-seed"));
        let cp = wf.as_checkpoint_session();
        cp.seed_interactive_inputs(
            &json!({"user_inputs": {"a": {"aa": "any key"}}, "raw_inputs": null}),
        )
        .unwrap();

        let node_state = wf.create_node_state("a", "").expect("node state");
        assert_eq!(
            node_state.get(&json!(INTERACTIVE_INPUT)),
            Some(json!([{"aa": "any key"}]))
        );

        cp.seed_interactive_inputs(
            &json!({"user_inputs": {"a": {"aa": "next"}}, "raw_inputs": null}),
        )
        .unwrap();
        assert_eq!(
            node_state.get(&json!(INTERACTIVE_INPUT)),
            Some(json!([{"aa": "any key"}, {"aa": "next"}]))
        );
    }

    /// `raw_inputs` takes the other branch: merged into the **workflow**
    /// partition and committed (`inmemory.py:475-478`), leaving node queues
    /// untouched.
    #[test]
    fn workflow_session_seed_raw_inputs_goes_to_workflow_partition() {
        let wf = WorkflowSession::root(Some("wf-raw"));
        let cp = wf.as_checkpoint_session();
        cp.seed_interactive_inputs(&json!({"user_inputs": {}, "raw_inputs": {"q": "hi"}}))
            .unwrap();

        assert_eq!(
            wf.state().get_workflow(&json!(INTERACTIVE_INPUT)),
            Some(json!({"q": "hi"}))
        );
    }

    /// A malformed envelope (neither a valid `InteractiveInput` shape nor
    /// decodable) errors rather than silently dropping the caller's input.
    #[test]
    fn workflow_session_seed_malformed_inputs_errors() {
        let wf = WorkflowSession::root(Some("wf-bad"));
        let cp = wf.as_checkpoint_session();
        assert!(cp
            .seed_interactive_inputs(&json!(["not", "an", "envelope"]))
            .is_err());
    }

    /// `SubWorkflowSession` reaches `pre_workflow_execute` too (its state is a
    /// node-scoped `WorkflowCommitState`), so it routes a resumed input the
    /// same way and exposes the same pending-updates surface.
    #[test]
    fn sub_workflow_session_routes_interactive_inputs() {
        let parent: Arc<dyn BaseSession> =
            Arc::new(WorkflowSession::root(Some("wf-sub"))) as Arc<dyn BaseSession>;
        let sub = SubWorkflowSession::with_id(parent, "sub-1", "sub-wf");
        let cp = sub.as_checkpoint_session();
        cp.seed_interactive_inputs(&json!({"user_inputs": {"n": 7}, "raw_inputs": null}))
            .unwrap();

        // The queue lives under the derived executable id (`node_executable_id`
        // is the inner NodeSession's id, so `sub-1.n`) - same derivation
        // `append_node_interactive_input` performs.
        let parent_id = sub.node_executable_id().unwrap_or("");
        let executable_id = if parent_id.is_empty() {
            "n".to_string()
        } else {
            format!("{parent_id}.n")
        };
        let node_state = sub
            .create_node_state(&executable_id, parent_id)
            .expect("node state");
        assert_eq!(node_state.get(&json!(INTERACTIVE_INPUT)), Some(json!([7])));

        let mut updates = Map::new();
        updates.insert(
            crate::session::state_traits::GLOBAL_STATE_UPDATES_KEY.to_string(),
            json!({"n": [{"x": 1}]}),
        );
        cp.set_state_updates_map(updates);
        let restored = cp.state_updates_map().expect("updates");
        assert_eq!(
            restored.get(crate::session::state_traits::GLOBAL_STATE_UPDATES_KEY),
            Some(&json!({"n": [{"x": 1}]}))
        );
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/session/session.rs 整体挪入
// （session 子模块收 pub(crate)，外部测试挪入 crate 内部；迁移自 Java WorkflowSession/NodeSession/BaseSession 相关）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

    use std::collections::HashMap;
    use std::sync::Arc;

    use serde_json::{Map, json};

    use crate::session::agent_session::{AgentGroupSessionApi, AgentSessionApi, WorkflowSessionApi};
    use crate::store::checkpoint::CheckpointSession;
    use super::{BaseSession, NodeSession, WorkflowSession};
    use crate::session::state_traits::{InMemoryState, State};

    fn map_of(pairs: &[(&str, i64)]) -> Map<String, serde_json::Value> {
        let mut m = Map::new();
        for (k, v) in pairs {
            m.insert(k.to_string(), json!(v));
        }
        m
    }

    #[test]
    fn workflow_context_global_state_via_commit_user_inputs() {
        let state_arc = Arc::new(InMemoryState::create_empty());
        let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
            Some("wf1"),
            None,
            None,
            Some(state_arc.clone()),
            None,
        ));
        state_arc.commit_user_inputs(map_of(&[("a", 1), ("b", 2)]));
        assert_eq!(context.state().get_global(&json!("a")), Some(json!(1)));
        assert_eq!(context.state().get_global(&json!("b")), Some(json!(2)));
    }

    #[test]
    fn node_inherits_workflow_global_state() {
        let state_arc = Arc::new(InMemoryState::create_empty());
        let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
            Some("wf1"),
            None,
            None,
            Some(state_arc.clone()),
            None,
        ));
        state_arc.get_global_state().update_by_id("default", map_of(&[("a", 1), ("b", 2)])).unwrap();
        state_arc.get_global_state().commit(Some("default"));

        let node1 = NodeSession::with_id(context, "node1");
        assert_eq!(node1.node_id(), Some("node1"));
        assert_eq!(node1.executable_id(), "node1");
        assert_eq!(node1.parent_id(), "");
        assert_eq!(node1.state().get_global(&json!("a")), Some(json!(1)));
        assert_eq!(node1.state().get_global(&json!("b")), Some(json!(2)));
    }

    #[test]
    fn node_update_and_commit() {
        let state_arc = Arc::new(InMemoryState::create_empty());
        let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
            Some("wf1"),
            None,
            None,
            Some(state_arc.clone()),
            None,
        ));
        state_arc.commit_user_inputs(map_of(&[("a", 1), ("b", 2)]));

        let node1: Arc<dyn BaseSession> = Arc::new(NodeSession::with_id(context, "node1"));
        node1.shared_state().update_global(map_of(&[("c", 3)]));
        let mut url = Map::new();
        url.insert("url".to_string(), json!("0.0.0.1"));
        node1.shared_state().update(url).unwrap();
        state_arc.commit();

        assert_eq!(state_arc.get_global(&json!("c")), Some(json!(3)));
        assert_eq!(node1.state().get(&json!("url")), Some(json!("0.0.0.1")));
    }

    #[test]
    fn node2_sees_global_not_component() {
        let state_arc = Arc::new(InMemoryState::create_empty());
        let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
            Some("wf1"),
            None,
            None,
            Some(state_arc.clone()),
            None,
        ));
        state_arc.commit_user_inputs(map_of(&[("a", 1), ("b", 2)]));

        let node1: Arc<dyn BaseSession> = Arc::new(NodeSession::with_id(context.clone(), "node1"));
        node1.shared_state().update_global(map_of(&[("c", 3)]));
        let mut url = Map::new();
        url.insert("url".to_string(), json!("0.0.0.1"));
        node1.shared_state().update(url).unwrap();
        state_arc.commit();

        let node2 = NodeSession::with_id(context, "node2");
        assert_eq!(node2.state().get_global(&json!("c")), Some(json!(3)));
        // node2 must not see node1's component state.
        assert_eq!(node2.state().get(&json!("url")), None);
    }

    #[test]
    fn nested_workflow_hierarchy() {
        let state_arc = Arc::new(InMemoryState::create_empty());
        let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
            Some("wf1"),
            None,
            None,
            Some(state_arc.clone()),
            None,
        ));
        state_arc.commit_user_inputs(map_of(&[("a", 1), ("b", 2)]));

        let sub_workflow = NodeSession::with_id(context, "sub_workflow1");
        let sub_node1 = NodeSession::with_id(Arc::new(sub_workflow) as Arc<dyn BaseSession>, "node1");
        assert_eq!(sub_node1.node_id(), Some("node1"));
        assert_eq!(sub_node1.parent_id(), "sub_workflow1");
        assert_eq!(sub_node1.executable_id(), "sub_workflow1.node1");
    }

    #[test]
    fn nested_sub_node_state_update_and_commit() {
        let state_arc = Arc::new(InMemoryState::create_empty());
        let context: Arc<dyn BaseSession> = Arc::new(WorkflowSession::new(
            Some("wf1"),
            None,
            None,
            Some(state_arc.clone()),
            None,
        ));
        state_arc.commit_user_inputs(map_of(&[("a", 11), ("b", 12)]));

        let sub_workflow = NodeSession::with_id(context, "sub_workflow1");
        let sub_node1: Arc<dyn BaseSession> =
            Arc::new(NodeSession::with_id(Arc::new(sub_workflow) as Arc<dyn BaseSession>, "node1"));
        sub_node1.shared_state().update_global(map_of(&[("c", 4)]));
        let mut url = Map::new();
        url.insert("url".to_string(), json!("0.0.0.2"));
        sub_node1.shared_state().update(url).unwrap();
        state_arc.commit();

        assert_eq!(sub_node1.state().get_global(&json!("c")), Some(json!(4)));
        assert_eq!(sub_node1.state().get(&json!("url")), Some(json!("0.0.0.2")));
    }

    #[test]
    fn workflow_auto_generates_session_id() {
        let session = WorkflowSession::root(Some("wf1"));
        assert!(!session.session_id().is_empty());
    }

    #[test]
    fn workflow_preserves_parent_session_id() {
        let parent = Arc::new(WorkflowSession::new(
            Some("wf1"),
            None,
            Some("parent-session-id"),
            None,
            None,
        )) as Arc<dyn BaseSession>;
        let child = WorkflowSession::with_parent(Some("wf2"), Some(parent));
        assert_eq!(child.session_id(), "parent-session-id");
    }

    #[test]
    fn workflow_nesting_depth_root_is_zero() {
        let session = WorkflowSession::root(Some("wf1"));
        assert_eq!(session.workflow_nesting_depth(), 0);
    }

    #[test]
    fn node_uses_parent_config() {
        let parent = Arc::new(WorkflowSession::root(Some("wf1"))) as Arc<dyn BaseSession>;
        parent
            .config()
            .add_workflow_config("wf1", json!({"spec": {"compConfigs": {"node1": {"type": "llm"}}}}))
            .unwrap();
        let node = NodeSession::with_id(parent, "node1");
        // Node delegates config() to its parent session.
        assert_eq!(node.node_config(), Some(json!({"type": "llm"})));
    }

    // ==========================================================================
    // 集成测试（原 src/tests/migrate/it，已按模块并入本文件）
    // ==========================================================================
    // Java `multiagent/MultiAgentFacadeTest.java`（AgentGroupSessionApi 门面）：
    // - createAgentGroupSessionUsesMultiagentFacade
    // - agentGroupSessionApiRetainsAgentSessionHelpers
    // Java `systemtest/SessionSystemTest.java`（WorkflowSessionApi / AgentSessionApi）：
    // - testWorkflowSessionCreation / testWorkflowSessionAutoId / testMultipleSessions
    // - testWorkflowSessionWithEnvs

    #[test]
    fn create_agent_group_session_uses_multiagent_facade() {
        // Java MultiAgentFacadeTest.createAgentGroupSessionUsesMultiagentFacade
        let mut envs = HashMap::new();
        envs.insert("topic".to_string(), json!("facade"));
        let session = AgentGroupSessionApi::create(Some("group-session"), Some(&envs));

        assert_eq!(session.session_id(), "group-session");
        assert_eq!(session.get_inner().get_env_or("topic", json!("")), json!("facade"));
    }

    #[test]
    fn agent_group_session_api_retains_agent_session_helpers() {
        // Java MultiAgentFacadeTest.agentGroupSessionApiRetainsAgentSessionHelpers
        let mut envs = HashMap::new();
        envs.insert("owner".to_string(), json!("ops"));
        let session = AgentGroupSessionApi::new(Some("group-session"), Some(&envs));

        session
            .get_inner()
            .update_state(HashMap::from([("phase".to_string(), json!("routing"))]));

        assert_eq!(session.get_inner().get_state("phase"), Some(json!("routing")));
        assert_eq!(session.get_inner().get_env_or("owner", json!("")), json!("ops"));
    }

    #[test]
    fn agent_group_session_api_auto_id_and_independent_ids() {
        let a = AgentGroupSessionApi::empty();
        let b = AgentGroupSessionApi::empty();
        assert!(!a.session_id().is_empty());
        assert_ne!(a.session_id(), b.session_id());
    }

    // 团队元数据富化（`enrich_with_team_metadata`）为私有方法，仅在生产模块内联测试
    // 中覆盖（`agent_session.rs::agent_group_session_api_team_enrichment`），此处仅迁移
    // facade 的 team_id / current_agent_id 存取语义。
    #[test]
    fn agent_group_session_team_id_metadata_accessors() {
        let api = AgentGroupSessionApi::with_id(Some("grp-1"));
        assert_eq!(api.team_id(), None);

        api.set_team_id(Some("team-A"));
        api.set_current_agent_id(Some("agent-B"));
        assert_eq!(api.team_id(), Some("team-A".to_string()));
        assert_eq!(api.current_agent_id(), Some("agent-B".to_string()));
    }

    #[test]
    fn workflow_session_creation_with_session_id() {
        // Java testWorkflowSessionCreation
        let session = WorkflowSessionApi::with_id(Some("sess-1"));
        assert_eq!(session.session_id(), "sess-1");
    }

    #[test]
    fn workflow_session_auto_generated_session_id() {
        // Java testWorkflowSessionAutoId
        let session = WorkflowSessionApi::with_id(None);
        assert!(!session.session_id().is_empty());
    }

    #[test]
    fn workflow_session_multiple_sessions_independent_ids() {
        // Java testMultipleSessions
        let s1 = WorkflowSessionApi::with_id(None);
        let s2 = WorkflowSessionApi::with_id(None);
        assert_ne!(s1.session_id(), s2.session_id());
    }

    #[test]
    fn workflow_session_with_environment_variables() {
        // Java testWorkflowSessionWithEnvs
        let mut envs = HashMap::new();
        envs.insert("DEBUG".to_string(), json!("true"));
        envs.insert("MAX_RETRIES".to_string(), json!(3));
        let session = WorkflowSessionApi::new(None, Some("env-session"), Some(&envs));

        assert_eq!(session.session_id(), "env-session");
        assert_eq!(session.envs().get("DEBUG"), Some(&json!("true")));
        assert_eq!(session.envs().get("MAX_RETRIES"), Some(&json!(3)));
    }

    #[test]
    fn agent_session_api_env_and_state_helpers() {
        // Java AgentSessionApi 辅助（SessionSystemTest 间接覆盖）
        let mut envs = HashMap::new();
        envs.insert("owner".to_string(), json!("ops"));
        let session = AgentSessionApi::with_envs(Some("agent-s"), Some(&envs));

        assert_eq!(session.session_id(), "agent-s");
        assert_eq!(session.get_env_or("owner", json!("")), json!("ops"));
        assert_eq!(session.get_env("missing"), None);

        session.update_state(HashMap::from([("phase".to_string(), json!("routing"))]));
        assert_eq!(session.get_state("phase"), Some(json!("routing")));
    }
}
