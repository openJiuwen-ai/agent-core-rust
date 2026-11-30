//! Shared test doubles for the condition modules.
//!
//! The Python suite (`tests/unit_tests/core/condition/test_condition.py`)
//! drives every condition through a `MagicMock(BaseSession)` whose state is a
//! `Mock(spec=CommitState)` — assertions are made *on the mock*, not on a real
//! workflow state (`assert get_inputs.assert_called_once_with(...)`,
//! `get.return_value = 0`, `update.assert_called_once_with(...)`).
//!
//! [`RecordingState`] is the Rust stand-in: a real `State` whose reads are
//! scripted and whose writes are recorded. [`mock_session`] wires it into the
//! smallest `BaseSession` that satisfies the trait (the shape
//! `workflow/components/component.rs` uses for its own tests — kept separate
//! here because those doubles live inside that module's `#[cfg(test)]`).

use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};

use crate::common::exception::BaseError;
use crate::session::callback::CallbackManager;
use crate::session::config::Config;
use crate::session::internal::BaseSession;
use crate::session::state_traits::{RecoverableState, State};
use crate::session::stream_emitter::StreamWriterManager;
use crate::session::tracer::tracer::Tracer;
use crate::store::checkpoint::{CheckpointSession, SharedCheckpointer};

/// Everything the Python mock state scripts or records.
#[derive(Default)]
struct Inner {
    /// `get_inputs.return_value` (Python default `{}`).
    inputs_return: Option<Value>,
    /// `get.return_value` (Python default `0`).
    get_return: Option<Value>,
    /// `get_global.side_effect` — a per-path table (Python default `None`).
    globals: Map<String, Value>,
    /// `update_by_id`-style single-key values set through `update_global`.
    globals_mut: Map<String, Value>,

    get_inputs_calls: Vec<Value>,
    get_calls: Vec<Value>,
    get_global_calls: Vec<Value>,
    set_outputs_calls: Vec<Value>,
    update_calls: Vec<Map<String, Value>>,
    update_global_calls: Vec<Map<String, Value>>,
    commit_cmp_calls: usize,
    commit_calls: usize,
}

/// A `State` that scripts its reads and records its writes.
pub struct RecordingState {
    inner: Mutex<Inner>,
}

impl Default for RecordingState {
    fn default() -> Self {
        Self::new()
    }
}

impl RecordingState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
        }
    }

    // ---- scripting (test setup) ----

    /// `mock_state.get_inputs.return_value = v`.
    pub fn set_inputs_return(&self, v: Value) {
        self.inner.lock().expect("state lock").inputs_return = Some(v);
    }

    /// `mock_state.get.return_value = v` — the loop index in every Python case.
    pub fn set_get_return(&self, v: Value) {
        self.inner.lock().expect("state lock").get_return = Some(v);
    }

    /// `mock_state.get_global.side_effect = lambda path: ...` — one entry per
    /// path. Unlisted paths read as `None` (Python's `else None`).
    pub fn set_global(&self, path: &str, v: Value) {
        self.inner
            .lock()
            .expect("state lock")
            .globals
            .insert(path.to_string(), v);
    }

    // ---- assertions (test verification) ----

    pub fn get_inputs_calls(&self) -> Vec<Value> {
        self.inner.lock().expect("state lock").get_inputs_calls.clone()
    }

    pub fn get_calls(&self) -> Vec<Value> {
        self.inner.lock().expect("state lock").get_calls.clone()
    }

    pub fn get_global_calls(&self) -> Vec<Value> {
        self.inner.lock().expect("state lock").get_global_calls.clone()
    }

    pub fn set_outputs_calls(&self) -> Vec<Value> {
        self.inner.lock().expect("state lock").set_outputs_calls.clone()
    }

    pub fn update_calls(&self) -> Vec<Map<String, Value>> {
        self.inner.lock().expect("state lock").update_calls.clone()
    }

    pub fn commit_cmp_calls(&self) -> usize {
        self.inner.lock().expect("state lock").commit_cmp_calls
    }

    /// `commit()` calls (`loop_comp.py:326`, `intermediate_loop_var.py:22`).
    pub fn commit_calls(&self) -> usize {
        self.inner.lock().expect("state lock").commit_calls
    }
}

impl RecordingState {
    fn get_calls_impl(&self, key: &Value) -> Option<Value> {
        let mut inner = self.inner.lock().expect("state lock");
        inner.get_calls.push(key.clone());
        Some(inner.get_return.clone().unwrap_or_else(|| json!(0)))
    }
}

impl RecoverableState for RecordingState {
    fn get_state(&self) -> Map<String, Value> {
        let inner = self.inner.lock().expect("state lock");
        let mut state = inner.globals.clone();
        for (k, v) in inner.globals_mut.iter() {
            state.insert(k.clone(), v.clone());
        }
        state
    }
    fn set_state(&self, state: Map<String, Value>) {
        self.inner.lock().expect("state lock").globals = state;
    }
}

impl State for RecordingState {
    fn get_global(&self, key: &Value) -> Option<Value> {
        let mut inner = self.inner.lock().expect("state lock");
        inner.get_global_calls.push(key.clone());
        match key {
            Value::String(path) => inner
                .globals
                .get(path)
                .or_else(|| inner.globals_mut.get(path))
                .cloned()
                .or(Some(Value::Null)),
            _ => Some(Value::Null),
        }
    }

