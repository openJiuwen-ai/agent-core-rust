//! Mirrors Java `BackgroundCompletionPinPolicy` — defers background-completion
//! pin release while foreground React work is still active so
//! `cleanupSession` cannot run mid-flight and drop an in-progress FG TA commit.
//!
//! The Java `Supplier<Map<String,String>> runningTaskSessionIds` is modeled
//! directly as the shared running-tasks map (`Arc<Mutex<HashMap<…>>>`): Rust
//! can hand the live `Arc` to a sibling module without an indirection closure,
//! and the async methods lock it while collecting candidates (Java locks
//! `runningTasks` with the same "snapshot ids, then query" discipline).

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::{Mutex, RwLock};

use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::task::{Task, TaskFilter, TaskStatus};
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::scheduler::duplex_task_scheduler::RunningTaskEntry;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::session::agent_session::TaskScopedAgentSessionApi;

/// The shared running-tasks map (mirrors Java `runningTasks`).
pub type RunningTasksMap = Arc<Mutex<HashMap<String, RunningTaskEntry>>>;

/// Mirrors Java inner `BackgroundCompletionPinPolicy`.
pub struct BackgroundCompletionPinPolicy {
    task_manager: Arc<AsyncTaskManager>,
    /// Live snapshot of running taskId → entry (Java
    /// `Supplier<Map<String,String>> runningTaskSessionIds` collapses to the
    /// shared map since the lock discipline already matches).
    running_tasks: RunningTasksMap,
    deferred_background_pin_releases: RwLock<HashMap<String, u32>>,
    /// Mirrors Java `backgroundCompletionPinReleaser: Consumer<AgentSessionApi>`.
    background_completion_pin_releaser:
        RwLock<Option<Arc<dyn Fn(&TaskScopedAgentSessionApi) + Send + Sync>>>,
}

impl BackgroundCompletionPinPolicy {
    pub fn new(
        task_manager: Arc<AsyncTaskManager>,
        running_tasks: RunningTasksMap,
    ) -> Self {
        Self {
            task_manager,
            running_tasks,
            deferred_background_pin_releases: RwLock::new(HashMap::new()),
            background_completion_pin_releaser: RwLock::new(None),
        }
    }

    /// Mirrors Java `setReleaser(Consumer)`. `None` clears it.
    pub async fn set_releaser(
        &self,
        releaser: Option<Arc<dyn Fn(&TaskScopedAgentSessionApi) + Send + Sync>>,
    ) {
        *self.background_completion_pin_releaser.write().await = releaser;
    }

    /// Clears deferred pin-release accounting when a session is torn down.
    pub async fn clear_deferred(&self, session_id: &str) {
        if session_id.is_empty() {
            return;
        }
        self.deferred_background_pin_releases
            .write()
            .await
            .remove(session_id);
    }

    /// Read-only peek at a session's deferred pin-release count (test observer;
    /// mirrors Java `deferredBackgroundPinReleases.get(sessionId)`).
    pub async fn deferred_count(&self, session_id: &str) -> u32 {
        *self
            .deferred_background_pin_releases
            .read()
            .await
            .get(session_id)
            .unwrap_or(&0)
    }

    /// Mirrors Java static `isBackgroundCheckpointRound(Task)`: a background
    /// completion, remote-delegation progress, or MCP async progress task.
    pub fn is_background_checkpoint_round(task: &Task) -> bool {
        BackgroundDelegationCompletionPayload::is_background_completion_task(task)
            || RemoteDelegationProgressPayload::is_remote_delegation_progress_task(task)
            || McpAsyncTaskProgressPayload::is_mcp_async_task_progress_task(task)
    }

