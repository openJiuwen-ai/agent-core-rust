//! InMemoryCheckpointer - process-lifetime, no-persistence default.
//!
//! Mirrors Java `com.openjiuwen.core.session.checkpointer.InMemoryCheckpointer`.
//!
//! Two parallel persistence channels:
//! - **message channel** (`snapshots` / `workflow_snapshots`): the
//!   `SessionSnapshot` / `WorkflowSnapshot` save/recover/clear path (the
//!   pre-existing async `save`/`recover`/`clear`/`save_workflow`/... API).
//! - **state-map channel** (`agent_state_blobs` / `agent_team_state_blobs` /
//!   `workflow_state_blobs` / `workflow_update_blobs` /
//!   `session_to_workflow_ids`): the lifecycle-hook path that saves/restores
//!   the session's full state map (Java `InMemoryAgentStorage` /
//!   `InMemoryWorkflowStorage`, Python `AgentTeamStorage` - M05, keyed by
//!   `session.team_id()` over the global partition). Added non-breaking.
//!
//! `graph_store` is an [`InMemoryStore`] (Java `new InMemoryStore()`); that
//! type also lives here — it is the default backend of the
//! [`GraphStore`] face (sunk from `graph::store` on 2026-10-08).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;
use serde_json::{Map, Value};

use super::{
    CheckpointSession, Checkpointer, CheckpointerProvider, GraphStore, SessionSnapshot,
    SharedCheckpointer, WorkflowSnapshot, TASK_STATUS_INTERRUPT, TYPE_IN_MEMORY,
};
use crate::common::constants::INTERACTIVE_INPUT;
use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};

// ---- InMemoryStore (Java `InMemoryStore`) ----

/// In-memory [`GraphStore`] (Java `InMemoryStore`). `HashMap` keyed by session
/// then namespace; `delete` does prefix matching and drops empty session
/// entries. Deep-copy isolation is `Clone` on the blob (Java's reflective
/// `deepCopy` walker became a plain JSON clone — the payload is opaque
/// [`serde_json::Value`], so a `Value` clone is the deep copy).
///
/// Sunk from `graph::store` on 2026-10-08 together with the face it implements.
#[derive(Default)]
pub struct InMemoryStore {
    inner: Mutex<HashMap<String, HashMap<String, Value>>>,
}

impl InMemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl GraphStore for InMemoryStore {
    fn get(&self, session_id: &str, ns: &str) -> Option<Value> {
        let inner = self.inner.lock().ok()?;
        inner.get(session_id)?.get(ns).cloned()
    }

    fn save(&self, session_id: &str, ns: &str, state: Value) {
        if let Ok(mut inner) = self.inner.lock() {
            inner
                .entry(session_id.to_string())
                .or_default()
                .insert(ns.to_string(), state);
        }
    }

    fn delete(&self, session_id: &str, ns: Option<&str>) {
        if let Ok(mut inner) = self.inner.lock() {
            match ns {
                None => {
                    inner.remove(session_id);
                }
                Some(prefix) => {
                    if let Some(session_map) = inner.get_mut(session_id) {
                        let to_remove: Vec<String> = session_map
                            .keys()
                            .filter(|k| k.starts_with(prefix))
                            .cloned()
                            .collect();
                        for k in to_remove {
                            session_map.remove(&k);
                        }
                        if session_map.is_empty() {
                            inner.remove(session_id);
                        }
                    }
                }
            }
        }
    }
}

/// Process-lifetime in-memory checkpointer.
///
/// Fine for tests and ephemeral sessions. Not suitable for restart-resume -
/// a process crash or restart loses everything.
pub struct InMemoryCheckpointer {
    // ---- message channel (pre-existing) ----
    snapshots: Mutex<HashMap<String, SessionSnapshot>>,
    workflow_snapshots: Mutex<HashMap<String, HashMap<String, WorkflowSnapshot>>>,
    // ---- state-map channel (Java InMemoryAgentStorage / InMemoryWorkflowStorage) ----
    /// `session_id -> agent_id -> state map` (Java `InMemoryAgentStorage.stateBlobs`).
    agent_state_blobs: Mutex<HashMap<String, HashMap<String, Map<String, Value>>>>,
    /// `session_id -> team_id -> global state map` (Python `_agent_team_stores`
    /// of `AgentTeamStorage`, whose `state_blobs` is keyed by `session.team_id()`
    /// and whose saved value is `session.state().get_global(None)`,
    /// `checkpointer/inmemory.py:494-514`). Same nesting as the agent channel;
    /// only the entity id (team vs agent) and the state partition differ.
    agent_team_state_blobs: Mutex<HashMap<String, HashMap<String, Map<String, Value>>>>,
    /// `session_id -> workflow_id -> state map` (Java `InMemoryWorkflowStorage.stateBlobs`).
    workflow_state_blobs: Mutex<HashMap<String, HashMap<String, Map<String, Value>>>>,
    /// `session_id -> workflow_id -> pending updates` (Java `stateUpdatesBlobs`).
    /// Populated only when the session exposes pending commit buffers
    /// (`CheckpointSession::state_updates_map` returning `Some` — the workflow
    /// session types, C42); agent sessions leave it empty.
    workflow_update_blobs: Mutex<HashMap<String, HashMap<String, Map<String, Value>>>>,
    /// `session_id -> {workflow_id}` (Java `sessionToWorkflowIds`).
    session_to_workflow_ids: Mutex<HashMap<String, HashSet<String>>>,
    /// Graph checkpoint store (Java `graphStore = new InMemoryStore()`).
    /// `Arc` so [`Checkpointer::graph_store`] can hand out the shared
    /// instance (C22; the field comment in the module docs still applies —
    /// it is Java's `new InMemoryStore()`).
    graph_store: Arc<InMemoryStore>,
}

impl InMemoryCheckpointer {
    pub fn new() -> Self {
        Self {
            snapshots: Mutex::new(HashMap::new()),
            workflow_snapshots: Mutex::new(HashMap::new()),
            agent_state_blobs: Mutex::new(HashMap::new()),
            agent_team_state_blobs: Mutex::new(HashMap::new()),
            workflow_state_blobs: Mutex::new(HashMap::new()),
            workflow_update_blobs: Mutex::new(HashMap::new()),
            session_to_workflow_ids: Mutex::new(HashMap::new()),
            graph_store: Arc::new(InMemoryStore::new()),
        }
    }

    // ---- state-map channel helpers (Java InMemoryAgentStorage) ----

    /// Save the agent state map keyed by `(session_id, agent_id)`.
    fn save_agent_state(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        let agent_id = session.agent_id().to_string();
        let state = session.state_map();
        let mut store = self
            .agent_state_blobs
            .lock()
            .map_err(|e| build_error(StatusCode::SessionError, format!("agent_state lock: {e}")))?;
        store.entry(session_id).or_default().insert(agent_id, state);
        Ok(())
    }

