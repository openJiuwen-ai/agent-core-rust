//! Mirrors Java `SchedulerSessionRegistry` (scheduler-side session tables).
//!
//! Dual session tables for duplex scheduling: sessionId → primary session, and
//! taskId → task-bound session (sticky parallel may bind a different
//! instance). [`TaskExecutePipeline`](super::task_execute_pipeline) resolves
//! via [`Self::resolve_session_for_task`] (task table first, mirroring Java).

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::RwLock;

use crate::controller::task::Task;
use crate::session::agent_session::TaskScopedAgentSessionApi;

/// Mirrors Java inner `SchedulerSessionRegistry` — owned separately since
/// `TaskLifecyclePublisher` needs the primary-session map for the completion
/// signal and the scheduler shell no longer owns the maps.
#[derive(Default)]
pub struct SchedulerSessionRegistry {
    /// Session id -> primary session (mirrors Java `sessions`).
    sessions: RwLock<HashMap<String, Arc<TaskScopedAgentSessionApi>>>,
    /// Task id -> task-scoped session (mirrors Java `taskSessions`).
    task_sessions: RwLock<HashMap<String, Arc<TaskScopedAgentSessionApi>>>,
}

impl SchedulerSessionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mirrors Java `getSessions()` (returns the session ids).
    pub async fn get_sessions(&self) -> Vec<String> {
        self.sessions.read().await.keys().cloned().collect()
    }

    /// Mirrors Java `registerTaskSession(taskId, session)`.
    pub async fn register_task_session(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) {
        self.task_sessions
            .write()
            .await
            .insert(task_id.to_string(), session);
    }

    /// Mirrors Java `unregisterTaskSession(taskId)`.
    pub async fn unregister_task_session(&self, task_id: &str) {
        self.task_sessions.write().await.remove(task_id);
    }

    /// Mirrors Java `resolveSessionForTask(task)`:
    /// `taskSessions.get(taskId)` else `sessions.get(sessionId)`.
    pub async fn resolve_session_for_task(
        &self,
        task: &Task,
    ) -> Option<Arc<TaskScopedAgentSessionApi>> {
        if let Some(s) = self.task_sessions.read().await.get(&task.task_id).cloned() {
            return Some(s);
        }
        self.sessions.read().await.get(&task.session_id).cloned()
    }

    /// Mirrors Java `sessions.put(sessionId, session)`.
    pub async fn register_session(
        &self,
        session_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) {
        self.sessions
            .write()
            .await
            .insert(session_id.to_string(), session);
    }

    /// Mirrors Java `getSessions().putIfAbsent(sessionId, session)`: register a
    /// session only when it is absent, preserving a live-stream session over a
    /// late/background re-registration.
    pub async fn register_session_if_absent(
        &self,
        session_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) {
        self.sessions
            .write()
            .await
            .entry(session_id.to_string())
            .or_insert(session);
    }

    /// Mirrors Java `sessions.remove(sessionId)`.
    pub async fn remove_session(&self, session_id: &str) -> Option<Arc<TaskScopedAgentSessionApi>> {
        self.sessions.write().await.remove(session_id)
    }

    /// Read-only session lookup by id. Used by the mcp.task direct-connection
    /// chain to resolve the owned `Arc<TaskScopedAgentSessionApi>` for an
    /// in-flight task.
    pub async fn get_session(&self, session_id: &str) -> Option<Arc<TaskScopedAgentSessionApi>> {
        self.sessions.read().await.get(session_id).cloned()
    }

    /// Resolve the primary session for a session id (mirrors Java
    /// `sessions.get(sessionId)`). Used by `RoutingEventHandler` to recover the
    /// live session from the `session_id` carried by `EventHandlerInput`.
    pub async fn resolve_session(
        &self,
        session_id: &str,
    ) -> Option<Arc<TaskScopedAgentSessionApi>> {
        self.sessions.read().await.get(session_id).cloned()
    }
}