    /// Mirrors Java `releaseIfNeeded(taskId, session)`: for a
    /// background-checkpoint task with no active foreground work, release the
    /// pin once; if foreground work remains, defer (increment count) and flush
    /// later. For a non-background task, just attempt a flush.
    pub async fn release_if_needed(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
    ) {
        let releaser = self.background_completion_pin_releaser.read().await.clone();
        let Some(releaser) = releaser else {
            return;
        };
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        let Some(task) = tasks.into_iter().next() else {
            return;
        };
        let session_id = session.session_id().to_string();
        if !Self::is_background_checkpoint_round(&task) {
            self.flush_deferred_if_idle(session, task_id).await;
            return;
        }
        if self
            .has_active_foreground_work(&session_id, Some(task_id))
            .await
        {
            let mut deferred = self.deferred_background_pin_releases.write().await;
            let count = deferred.entry(session_id.clone()).or_insert(0);
            *count += 1;
            log::info!(
                "DuplexTaskScheduler: deferring background completion pin release for session {} (foreground work still active), deferredCount={}",
                session_id,
                count
            );
            return;
        }
        releaser(session);
    }

    /// Mirrors Java `flushDeferredIfIdle(session, finishingTaskId)`: if a
    /// deferred count exists and no foreground work remains, release that many
    /// pins.
    async fn flush_deferred_if_idle(
        &self,
        session: &TaskScopedAgentSessionApi,
        finishing_task_id: &str,
    ) {
        let session_id = session.session_id().to_string();
        let pending = *self
            .deferred_background_pin_releases
            .read()
            .await
            .get(&session_id)
            .unwrap_or(&0);
        if pending == 0 {
            return;
        }
        if self
            .has_active_foreground_work(&session_id, Some(finishing_task_id))
            .await
        {
            return;
        }
        let owed = self
            .deferred_background_pin_releases
            .write()
            .await
            .remove(&session_id)
            .unwrap_or(0);
        if owed == 0 {
            return;
        }
        let releaser = self.background_completion_pin_releaser.read().await.clone();
        let Some(releaser) = releaser else {
            return;
        };
        for _ in 0..owed {
            releaser(session);
        }
        log::info!(
            "DuplexTaskScheduler: released {} deferred background completion pin(s) for session {}",
            owed,
            session_id
        );
    }

    /// Mirrors Java `hasActiveForegroundWork(sessionId, excludingTaskId)`.
    ///
    /// A running task whose lookup is empty (task gone from the manager but
    /// still in `runningTasks`) counts as foreground (Java:
    /// `running.isEmpty() || !isBackgroundCheckpointRound(running.get(0))`).
    pub async fn has_active_foreground_work(
        &self,
        session_id: &str,
        excluding_task_id: Option<&str>,
    ) -> bool {
        if session_id.is_empty() {
            return false;
        }
        // 1. Running tasks for this session (lock briefly, collect ids, then do
        //    the async manager lookups outside the lock).
        let candidate_task_ids: Vec<String> = {
            let rt = self.running_tasks.lock().await;
            rt.iter()
                .filter(|(id, entry)| {
                    excluding_task_id.map_or(true, |ex| id.as_str() != ex)
                        && entry.session_id == session_id
                })
                .map(|(id, _)| id.clone())
                .collect()
        };
        for tid in candidate_task_ids {
            let tasks = self
                .task_manager
                .get_task(&TaskFilter::by_task_id(&tid))
                .await
                .unwrap_or_default();
            let is_foreground = tasks
                .first()
                .map(|t| !Self::is_background_checkpoint_round(t))
                .unwrap_or(true);
            if is_foreground {
                return true;
            }
        }
        // 2. Session tasks that are non-background + Submitted/Working.
        let session_tasks = self
            .task_manager
            .get_task(&TaskFilter::by_session_id(session_id))
            .await
            .unwrap_or_default();
        for t in session_tasks {
            if Some(t.task_id.as_str()) == excluding_task_id {
                continue;
            }
            if Self::is_background_checkpoint_round(&t) {
                continue;
            }
            if t.status == TaskStatus::Submitted || t.status == TaskStatus::Working {
                return true;
            }
        }
        false
    }
}
