//! Checkpointer — session state persistence for ReAct agents.
//!
//! Mirrors Python openjiuwen's `core.session.checkpointer` architecture:
//! - `Checkpointer` trait: lifecycle hooks (`pre_agent_execute` recover,
//!   `interrupt_agent_execute` / `post_agent_execute` save).
//! - `InMemoryCheckpointer`: default no-persistence impl (process-lifetime).
//! - Storage layer is pluggable: a `Checkpointer` may own a KV store
//!   (rusqlite, in-memory) or bridge to a host KV store via JNI/napi (the
//!   "dual-track" decision — see docs/ffi_route_and_phase_plan.md).
//!
//! MVP scope (decided 2026-07-05): persist ONLY the conversation messages
//! (`Vec<BaseMessage>`). Covers multi-turn history + process-restart resume.
//! session.state() misc, workflow interrupt state, tool internal state are
//! NOT persisted yet.

pub mod inmemory;

use async_trait::async_trait;
use std::sync::Arc;

use crate::common::exception::BaseError;
use crate::foundation::llm::message::BaseMessage;

/// Snapshot of session state to persist.
///
/// MVP: only conversation messages. Add fields here as scope grows
/// (session.state(), workflow interrupt, ...) — a version tag is included
/// so a future schema change can be detected on recover.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SessionSnapshot {
    /// Schema version — bump when fields change; reject mismatched versions on recover.
    pub version: u32,
    /// Conversation messages in order (user/assistant/tool).
    pub messages: Vec<BaseMessage>,
}

impl SessionSnapshot {
    /// Current snapshot schema version.
    pub const VERSION: u32 = 1;

    /// Build a snapshot from the given messages.
    pub fn from_messages(messages: &[BaseMessage]) -> Self {
        Self {
            version: Self::VERSION,
            messages: messages.to_vec(),
        }
    }
}

/// Snapshot of workflow state to persist.
///
/// Mirrors Java `InMemoryWorkflowStorage` (keyed by `(session_id, workflow_id)`):
/// the assembled workflow state plus optional pending commit updates. Workflow
/// storage is a separate channel from the agent message snapshot - a session
/// may have multiple concurrent workflows, each checkpointed independently.
///
/// Deepcopy is free in Rust: `Clone` on `serde_json::Value` is already a deep
/// copy (no shared mutable interior), so Java's manual `deepCopyMap`/`copyValue`
/// recursion is unnecessary here.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WorkflowSnapshot {
    /// Schema version - bump when fields change.
    pub version: u32,
    /// Assembled workflow state (io/global/comp/workflow/trace partitions).
    pub state: serde_json::Value,
    /// Pending commit updates (None if this snapshot is not a `WorkflowCommitState`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates: Option<serde_json::Value>,
}

impl WorkflowSnapshot {
    /// Current workflow snapshot schema version.
    pub const VERSION: u32 = 1;

    /// Build a workflow snapshot from assembled state.
    pub fn new(state: serde_json::Value) -> Self {
        Self {
            version: Self::VERSION,
            state,
            updates: None,
        }
    }

    /// Build a workflow snapshot with pending commit updates.
    pub fn with_updates(state: serde_json::Value, updates: serde_json::Value) -> Self {
        Self {
            version: Self::VERSION,
            state,
            updates: Some(updates),
        }
    }
}

/// Checkpointer — persists and restores session snapshots.
///
/// Mirrors Python `openjiuwen.core.session.checkpointer.base.Checkpointer`.
/// The trait is `Send + Sync` so it can live behind an `Arc<dyn Checkpointer>`
/// shared across tokio workers / JNI threads.
///
/// Implementations:
/// - [`InMemoryCheckpointer`] — default, no persistence (process-lifetime).
/// - future: `SqliteCheckpointer` (rusqlite, optional feature),
///   `JniKvStoreCheckpointer` (callbacks Java `BaseKVStore` via JNI).
#[async_trait]
pub trait Checkpointer: Send + Sync {
    /// Save the snapshot for `session_id`. Called at interrupt / post-execute.
    async fn save(&self, session_id: &str, snapshot: &SessionSnapshot) -> Result<(), BaseError>;

    /// Recover the snapshot for `session_id`. Called at pre-execute (loop start).
    /// Returns `None` if no prior snapshot exists (fresh session).
    async fn recover(&self, session_id: &str) -> Result<Option<SessionSnapshot>, BaseError>;

    /// Clear the snapshot for `session_id` (session teardown / explicit reset).
    async fn clear(&self, session_id: &str) -> Result<(), BaseError>;

