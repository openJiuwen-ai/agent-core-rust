use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::common::constants::{INTERACTION, INTERACTIVE_INPUT};
use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::session::interrupt::{GraphInterrupt, Interrupt};
use crate::store::checkpoint::{CheckpointSession, Checkpointer};
use crate::session::internal::BaseSession;
use crate::session::state_traits::{RecoverableState, State};
use crate::session::stream::OutputSchema;

/// Interactive input - user feedback for interrupted workflows/tools.
///
/// Mirrors Java `com.openjiuwen.core.session.interaction.InteractiveInput`.
/// Two fields: `user_inputs` (id -> value map) and `raw_inputs` (unbound raw
/// input). Validation parity: the raw-inputs constructor rejects `Value::Null`
/// (reason "value of raw_inputs is none"); `update` rejects a `raw_inputs`
/// conflict FIRST (reason "raw_inputs isExisted, update is invalid"), then a
/// null value (reason "value is none or node_id is none"). Both raise
/// `InteractionInputInvalid` (code 111110). `set_raw_inputs` / serde
/// deserialization do NOT re-validate (Java parity - validation lives only in
/// the explicit constructor + `update`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InteractiveInput {
    #[serde(default)]
    user_inputs: HashMap<String, Value>,
    #[serde(default)]
    raw_inputs: Option<Value>,
}

impl InteractiveInput {
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct with raw inputs (Java `InteractiveInput(Object rawInputs)`).
    /// Rejects `Value::Null` with `InteractionInputInvalid`
    /// (reason "value of raw_inputs is none").
    pub fn from_raw(raw: Value) -> Result<Self, BaseError> {
        if raw.is_null() {
            return Err(build_error_with_kv(
                StatusCode::InteractionInputInvalid,
                "",
                &[(
                    "reason",
                    Value::String("value of raw_inputs is none".to_string()),
                )],
            ));
        }
        Ok(Self {
            user_inputs: HashMap::new(),
            raw_inputs: Some(raw),
        })
    }

    /// Bind a user input to a node id (Java `update(String nodeId, Object value)`).
    /// Rejects a `raw_inputs` conflict first, then a null value - both raise
    /// `InteractionInputInvalid`. Overwrites an existing entry for `node_id`
    /// (Java `Map.put` semantics).
    pub fn update(&mut self, node_id: &str, value: Value) -> Result<(), BaseError> {
        if self.raw_inputs.is_some() {
            return Err(build_error_with_kv(
                StatusCode::InteractionInputInvalid,
                "",
                &[(
                    "reason",
                    Value::String("raw_inputs isExisted, update is invalid".to_string()),
                )],
            ));
        }
        if value.is_null() {
            return Err(build_error_with_kv(
                StatusCode::InteractionInputInvalid,
                "",
                &[(
                    "reason",
                    Value::String("value is none or node_id is none".to_string()),
                )],
            ));
        }
        self.user_inputs.insert(node_id.to_string(), value);
        Ok(())
    }

    pub fn user_inputs(&self) -> &HashMap<String, Value> {
        &self.user_inputs
    }

    pub fn raw_inputs(&self) -> Option<&Value> {
        self.raw_inputs.as_ref()
    }

    // ---- Value-envelope surface (C22) ----
    //
    // Python passes a live `InteractiveInput` object through the graph/
    // workflow `invoke` envelope and discriminates it with `isinstance`
    // (graph.py:327, workflow.py:747). The Rust envelope is a serde `Value`
    // with no type tag, so the object travels as its serialized shape and
    // the exact-two-key rule below is the discriminator. A plain inputs dict
    // that happens to carry exactly `user_inputs` + `raw_inputs` is
    // indistinguishable — accepted divergence (a typed object channel would
    // change every `Executable` signature).

    /// Serialize to the wire shape (always exactly `{user_inputs, raw_inputs}`
    /// — serde emits both fields; `raw_inputs` may be null).
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Whether `v` carries the serialized [`InteractiveInput`] shape — the
    /// `isinstance` stand-in for Value envelopes.
    pub fn is_serialized_shape(v: &Value) -> bool {
        match v.as_object() {
            Some(m) => {
                m.len() == 2 && m.contains_key("user_inputs") && m.contains_key("raw_inputs")
            }
            None => false,
        }
    }

    /// Parse back from the wire shape (round-trips [`Self::to_value`]).
    pub fn from_value(v: Value) -> Option<Self> {
        serde_json::from_value(v).ok()
    }
}

/// Interaction output payload written to the stream + carried by interrupts.
///
/// Mirrors Java `com.openjiuwen.core.session.interaction.InteractionOutput`
/// (plain `Serializable`; fields `id: String`, `value: Object`). `id` is the
/// session id (agent interaction) or executable/node id (workflow interaction);
/// `value` is the interaction descriptor passed to `waitUserInputs`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InteractionOutput {
    pub id: String,
    pub value: Value,
}

impl InteractionOutput {
    /// No-arg constructor (Java `InteractionOutput()`): empty id, null value.
    pub fn new() -> Self {
        Self {
            id: String::new(),
            value: Value::Null,
        }
    }