    fn update_global(&self, data: Map<String, Value>) {
        let mut inner = self.inner.lock().expect("state lock");
        inner.update_global_calls.push(data.clone());
        for (k, v) in data {
            inner.globals_mut.insert(k, v);
        }
    }

    fn update_trace(&self, _span: Value) {}

    fn update(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        let mut inner = self.inner.lock().expect("state lock");
        inner.update_calls.push(data.clone());
        for (k, v) in data {
            inner.globals_mut.insert(k, v);
        }
        Ok(())
    }

    fn get(&self, key: &Value) -> Option<Value> {
        self.get_calls_impl(key)
    }

    fn dump(&self) -> Map<String, Value> {
        self.get_state()
    }

    fn get_inputs(&self, schema: &Value) -> Option<Value> {
        let mut inner = self.inner.lock().expect("state lock");
        inner.get_inputs_calls.push(schema.clone());
        Some(inner.inputs_return.clone().unwrap_or_else(|| json!({})))
    }

    fn set_outputs(&self, results: Value) {
        self.inner
            .lock()
            .expect("state lock")
            .set_outputs_calls
            .push(results);
    }

    fn commit_cmp(&self) {
        self.inner.lock().expect("state lock").commit_cmp_calls += 1;
    }

    fn commit(&self) {
        self.inner.lock().expect("state lock").commit_calls += 1;
    }
}

/// The smallest `BaseSession` that satisfies the trait — a session id, a
/// config, a callback manager and the [`RecordingState`].
///
/// `node_id` / `parent_id` are scripted ([`mock_session_with_node`]) for the
/// loop callbacks, whose output format compares against `session.node_id()`
/// (`output.py:33`) and whose set-variable component walks
/// `parent()` (`loop_comp.py:271`).
pub struct RecordingSession {
    session_id: String,
    workflow_id: String,
    agent_id: String,
    node_id: Option<String>,
    parent_id: String,
    config: Config,
    state: Arc<RecordingState>,
    callback_manager: CallbackManager,
    parent: Option<Arc<dyn BaseSession>>,
}

impl CheckpointSession for RecordingSession {
    fn session_id(&self) -> &str {
        &self.session_id
    }
    fn state_map(&self) -> Map<String, Value> {
        self.state.get_state()
    }
    fn set_state_map(&self, state: Map<String, Value>) {
        self.state.set_state(state);
    }
    fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
        self.state.update(data)
    }
    fn force_delete_workflow_state(&self) -> bool {
        false
    }
    fn workflow_id(&self) -> &str {
        &self.workflow_id
    }
    fn agent_id(&self) -> &str {
        &self.agent_id
    }
}

impl BaseSession for RecordingSession {
    // manual upcast (rust 1.75: no trait upcasting coercion)
    fn as_checkpoint_session(&self) -> &dyn CheckpointSession {
        self
    }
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
        self.state.as_ref()
    }
    fn shared_state(&self) -> Arc<dyn State> {
        self.state.clone()
    }
    fn node_id(&self) -> Option<&str> {
        self.node_id.as_deref()
    }
    fn parent_id(&self) -> &str {
        &self.parent_id
    }
    fn parent(&self) -> Option<Arc<dyn BaseSession>> {
        self.parent.clone()
    }
}

/// `MagicMock(spec=BaseSession)` + `Mock(spec=CommitState)`: the pair the
/// Python suite holds as `self.mock_session` / `self.mock_state`.
pub fn mock_session() -> (Arc<dyn BaseSession>, Arc<RecordingState>) {
    recording_session(None, String::new(), None)
}

/// [`mock_session`] with the node identity scripted: `node_id` is what
/// `BaseSession::node_id` answers and `parent_id` what `parent_id` answers
/// (the loop callbacks read both — `output.py:33`, `loop_comp.py:455`).
pub fn mock_session_with_node(node_id: &str) -> (Arc<dyn BaseSession>, Arc<RecordingState>) {
    recording_session(Some(node_id.to_string()), String::new(), None)
}

/// [`mock_session_with_node`] plus a parent session (`loop_comp.py:271` reaches
/// `getattr(session, "_inner").parent()`).
pub fn mock_session_with_parent(
    node_id: &str,
    parent: Arc<dyn BaseSession>,
) -> (Arc<dyn BaseSession>, Arc<RecordingState>) {
    recording_session(Some(node_id.to_string()), String::new(), Some(parent))
}

fn recording_session(
    node_id: Option<String>,
    parent_id: String,
    parent: Option<Arc<dyn BaseSession>>,
) -> (Arc<dyn BaseSession>, Arc<RecordingState>) {
    let state = Arc::new(RecordingState::new());
    let session = Arc::new(RecordingSession {
        session_id: "session_id".to_string(),
        workflow_id: "workflow_id".to_string(),
        agent_id: "agent_id".to_string(),
        node_id,
        parent_id,
        config: Config::new(),
        state: state.clone(),
        callback_manager: CallbackManager::new(),
        parent,
    });
    (session, state)
}