    /// Recover the agent state map for `(session_id, agent_id)` into `session.state()`.
    fn recover_agent_state(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        let agent_id = session.agent_id().to_string();
        let state = {
            let store = self.agent_state_blobs.lock().map_err(|e| {
                build_error(StatusCode::SessionError, format!("agent_state lock: {e}"))
            })?;
            store
                .get(&session_id)
                .and_then(|m| m.get(&agent_id))
                .cloned()
        };
        if let Some(state) = state {
            session.set_state_map(state);
        }
        Ok(())
    }

    // ---- state-map channel helpers (Python InMemoryCheckpointer team channel) ----

    /// Lock the team state channel, mapping a poisoned mutex onto
    /// `SessionError`. The sibling channels inline the same `map_err` at each
    /// site; this longer field name pushes that call past rustfmt's one-line
    /// budget, so it is factored out once here.
    fn lock_agent_team_state(
        &self,
    ) -> Result<
        std::sync::MutexGuard<'_, HashMap<String, HashMap<String, Map<String, Value>>>>,
        BaseError,
    > {
        self.agent_team_state_blobs
            .lock()
            .map_err(|e| build_error(StatusCode::SessionError, format!("agent_team lock: {e}")))
    }

    /// Save the team's **global** state map keyed by `(session_id, team_id)`
    /// (Python `AgentTeamStorage.save`, whose `_get_state_to_save` is
    /// `session.state().get_global(None)`).
    ///
    /// Rust has no global/agent partition split on this seam: `SessionState`
    /// keeps a single map (`session/state.rs`), so `state_map()` *is* the
    /// global partition for these sessions. See
    /// [`Checkpointer::pre_agent_team_execute`] for the matching note.
    fn save_agent_team_state(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        let team_id = session.team_id().to_string();
        let state = session.state_map();
        let mut store = self.lock_agent_team_state()?;
        store.entry(session_id).or_default().insert(team_id, state);
        Ok(())
    }

    /// Recover the team's global state map for `(session_id, team_id)`.
    /// Python's `recover` is a silent no-op when the blob is absent, so a fresh
    /// team session recovers as `Ok(())` with nothing written.
    fn recover_agent_team_state(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        let team_id = session.team_id().to_string();
        let state = {
            let store = self.lock_agent_team_state()?;
            store
                .get(&session_id)
                .and_then(|m| m.get(&team_id))
                .cloned()
        };
        if let Some(state) = state {
            session.set_state_map(state);
        }
        Ok(())
    }

    /// Whether a team store entry exists for `session_id` (Python
    /// `self._agent_team_stores.get(session_id)`).
    fn agent_team_store_exists(&self, session_id: &str) -> Result<bool, BaseError> {
        let store = self.lock_agent_team_state()?;
        Ok(store.contains_key(session_id))
    }

    // ---- state-map channel helpers (Java InMemoryWorkflowStorage) ----

    /// Save the workflow state map + pending commit updates keyed by
    /// `(session_id, workflow_id)` (Python `WorkflowStorage.save`,
    /// `checkpointer/inmemory.py:456-466`: two blobs, the assembled state and
    /// `state().get_updates()`).
    fn save_workflow_state(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        let workflow_id = session.workflow_id().to_string();
        let state = session.state_map();
        {
            let mut store = self.workflow_state_blobs.lock().map_err(|e| {
                build_error(StatusCode::SessionError, format!("wf_state lock: {e}"))
            })?;
            store
                .entry(session_id.clone())
                .or_default()
                .insert(workflow_id.clone(), state);
        }
        // Second blob - `None` for a session whose state keeps no commit
        // buffers (Python's falsy-blob skip makes the two agree).
        if let Some(updates) = session.state_updates_map() {
            let mut store = self
                .workflow_update_blobs
                .lock()
                .map_err(|e| build_error(StatusCode::SessionError, format!("wf_upd lock: {e}")))?;
            store
                .entry(session_id.clone())
                .or_default()
                .insert(workflow_id.clone(), updates);
        }
        let mut ids = self
            .session_to_workflow_ids
            .lock()
            .map_err(|e| build_error(StatusCode::SessionError, format!("wf_ids lock: {e}")))?;
        ids.entry(session_id).or_default().insert(workflow_id);
        Ok(())
    }

    /// Recover the workflow state map for `(session_id, workflow_id)`.
    fn recover_workflow_state(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        let workflow_id = session.workflow_id().to_string();
        let state = {
            let store = self.workflow_state_blobs.lock().map_err(|e| {
                build_error(StatusCode::SessionError, format!("wf_state lock: {e}"))
            })?;
            store
                .get(&session_id)
                .and_then(|m| m.get(&workflow_id))
                .cloned()
        };
        if let Some(state) = state {
            session.set_state_map(state);
        }
        Ok(())
    }

    /// Restore the pending commit updates for `(session_id, workflow_id)`
    /// (Python `WorkflowStorage.recover`'s tail, `inmemory.py:493-496`:
    /// `session.state().set_updates(state_updates)`).
    fn recover_workflow_updates(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        let workflow_id = session.workflow_id().to_string();
        let updates = {
            let store = self
                .workflow_update_blobs
                .lock()
                .map_err(|e| build_error(StatusCode::SessionError, format!("wf_upd lock: {e}")))?;
            store
                .get(&session_id)
                .and_then(|m| m.get(&workflow_id))
                .cloned()
        };
        if let Some(updates) = updates {
            session.set_state_updates_map(updates);
        }
        Ok(())
    }

    fn workflow_state_exists(
        &self,
        session_id: &str,
        workflow_id: &str,
    ) -> Result<bool, BaseError> {
        let store = self
            .workflow_state_blobs
            .lock()
            .map_err(|e| build_error(StatusCode::SessionError, format!("wf_state lock: {e}")))?;
        Ok(store
            .get(session_id)
            .and_then(|m| m.get(workflow_id))
            .is_some())
    }

    /// Synchronous existence check across both channels (message + state-map).
    /// Used by the sync lifecycle hooks / tests; the async [`Checkpointer::session_exists`]
    /// is the public API.
    pub fn session_exists_sync(&self, session_id: &str) -> bool {
        if let Ok(s) = self.snapshots.lock() {
            if s.contains_key(session_id) {
                return true;
            }
        }
        if let Ok(wf) = self.workflow_snapshots.lock() {
            if wf.contains_key(session_id) && !wf.get(session_id).map_or(true, |m| m.is_empty()) {
                return true;
            }
        }
        if let Ok(a) = self.agent_state_blobs.lock() {
            if a.contains_key(session_id) {
                return true;
            }
        }
        if let Ok(t) = self.agent_team_state_blobs.lock() {
            if t.contains_key(session_id) {
                return true;
            }
        }
        if let Ok(w) = self.workflow_state_blobs.lock() {
            if w.contains_key(session_id) {
                return true;
            }
        }
        false
    }

