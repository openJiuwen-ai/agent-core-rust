use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::common::exception::BaseError;
use crate::session::config::Config;
use crate::session::internal::{BaseSession, WorkflowSession};
use crate::session::session_api::SessionApi;
use crate::session::state::SessionState;
use crate::session::state_traits::{RecoverableState, State};
use crate::session::stream::OutputSchema;
use crate::store::checkpoint::{CheckpointSession, Checkpointer, SharedCheckpointer};

/// Session — represents a single agent conversation session.
///
/// Manages:
/// - Session ID and metadata
/// - Stream output (write/read chunks)
/// - Session state (key-value store)
/// - Checkpointer (optional; persists conversation messages for restart-resume)
pub struct Session {
    session_id: String,
    config: Config,
    state: SessionState,
    agent_id: Option<String>,
    stream_tx: mpsc::Sender<OutputSchema>,
    // `Mutex` so `Session: Sync` (mpsc::Receiver is Send but not Sync). Required
    // for `impl SessionApi for Session` (SessionApi: Send + Sync) so `&dyn Session`
    // can be held across `.await` in callback/tracer/checkpointer hooks.
    stream_rx: Mutex<Option<mpsc::Receiver<OutputSchema>>>,
    checkpointer: Option<SharedCheckpointer>,
    // Interior-mutable so the `SessionApi::set_current_operator_id(&self, …)`
    // trait method (takes `&self`) can mutate it.
    current_operator_id: Mutex<Option<String>>,
}

/// `Session` adapts to the checkpointer's minimal session view (Java
/// `BaseSession`, narrowed). `agent_id` falls back to `session_id` when unset
/// (Java `getAgentId` reflective fallback) - matching the `CheckpointSession`
/// default, but overridden here so a real agent id is used when present.
impl CheckpointSession for Session {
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

    fn agent_id(&self) -> &str {
        self.agent_id.as_deref().unwrap_or(&self.session_id)
    }
}

impl Session {
    pub fn new(session_id: Option<&str>) -> Self {
        let id = session_id
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let (tx, rx) = mpsc::channel(1000);
        // Auto-pick up the process-global default checkpointer (installed by
        // a binding host at startup, or falls back to in-memory). A caller
        // can still override per-session via `set_checkpointer`.
        let checkpointer = Some(crate::store::checkpoint::get_default_checkpointer());
        Self {
            session_id: id,
            config: Config::new(),
            state: SessionState::new(),
            agent_id: None,
            stream_tx: tx,
            stream_rx: Mutex::new(Some(rx)),
            checkpointer,
            current_operator_id: Mutex::new(None),
        }
    }

    pub fn with_agent(session_id: Option<&str>, agent_id: &str) -> Self {
        let mut session = Self::new(session_id);
        session.agent_id = Some(agent_id.to_string());
        session
    }

    pub fn get_session_id(&self) -> &str {
        &self.session_id
    }

    pub fn agent_id(&self) -> Option<&str> {
        self.agent_id.as_deref()
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut Config {
        &mut self.config
    }

    /// Get the session's checkpointer, if any.
    ///
    /// Returns a cloned `Arc<dyn Checkpointer>` (cheap — just bumps the refcount)
    /// so callers can `await` on it without borrowing `self`.
    pub fn checkpointer(&self) -> Option<SharedCheckpointer> {
        self.checkpointer.clone()
    }

    /// Set (or replace) the session's checkpointer.
    ///
    /// Pass `None` to clear. Setting a checkpointer does NOT auto-recover —
    /// the ReAct loop calls `checkpointer.recover()` at loop start.
    pub fn set_checkpointer(&mut self, cp: Option<SharedCheckpointer>) {
        self.checkpointer = cp;
    }

    /// Write an output schema to the stream.
    pub async fn write_stream(&self, schema: OutputSchema) -> Result<(), String> {
        self.stream_tx
            .send(schema)
            .await
            .map_err(|e| format!("Stream closed: {}", e))
    }

    /// Take the stream receiver (can only be called once).
    pub fn take_stream_rx(&mut self) -> Option<mpsc::Receiver<OutputSchema>> {
        self.stream_rx.lock().unwrap().take()
    }

    /// Get a clone of the stream sender for external use.
    pub fn stream_sender(&self) -> mpsc::Sender<OutputSchema> {
        self.stream_tx.clone()
    }

    pub fn get_state(&self, key: &str) -> Option<serde_json::Value> {
        self.state.get_global(key)
    }

    pub fn dump_state(&self) -> HashMap<String, serde_json::Value> {
        self.state.dump()
    }
}

/// `Session` implements [`SessionApi`] (the Java `Session` interface port) so
/// it can be used through `&dyn SessionApi` / `Arc<dyn SessionApi>` by the
/// session subsystem (context holder, callbacks, tracers, checkpointers).
///
/// `write_stream` keeps the trait's default no-op here - the concrete streaming
/// path is the inherent async `write_stream(OutputSchema)` used by react_agent;
/// wiring the trait to it lands in Commit 2 (stream parity).
impl SessionApi for Session {
    fn get_session_id(&self) -> &str {
        &self.session_id
    }

    fn get_state(&self, key: &str) -> Option<serde_json::Value> {
        self.state.get_global(key)
    }

    fn update_state(&self, state: &HashMap<String, serde_json::Value>) -> Result<(), BaseError> {
        self.state.update_global(state);
        Ok(())
    }

    fn set_current_operator_id(&self, operator_id: Option<&str>) {
        if let Ok(mut m) = self.current_operator_id.lock() {
            *m = operator_id.map(|s| s.to_string());
        }
    }

