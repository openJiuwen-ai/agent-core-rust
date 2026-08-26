//! Mirrors Java `TaskExecutePipeline` — the per-task execute path: timeout
//! wrapper, checkpoint pre/post-run, executor resolution + binding, chunk
//! dispatch through the lifecycle publisher, and failure handling with the
//! background-completion failure notification through the *real* async-task
//! result sink.
//!
//! # Sink is now `Some` (not collapsed)
//!
//! The old single-file `DuplexTaskScheduler` collapsed the Java
//! `abilityManager instanceof AbilityManager` guard to `sink=None` (no-op),
//! claiming core `AbilityManager` does not impl `McpAsyncTaskResultSinkSource`.
//! That is outdated: `DuplexAbilityManager` impls both
//! [`AbilityManager`](crate::duplexagent::ability_manager::AbilityManager) and
//! `McpAsyncTaskResultSinkSource`, and the sink is installed on the agent-side
//! instance. The controller now shares the same `Arc<DuplexAbilityManager>`
//! with the scheduler, so this pipeline resolves the sink and hands it to
//! `BackgroundDelegationResultPublisher::publish_failure` — the Java
//! `publishFailure(manager.getMcpAsyncTaskResultSink(), …)` call translates
//! verbatim.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::RwLock;

use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::{ControllerOutputChunk, ControllerOutputPayload};
use crate::controller::task::{Task, TaskFilter, TaskStatus};
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_parallel_support as parallel_support;
use crate::duplexagent::delegation::background_delegation_result_publisher::BackgroundDelegationResultPublisher;
use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
use crate::duplexagent::scheduler::background_completion_pin_policy::{
    BackgroundCompletionPinPolicy, RunningTasksMap,
};
use crate::duplexagent::scheduler::duplex_task_executor::{
    DuplexTaskExecutor, DuplexTaskExecutorRegistry,
};
use crate::duplexagent::scheduler::task_lifecycle_publisher::TaskLifecyclePublisher;
use crate::duplexagent::schema::background_completion::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::deferred_a2a_handoff_settle as deferred_a2a_settle;
use crate::duplexagent::schema::keys::InFlightDelegationKeys;
use crate::session::agent_session::TaskScopedAgentSessionApi;

/// Mirrors the Java `TaskExecutePipeline` — owns the execute path only.
pub struct TaskExecutePipeline {
    config: Arc<RwLock<DuplexControllerConfig>>,
    task_manager: Arc<AsyncTaskManager>,
    executor_registry: Arc<DuplexTaskExecutorRegistry>,
    /// Shared with the controller-side agent instance: the async-task result
    /// sink lives here (Java `abilityManager`).
    ability_manager: Arc<DuplexAbilityManager>,
    lifecycle_publisher: Arc<TaskLifecyclePublisher>,
    /// Shared running-task map (Java `runningTasks`) — pipeline removes the
    /// entry in its finally block, so it holds the map directly instead of
    /// going through scheduler callbacks.
    running_tasks: RunningTasksMap,
    pin_policy: Arc<BackgroundCompletionPinPolicy>,
}