    /// Clear the workflow state map for `(session_id, workflow_id)`.
    fn clear_workflow_state(&self, session_id: &str, workflow_id: &str) -> Result<(), BaseError> {
        let mut store = self
            .workflow_state_blobs
            .lock()
            .map_err(|e| build_error(StatusCode::SessionError, format!("wf_state lock: {e}")))?;
        if let Some(m) = store.get_mut(session_id) {
            m.remove(workflow_id);
            if m.is_empty() {
                store.remove(session_id);
            }
        }
        let mut upd = self
            .workflow_update_blobs
            .lock()
            .map_err(|e| build_error(StatusCode::SessionError, format!("wf_upd lock: {e}")))?;
        if let Some(m) = upd.get_mut(session_id) {
            m.remove(workflow_id);
            if m.is_empty() {
                upd.remove(session_id);
            }
        }
        let mut ids = self
            .session_to_workflow_ids
            .lock()
            .map_err(|e| build_error(StatusCode::SessionError, format!("wf_ids lock: {e}")))?;
        if let Some(set) = ids.get_mut(session_id) {
            set.remove(workflow_id);
            if set.is_empty() {
                ids.remove(session_id);
            }
        }
        Ok(())
    }
}

impl Default for InMemoryCheckpointer {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Checkpointer for InMemoryCheckpointer {
    async fn save(&self, session_id: &str, snapshot: &SessionSnapshot) -> Result<(), BaseError> {
        let mut store = self.snapshots.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer save lock: {e}"),
            )
        })?;
        store.insert(session_id.to_string(), snapshot.clone());
        log::debug!(
            "InMemoryCheckpointer.save: session={} messages={}",
            session_id,
            snapshot.messages.len()
        );
        Ok(())
    }

    async fn recover(&self, session_id: &str) -> Result<Option<SessionSnapshot>, BaseError> {
        let store = self.snapshots.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer recover lock: {e}"),
            )
        })?;
        let snapshot = store.get(session_id).cloned();
        if let Some(ref s) = snapshot {
            log::debug!(
                "InMemoryCheckpointer.recover: session={} messages={}",
                session_id,
                s.messages.len()
            );
        } else {
            log::debug!(
                "InMemoryCheckpointer.recover: session={} (no snapshot)",
                session_id
            );
        }
        Ok(snapshot)
    }

    async fn clear(&self, session_id: &str) -> Result<(), BaseError> {
        let mut store = self.snapshots.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer clear lock: {e}"),
            )
        })?;
        store.remove(session_id);
        log::debug!("InMemoryCheckpointer.clear: session={}", session_id);
        Ok(())
    }

    async fn save_workflow(
        &self,
        session_id: &str,
        workflow_id: &str,
        snapshot: &WorkflowSnapshot,
    ) -> Result<(), BaseError> {
        let mut store = self.workflow_snapshots.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer save_workflow lock: {e}"),
            )
        })?;
        store
            .entry(session_id.to_string())
            .or_default()
            .insert(workflow_id.to_string(), snapshot.clone());
        log::debug!(
            "InMemoryCheckpointer.save_workflow: session={} workflow={}",
            session_id,
            workflow_id
        );
        Ok(())
    }

    async fn recover_workflow(
        &self,
        session_id: &str,
        workflow_id: &str,
    ) -> Result<Option<WorkflowSnapshot>, BaseError> {
        let store = self.workflow_snapshots.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer recover_workflow lock: {e}"),
            )
        })?;
        let snapshot = store
            .get(session_id)
            .and_then(|m| m.get(workflow_id))
            .cloned();
        if snapshot.is_some() {
            log::debug!(
                "InMemoryCheckpointer.recover_workflow: session={} workflow={}",
                session_id,
                workflow_id
            );
        } else {
            log::debug!(
                "InMemoryCheckpointer.recover_workflow: session={} workflow={} (no snapshot)",
                session_id,
                workflow_id
            );
        }
        Ok(snapshot)
    }

    async fn clear_workflow(&self, session_id: &str, workflow_id: &str) -> Result<(), BaseError> {
        let mut store = self.workflow_snapshots.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer clear_workflow lock: {e}"),
            )
        })?;
        let removed = store
            .get_mut(session_id)
            .and_then(|m| m.remove(workflow_id));
        // Drop the session entry if it has no workflows left, to keep the map tidy.
        if store.get(session_id).map_or(true, |m| m.is_empty()) {
            store.remove(session_id);
        }
        if removed.is_some() {
            log::debug!(
                "InMemoryCheckpointer.clear_workflow: session={} workflow={}",
                session_id,
                workflow_id
            );
        }
        Ok(())
    }

    async fn session_exists(&self, session_id: &str) -> Result<bool, BaseError> {
        // Message channel.
        let agent = self.snapshots.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer session_exists lock: {e}"),
            )
        })?;
        if agent.contains_key(session_id) {
            return Ok(true);
        }
        let wf = self.workflow_snapshots.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer session_exists lock: {e}"),
            )
        })?;
        if wf.contains_key(session_id) && !wf.get(session_id).map_or(true, |m| m.is_empty()) {
            return Ok(true);
        }
        // State-map channel (Java `sessionExists`: agentStores OR workflowStores;
        // Python `inmemory.py:306-310` adds `_agent_team_stores`).
        let agent_blobs = self.agent_state_blobs.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer session_exists lock: {e}"),
            )
        })?;
        if agent_blobs.contains_key(session_id) {
            return Ok(true);
        }
        let team_blobs = self.agent_team_state_blobs.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer session_exists lock: {e}"),
            )
        })?;
        if team_blobs.contains_key(session_id) {
            return Ok(true);
        }
        let wf_blobs = self.workflow_state_blobs.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer session_exists lock: {e}"),
            )
        })?;
        Ok(wf_blobs.contains_key(session_id))
    }

    async fn release(&self, session_id: &str) -> Result<(), BaseError> {
        // Message channel.
        self.clear(session_id).await?;
        let mut wf = self.workflow_snapshots.lock().map_err(|e| {
            build_error(
                StatusCode::SessionError,
                format!("checkpointer release lock: {e}"),
            )
        })?;
        let _ = wf.remove(session_id);
        // State-map channel: graph delete per workflow id, then drop the stores
        // (Java `release`: for each workflowId -> graphStore.delete; remove stores).
        let workflow_ids: Vec<String> = {
            let mut ids = self.session_to_workflow_ids.lock().map_err(|e| {
                build_error(
                    StatusCode::SessionError,
                    format!("checkpointer release lock: {e}"),
                )
            })?;
            ids.remove(session_id)
                .map(|s| s.into_iter().collect())
                .unwrap_or_default()
        };
        for wf_id in &workflow_ids {
            self.graph_store.delete(session_id, Some(wf_id));
        }
        if let Ok(mut store) = self.workflow_state_blobs.lock() {
            store.remove(session_id);
        }
        if let Ok(mut upd) = self.workflow_update_blobs.lock() {
            upd.remove(session_id);
        }
        if let Ok(mut agent) = self.agent_state_blobs.lock() {
            agent.remove(session_id);
        }
        if let Ok(mut team) = self.agent_team_state_blobs.lock() {
            team.remove(session_id);
        }
        log::debug!(
            "InMemoryCheckpointer.release: session={} workflows_cleared={}",
            session_id,
            workflow_ids.len()
        );
        Ok(())
    }

    // ---- Lifecycle hooks (Java InMemoryCheckpointer overrides) ----

    fn pre_workflow_execute(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        let workflow_id = session.workflow_id().to_string();

        // Ensure the workflow store + session-to-workflow-ids entries exist
        // (Java `workflowStores.computeIfAbsent` + `sessionToWorkflowIds.computeIfAbsent`).
        {
            let mut store = self.workflow_state_blobs.lock().map_err(|e| {
                build_error(StatusCode::SessionError, format!("wf_state lock: {e}"))
            })?;
            store.entry(session_id.clone()).or_default();
        }
        {
            let mut ids = self
                .session_to_workflow_ids
                .lock()
                .map_err(|e| build_error(StatusCode::SessionError, format!("wf_ids lock: {e}")))?;
            ids.entry(session_id.clone()).or_default();
        }

        // Interactive resume: Python `WorkflowStorage.recover`
        // (`checkpointer/inmemory.py:468-497`) - restore the state map, route
        // the `InteractiveInput` back into state, then restore the pending
        // commit updates (in that order; the routing commits, so the updates
        // must land after it to survive).
        if let Some(inputs) = inputs {
            log::debug!(
                "InMemoryCheckpointer.pre_workflow_execute: restoring workflow session, \
                 session={}, workflow={}",
                session_id,
                workflow_id
            );
            self.recover_workflow_state(session)?;
            session.seed_interactive_inputs(inputs)?;
            self.recover_workflow_updates(session)?;
            return Ok(());
        }

        // No interactive input: either force-clear or error if state lingers.
        if !self.workflow_state_exists(&session_id, &workflow_id)? {
            return Ok(());
        }
        if session.force_delete_workflow_state() {
            log::debug!(
                "InMemoryCheckpointer.pre_workflow_execute: force-clearing workflow checkpoints, \
                 session={}, workflow={}",
                session_id,
                workflow_id
            );
            self.clear_workflow_state(&session_id, &workflow_id)?;
            self.graph_store.delete(&session_id, Some(&workflow_id));
            return Ok(());
        }
        Err(build_error_with_kv(
            StatusCode::CheckpointerPreWorkflowExecutionError,
            "workflow state exists but non-interactive input and cleanup is disabled",
            &[
                ("session_id", Value::String(session_id)),
                ("workflow", Value::String(workflow_id)),
                (
                    "reason",
                    Value::String(
                        "workflow state exists but non-interactive input and cleanup is disabled"
                            .to_string(),
                    ),
                ),
            ],
        ))
    }

    fn post_workflow_execute(
        &self,
        session: &dyn CheckpointSession,
        result: Option<&Value>,
        exception: Option<&BaseError>,
    ) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        let workflow_id = session.workflow_id().to_string();

        if exception.is_some() {
            // Java: if workflowStore == null -> throw POST error; else save + rethrow.
            // Rust: `BaseError` is not `Clone` (it carries a `Box<dyn Error>` source),
            // so the hook saves the checkpoint and returns `Ok` - the caller (workflow
            // runtime) propagates the original exception it already holds. If no store
            // exists (pre_workflow_execute never ran), return a POST error (parity).
            let has_store = {
                let store = self.workflow_state_blobs.lock().map_err(|e| {
                    build_error(StatusCode::SessionError, format!("wf_state lock: {e}"))
                })?;
                store.contains_key(&session_id)
            };
            if !has_store {
                return Err(build_error_with_kv(
                    StatusCode::CheckpointerPostWorkflowExecutionError,
                    "workflow store not found",
                    &[
                        ("workflow", Value::String(workflow_id)),
                        (
                            "reason",
                            Value::String("workflow store not found".to_string()),
                        ),
                    ],
                ));
            }
            self.save_workflow_state(session)?;
            return Ok(());
        }

        // Interrupt result: a map carrying `TASK_STATUS_INTERRUPT` -> save + return.
        if let Some(res) = result {
            if let Some(map) = res.as_object() {
                if map.contains_key(TASK_STATUS_INTERRUPT) {
                    self.save_workflow_state(session)?;
                    return Ok(());
                }
            }
        }

        // Normal completion - clear checkpoints (Java: graphStore.delete + clear).
        log::debug!(
            "InMemoryCheckpointer.post_workflow_execute: clearing on completion, session={}, \
             workflow={}",
            session_id,
            workflow_id
        );
        self.graph_store.delete(&session_id, Some(&workflow_id));
        self.clear_workflow_state(&session_id, &workflow_id)?;
        Ok(())
    }

    fn pre_agent_execute(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        // Ensure the agent store entry exists (Java `agentStores.computeIfAbsent`).
        {
            let mut store = self.agent_state_blobs.lock().map_err(|e| {
                build_error(StatusCode::SessionError, format!("agent_state lock: {e}"))
            })?;
            store.entry(session_id).or_default();
        }
        self.recover_agent_state(session)?;
        if let Some(inputs) = inputs {
            // Java: `state.update(Map.of(INTERACTIVE_INPUT, List.of(inputs)))`.
            let mut m = Map::new();
            m.insert(
                INTERACTIVE_INPUT.to_string(),
                Value::Array(vec![inputs.clone()]),
            );
            session.update_state(m)?;
        }
        Ok(())
    }

    fn interrupt_agent_execute(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let has_store = {
            let store = self.agent_state_blobs.lock().map_err(|e| {
                build_error(StatusCode::SessionError, format!("agent_state lock: {e}"))
            })?;
            store.contains_key(session_id)
        };
        if !has_store {
            return Err(build_error_with_kv(
                StatusCode::CheckpointerInterruptAgentError,
                "agent store not found",
                &[
                    ("session_id", Value::String(session_id.to_string())),
                    ("reason", Value::String("agent store not found".to_string())),
                ],
            ));
        }
        self.save_agent_state(session)
    }

    fn post_agent_execute(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let has_store = {
            let store = self.agent_state_blobs.lock().map_err(|e| {
                build_error(StatusCode::SessionError, format!("agent_state lock: {e}"))
            })?;
            store.contains_key(session_id)
        };
        if !has_store {
            return Err(build_error_with_kv(
                StatusCode::CheckpointerPostAgentExecutionError,
                "agent store not found",
                &[
                    ("session_id", Value::String(session_id.to_string())),
                    ("reason", Value::String("agent store not found".to_string())),
                ],
            ));
        }
        self.save_agent_state(session)
    }

    fn pre_agent_team_execute(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        // Ensure the team store entry exists (Python `setdefault(session_id,
        // AgentTeamStorage())`) - this is what `post_agent_team_execute`'s
        // not-found guard below then keys off.
        {
            let mut store = self.lock_agent_team_state()?;
            store.entry(session_id).or_default();
        }
        self.recover_agent_team_state(session)?;
        if let Some(inputs) = inputs {
            // Python: `session.state().update_global({INTERACTIVE_INPUT: [inputs]})`
            // (`inmemory.py:204`). Rust's `SessionState` is global-only
            // (`session/state.rs`), so `update_state` - the counterpart of the
            // serialized `update()` - lands in exactly that partition.
            let mut m = Map::new();
            m.insert(
                INTERACTIVE_INPUT.to_string(),
                Value::Array(vec![inputs.clone()]),
            );
            session.update_state(m)?;
        }
        Ok(())
    }

    fn post_agent_team_execute(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id().to_string();
        if !self.agent_team_store_exists(&session_id)? {
            let team_id = session.team_id().to_string();
            return Err(build_error_with_kv(
                StatusCode::CheckpointerPostAgentExecutionError,
                "agent team store not found",
                &[
                    ("session_id", Value::String(session_id)),
                    // Python keys this one `agent=team_id` (`inmemory.py:280`);
                    // the sibling agent hook passes `session_id` instead. The
                    // errmsg template wants both (`post agent execute error,
                    // session_id={session_id}, agent={agent}, ...`), so supply
                    // both rather than under-filling it.
                    ("agent", Value::String(team_id)),
                    (
                        "reason",
                        Value::String("agent team store not found".to_string()),
                    ),
                ],
            ));
        }
        self.save_agent_team_state(session)
    }

    fn graph_store(&self) -> Option<Arc<dyn GraphStore>> {
        Some(self.graph_store.clone())
    }
}