    fn get_current_operator_id(&self) -> Option<String> {
        self.current_operator_id.lock().ok().and_then(|m| m.clone())
    }
}

/// Create a new agent session.
pub fn create_agent_session(session_id: Option<&str>, agent_id: Option<&str>) -> Session {
    match agent_id {
        Some(id) => Session::with_agent(session_id, id),
        None => Session::new(session_id),
    }
}

/// A **root workflow session** — the `session` argument of
/// [`Workflow::invoke`](crate::workflow::Workflow::invoke) /
/// [`Workflow::stream`](crate::workflow::Workflow::stream) for callers outside
/// this crate (capi / jni / napi / py).
///
/// Python's equivalent is the carrier object `create_workflow_session()`
/// (`session/workflow.py:50`), which the port does not model (see the module
/// divergences in `workflow/engine.rs`): the invoke paths only ever read
/// `session_id()`, `config()` and `state()` off it, so a bare
/// [`WorkflowSession`](crate::session::internal::WorkflowSession) with no parent
/// carries the whole surface. `None` leaves the id to `WorkflowSession::new`
/// (a fresh UUID); the config it hands out is a fresh [`Config`], which is what
/// seeding `_execute_timeout` and friends through
/// [`Config`](crate::session::Config) needs.
///
/// The return type is `Arc<dyn BaseSession>` even though [`BaseSession`] stays
/// crate-private: naming the trait is not part of the consumer contract, and
/// the value is created and consumed in one expression on the caller's side.
pub fn create_workflow_session(session_id: Option<&str>) -> Arc<dyn BaseSession> {
    Arc::new(WorkflowSession::new(None, None, session_id, None, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_new_auto_id() {
        let session = Session::new(None);
        assert!(!session.get_session_id().is_empty());
    }

    #[test]
    fn session_new_auto_picks_global_default() {
        let session = Session::new(Some("cp-auto-test"));
        assert!(session.checkpointer().is_some());
    }

    #[test]
    fn session_new_custom_id() {
        let session = Session::new(Some("my-session"));
        assert_eq!(session.get_session_id(), "my-session");
    }

    #[test]
    fn session_with_agent() {
        let session = Session::with_agent(Some("s1"), "agent-1");
        assert_eq!(session.get_session_id(), "s1");
        assert_eq!(session.agent_id(), Some("agent-1"));
    }

    #[test]
    fn create_agent_session_no_agent() {
        let session = create_agent_session(Some("s2"), None);
        assert_eq!(session.get_session_id(), "s2");
        assert!(session.agent_id().is_none());
    }

    #[test]
    fn create_workflow_session_carries_id_config_state() {
        // `None` -> a fresh UUID (the `WorkflowSession::new` fallback), and two
        // roots never collide.
        let root = create_workflow_session(None);
        let other = create_workflow_session(None);
        assert!(!root.session_id().is_empty());
        assert_ne!(root.session_id(), other.session_id());

        // An explicit id round-trips, and the three accessors the workflow
        // invoke paths read (`session_id()` / `config()` / `state()` -
        // `workflow/engine.rs:139`) are all reachable off the trait object.
        let named = create_workflow_session(Some("wf-root"));
        assert_eq!(named.session_id(), "wf-root");
        // Fresh `Config`, so nothing has registered a workflow config yet.
        assert!(named.config().get_workflow_config("wf-root").is_none());
        // Fresh state: a root session has no committed inputs/outputs.
        assert!(named.state().get_outputs(None).is_none());
        assert!(named.parent().is_none());

        // The state is a real workflow state - seeding inputs commits, and the
        // root of *another* session stays untouched (no shared parents here).
        let mut inputs = Map::new();
        inputs.insert("k".to_string(), serde_json::json!(1));
        named.state().commit_user_inputs(inputs);
        assert!(other.state().get_outputs(None).is_none());
    }

    #[tokio::test]
    async fn session_write_stream() {
        let session = Session::new(None);
        let schema = crate::session::stream::OutputSchema::answer("hello");
        let result = session.write_stream(schema).await;
        assert!(result.is_ok());
    }

    #[test]
    fn session_take_stream_rx_once() {
        let mut session = Session::new(None);
        let rx = session.take_stream_rx();
        assert!(rx.is_some());
        let rx2 = session.take_stream_rx();
        assert!(rx2.is_none());
    }

    #[test]
    fn session_state() {
        let session = Session::new(None);
        SessionApi::update_state(
            &session,
            &HashMap::from([("key".to_string(), serde_json::json!("value"))]),
        )
        .unwrap();
        assert_eq!(
            session.get_state("key").unwrap(),
            serde_json::json!("value")
        );
    }

    #[test]
    fn session_impls_session_api() {
        let session = Session::new(Some("api-1"));
        let api: &dyn SessionApi = &session;
        assert_eq!(api.get_session_id(), "api-1");
        // Trait-dispatched update_state takes &self (interior mutability).
        let mut upd = HashMap::new();
        upd.insert("k".to_string(), serde_json::json!(1));
        api.update_state(&upd).unwrap();
        assert_eq!(api.get_state("k"), Some(serde_json::json!(1)));
    }

    #[test]
    fn session_current_operator_id_via_trait() {
        let session = Session::new(None);
        let api: &dyn SessionApi = &session;
        assert!(api.get_current_operator_id().is_none());
        api.set_current_operator_id(Some("op-1"));
        assert_eq!(api.get_current_operator_id(), Some("op-1".to_string()));
        api.set_current_operator_id(None);
        assert!(api.get_current_operator_id().is_none());
    }

    #[test]
    fn session_is_send_sync() {
        // Session must be Send + Sync so Arc<dyn SessionApi> can cross awaits.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Session>();
    }
}
