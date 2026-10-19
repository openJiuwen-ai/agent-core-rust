//! Duplex task-executor trait + registry.
//!
//! The duplex scheduler executes tasks via `TaskScopedAgentSessionApi` sessions
//! (vs the base single-agent [`TaskExecutor`](crate::controller::modules::task_executor::TaskExecutor)
//! whose seam uses `&mut Session`). Rust has no way for one type to impl both
//! seams, so the duplex path gets its own executor trait. This is the seam
//! unification deferred from the `ReActTaskExecutor` sink block: the scheduler
//! holds `Arc<dyn DuplexTaskExecutor>` and the react executor impls it.
//!
//! Java resolves executors per-task via `TaskExecutorRegistry.getTaskExecutor(type, deps)`
//! (a builder consuming `TaskExecutorDependencies`). The rust duplex scheduler
//! uses **pre-registered** executors instead: `ReActTaskExecutor` only reads
//! long-lived shared `Arc`s (`task_manager`, `context_engine`) plus its
//! `react_loop`/`owner_agent`, so building once at controller init is
//! semantically equivalent to java's per-task construction (no per-task deps
//! state is consumed). This also sidesteps the `TaskExecutorDependencies.event_queue`
//! type gap (`Arc<EventQueue>` base vs the duplex `Arc<ParallelEventQueue>`).

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::RwLock;

use crate::controller::modules::task_executor::{CancelCheckResult, PauseCheckResult};
use crate::controller::schema::controller_output::ControllerOutputChunk;
use crate::session::agent_session::TaskScopedAgentSessionApi;

/// Executor for a duplex task. Mirrors the `AgentSessionApi`-typed slice of
/// java `TaskExecutor` used by `DuplexTaskScheduler` — at runtime Java always
/// passes a `TaskScopedAgentSessionApi` so OUTPUT `writeStream` routes by
/// `currentTaskId`.
///
/// `execute_ability` is the real seam; `can_pause`/`pause`/`can_cancel`/`cancel`
/// default to no-ops (java base `TaskExecutor` defaults), so a concrete executor
/// (e.g. `ReActTaskExecutor`) inherits inert pause/cancel until it overrides
/// them - the scheduler's pause/cancel path works structurally against the
/// defaults.
#[async_trait]
pub trait DuplexTaskExecutor: Send + Sync {
    /// Execute the task, returning the terminal + intermediate chunks. Mirrors
    /// java `executeAbility(taskId, AgentSessionApi) -> Iterator<ControllerOutputChunk>`;
    /// rust collects into a `Vec` (the react executor already does so).
    ///
    /// Receives the same `TaskScopedAgentSessionApi` the scheduler already
    /// `set_current_task`'d — do not strip to `get_inner()` for OUTPUT writes.
    async fn execute_ability(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<Vec<ControllerOutputChunk>, String>;

    async fn can_pause(&self, _task_id: &str, _session_id: &str) -> PauseCheckResult {
        PauseCheckResult::new(false, "pause not supported")
    }

    async fn pause(&self, _task_id: &str, _session_id: &str) -> bool {
        false
    }

    async fn can_cancel(&self, _task_id: &str, _session_id: &str) -> CancelCheckResult {
        CancelCheckResult::new(false, "cancel not supported")
    }

    async fn cancel(&self, _task_id: &str, _session_id: &str) -> bool {
        false
    }
}

/// Registry of pre-registered duplex executors keyed by task type. Mirrors the
/// lookup slice of java `TaskExecutorRegistry` (pre-registered, not builder-
/// based - see the module doc).
pub struct DuplexTaskExecutorRegistry {
    executors: RwLock<HashMap<String, Arc<dyn DuplexTaskExecutor>>>,
}

impl DuplexTaskExecutorRegistry {
    pub fn new() -> Self {
        Self {
            executors: RwLock::new(HashMap::new()),
        }
    }

    pub async fn register_executor(&self, task_type: &str, executor: Arc<dyn DuplexTaskExecutor>) {
        self.executors
            .write()
            .await
            .insert(task_type.to_string(), executor);
    }