// ---------------------------------------------------------------------------
// Provider (Java `InMemoryCheckpointerProvider`)
// ---------------------------------------------------------------------------

/// Built-in provider for the in-memory checkpointer (Java
/// `InMemoryCheckpointerProvider`). Returns a shared singleton - matching
/// Java's `private static final Checkpointer INSTANCE`.
#[derive(Default)]
pub struct InMemoryCheckpointerProvider;

impl InMemoryCheckpointerProvider {
    pub fn new() -> Self {
        Self
    }
}

impl CheckpointerProvider for InMemoryCheckpointerProvider {
    fn type_name(&self) -> &str {
        TYPE_IN_MEMORY
    }

    fn create(&self, _conf: &HashMap<String, Value>) -> Result<SharedCheckpointer, BaseError> {
        static INSTANCE: OnceLock<SharedCheckpointer> = OnceLock::new();
        Ok(INSTANCE
            .get_or_init(|| Arc::new(InMemoryCheckpointer::new()))
            .clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::BaseMessage;
    use crate::session::config::Config;
    use crate::session::constants::FORCE_DEL_WORKFLOW_STATE_KEY;
    use crate::session::state::SessionState;
    use crate::session::state_traits::{RecoverableState, State};

    fn sample_messages() -> Vec<BaseMessage> {
        vec![
            BaseMessage {
                role: "user".to_string(),
                content: serde_json::Value::String("hello".to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            BaseMessage {
                role: "assistant".to_string(),
                content: serde_json::Value::String("hi there".to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
        ]
    }

    /// Minimal `CheckpointSession` impl backed by a `Session`-like struct, for
    /// driving the lifecycle hooks in tests without the full `Session` runtime.
    struct TestSession {
        session_id: String,
        agent_id: String,
        team_id: String,
        config: Config,
        state: SessionState,
    }

    impl TestSession {
        fn new(session_id: &str, agent_id: &str) -> Self {
            Self {
                session_id: session_id.to_string(),
                agent_id: agent_id.to_string(),
                team_id: session_id.to_string(),
                config: Config::new(),
                state: SessionState::new(),
            }
        }

        /// A session whose `team_id()` differs from its `session_id()` - the
        /// shape a real `TeamSession` has (M06).
        fn new_team(session_id: &str, team_id: &str) -> Self {
            Self {
                session_id: session_id.to_string(),
                agent_id: session_id.to_string(),
                team_id: team_id.to_string(),
                config: Config::new(),
                state: SessionState::new(),
            }
        }
    }

    impl CheckpointSession for TestSession {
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
            &self.agent_id
        }
        fn team_id(&self) -> &str {
            &self.team_id
        }
    }

    #[tokio::test]
    async fn workflow_save_recover_roundtrip() {
        let cp = InMemoryCheckpointer::new();
        let snap = WorkflowSnapshot::new(serde_json::json!({"step": 1, "vals": {"a": 1}}));
        cp.save_workflow("sess", "wf-1", &snap).await.unwrap();
        let recovered = cp
            .recover_workflow("sess", "wf-1")
            .await
            .unwrap()
            .expect("workflow snapshot should exist");
        assert_eq!(recovered.version, WorkflowSnapshot::VERSION);
        assert_eq!(recovered.state["step"], 1);
        assert!(recovered.updates.is_none());
    }

    #[tokio::test]
    async fn workflow_recover_missing_returns_none() {
        let cp = InMemoryCheckpointer::new();
        assert!(cp.recover_workflow("nope", "nope").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn workflow_clear_removes_snapshot() {
        let cp = InMemoryCheckpointer::new();
        let snap = WorkflowSnapshot::new(serde_json::json!({}));
        cp.save_workflow("sess", "wf-1", &snap).await.unwrap();
        assert!(cp.recover_workflow("sess", "wf-1").await.unwrap().is_some());
        cp.clear_workflow("sess", "wf-1").await.unwrap();
        assert!(cp.recover_workflow("sess", "wf-1").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn workflow_multiple_workflows_per_session_isolated() {
        let cp = InMemoryCheckpointer::new();
        cp.save_workflow(
            "sess",
            "wf-a",
            &WorkflowSnapshot::new(serde_json::json!({"who": "a"})),
        )
        .await
        .unwrap();
        cp.save_workflow(
            "sess",
            "wf-b",
            &WorkflowSnapshot::new(serde_json::json!({"who": "b"})),
        )
        .await
        .unwrap();
        assert_eq!(
            cp.recover_workflow("sess", "wf-a")
                .await
                .unwrap()
                .unwrap()
                .state["who"],
            "a"
        );
        assert_eq!(
            cp.recover_workflow("sess", "wf-b")
                .await
                .unwrap()
                .unwrap()
                .state["who"],
            "b"
        );
        // Clearing one leaves the other intact.
        cp.clear_workflow("sess", "wf-a").await.unwrap();
        assert!(cp.recover_workflow("sess", "wf-a").await.unwrap().is_none());
        assert!(cp.recover_workflow("sess", "wf-b").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn workflow_snapshot_deepcopy_isolation() {
        // Mutating the recovered snapshot must not affect the stored one
        // (Clone on serde_json::Value is a deep copy - no shared interior).
        let cp = InMemoryCheckpointer::new();
        let snap = WorkflowSnapshot::new(serde_json::json!({"nested": {"v": 1}}));
        cp.save_workflow("sess", "wf-1", &snap).await.unwrap();
        let mut r1 = cp.recover_workflow("sess", "wf-1").await.unwrap().unwrap();
        r1.state["nested"]["v"] = serde_json::json!(999);
        // Recover again - stored value must be unchanged.
        let r2 = cp.recover_workflow("sess", "wf-1").await.unwrap().unwrap();
        assert_eq!(r2.state["nested"]["v"], 1);
    }

    #[tokio::test]
    async fn session_exists_checks_both_channels() {
        let cp = InMemoryCheckpointer::new();
        assert!(!cp.session_exists("sess").await.unwrap());
        // Workflow-only entry counts as existence.
        cp.save_workflow(
            "sess",
            "wf-1",
            &WorkflowSnapshot::new(serde_json::json!({})),
        )
        .await
        .unwrap();
        assert!(cp.session_exists("sess").await.unwrap());
    }

    #[tokio::test]
    async fn release_clears_agent_and_all_workflows() {
        let cp = InMemoryCheckpointer::new();
        cp.save("sess", &SessionSnapshot::from_messages(&sample_messages()))
            .await
            .unwrap();
        cp.save_workflow(
            "sess",
            "wf-1",
            &WorkflowSnapshot::new(serde_json::json!({})),
        )
        .await
        .unwrap();
        cp.save_workflow(
            "sess",
            "wf-2",
            &WorkflowSnapshot::new(serde_json::json!({})),
        )
        .await
        .unwrap();
        assert!(cp.session_exists("sess").await.unwrap());
        cp.release("sess").await.unwrap();
        assert!(!cp.session_exists("sess").await.unwrap());
        assert!(cp.recover("sess").await.unwrap().is_none());
        assert!(cp.recover_workflow("sess", "wf-1").await.unwrap().is_none());
        assert!(cp.recover_workflow("sess", "wf-2").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn workflow_snapshot_serde_roundtrip() {
        let snap = WorkflowSnapshot::with_updates(
            serde_json::json!({"step": 2}),
            serde_json::json!({"pending": [1, 2]}),
        );
        let json = serde_json::to_string(&snap).unwrap();
        let back: WorkflowSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back.version, WorkflowSnapshot::VERSION);
        assert_eq!(back.state["step"], 2);
        assert_eq!(back.updates.unwrap()["pending"][1], 2);
    }

    #[tokio::test]
    async fn save_recover_roundtrip() {
        let cp = InMemoryCheckpointer::new();
        let msgs = sample_messages();
        let snap = SessionSnapshot::from_messages(&msgs);
        cp.save("s1", &snap).await.unwrap();
        let recovered = cp
            .recover("s1")
            .await
            .unwrap()
            .expect("snapshot should exist");
        assert_eq!(recovered.messages.len(), 2);
        assert_eq!(recovered.messages[0].role, "user");
        assert_eq!(recovered.messages[1].role, "assistant");
    }

    #[tokio::test]
    async fn recover_missing_returns_none() {
        let cp = InMemoryCheckpointer::new();
        let recovered = cp.recover("nonexistent").await.unwrap();
        assert!(recovered.is_none());
    }

    #[tokio::test]
    async fn clear_removes_snapshot() {
        let cp = InMemoryCheckpointer::new();
        let snap = SessionSnapshot::from_messages(&sample_messages());
        cp.save("s2", &snap).await.unwrap();
        assert!(cp.recover("s2").await.unwrap().is_some());
        cp.clear("s2").await.unwrap();
        assert!(cp.recover("s2").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn snapshot_version_is_set() {
        let snap = SessionSnapshot::from_messages(&sample_messages());
        assert_eq!(snap.version, SessionSnapshot::VERSION);
    }

    #[tokio::test]
    async fn snapshot_serde_roundtrip() {
        let snap = SessionSnapshot::from_messages(&sample_messages());
        let json = serde_json::to_string(&snap).unwrap();
        let back: SessionSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back.messages.len(), 2);
        assert_eq!(back.version, SessionSnapshot::VERSION);
    }

    // ---- lifecycle-hook (state-map channel) tests ----

    #[test]
    fn agent_pre_recover_then_post_save_roundtrip() {
        // pre -> post on a fresh session: post saves the (empty) state; a second
        // pre on the SAME session recovers it. State mutated between is persisted.
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("s1", "a1");
        cp.pre_agent_execute(&sess, None).unwrap();
        // Mutate state, then post -> save.
        let mut m = Map::new();
        m.insert("k".to_string(), Value::String("v".to_string()));
        sess.state.update(m).unwrap();
        cp.post_agent_execute(&sess).unwrap();
        assert!(cp.session_exists_sync("s1"));

        // New session handle, same id/agent: pre should restore the saved state.
        let sess2 = TestSession::new("s1", "a1");
        cp.pre_agent_execute(&sess2, None).unwrap();
        assert_eq!(
            sess2.state.get(&Value::String("k".to_string())),
            Some(Value::String("v".to_string()))
        );
    }

    #[test]
    fn agent_pre_with_inputs_seeds_interactive_input() {
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("s2", "a1");
        cp.pre_agent_execute(&sess, Some(&Value::String("ask-user".to_string())))
            .unwrap();
        // `update` writes into the global partition; query via `State::get`.
        let ii = sess
            .state
            .get(&Value::String(INTERACTIVE_INPUT.to_string()))
            .expect("INTERACTIVE_INPUT seeded");
        let arr = ii.as_array().expect("value is a list");
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0], Value::String("ask-user".to_string()));
    }

    #[test]
    fn interrupt_without_pre_errors() {
        // Java: interruptAgentExecute throws if the agent store was never created.
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("s3", "a1");
        let err = cp.interrupt_agent_execute(&sess).unwrap_err();
        assert_eq!(err.status(), StatusCode::CheckpointerInterruptAgentError);
    }

    #[test]
    fn post_without_pre_errors() {
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("s4", "a1");
        let err = cp.post_agent_execute(&sess).unwrap_err();
        assert_eq!(
            err.status(),
            StatusCode::CheckpointerPostAgentExecutionError
        );
    }

    // ---- agent-team lifecycle-hook tests (M05) ----

    #[test]
    fn team_pre_recover_then_post_save_roundtrip() {
        // Mirrors `agent_pre_recover_then_post_save_roundtrip`: post saves the
        // team's global state; a second handle on the same (session, team)
        // recovers it.
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new_team("ts1", "team-a");
        cp.pre_agent_team_execute(&sess, None).unwrap();
        let mut m = Map::new();
        m.insert("k".to_string(), Value::String("v".to_string()));
        sess.state.update(m).unwrap();
        cp.post_agent_team_execute(&sess).unwrap();
        assert!(cp.session_exists_sync("ts1"));

        let sess2 = TestSession::new_team("ts1", "team-a");
        cp.pre_agent_team_execute(&sess2, None).unwrap();
        assert_eq!(
            sess2.state.get(&Value::String("k".to_string())),
            Some(Value::String("v".to_string()))
        );
    }

    #[test]
    fn team_pre_with_inputs_seeds_interactive_input() {
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new_team("ts2", "team-a");
        cp.pre_agent_team_execute(&sess, Some(&Value::String("ask-user".to_string())))
            .unwrap();
        let ii = sess
            .state
            .get(&Value::String(INTERACTIVE_INPUT.to_string()))
            .expect("INTERACTIVE_INPUT seeded");
        let arr = ii.as_array().expect("value is a list");
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0], Value::String("ask-user".to_string()));
    }

    #[test]
    fn team_post_without_pre_errors() {
        // Python raises CHECKPOINTER_POST_AGENT_EXECUTION_ERROR with
        // `agent=team_id` when `_agent_team_stores` has no entry for the session.
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new_team("ts3", "team-a");
        let err = cp.post_agent_team_execute(&sess).unwrap_err();
        assert_eq!(
            err.status(),
            StatusCode::CheckpointerPostAgentExecutionError
        );
    }

    #[test]
    fn team_channel_persists_the_whole_map_no_local_partition() {
        // Divergence pin, not a port: Python's
        // `test_inmemory_agent_group_storage_save_recover_exists_and_clear`
        // asserts `recovered.state().get("agent_local") is None` - i.e. the
        // *local* partition must NOT survive, because `AgentTeamStorage` saves
        // `state().get_global(None)`. Rust's `SessionState` is a single global
        // map (a local `update` lands in it too - `session/state.rs:164`), so
        // there is no local partition to exclude. The case is therefore not
        // ported (D10); this test pins the collapse so it stays visible.
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new_team("ts7", "team-a");
        cp.pre_agent_team_execute(&sess, None).unwrap();
        let mut m = Map::new();
        m.insert(
            "agent_local".to_string(),
            Value::String("also_restored".to_string()),
        );
        sess.state.update(m).unwrap();
        cp.post_agent_team_execute(&sess).unwrap();

        let sess2 = TestSession::new_team("ts7", "team-a");
        cp.pre_agent_team_execute(&sess2, None).unwrap();
        assert_eq!(
            sess2.state.get(&Value::String("agent_local".to_string())),
            Some(Value::String("also_restored".to_string()))
        );
    }

    #[test]
    fn team_state_is_keyed_by_team_id_not_session_id() {
        // Two teams sharing one session id keep separate global state - the
        // reason the channel is keyed by `session.team_id()`.
        let cp = InMemoryCheckpointer::new();
        let a = TestSession::new_team("ts4", "team-a");
        cp.pre_agent_team_execute(&a, None).unwrap();
        let mut m = Map::new();
        m.insert("who".to_string(), Value::String("a".to_string()));
        a.state.update(m).unwrap();
        cp.post_agent_team_execute(&a).unwrap();

        let b = TestSession::new_team("ts4", "team-b");
        cp.pre_agent_team_execute(&b, None).unwrap();
        // `team-b` has no blob yet -> nothing restored.
        assert_eq!(b.state.get(&Value::String("who".to_string())), None);

        // `team-a`'s blob survives.
        let a2 = TestSession::new_team("ts4", "team-a");
        cp.pre_agent_team_execute(&a2, None).unwrap();
        assert_eq!(
            a2.state.get(&Value::String("who".to_string())),
            Some(Value::String("a".to_string()))
        );
    }

    #[test]
    fn team_and_agent_channels_do_not_clobber() {
        // Same (session_id, agent_id, team_id) triple: the two channels are
        // separate maps, so writing one must not disturb the other.
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("ts5", "a1");
        cp.pre_agent_execute(&sess, None).unwrap();
        cp.pre_agent_team_execute(&sess, None).unwrap();
        let mut m = Map::new();
        m.insert("agent_only".to_string(), Value::String("1".to_string()));
        sess.state.update(m).unwrap();
        cp.post_agent_execute(&sess).unwrap();

        // New handle: agent pre restores the agent blob...
        let s2 = TestSession::new("ts5", "a1");
        cp.pre_agent_execute(&s2, None).unwrap();
        assert_eq!(
            s2.state.get(&Value::String("agent_only".to_string())),
            Some(Value::String("1".to_string()))
        );
        // ...and the team channel had no blob, so team pre leaves state alone.
        s2.state.clear();
        cp.pre_agent_team_execute(&s2, None).unwrap();
        assert_eq!(s2.state.get(&Value::String("agent_only".to_string())), None);
    }

    #[tokio::test]
    async fn release_drops_the_team_store() {
        // Python `release` pops `_agent_team_stores[session_id]`; afterwards the
        // post hook sees no store and errors again.
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new_team("ts6", "team-a");
        cp.pre_agent_team_execute(&sess, None).unwrap();
        cp.post_agent_team_execute(&sess).unwrap();

        cp.release("ts6").await.unwrap();
        assert!(!cp.session_exists_sync("ts6"));
        let err = cp.post_agent_team_execute(&sess).unwrap_err();
        assert_eq!(
            err.status(),
            StatusCode::CheckpointerPostAgentExecutionError
        );
    }

    #[test]
    fn workflow_pre_no_inputs_no_state_is_noop() {
        // Fresh workflow, no inputs, no prior state -> pre returns Ok (no-op).
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("w1", "w1");
        cp.pre_workflow_execute(&sess, None).unwrap();
    }

    #[test]
    fn workflow_pre_no_inputs_with_lingering_state_errors_without_force_delete() {
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("w2", "w2");
        // Plant lingering workflow state by running a save via post (interrupt path).
        cp.pre_workflow_execute(&sess, None).unwrap();
        let res = serde_json::json!({ TASK_STATUS_INTERRUPT: true });
        cp.post_workflow_execute(&sess, Some(&res), None).unwrap();
        // Now pre with no inputs and no force-delete should error.
        let err = cp.pre_workflow_execute(&sess, None).unwrap_err();
        assert_eq!(
            err.status(),
            StatusCode::CheckpointerPreWorkflowExecutionError
        );
    }

    #[test]
    fn workflow_pre_no_inputs_with_force_delete_clears() {
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("w3", "w3");
        sess.config
            .set_env(FORCE_DEL_WORKFLOW_STATE_KEY, Value::Bool(true));
        cp.pre_workflow_execute(&sess, None).unwrap();
        let res = serde_json::json!({ TASK_STATUS_INTERRUPT: true });
        cp.post_workflow_execute(&sess, Some(&res), None).unwrap();
        // Force-delete path: pre clears instead of erroring.
        cp.pre_workflow_execute(&sess, None).unwrap();
    }

    #[test]
    fn workflow_post_normal_completion_clears_state() {
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("w4", "w4");
        cp.pre_workflow_execute(&sess, None).unwrap();
        // Normal completion (no interrupt key, no exception) -> state cleared.
        cp.post_workflow_execute(&sess, Some(&Value::Null), None)
            .unwrap();
        assert!(!cp.session_exists_sync("w4"));
    }

    #[test]
    fn workflow_post_interrupt_saves_state() {
        let cp = InMemoryCheckpointer::new();
        let sess = TestSession::new("w5", "w5");
        cp.pre_workflow_execute(&sess, None).unwrap();
        let mut m = Map::new();
        m.insert("phase".to_string(), Value::Number(7.into()));
        sess.state.update(m).unwrap();
        let res = serde_json::json!({ TASK_STATUS_INTERRUPT: true });
        cp.post_workflow_execute(&sess, Some(&res), None).unwrap();
        assert!(cp.session_exists_sync("w5"));
    }

    #[test]
    fn graph_store_override_returns_inmemory_store() {
        let cp = InMemoryCheckpointer::new();
        let gs = cp.graph_store().expect("InMemory exposes a graph store");
        gs.save("g1", "ns1", serde_json::json!({ "step": 1 }));
        let got = gs.get("g1", "ns1").expect("saved state present");
        assert_eq!(got["step"], 1);
        gs.delete("g1", Some("ns1"));
        assert!(gs.get("g1", "ns1").is_none());
    }

    // ---- InMemoryStore (moved from `graph::store` with the face, 2026-10-08) ----

    #[test]
    fn in_memory_store_get_save_delete() {
        let store = InMemoryStore::new();
        store.save("s1", "ns1", serde_json::json!({ "ns": "ns1", "step": 1 }));
        assert_eq!(store.get("s1", "ns1").unwrap()["step"], 1);
        assert!(store.get("s1", "missing").is_none());

        // prefix delete: "ns1" prefix matches "ns1" and "ns1:child"
        store.save("s1", "ns1:child", serde_json::json!({ "ns": "ns1:child", "step": 2 }));
        store.delete("s1", Some("ns1"));
        assert!(store.get("s1", "ns1").is_none());
        assert!(store.get("s1", "ns1:child").is_none());
        // session entry dropped when its ns-map empties.
        assert!(store.get("s1", "anything").is_none());

        // delete-all by None.
        store.save("s2", "nsX", serde_json::json!({ "ns": "nsX", "step": 3 }));
        store.delete("s2", None);
        assert!(store.get("s2", "nsX").is_none());
    }

    #[test]
    fn graph_store_trait_object_holdable() {
        // `Arc<dyn GraphStore>` is the shape the checkpointer hands to the
        // engine's sync seam.
        let store: Arc<dyn GraphStore> = Arc::new(InMemoryStore::new());
        store.save("s", "ns", serde_json::json!({ "ns": "ns" }));
        assert!(store.get("s", "ns").is_some());
    }

    #[test]
    fn inmemory_provider_returns_singleton() {
        let p = InMemoryCheckpointerProvider::new();
        let a = p.create(&HashMap::new()).unwrap();
        let b = p.create(&HashMap::new()).unwrap();
        // Same singleton (Arc ptr eq).
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(p.type_name(), TYPE_IN_MEMORY);
    }

    // ========================================================================
    // Stress tests (opt-in via #[ignore]; run with `cargo test -- --ignored`).
    // ========================================================================

    /// Stress 1 - concurrent save/recover across many sessions on ONE
    /// shared checkpointer (mirrors the global-default usage: many
    /// sessions, one `Arc<dyn Checkpointer>`). Each task writes its own
    /// session and reads it back; asserts no cross-session bleed and the
    /// Mutex survives contention.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "stress: concurrent checkpointer"]
    async fn stress_concurrent_sessions_one_checkpointer() {
        let cp = std::sync::Arc::new(InMemoryCheckpointer::new());
        let n = 64;
        let mut handles = Vec::with_capacity(n);
        for i in 0..n {
            let cp = cp.clone();
            handles.push(tokio::spawn(async move {
                let id = format!("stress-s{}", i);
                let mut msgs = sample_messages();
                // Tag the user message so we can verify per-session isolation.
                msgs[0].content = serde_json::Value::String(format!("hello-{}", i));
                let snap = SessionSnapshot::from_messages(&msgs);
                cp.save(&id, &snap).await.unwrap();
                // Recover and verify the tag matches THIS session's index.
                let r = cp.recover(&id).await.unwrap().expect("snapshot must exist");
                let txt = r.messages[0].content.as_str().unwrap_or("");
                assert!(
                    txt.contains(&format!("hello-{}", i)),
                    "session {} bled into another: {}",
                    i,
                    txt
                );
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        // All 64 snapshots should be present and distinct.
        let mut present = 0;
        for i in 0..n {
            if cp
                .recover(&format!("stress-s{}", i))
                .await
                .unwrap()
                .is_some()
            {
                present += 1;
            }
        }
        assert_eq!(present, n, "all {} sessions should persist", n);
    }

    /// Stress 2 - long run of save->recover->append->save on one session,
    /// mirroring the ReAct loop's per-turn writeback. After N rounds the
    /// recovered message count should equal 2 (initial) + N (appended).
    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    #[ignore = "stress: long-run checkpointer growth"]
    async fn stress_long_run_grow_one_session() {
        let cp = InMemoryCheckpointer::new();
        let id = "grow-session";
        cp.save(id, &SessionSnapshot::from_messages(&sample_messages()))
            .await
            .unwrap();

        let rounds = 200;
        for i in 0..rounds {
            // Recover, append, save - the ReAct loop's pattern.
            let mut r = cp.recover(id).await.unwrap().expect("must exist");
            r.messages.push(BaseMessage {
                role: "assistant".to_string(),
                content: serde_json::Value::String(format!("turn-{}", i)),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            });
            cp.save(id, &r).await.unwrap();
        }
        let final_snap = cp.recover(id).await.unwrap().expect("must exist");
        assert_eq!(
            final_snap.messages.len(),
            2 + rounds,
            "expected {} messages after {} rounds, got {}",
            2 + rounds,
            rounds,
            final_snap.messages.len()
        );
    }

    /// Stress 3 - clear on a missing session is a no-op (not an error).
    #[tokio::test]
    #[ignore = "stress: clear-missing idempotency"]
    async fn stress_clear_missing_is_noop() {
        let cp = InMemoryCheckpointer::new();
        // Repeatedly clear a session that was never saved - no error.
        for _ in 0..50 {
            cp.clear("never-existed").await.unwrap();
        }
    }
}