impl TaskExecutePipeline {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: Arc<RwLock<DuplexControllerConfig>>,
        task_manager: Arc<AsyncTaskManager>,
        executor_registry: Arc<DuplexTaskExecutorRegistry>,
        ability_manager: Arc<DuplexAbilityManager>,
        lifecycle_publisher: Arc<TaskLifecyclePublisher>,
        running_tasks: RunningTasksMap,
        pin_policy: Arc<BackgroundCompletionPinPolicy>,
    ) -> Self {
        Self {
            config,
            task_manager,
            executor_registry,
            ability_manager,
            lifecycle_publisher,
            running_tasks,
            pin_policy,
        }
    }

    /// Mirrors Java `executeTaskWrapper(taskId, session)`: runs
    /// [`Self::execute_task`] under an optional `task_timeout` watchdog
    /// (java: ScheduledExecutorService that interrupts the thread; rust:
    /// `tokio::time::timeout` races + drops the future on elapsed), maps any
    /// failure to [`Self::handle_task_execution_failure`], then ALWAYS runs
    /// the finally cleanup (remove from `runningTasks`, release the background
    /// pin, ensure the session completion signal).
    pub async fn execute_wrapper(&self, task_id: &str, session: Arc<TaskScopedAgentSessionApi>) {
        let timeout_opt = self.config.read().await.base.task_timeout;
        let exec_result: Result<(), String> = match timeout_opt {
            Some(secs) if secs > 0.0 => {
                match tokio::time::timeout(
                    Duration::from_secs_f64(secs),
                    self.execute_task(task_id, Arc::clone(&session)),
                )
                .await
                {
                    Ok(inner) => inner,
                    Err(_elapsed) => Err(format!("Task timeout after {} seconds", secs)),
                }
            }
            _ => self.execute_task(task_id, Arc::clone(&session)).await,
        };
        if let Err(msg) = &exec_result {
            log::error!("Task {} execution failed: {}", task_id, msg);
            self.handle_task_execution_failure(task_id, &session, msg.as_str())
                .await;
        }
        // finally: cleanup always runs (success or failure).
        self.running_tasks.lock().await.remove(task_id);
        self.pin_policy.release_if_needed(task_id, &session).await;
        self.lifecycle_publisher
            .ensure_session_completion_signal(session.session_id())
            .await;
    }

    /// Mirrors Java `executeTask(taskId, session)`: set the current task,
    /// run the body, clear the current task (finally).
    async fn execute_task(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<(), String> {
        parallel_support::set_current_task(session.as_ref(), task_id);
        let result = self.execute_body(task_id, Arc::clone(&session)).await;
        parallel_support::clear_current_task(session.as_ref());
        result
    }

    /// Mirrors Java `executeTaskBody(taskId, session)`: fetch the task (error
    /// if absent), and for a background checkpoint round `resetRunState` +
    /// `preRun(Map.of())` before the body, `postRunBackgroundCheckpoint` after.
    async fn execute_body(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
    ) -> Result<(), String> {
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .map_err(|e| format!("Task lookup failed for {task_id}: {e}"))?;
        let task = tasks
            .into_iter()
            .next()
            .ok_or_else(|| format!("task {} not found", task_id))?;
        log::info!("Executing task {} (type: {})", task_id, task.task_type);
        let checkpoint_round = BackgroundCompletionPinPolicy::is_background_checkpoint_round(&task);
        if checkpoint_round {
            session.get_inner().reset_run_state();
            let empty = serde_json::Value::Object(serde_json::Map::new());
            let _ = session.get_inner().pre_run(Some(&empty)).await;
        }
        let result = self
            .execute_body_core(task_id, Arc::clone(&session), &task)
            .await;
        if checkpoint_round {
            self.post_run_background_checkpoint(session.as_ref()).await;
        }
        result
    }

    /// Mirrors Java `executeBodyCore(taskId, session, task)`: resolve the
    /// pre-built executor, stamp it on the running entry, mark WORKING, run
    /// `execute_ability`, and for each chunk stamp the task id + dispatch —
    /// terminal chunks go through the lifecycle publisher (status, publish,
    /// stream, then break), processing chunks stream + continue.
    /// `execute_ability` errors propagate to [`Self::execute_wrapper`].
    async fn execute_body_core(
        &self,
        task_id: &str,
        session: Arc<TaskScopedAgentSessionApi>,
        task: &Task,
    ) -> Result<(), String> {
        let executor = self
            .executor_registry
            .get_executor(&task.task_type)
            .await
            .ok_or_else(|| format!("No executor registered for task type: {}", task.task_type))?;
        {
            let mut rt = self.running_tasks.lock().await;
            if let Some(entry) = rt.get_mut(task_id) {
                entry.executor = Some(Arc::clone(&executor));
            }
        }
        self.task_manager
            .update_task_status(task_id, TaskStatus::Working, None)
            .await;
        // Pass the same TaskScoped session (Java `executeAbility(taskId, session)`);
        // do NOT strip to get_inner() — OUTPUT writes must route by current_task_id.
        let chunks = executor
            .execute_ability(task_id, Arc::clone(&session))
            .await?;
        for mut chunk in chunks {
            parallel_support::stamp_task_id(&mut chunk, task_id);
            if self
                .lifecycle_publisher
                .handle_terminal_chunk_if_present(task_id, session.as_ref(), &chunk)
                .await
            {
                break;
            }
            // "processing" -> stream + continue.
            let _ = self
                .lifecycle_publisher
                .write_stream(session.as_ref(), task_id, &chunk)
                .await;
        }
        Ok(())
    }

    /// Mirrors Java `postRunBackgroundCheckpoint(session)`: the emitter-close
    /// half of `session.postRun()` (the snapshot save happens inside
    /// `ReactLoop.run`'s finally — the scheduler layer cannot construct a
    /// `snapshot_builder`). `StreamEmitter::close` is CAS-idempotent, so
    /// running after ReactLoop's save is safe.
    async fn post_run_background_checkpoint(&self, session: &TaskScopedAgentSessionApi) {
        session
            .get_inner()
            .get_inner()
            .stream_writer_manager()
            .get_stream_emitter()
            .close()
            .await;
    }

    /// Mirrors Java `handleTaskExecutionFailure(taskId, session, errorMessage)`:
    /// mark the task FAILED, write+publish a `task_failed` chunk, then notify
    /// background-completion failure.
    pub(crate) async fn handle_task_execution_failure(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
        error_message: &str,
    ) {
        self.task_manager
            .update_task_status(task_id, TaskStatus::Failed, Some(error_message))
            .await;
        let mut failed_chunk =
            ControllerOutputChunk::new(0, ControllerOutputPayload::task_failed(error_message))
                .with_last_chunk();
        parallel_support::stamp_task_id(&mut failed_chunk, task_id);
        let _ = self
            .lifecycle_publisher
            .write_stream(session, task_id, &failed_chunk)
            .await;
        self.lifecycle_publisher
            .publish_task_event_safely(task_id, session, &failed_chunk)
            .await;
        self.notify_background_completion_failure(task_id, session, error_message)
            .await;
    }

    /// Mirrors Java `notifyBackgroundCompletionFailure(taskId, session,
    /// errorMessage)`: for a background-completion task, fail the deferred A2A
    /// handoff settle slot (if any) and publish a failure through the real
    /// async-task result sink resolved from the shared ability manager.
    pub(crate) async fn notify_background_completion_failure(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
        error_message: &str,
    ) {
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        let Some(task) = tasks.into_iter().next() else {
            return;
        };
        if !BackgroundDelegationCompletionPayload::is_background_completion_task(&task) {
            return;
        }
        let a2a_task_id = task
            .metadata
            .as_ref()
            .and_then(|m| m.as_object())
            .and_then(|o| o.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID))
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        if let Some(a2a) = a2a_task_id {
            // Java passes `new IllegalStateException(errorMessage != null ?
            // errorMessage : "U*d failed")`; rust `&str` is never null so the
            // "U*d failed" fallback is dead here — pass the message through.
            deferred_a2a_settle::fail(a2a, Some(error_message));
        }
        // Java: `if (!(abilityManager instanceof AbilityManager manager)) return;`
        // `backgroundDelegationResultPublisher.publishFailure(manager.getMcpAsyncTaskResultSink(),
        // session.getSession(), task, new IllegalStateException(errorMessage));`
        // DuplexAbilityManager statically impls both traits, so the instanceof
        // collapses; the sink is real now (installed on the shared agent-side
        // instance by `set_mcp_async_task_result_sink_shared`).
        let sink = self.ability_manager.get_mcp_async_task_result_sink();
        BackgroundDelegationResultPublisher::publish_failure(
            sink.as_deref(),
            session.get_inner(),
            &task,
            Some(error_message),
        );
    }
}