    pub async fn remove_executor(&self, task_type: &str) {
        self.executors.write().await.remove(task_type);
    }

    pub async fn get_executor(&self, task_type: &str) -> Option<Arc<dyn DuplexTaskExecutor>> {
        self.executors.read().await.get(task_type).cloned()
    }

    pub async fn has_executor(&self, task_type: &str) -> bool {
        self.executors.read().await.contains_key(task_type)
    }
}

impl Default for DuplexTaskExecutorRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Routes `execute_ability` to the native rust react executor when a concurrent
/// plan stashed an [`LlmPendingResult`] in
/// [`llm_pending_task_registry`](crate::duplexagent::matcher::coordinator::llm_pending_task_registry);
/// otherwise delegates to the JNI (or other) fallback executor. Used when demo
/// registers `JniDuplexTaskExecutorAdapter` so `run_from_pending` still runs
/// in rust while ordinary react tasks stay on Java.
pub struct PendingFirstDuplexTaskExecutor {
    native: Arc<crate::duplexagent::react::react_task_executor::ReActTaskExecutor>,
    fallback: Arc<dyn DuplexTaskExecutor>,
}

impl PendingFirstDuplexTaskExecutor {
    pub fn new(
        native: Arc<crate::duplexagent::react::react_task_executor::ReActTaskExecutor>,
        fallback: Arc<dyn DuplexTaskExecutor>,
    ) -> Self {
        Self { native, fallback }
    }
}

#[async_trait]
impl DuplexTaskExecutor for PendingFirstDuplexTaskExecutor {
    async fn execute_ability(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<Vec<ControllerOutputChunk>, String> {
        if crate::duplexagent::matcher::coordinator::llm_pending_task_registry::contains(task_id)
            .await
        {
            return self.native.execute_ability(task_id, session).await;
        }
        self.fallback.execute_ability(task_id, session).await
    }

    async fn can_pause(&self, task_id: &str, session_id: &str) -> PauseCheckResult {
        self.fallback.can_pause(task_id, session_id).await
    }

    async fn pause(&self, task_id: &str, session_id: &str) -> bool {
        self.fallback.pause(task_id, session_id).await
    }

    async fn can_cancel(&self, task_id: &str, session_id: &str) -> CancelCheckResult {
        self.fallback.can_cancel(task_id, session_id).await
    }

    async fn cancel(&self, task_id: &str, session_id: &str) -> bool {
        self.fallback.cancel(task_id, session_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::controller_output::ControllerOutputPayload;
    use crate::session::agent_session::AgentSessionApi;

    struct EchoExecutor;

    #[async_trait]
    impl DuplexTaskExecutor for EchoExecutor {
        async fn execute_ability(
            &self,
            _task_id: &str,
            _session: Arc<TaskScopedAgentSessionApi>,
        ) -> Result<Vec<ControllerOutputChunk>, String> {
            Ok(vec![ControllerOutputChunk::new(
                0,
                ControllerOutputPayload::task_completion(vec![]),
            )
            .with_last_chunk()])
        }
    }

    #[tokio::test]
    async fn register_get_remove() {
        let reg = DuplexTaskExecutorRegistry::new();
        assert!(!reg.has_executor("react").await);
        reg.register_executor("react", Arc::new(EchoExecutor)).await;
        assert!(reg.has_executor("react").await);
        let exec = reg.get_executor("react").await;
        assert!(exec.is_some());

        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("s1")),
        )));
        let chunks = exec.unwrap().execute_ability("t1", session).await.unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].controller_payload.type_, "task_completion");

        reg.remove_executor("react").await;
        assert!(!reg.has_executor("react").await);
    }

    #[tokio::test]
    async fn pause_cancel_defaults_are_noop() {
        let exec = EchoExecutor;
        assert!(!exec.can_pause("t1", "s1").await.can_pause);
        assert!(!exec.pause("t1", "s1").await);
        assert!(!exec.can_cancel("t1", "s1").await.can_cancel);
        assert!(!exec.cancel("t1", "s1").await);
    }
}