    /// Construct with id + value (Java `InteractionOutput(String id, Object value)`).
    pub fn with(id: impl Into<String>, value: Value) -> Self {
        Self {
            id: id.into(),
            value,
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn value(&self) -> &Value {
        &self.value
    }
}

impl Default for InteractionOutput {
    fn default() -> Self {
        Self::new()
    }
}

/// Error raised when an agent execution is interrupted for user interaction.
///
/// Mirrors Java `com.openjiuwen.core.session.interaction.AgentInterrupt`
/// (extends RuntimeException — here an Execution-class `BaseError` so the
/// ReAct loop can catch it as recoverable). Carried message matches Java's
/// `AgentInterrupt(String message)`.
#[derive(Debug, Clone)]
pub struct AgentInterrupt {
    pub message: Option<String>,
}

impl AgentInterrupt {
    pub fn new() -> Self {
        Self { message: None }
    }

    pub fn with_message(message: impl Into<String>) -> Self {
        Self {
            message: Some(message.into()),
        }
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Convert to a `BaseError` (Execution class — recoverable) so the host
    /// / ReAct loop can inspect it uniformly with other recoverable errors.
    pub fn into_error(self) -> BaseError {
        build_error(
            StatusCode::SessionError,
            self.message
                .unwrap_or_else(|| "Agent interrupted for user interaction.".to_string()),
        )
    }
}

impl Default for AgentInterrupt {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for AgentInterrupt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.message {
            Some(m) => write!(f, "AgentInterrupt: {m}"),
            None => write!(f, "AgentInterrupt"),
        }
    }
}

impl std::error::Error for AgentInterrupt {}

/// Simple agent interaction — interrupts agent execution via the checkpointer.
///
/// Mirrors Java `com.openjiuwen.core.session.interaction.SimpleAgentInteraction`.
/// Java casts `agentSession.checkpointer()` to the abstract `Checkpointer` and
/// calls `interruptAgentExecute(session)`, then throws `AgentInterrupt`.
/// Rust's checkpointer has no per-call `interrupt_agent_execute` slot (the
/// save/recover/clear surface is the persistence primitive); interrupt in Rust
/// is modeled as: persist the current snapshot (the "save on interruption" the
/// InMemoryCheckpointer does inside `interruptAgentExecute`), then raise
/// `AgentInterrupt`. The snapshot-build is delegated to the caller via the
/// `AgentSessionApi` (which owns the messages list) — this struct is the thin
/// interrupt façade over the checkpointer + error.
#[derive(Clone)]
pub struct SimpleAgentInteraction {
    checkpointer: Option<Arc<dyn crate::store::checkpoint::Checkpointer>>,
    snapshot_builder: Arc<dyn Fn() -> crate::store::checkpoint::SessionSnapshot + Send + Sync>,
}

impl SimpleAgentInteraction {
    /// Construct with the checkpointer + a snapshot-builder closure. The
    /// builder is invoked at interrupt time to snapshot the live messages
    /// (mirrors Java's `agentStore.save(session)` reading session.state()).
    pub fn new(
        checkpointer: Option<Arc<dyn crate::store::checkpoint::Checkpointer>>,
        snapshot_builder: Arc<
            dyn Fn() -> crate::store::checkpoint::SessionSnapshot + Send + Sync,
        >,
    ) -> Self {
        Self {
            checkpointer,
            snapshot_builder,
        }
    }

    /// Wait for user inputs by interrupting agent execution: persist the
    /// current snapshot (save-on-interrupt), then raise `AgentInterrupt`.
    ///
    /// This is `async` because the checkpointer save is async. The Java
    /// version is synchronous and throws; Rust returns the `AgentInterrupt`
    /// as `Err` from the await — callers propagate it up as a control-flow
    /// signal (the ReAct loop's outer driver catches it to pause for input).
    pub async fn wait_user_inputs(
        &self,
        session_id: &str,
        message: Option<&str>,
    ) -> Result<(), AgentInterrupt> {
        if let Some(cp) = &self.checkpointer {
            let snap = (self.snapshot_builder)();
            if let Err(e) = cp.save(session_id, &snap).await {
                log::warn!(
                    "SimpleAgentInteraction: checkpointer save-on-interrupt failed (session={}): {}",
                    session_id,
                    e
                );
            }
        }
        Err(match message {
            Some(m) => AgentInterrupt::with_message(m),
            None => AgentInterrupt::new(),
        })
    }
}

// ======================= BaseInteraction hierarchy =======================
// Mirrors Java `com.openjiuwen.core.session.interaction.{BaseInteraction,
// AgentInteraction, WorkflowInteraction}`. Java's abstract `BaseInteraction`
// class (protected mutable fields `interactiveInputs` /
// `latestInteractiveInputs` / `idx` + `session`; constructor calls
// `initInteractiveInputs`; abstract `waitUserInputs`; default `userLatestInput`
// returning null) becomes a `BaseInteraction` struct holding the shared state
// + an `Interaction` trait for the abstract method. `AgentInteraction` /
// `WorkflowInteraction` own a `BaseInteraction` (composition) and impl
// `Interaction`.

/// Unified error raised by `Interaction::wait_user_inputs` - either an
/// `AgentInterrupt` (agent-level, Java `AgentInteraction`) or a
/// `GraphInterrupt` (workflow-level, Java `WorkflowInteraction`). Java throws
/// one or the other; Rust returns `Err` of this enum.
#[derive(Debug, Clone)]
pub enum InteractionError {
    Agent(AgentInterrupt),
    Graph(GraphInterrupt),
}

/// Shared base state + helpers for interaction subclasses
/// (Java `BaseInteraction`).
pub struct BaseInteraction {
    session: Arc<dyn BaseSession>,
    interactive_inputs: Mutex<Option<Vec<Value>>>,
    latest: Mutex<Option<Value>>,
    idx: AtomicU32,
}

impl BaseInteraction {
    /// Java `BaseInteraction(session, defaultInput)` then `initInteractiveInputs`.
    /// `default_input` seeds the queue as `[default_input]` when `Some`.
    pub fn new(session: Arc<dyn BaseSession>, default_input: Option<Value>) -> Self {
        let interactive_inputs = default_input.map(|d| vec![d]);
        let base = Self {
            session,
            interactive_inputs: Mutex::new(interactive_inputs),
            latest: Mutex::new(None),
            idx: AtomicU32::new(0),
        };
        base.init_interactive_inputs();
        base
    }

    /// Java `initInteractiveInputs` - reads `state.get(INTERACTIVE_INPUT)`; if a
    /// list, merges it (state list first, then the constructor-seeded queue).
    /// If the resulting queue is non-empty, writes it back to state + sets
    /// `latest` to its last element.
    fn init_interactive_inputs(&self) {
        let key = Value::String(INTERACTIVE_INPUT.to_string());
        if let Some(Value::Array(input_list)) = self.session.shared_state().get(&key) {
            let mut guard = self.interactive_inputs.lock().unwrap();
            match guard.as_mut() {
                Some(existing) => {
                    let mut merged = input_list.clone();
                    merged.append(existing);
                    *guard = Some(merged);
                }
                None => *guard = Some(input_list.clone()),
            }
        }
        // If the resulting queue is non-empty, write it back + set latest.
        let to_write: Option<(Vec<Value>, Option<Value>)> = {
            let guard = self.interactive_inputs.lock().unwrap();
            guard.as_ref().and_then(|list| {
                if list.is_empty() {
                    None
                } else {
                    Some((list.clone(), list.last().cloned()))
                }
            })
        };
        if let Some((list, last)) = to_write {
            let mut update_map = Map::new();
            update_map.insert(INTERACTIVE_INPUT.to_string(), Value::Array(list));
            let _ = self.session.shared_state().update(update_map);
            if let Some(l) = last {
                *self.latest.lock().unwrap() = Some(l);
            }
        }
    }

    /// Java `getNextInteractiveInput` - returns the next queued input + bumps
    /// `idx`; `None` when exhausted (`idx` unchanged on miss).
    pub fn get_next_interactive_input(&self) -> Option<Value> {
        let result = {
            let guard = self.interactive_inputs.lock().unwrap();
            if let Some(list) = guard.as_ref() {
                let i = self.idx.load(Ordering::Acquire) as usize;
                if i < list.len() {
                    Some(list[i].clone())
                } else {
                    None
                }
            } else {
                None
            }
        };
        if result.is_some() {
            self.idx.fetch_add(1, Ordering::AcqRel);
        }
        result
    }

    pub fn session(&self) -> &dyn BaseSession {
        self.session.as_ref()
    }
    pub fn idx(&self) -> u32 {
        self.idx.load(Ordering::Acquire)
    }
    /// Take + clear `latest` (Java `WorkflowInteraction.userLatestInput`).
    pub fn take_latest(&self) -> Option<Value> {
        self.latest.lock().unwrap().take()
    }
}

/// Abstract interaction surface (Java `BaseInteraction` abstract method).
pub trait Interaction: Send + Sync {
    /// Java `waitUserInputs(Object value)` - returns the next user input or
    /// raises an interrupt.
    fn wait_user_inputs(&self, value: Value) -> Result<Value, InteractionError>;
    /// Java `userLatestInput(Object value)` - default returns null. Overridden
    /// by `WorkflowInteraction`.
    fn user_latest_input(&self, _value: Value) -> Result<Value, InteractionError> {
        Ok(Value::Null)
    }
}

/// Write the interaction stream event `{type:INTERACTION, index:idx, payload}`
/// to the session's output writer (Java `outputWriter.write(data)`). No-op when
/// the output writer is absent. Constructs `OutputSchema` directly (bypassing
/// the validator - the Java validator just rebuilds the same `OutputSchema`
/// from the map).
fn write_interaction_event(session: &dyn BaseSession, idx: u32, payload: &InteractionOutput) {
    if let Some(swm) = session.stream_writer_manager() {
        if let Some(writer) = swm.get_output_writer() {
            let payload_val = serde_json::to_value(payload).unwrap_or(Value::Null);
            let _ = writer.write_sync(OutputSchema::new(INTERACTION, idx, payload_val));
        }
    }
}

/// Agent-level interaction (Java `AgentInteraction extends BaseInteraction`).
///
/// Java `waitUserInputs`: if a queued input exists, return it; else call
/// `checkpointer.interruptAgentExecute(session)`, write the interaction stream
/// event, and throw `AgentInterrupt()`. No Java caller (parity port,
/// test-covered).
pub struct AgentInteraction {
    base: BaseInteraction,
}

impl AgentInteraction {
    /// Java `AgentInteraction(session)` -> `super(session)` (no default input).
    pub fn new(session: Arc<dyn BaseSession>) -> Self {
        Self {
            base: BaseInteraction::new(session, None),
        }
    }
    pub fn base(&self) -> &BaseInteraction {
        &self.base
    }
}

impl Interaction for AgentInteraction {
    fn wait_user_inputs(&self, value: Value) -> Result<Value, InteractionError> {
        if let Some(inputs) = self.base.get_next_interactive_input() {
            return Ok(inputs);
        }
        // Java: checkpointer.interruptAgentExecute(session).
        if let Some(cp) = self.base.session().checkpointer() {
            let _ = cp.interrupt_agent_execute(self.base.session().as_checkpoint_session());
        }
        let payload = InteractionOutput::with(self.base.session().session_id().to_string(), value);
        write_interaction_event(self.base.session(), self.base.idx(), &payload);
        Err(InteractionError::Agent(AgentInterrupt::new()))
    }
}

/// Workflow-level interaction (Java `WorkflowInteraction extends BaseInteraction`).
///
/// Interrupts *graph* execution for user input. Java mirrors:
/// - ctor: `super(session, getWorkflowInteractiveInput(session))`; `nodeId =
///   getExecutableId(session)`.
/// - `getWorkflowInteractiveInput`: only when `state instanceof
///   WorkflowStateCollection`, read `getWorkflow(INTERACTIVE_INPUT)`; if present,
///   clear it (`updateWorkflow({INTERACTIVE_INPUT:null})`) and, when `state
///   instanceof WorkflowCommitState`, `commitWorkflow()`.
/// - `getExecutableId`: `session instanceof NodeSession -> executableId()`,
///   else `sessionId()`.
/// - `waitUserInputs`: return queued input if any; else `commitCmp()`, write
///   the interaction event, throw `GraphInterrupt(Interrupt(outputData))`.
/// - `userLatestInput`: if `latest` set, return + clear it; else write the event
///   + throw `GraphInterrupt`.
///
/// Rust parity: the `instanceof WorkflowStateCollection` / `instanceof
/// WorkflowCommitState` gates collapse into the `State` trait's default
/// `get_workflow` / `update_workflow` / `commit_cmp` / `commit_workflow`
/// methods — non-workflow states (e.g. `SessionState`) leave them as no-ops /
/// `None`, exactly mirroring Java's "not an instance -> skip" branch. The
/// `instanceof NodeSession` gate maps to `node_executable_id()` returning
/// `Some` (only `NodeSession` overrides it).
pub struct WorkflowInteraction {
    base: BaseInteraction,
    node_id: String,
}

impl WorkflowInteraction {
    /// Java `WorkflowInteraction(session)` ->
    /// `super(session, getWorkflowInteractiveInput(session))` +
    /// `this.nodeId = getExecutableId(session)`.
    pub fn new(session: Arc<dyn BaseSession>) -> Self {
        let default_input = get_workflow_interactive_input(session.as_ref());
        let node_id = get_executable_id(session.as_ref());
        Self {
            base: BaseInteraction::new(session, default_input),
            node_id,
        }
    }
    pub fn base(&self) -> &BaseInteraction {
        &self.base
    }
    pub fn node_id(&self) -> &str {
        &self.node_id
    }
}

/// Java `getWorkflowInteractiveInput(session)`. Reads `getWorkflow(INTERACTIVE_INPUT)`
/// off the workflow state partition; if present, clears it and (for `WorkflowCommitState`)
/// commits the workflow partition so the clear persists. Returns the consumed input.
/// `None` when the state is not a workflow state (Java `!(state instanceof
/// WorkflowStateCollection)` -> null) or no input is set.
fn get_workflow_interactive_input(session: &dyn BaseSession) -> Option<Value> {
    let state = session.shared_state();
    let key = Value::String(INTERACTIVE_INPUT.to_string());
    let interactive_input = state.get_workflow(&key)?;
    // Present -> clear it on the workflow partition (Java
    // `updateWorkflow({INTERACTIVE_INPUT: null})`).
    let mut clear = Map::new();
    clear.insert(INTERACTIVE_INPUT.to_string(), Value::Null);
    state.update_workflow(clear);
    // Java nested gate: `state instanceof WorkflowCommitState -> commitWorkflow()`.
    // `commit_workflow` is a no-op for non-`WorkflowCommitState` workflow states,
    // so calling it unconditionally mirrors the Java behaviour (only the commit
    // state actually commits).
    state.commit_workflow();
    Some(interactive_input)
}

/// Java `getExecutableId(session)`: `session instanceof NodeSession ->
/// nodeSession.executableId()`, else `session.sessionId()`. Rust maps the
/// instanceof gate to `node_executable_id()` (only `NodeSession` returns `Some`).
fn get_executable_id(session: &dyn BaseSession) -> String {
    match session.node_executable_id() {
        Some(id) => id.to_string(),
        None => session.session_id().to_string(),
    }
}

impl Interaction for WorkflowInteraction {
    fn wait_user_inputs(&self, value: Value) -> Result<Value, InteractionError> {
        if let Some(inputs) = self.base.get_next_interactive_input() {
            return Ok(inputs);
        }
        // Java: `state instanceof WorkflowStateCollection -> commitCmp()`.
        self.base.session().shared_state().commit_cmp();
        let payload = InteractionOutput::with(self.node_id.clone(), value);
        write_interaction_event(self.base.session(), self.base.idx(), &payload);
        let output_data = build_output_data(self.base.idx(), &payload);
        Err(InteractionError::Graph(GraphInterrupt::with_value(
            Interrupt::new(output_data),
        )))
    }

    fn user_latest_input(&self, value: Value) -> Result<Value, InteractionError> {
        if let Some(latest) = self.base.take_latest() {
            return Ok(latest);
        }
        let payload = InteractionOutput::with(self.node_id.clone(), value);
        write_interaction_event(self.base.session(), self.base.idx(), &payload);
        let output_data = build_output_data(self.base.idx(), &payload);
        Err(InteractionError::Graph(GraphInterrupt::with_value(
            Interrupt::new(output_data),
        )))
    }
}

/// Build the `outputData` map written to the stream *and* carried by the
/// `Interrupt` (Java `outputData = {type, index, payload}`).
fn build_output_data(idx: u32, payload: &InteractionOutput) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), Value::String(INTERACTION.to_string()));
    m.insert("index".into(), Value::Number(idx.into()));
    m.insert(
        "payload".into(),
        serde_json::to_value(payload).unwrap_or(Value::Null),
    );
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ---- BaseSession mock for interaction tests ----
    use crate::session::callback::CallbackManager;
    use crate::store::checkpoint::SharedCheckpointer;
    use crate::session::config::Config;
    use crate::session::state::SessionState;
    use crate::session::stream_emitter::StreamWriterManager;
    use crate::session::tracer::tracer::Tracer;

    struct MockSession {
        session_id: String,
        config: Arc<Config>,
        state: Arc<SessionState>,
        callback_manager: Arc<CallbackManager>,
        swm: Option<StreamWriterManager>,
    }
    impl MockSession {
        fn new(session_id: &str) -> Self {
            Self {
                session_id: session_id.to_string(),
                config: Arc::new(Config::new()),
                state: Arc::new(SessionState::new()),
                callback_manager: Arc::new(CallbackManager::new()),
                swm: None,
            }
        }
        fn with_state(session_id: &str, state: Arc<SessionState>) -> Self {
            Self {
                session_id: session_id.to_string(),
                config: Arc::new(Config::new()),
                state,
                callback_manager: Arc::new(CallbackManager::new()),
                swm: None,
            }
        }
        fn with_swm(mut self) -> Self {
            self.swm = Some(StreamWriterManager::default_manager());
            self
        }
        fn arc(self) -> Arc<dyn BaseSession> {
            Arc::new(self) as Arc<dyn BaseSession>
        }
    }

    /// Workflow-scoped mock — `shared_state` is a `WorkflowCommitState` (so the
    /// `get_workflow`/`update_workflow`/`commit_*` trait surface is live, not
    /// no-op), and `node_executable_id` returns `Some` to exercise the
    /// `get_executable_id` NodeSession branch.
    struct MockWorkflowSession {
        session_id: String,
        config: Arc<Config>,
        state: Arc<dyn State>,
        node_exec_id: Option<String>,
        callback_manager: Arc<CallbackManager>,
        swm: Option<StreamWriterManager>,
    }
    impl MockWorkflowSession {
        fn new(session_id: &str, state: Arc<dyn State>, node_exec_id: Option<String>) -> Self {
            Self {
                session_id: session_id.to_string(),
                config: Arc::new(Config::new()),
                state,
                node_exec_id,
                callback_manager: Arc::new(CallbackManager::new()),
                swm: None,
            }
        }
        fn with_swm(mut self) -> Self {
            self.swm = Some(StreamWriterManager::default_manager());
            self
        }
        fn arc(self) -> Arc<dyn BaseSession> {
            Arc::new(self) as Arc<dyn BaseSession>
        }
    }
    impl CheckpointSession for MockWorkflowSession {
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
    }
    impl BaseSession for MockWorkflowSession {
        fn tracer(&self) -> Option<&Tracer> {
            None
        }
        fn stream_writer_manager(&self) -> Option<&StreamWriterManager> {
            self.swm.as_ref()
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
        fn node_executable_id(&self) -> Option<&str> {
            self.node_exec_id.as_deref()
        }
        fn as_checkpoint_session(&self) -> &dyn CheckpointSession {
            self
        }
    }
    impl CheckpointSession for MockSession {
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
    }
    impl BaseSession for MockSession {
        fn tracer(&self) -> Option<&Tracer> {
            None
        }
        fn stream_writer_manager(&self) -> Option<&StreamWriterManager> {
            self.swm.as_ref()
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

    #[test]
    fn agent_interaction_no_input_raises_agent_interrupt() {
        let session = MockSession::new("agent-1").arc();
        let interaction = AgentInteraction::new(session);
        let err = interaction
            .wait_user_inputs(json!("reply please"))
            .unwrap_err();
        match err {
            InteractionError::Agent(a) => assert!(a.message().is_none()),
            other => panic!("expected Agent, got {other:?}"),
        }
        // idx unchanged (no input consumed).
        assert_eq!(interaction.base().idx(), 0);
    }

    #[test]
    fn agent_interaction_returns_queued_input() {
        // Seed INTERACTIVE_INPUT before construction (init reads it).
        let state = Arc::new(SessionState::new());
        let mut seed = Map::new();
        seed.insert(
            INTERACTIVE_INPUT.to_string(),
            Value::Array(vec![json!("queued-reply")]),
        );
        state.update(seed).unwrap();
        let session = MockSession::with_state("agent-1", state).arc();
        let interaction = AgentInteraction::new(session);
        let got = interaction.wait_user_inputs(json!("ignored")).unwrap();
        assert_eq!(got, json!("queued-reply"));
        // idx bumped to 1.
        assert_eq!(interaction.base().idx(), 1);
        // Next call exhausts the queue -> AgentInterrupt.
        let err = interaction.wait_user_inputs(json!("again")).unwrap_err();
        assert!(matches!(err, InteractionError::Agent(_)));
    }

    #[test]
    fn agent_interaction_with_stream_writer_no_panic() {
        let session = MockSession::new("agent-1").with_swm().arc();
        let interaction = AgentInteraction::new(session);
        let err = interaction.wait_user_inputs(json!("reply")).unwrap_err();
        assert!(matches!(err, InteractionError::Agent(_)));
    }

    #[test]
    fn base_interaction_init_merges_state_list_with_default() {
        // default_input seeds [default]; state list merges in front.
        let state = Arc::new(SessionState::new());
        let mut seed = Map::new();
        seed.insert(
            INTERACTIVE_INPUT.to_string(),
            Value::Array(vec![json!("state-1"), json!("state-2")]),
        );
        state.update(seed).unwrap();
        let session = MockSession::with_state("agent-1", state).arc();
        let base = BaseInteraction::new(session, Some(json!("default")));
        // Merged queue = [state-1, state-2, default]; get_next drains in order.
        assert_eq!(base.get_next_interactive_input(), Some(json!("state-1")));
        assert_eq!(base.get_next_interactive_input(), Some(json!("state-2")));
        assert_eq!(base.get_next_interactive_input(), Some(json!("default")));
        assert_eq!(base.get_next_interactive_input(), None);
    }

    #[test]
    fn interactive_input_raw() {
        let ii = InteractiveInput::from_raw(json!("hello")).unwrap();
        assert_eq!(ii.raw_inputs().unwrap(), &json!("hello"));
        // Non-string raw inputs are allowed (Java `new InteractiveInput(42)`).
        let ii2 = InteractiveInput::from_raw(json!(42)).unwrap();
        assert_eq!(ii2.raw_inputs().unwrap(), &json!(42));
    }

    #[test]
    fn interactive_input_from_raw_rejects_null() {
        let err = InteractiveInput::from_raw(Value::Null).unwrap_err();
        assert_eq!(err.status(), StatusCode::InteractionInputInvalid);
        assert!(err.message().contains("value of raw_inputs is none"));
    }

    #[test]
    fn interactive_input_update() {
        let mut ii = InteractiveInput::new();
        ii.update("comp1", json!("value1")).unwrap();
        assert_eq!(ii.user_inputs().get("comp1"), Some(&json!("value1")));
        // Overwrite an existing key (Java `Map.put` semantics).
        ii.update("comp1", json!("value2")).unwrap();
        assert_eq!(ii.user_inputs().len(), 1);
        assert_eq!(ii.user_inputs().get("comp1"), Some(&json!("value2")));
    }

    #[test]
    fn interactive_input_update_rejects_raw_inputs_conflict() {
        let mut ii = InteractiveInput::from_raw(json!("raw")).unwrap();
        let err = ii.update("id", json!("value")).unwrap_err();
        assert_eq!(err.status(), StatusCode::InteractionInputInvalid);
        assert!(err
            .message()
            .contains("raw_inputs isExisted, update is invalid"));
    }

    #[test]
    fn interactive_input_update_rejects_null_value() {
        let mut ii = InteractiveInput::new();
        let err = ii.update("id", Value::Null).unwrap_err();
        assert_eq!(err.status(), StatusCode::InteractionInputInvalid);
        assert!(err.message().contains("value is none or node_id is none"));
    }

    // ---- Value-envelope surface (C22) ----

    #[test]
    fn interactive_input_value_roundtrip_and_shape() {
        // Empty instance: both keys present, raw_inputs null.
        let ii = InteractiveInput::new();
        let v = ii.to_value();
        assert_eq!(v, json!({"user_inputs": {}, "raw_inputs": null}));
        assert!(InteractiveInput::is_serialized_shape(&v));
        let back = InteractiveInput::from_value(v.clone()).unwrap();
        assert_eq!(back.user_inputs().len(), 0);
        assert_eq!(back.raw_inputs(), None);

        // Bound form round-trips (raw_inputs and user_inputs are mutually
        // exclusive — `update` rejects a raw conflict — so each form is
        // exercised on its own instance).
        let mut ii2 = InteractiveInput::new();
        ii2.update("comp1", json!("v1")).unwrap();
        let v2 = ii2.to_value();
        assert!(InteractiveInput::is_serialized_shape(&v2));
        let back2 = InteractiveInput::from_value(v2).unwrap();
        assert_eq!(back2.raw_inputs(), None);
        assert_eq!(back2.user_inputs().get("comp1"), Some(&json!("v1")));

        let ii3 = InteractiveInput::from_raw(json!("first")).unwrap();
        let v3 = ii3.to_value();
        assert!(InteractiveInput::is_serialized_shape(&v3));
        let back3 = InteractiveInput::from_value(v3).unwrap();
        assert_eq!(back3.raw_inputs(), Some(&json!("first")));
    }

    #[test]
    fn interactive_input_shape_detection_rejects_non_shapes() {
        // Missing / extra keys, arrays, scalars — all not the shape.
        assert!(!InteractiveInput::is_serialized_shape(&json!({"user_inputs": {}})));
        assert!(!InteractiveInput::is_serialized_shape(
            &json!({"user_inputs": {}, "raw_inputs": null, "extra": 1})
        ));
        assert!(!InteractiveInput::is_serialized_shape(&json!([])));
        assert!(!InteractiveInput::is_serialized_shape(&Value::Null));
        // A plain inputs dict does not collide.
        assert!(!InteractiveInput::is_serialized_shape(&json!({"x": 1})));
    }

    #[test]
    fn interaction_output_serde_and_equality() {
        let out = InteractionOutput::with("sess-1", json!("please reply"));
        assert_eq!(out.id(), "sess-1");
        assert_eq!(out.value(), &json!("please reply"));
        // Equality (Java `equals` on id + value).
        assert_eq!(
            out,
            InteractionOutput::with("sess-1", json!("please reply"))
        );
        assert_ne!(
            out,
            InteractionOutput::with("sess-2", json!("please reply"))
        );
        // Serde round-trip (Java field names `id`/`value`).
        let s = serde_json::to_string(&out).unwrap();
        assert_eq!(s, r#"{"id":"sess-1","value":"please reply"}"#);
        let de: InteractionOutput = serde_json::from_str(&s).unwrap();
        assert_eq!(de, out);
        // Default / no-arg constructor.
        let empty = InteractionOutput::new();
        assert_eq!(empty.id(), "");
        assert_eq!(empty.value(), &Value::Null);
    }

    #[test]
    fn agent_interrupt_message() {
        let a = AgentInterrupt::with_message("need input");
        assert_eq!(a.message(), Some("need input"));
        let err = a.into_error();
        assert_eq!(err.status(), StatusCode::SessionError);
        assert_eq!(err.message(), "need input");
    }

    #[test]
    fn agent_interrupt_display() {
        let a = AgentInterrupt::with_message("pause");
        assert_eq!(format!("{a}"), "AgentInterrupt: pause");
        let b = AgentInterrupt::new();
        assert_eq!(format!("{b}"), "AgentInterrupt");
    }

    #[tokio::test]
    async fn simple_interaction_raises_interrupt() {
        // No checkpointer — still raises the interrupt (save is skipped).
        let builder: Arc<dyn Fn() -> crate::store::checkpoint::SessionSnapshot + Send + Sync> =
            Arc::new(|| crate::store::checkpoint::SessionSnapshot::from_messages(&[]));
        let interaction = SimpleAgentInteraction::new(None, builder);
        let result = interaction
            .wait_user_inputs("s1", Some("reply please"))
            .await;
        assert!(result.is_err());
        let interrupt = result.unwrap_err();
        assert_eq!(interrupt.message(), Some("reply please"));
    }

    #[tokio::test]
    async fn simple_interaction_persists_then_interrupts() {
        use crate::models::message::BaseMessage;
        use crate::store::checkpoint::inmemory::InMemoryCheckpointer;
        use async_trait::async_trait;
        use std::sync::Mutex;

        // A tiny checkpointer that records save calls (decorates InMemory).
        struct Recording(InMemoryCheckpointer, Mutex<Vec<String>>);

        #[async_trait]
        impl crate::store::checkpoint::Checkpointer for Recording {
            async fn save(
                &self,
                session_id: &str,
                snapshot: &crate::store::checkpoint::SessionSnapshot,
            ) -> Result<(), BaseError> {
                self.1.lock().unwrap().push(session_id.to_string());
                self.0.save(session_id, snapshot).await
            }
            async fn recover(
                &self,
                session_id: &str,
            ) -> Result<Option<crate::store::checkpoint::SessionSnapshot>, BaseError>
            {
                self.0.recover(session_id).await
            }
            async fn clear(&self, session_id: &str) -> Result<(), BaseError> {
                self.0.clear(session_id).await
            }
        }

        let messages = vec![BaseMessage {
            role: "user".to_string(),
            content: serde_json::Value::String("hi".to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }];
        let messages_for_closure = messages.clone();
        let builder: Arc<dyn Fn() -> crate::store::checkpoint::SessionSnapshot + Send + Sync> =
            Arc::new(move || {
                crate::store::checkpoint::SessionSnapshot::from_messages(&messages_for_closure)
            });
        let recorded = Arc::new(Recording(
            InMemoryCheckpointer::new(),
            Mutex::new(Vec::new()),
        ));
        let cp: Arc<dyn crate::store::checkpoint::Checkpointer> = recorded.clone();
        let interaction = SimpleAgentInteraction::new(Some(cp), builder);

        let result = interaction.wait_user_inputs("s-int", Some("reply")).await;
        assert!(result.is_err());
        // Save-on-interrupt was called with the right session id.
        assert_eq!(
            recorded.1.lock().unwrap().as_slice(),
            &["s-int".to_string()]
        );
    }

    // ---- WorkflowInteraction (Java `WorkflowInteraction`) ----

    use crate::session::state_traits::InMemoryState;

    /// Build a workflow-scoped session whose `workflow_state` partition is
    /// pre-seeded with `INTERACTIVE_INPUT` (Java `getWorkflowInteractiveInput`
    /// reads + clears this). `node_exec_id = Some` exercises the NodeSession
    /// branch of `get_executable_id`.
    fn workflow_session_with_seed(
        session_id: &str,
        node_exec_id: Option<&str>,
        interactive_input: Option<Value>,
        swm: bool,
    ) -> Arc<dyn BaseSession> {
        let workflow_partition = match interactive_input {
            Some(v) => {
                let mut m = Map::new();
                m.insert(INTERACTIVE_INPUT.to_string(), v);
                m
            }
            None => Map::new(),
        };
        let wcs: Arc<dyn State> = Arc::new(InMemoryState::create(
            None,
            None,
            None,
            Some(workflow_partition),
            None,
        ));
        let mut s = MockWorkflowSession::new(session_id, wcs, node_exec_id.map(str::to_string));
        if swm {
            s = s.with_swm();
        }
        s.arc()
    }

    #[test]
    fn workflow_interaction_no_input_raises_graph_interrupt() {
        let session = workflow_session_with_seed("wf-1", Some("exec-node-1"), None, false);
        let interaction = WorkflowInteraction::new(session);
        let err = interaction.wait_user_inputs(json!("reply")).unwrap_err();
        match err {
            InteractionError::Graph(g) => {
                // The Interrupt carries the outputData payload
                // {type:INTERACTION, index, payload:{id, value}}.
                let v = g.value().expect("GraphInterrupt carries Interrupt");
                assert_eq!(v.0["type"], json!(INTERACTION));
                assert_eq!(v.0["index"], json!(0));
                assert_eq!(v.0["payload"]["id"], json!("exec-node-1"));
                assert_eq!(v.0["payload"]["value"], json!("reply"));
            }
            other => panic!("expected Graph, got {other:?}"),
        }
        // idx unchanged (no input consumed).
        assert_eq!(interaction.base().idx(), 0);
        assert_eq!(interaction.node_id(), "exec-node-1");
    }

    #[test]
    fn workflow_interaction_returns_queued_input_from_workflow_state() {
        // Seed INTERACTIVE_INPUT on the workflow partition BEFORE construction.
        // `getWorkflowInteractiveInput` consumes it as the default input, then
        // init seeds the queue. `wait_user_inputs` returns it (no interrupt).
        let session = workflow_session_with_seed("wf-1", None, Some(json!("queued-reply")), false);
        let interaction = WorkflowInteraction::new(session);
        let got = interaction.wait_user_inputs(json!("ignored")).unwrap();
        assert_eq!(got, json!("queued-reply"));
        assert_eq!(interaction.base().idx(), 1);
        // Queue exhausted -> next call raises GraphInterrupt.
        let err = interaction.wait_user_inputs(json!("again")).unwrap_err();
        assert!(matches!(err, InteractionError::Graph(_)));
    }

    #[test]
    fn workflow_interaction_with_stream_writer_no_panic() {
        let session = workflow_session_with_seed("wf-1", Some("node-x"), None, true);
        let interaction = WorkflowInteraction::new(session);
        let err = interaction.wait_user_inputs(json!("reply")).unwrap_err();
        assert!(matches!(err, InteractionError::Graph(_)));
    }

    #[test]
    fn workflow_interaction_node_id_falls_back_to_session_id() {
        // node_exec_id = None -> get_executable_id falls back to session_id.
        let session = workflow_session_with_seed("sess-9", None, None, false);
        let interaction = WorkflowInteraction::new(session);
        assert_eq!(interaction.node_id(), "sess-9");
        let err = interaction.wait_user_inputs(json!("v")).unwrap_err();
        match err {
            InteractionError::Graph(g) => {
                assert_eq!(g.value().unwrap().0["payload"]["id"], json!("sess-9"));
            }
            _ => panic!("expected Graph"),
        }
    }

    #[test]
    fn workflow_interaction_user_latest_returns_then_raises() {
        // Without a seeded latest (init only sets latest when the queue is
        // non-empty AND the workflow partition had an input), user_latest_input
        // raises immediately. Seed an input so init populates `latest`.
        let session = workflow_session_with_seed("wf-2", Some("n-2"), Some(json!("seed")), false);
        let interaction = WorkflowInteraction::new(session);
        // First call returns the latest (consumed from BaseInteraction::latest).
        let latest = interaction.user_latest_input(json!("prompt")).unwrap();
        assert_eq!(latest, json!("seed"));
        // Second call: latest cleared -> raises GraphInterrupt carrying the
        // prompt value.
        let err = interaction
            .user_latest_input(json!("prompt-2"))
            .unwrap_err();
        match err {
            InteractionError::Graph(g) => {
                assert_eq!(g.value().unwrap().0["payload"]["value"], json!("prompt-2"));
            }
            _ => panic!("expected Graph"),
        }
    }

    #[test]
    fn workflow_interaction_clears_consumed_workflow_input() {
        // After `getWorkflowInteractiveInput` consumes the seeded input, a fresh
        // WorkflowInteraction over the same state finds no input (cleared).
        let session = workflow_session_with_seed("wf-3", Some("n-3"), Some(json!("once")), false);
        let first = WorkflowInteraction::new(session.clone());
        assert_eq!(first.wait_user_inputs(json!("_")).unwrap(), json!("once"));
        let second = WorkflowInteraction::new(session);
        let err = second.wait_user_inputs(json!("_")).unwrap_err();
        assert!(matches!(err, InteractionError::Graph(_)));
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/session/interaction.rs 整体挪入
// （session 子模块收 pub(crate)，外部测试挪入 crate 内部；迁移自 Java InteractiveInputTest）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

    use serde_json::{Value, json};

    use crate::common::exception::StatusCode;
    use super::InteractiveInput;

    #[test]
    fn invalid_raw_inputs_throws() {
        let err = InteractiveInput::from_raw(Value::Null).unwrap_err();
        assert_eq!(err.status(), StatusCode::InteractionInputInvalid);
        assert!(err.message().contains("value of raw_inputs is none"));
    }

    #[test]
    fn update_with_raw_inputs_throws() {
        let mut ii = InteractiveInput::from_raw(json!("raw")).unwrap();
        let err = ii.update("node1", json!("value")).unwrap_err();
        assert_eq!(err.status(), StatusCode::InteractionInputInvalid);
        assert!(err.message().contains("raw_inputs isExisted, update is invalid"));
    }

    #[test]
    fn default_constructor_allows_update() {
        let mut ii = InteractiveInput::new();
        ii.update("node1", json!("value")).unwrap();
        assert_eq!(ii.user_inputs().get("node1"), Some(&json!("value")));
    }

    #[test]
    fn valid_raw_inputs() {
        let ii = InteractiveInput::from_raw(json!("raw")).unwrap();
        assert_eq!(ii.raw_inputs(), Some(&json!("raw")));
    }

    #[test]
    fn update_null_value_throws() {
        let mut ii = InteractiveInput::new();
        let err = ii.update("node1", Value::Null).unwrap_err();
        assert_eq!(err.status(), StatusCode::InteractionInputInvalid);
        assert!(err.message().contains("value is none or node_id is none"));
    }

    #[test]
    fn multiple_updates_accumulate() {
        let mut ii = InteractiveInput::new();
        ii.update("a", json!(1)).unwrap();
        ii.update("b", json!(2)).unwrap();
        assert_eq!(ii.user_inputs().len(), 2);
        assert_eq!(ii.user_inputs().get("a"), Some(&json!(1)));
        assert_eq!(ii.user_inputs().get("b"), Some(&json!(2)));
    }

    #[test]
    fn update_overwrites_existing() {
        let mut ii = InteractiveInput::new();
        ii.update("comp1", json!("value1")).unwrap();
        ii.update("comp1", json!("value2")).unwrap();
        assert_eq!(ii.user_inputs().len(), 1);
        assert_eq!(ii.user_inputs().get("comp1"), Some(&json!("value2")));
    }

    // 注：Java 的 `update(null, value)`（null nodeId）在 Rust 中无对应入参形态
    // （`update` 只校验 value 是否为 null，不校验 node_id），故该用例不迁移。
}
