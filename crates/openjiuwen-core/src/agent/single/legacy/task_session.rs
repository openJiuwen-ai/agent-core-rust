//! Legacy session wrapper. Mirrors Java
//! `com.openjiuwen.core.singleagent.legacy.TaskSession`.

use std::collections::HashMap;

use crate::session::agent_session::{AgentCard, AgentSessionApi};
use crate::agent::single::legacy::legacy_api;

/// Legacy session wrapper (`@Deprecated`).
///
/// Mirrors Java `com.openjiuwen.core.singleagent.legacy.TaskSession`. Wraps an
/// [`AgentSessionApi`] and exposes the subset of methods legacy code expects
/// (session id, state, post-run). Use `AgentSessionApi` directly in modern
/// code.
///
/// **Divergence - no `Session`/`SessionApi` impl:** java `TaskSession implements
/// Session`. Rust [`crate::session::session::Session`] is a struct (not a
/// trait) and [`crate::session::session_api::SessionApi`] carries the full
/// modern surface; the legacy wrapper instead exposes the delegated methods
/// directly (structural parity without the trait impl, matching Step 2's
/// controller-agent session-bridge approach).
pub struct TaskSession {
    inner: AgentSessionApi,
}

impl TaskSession {
    /// Wrap an existing agent session (java `TaskSession(AgentSessionApi)`).
    ///
    /// Emits a deprecation warning (java delegates to
    /// `LegacyApi.emitDeprecationWarning`).
    pub fn from_inner(inner: AgentSessionApi) -> Self {
        legacy_api::LegacyApi::emit_deprecation_warning("TaskSession", "AgentSessionApi");
        Self { inner }
    }

    /// Create with a session ID (java `TaskSession(String)`).
    pub fn with_session_id(session_id: &str) -> Self {
        Self::from_inner(AgentSessionApi::create(
            Some(session_id),
            None,
            AgentCard::None,
        ))
    }

    /// Create with the default session ID (java `TaskSession()`).
    pub fn new() -> Self {
        Self::from_inner(AgentSessionApi::create(None, None, AgentCard::None))
    }

    /// The underlying session (java `getInnerSession`).
    pub fn get_inner_session(&self) -> &AgentSessionApi {
        &self.inner
    }

    /// Post-run hook (java `postRun()`).
    ///
    /// **Divergence - no-op stub:** java `postRun()` delegates to
    /// `inner.postRun()`. Rust [`AgentSessionApi::post_run`] requires a
    /// `snapshot_builder` closure (the message buffer lives in the ReAct loop,
    /// not on the session), which the legacy no-arg wrapper cannot supply
    /// without clobbering the snapshot with an empty one. This stub logs a
    /// deprecation warning and no-ops; callers needing real post-run should
    /// use `AgentSessionApi::post_run(snapshot_builder)` directly.
    pub fn post_run(&self) {
        log::warn!(
            "TaskSession.post_run() is a deprecated no-op stub; use \
             AgentSessionApi::post_run(snapshot_builder) directly for real \
             snapshot persistence."
        );
    }

    // ==================== Session delegation ====================

    /// Session id (java `getSessionId`).
    pub fn get_session_id(&self) -> &str {
        self.inner.session_id()
    }

    /// State lookup (java `getState`).
    pub fn get_state(&self, key: &str) -> Option<serde_json::Value> {
        self.inner.get_state(key)
    }

    /// State update (java `updateState`).
    pub fn update_state(&self, state: HashMap<String, serde_json::Value>) {
        self.inner.update_state(state);
    }
}

impl Default for TaskSession {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_session_id_delegates_session_id() {
        let ts = TaskSession::with_session_id("ts-1");
        assert_eq!(ts.get_session_id(), "ts-1");
    }

    #[test]
    fn update_state_then_get_state_roundtrips() {
        let ts = TaskSession::with_session_id("ts-2");
        let mut state = HashMap::new();
        state.insert("k".to_string(), serde_json::json!("v"));
        ts.update_state(state);
        assert_eq!(ts.get_state("k"), Some(serde_json::json!("v")));
    }

    #[test]
    fn get_inner_session_returns_underlying() {
        let ts = TaskSession::with_session_id("ts-3");
        assert_eq!(ts.get_inner_session().session_id(), "ts-3");
    }

    #[test]
    fn post_run_is_a_noop_stub() {
        // Smoke test: the deprecated stub must not panic.
        let ts = TaskSession::with_session_id("ts-4");
        ts.post_run();
    }
}