    /// Save a workflow snapshot keyed by `(session_id, workflow_id)`.
    /// Default: no-op (backends that don't support workflow storage silently skip).
    async fn save_workflow(
        &self,
        _session_id: &str,
        _workflow_id: &str,
        _snapshot: &WorkflowSnapshot,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    /// Recover a workflow snapshot keyed by `(session_id, workflow_id)`.
    /// Default: `Ok(None)` (no workflow state on backends that don't support it).
    async fn recover_workflow(
        &self,
        _session_id: &str,
        _workflow_id: &str,
    ) -> Result<Option<WorkflowSnapshot>, BaseError> {
        Ok(None)
    }

    /// Clear a workflow snapshot keyed by `(session_id, workflow_id)`.
    /// Default: no-op.
    async fn clear_workflow(
        &self,
        _session_id: &str,
        _workflow_id: &str,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    /// Whether any checkpointed state exists for `session_id` (agent or
    /// workflow channel). Default: checks the agent channel via `recover`.
    async fn session_exists(&self, session_id: &str) -> Result<bool, BaseError> {
        Ok(self.recover(session_id).await?.is_some())
    }

    /// Release all checkpointed state for `session_id` - clears the agent
    /// snapshot AND every workflow snapshot for the session. Mirrors Java
    /// `Checkpointer.release(sessionId)` walking `sessionToWorkflowIds`.
    /// Default: clears only the agent channel; backends with workflow
    /// storage should override to clear workflows too.
    async fn release(&self, session_id: &str) -> Result<(), BaseError> {
        self.clear(session_id).await
    }
}

/// Type alias for the shared checkpointer reference held by `Session`.
pub type SharedCheckpointer = Arc<dyn Checkpointer>;

/// Construct the default in-memory checkpointer (no persistence).
///
/// Convenience for callers that want a process-lifetime checkpointer without
/// wiring a real KV store. Production deployments should inject a persistent
/// impl (`SqliteCheckpointer` on pure-Rust hosts, `JniKvStoreCheckpointer`
/// on Java hosts).
pub fn default_inmemory() -> SharedCheckpointer {
    Arc::new(inmemory::InMemoryCheckpointer::new())
}

// ---------------------------------------------------------------------------
// Process-global default checkpointer
// ---------------------------------------------------------------------------

/// Mirrors Java `CheckpointerFactory.setDefaultCheckpointer` / Python
/// `CheckpointerFactory.set_default_checkpointer`: a process-wide checkpointer
/// used by `Session::new` when no per-session checkpointer is set.
///
/// Binding hosts (Java via JNI, Python via PyO3) call `set_default_checkpointer`
/// once at startup to inject a host-backed KV store; pure-Rust hosts can
/// inject a `SqliteCheckpointer` instead. If never set, sessions fall back to
/// `default_inmemory()` (no persistence — contexts live only for the process
/// lifetime).
static DEFAULT_CHECKPOINTER: std::sync::OnceLock<SharedCheckpointer> = std::sync::OnceLock::new();

/// Set the process-default checkpointer. Idempotent after first call —
/// subsequent calls are logged and ignored (matching Java's volatile-field
/// overwrite semantics would surprise long-lived holders of the prior Arc).
/// Pass a persistent impl at startup; `Session::new` picks it up automatically.
pub fn set_default_checkpointer(cp: SharedCheckpointer) {
    if let Some(existing) = DEFAULT_CHECKPOINTER.get() {
        // Already set — keep the first one. Replacing mid-flight would break
        // sessions already holding the prior Arc; a restart is the safe way
        // to switch backends.
        log::debug!(
            "set_default_checkpointer: already set to {}, ignoring new {}",
            std::any::type_name_of_val(existing.as_ref()),
            std::any::type_name_of_val(cp.as_ref()),
        );
        return;
    }
    let _ = DEFAULT_CHECKPOINTER.set(cp);
    log::debug!("set_default_checkpointer: default checkpointer installed");
}

/// Get the process-default checkpointer. Falls back to `default_inmemory()`
/// if `set_default_checkpointer` was never called.
///
/// The fallback is itself a process-singleton (cached in `FALLBACK_INMEMORY`)
/// — `default_inmemory()` returns a fresh `InMemoryCheckpointer` each call, so
/// calling `unwrap_or_else(default_inmemory)` directly would hand every
/// `Session::new` a DIFFERENT empty checkpointer. save/recover would then
/// cross wires: a save on one instance is invisible to the next session's
/// recover → history never resumes → (when a persistent backend is later
/// wired) the "snowballing duplicates" pattern surfaces because recover picks
/// up stale/partial state. Caching the fallback once keeps all sessions on the
/// same in-memory store when no host-backed checkpointer is installed.
pub fn get_default_checkpointer() -> SharedCheckpointer {
    if let Some(cp) = DEFAULT_CHECKPOINTER.get() {
        return cp.clone();
    }
    static FALLBACK_INMEMORY: std::sync::OnceLock<SharedCheckpointer> = std::sync::OnceLock::new();
    FALLBACK_INMEMORY
        .get_or_init(default_inmemory)
        .clone()
}

/// Check whether a real (non-in-memory) default checkpointer was installed.
/// Useful for diagnostics ("persistence: enabled/disabled").
pub fn has_persistent_default() -> bool {
    DEFAULT_CHECKPOINTER.get().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_falls_back_to_inmemory_when_unset() {
        // In test processes set_default_checkpointer is never called, so the
        // default must be a usable (in-memory) checkpointer.
        let cp = get_default_checkpointer();
        // Round-trip via the trait to confirm it behaves as a checkpointer.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let snap = SessionSnapshot::from_messages(&[]);
        rt.block_on(async { cp.save("test-default", &snap).await }).unwrap();
        let got = rt.block_on(async { cp.recover("test-default").await }).unwrap();
        assert!(got.is_some());
        rt.block_on(async { cp.clear("test-default").await }).unwrap();
    }

    #[test]
    fn session_new_auto_picks_global_default() {
        // Session::new must install a (non-null) checkpointer from the global
        // default — never None — so save_contexts always has a target.
        let session = crate::session::session::Session::new(Some("cp-auto-test"));
        assert!(session.checkpointer().is_some());
    }
}
