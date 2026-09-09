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

use tokio::sync::{Mutex, RwLock};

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
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::deferred_a2a_handoff_settle as deferred_a2a_settle;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::context_engine::engine::ContextEngine;
use crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy;
use crate::foundation::llm::message::BaseMessage;
use crate::session::agent_session::TaskScopedAgentSessionApi;
use crate::session::checkpointer::SessionSnapshot;

/// Mirrors the Java `TaskExecutePipeline` — owns the execute path only.
pub struct TaskExecutePipeline {
    config: Arc<RwLock<DuplexControllerConfig>>,
    task_manager: Arc<AsyncTaskManager>,
    executor_registry: Arc<DuplexTaskExecutorRegistry>,
    /// Shared with the controller-side agent instance: the async-task result
    /// sink lives here (Java `abilityManager`).
    ability_manager: Arc<DuplexAbilityManager>,
    /// Shared with the react loop so a background checkpoint round can persist
    /// its message snapshot (Java passes `contextEngine` into the scheduler and
    /// the pipeline's `postRunBackgroundCheckpoint` runs `session.postRun()`,
    /// whose checkpointer saves the session's messages; rust threads the same
    /// engine here because the `snapshot_builder` closure must capture the
    /// messages, which live in the engine, not on the session).
    context_engine: Arc<Mutex<ContextEngine>>,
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
        context_engine: Arc<Mutex<ContextEngine>>,
        lifecycle_publisher: Arc<TaskLifecyclePublisher>,
        running_tasks: RunningTasksMap,
        pin_policy: Arc<BackgroundCompletionPinPolicy>,
    ) -> Self {
        Self {
            config,
            task_manager,
            executor_registry,
            ability_manager,
            context_engine,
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
            // Java checks `cfg.getTaskTimeout() != null` — ANY value arms the
            // watchdog; a zero/negative delay fires it immediately (java
            // `schedule(..., 0/negative ms)` runs at once).
            Some(secs) => {
                let dur = if secs > 0.0 {
                    Duration::from_secs_f64(secs)
                } else {
                    Duration::ZERO
                };
                match tokio::time::timeout(dur, self.execute_task(task_id, Arc::clone(&session)))
                    .await
                {
                    Ok(inner) => inner,
                    Err(_elapsed) => {
                        // Java watchdog log.
                        log::error!("Task {} timed out after {} seconds", task_id, secs);
                        Err(format!("Task timeout after {} seconds", secs))
                    }
                }
            }
            None => self.execute_task(task_id, Arc::clone(&session)).await,
        };
        if let Err(msg) = &exec_result {
            if msg.starts_with("Task timeout after") {
                // Java InterruptedException catch: "Task {} {}".
                log::error!("Task {} {}", task_id, msg);
            } else {
                log::error!("Task {} execution failed: {}", task_id, msg);
            }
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
        let task = match tasks.into_iter().next() {
            Some(t) => t,
            None => {
                // Java logs the not-found line before throwing the buildError.
                log::error!("Task {} not found", task_id);
                return Err(format!("task {} not found", task_id));
            }
        };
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
            self.post_run_background_checkpoint(task_id, session.as_ref())
                .await;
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

    /// Mirrors Java `postRunBackgroundCheckpoint(session)` — the three-branch
    /// checkpoint that runs after a background-completion round:
    /// (1) `TaskScopedAgentSessionApi` → full `postRun()` (mark POST_DONE +
    ///     refs>0 defer close+checkpoint; refs==0 close+checkpoint);
    /// (2) plain session + `isParallelSessionQueriesEnabled` + refs>0 → skip
    ///     the emitter-close, persist the checkpoint only;
    /// (3) otherwise → `postRun()`.
    ///
    /// Rust sessions are always task-scoped (Phase 2 collapsed the plain-session
    /// model — see `DuplexTaskScheduler` module doc), so branch (2) is a type
    /// dead branch; branches (1)/(3) both resolve to
    /// [`TaskScopedAgentSessionApi::post_run`], which drives mark-POST_DONE,
    /// the refs-aware emitter close, and the checkpointer save exactly like
    /// Java's TaskScoped `postRun()` (Java branch (3) is plain (`AgentSessionApi.
    /// postRun`), the rust type model folds it into the task-scoped entry).
    ///
    /// The `snapshot_builder` captures the session's live messages from the
    /// shared [`ContextEngine`]: the foreground shared buffer
    /// (`contexts[session_id]`) plus this task's isolated background buffer
    /// (`contexts[background-{taskId}]`). Java's
    /// `ContextEngine.saveContexts(session, null)` saves every context whose
    /// `sessionId()` matches the session — including the background buffers;
    /// the react loop's finally saves only the single `session_id` key, so
    /// without this aggregation background-round messages would never reach the
    /// checkpointer (the "无完整 checkpoint 链" gap). Built under the engine
    /// lock once, then handed to `post_run` as the sync closure it requires.
    ///
    /// Rust's bg `ModelContext` keeps the bg id as its `session_id` (a single
    /// key namespace), so the bg buffer is addressed explicitly by `task_id`
    /// (`BACKGROUND_CONTEXT_PREFIX` + task id) rather than by matching a real
    /// session id — that mapping is only known to the scheduler.
    async fn post_run_background_checkpoint(
        &self,
        task_id: &str,
        session: &TaskScopedAgentSessionApi,
    ) {
        let session_id = session.session_id().to_string();
        let bg_key = BackgroundCompletionPolicy::resolve_background_context_id(task_id);
        let snapshot = {
            let ce = self.context_engine.lock().await;
            let mut messages: Vec<BaseMessage> = Vec::new();
            if let Some(fg) = ce.get_context(&session_id) {
                messages.extend_from_slice(fg.get_messages());
            }
            if bg_key != session_id {
                if let Some(bg) = ce.get_context(&bg_key) {
                    // Do not double-count when the foreground and background
                    // maps alias (defensive — distinct keys in practice).
                    let fg_texts: Vec<String> =
                        messages.iter().map(|m| m.content_str()).collect();
                    for m in bg.get_messages() {
                        if !fg_texts.contains(&m.content_str()) {
                            messages.push(m.clone());
                        }
                    }
                }
            }
            SessionSnapshot::from_messages(&messages)
        };
        let builder: Arc<dyn Fn() -> SessionSnapshot + Send + Sync> =
            Arc::new(move || snapshot.clone());
        if let Err(e) = session.post_run(builder).await {
            log::error!(
                "post_run (background checkpoint) failed sessionId={}: {}",
                session_id,
                e
            );
        }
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
        // Java `String.valueOf(a2aTaskId).isBlank()` then passes the RAW
        // stringified value (`String.valueOf`) — non-string values stringify
        // and the value is NOT trimmed.
        let a2a_task_id = task
            .metadata
            .as_ref()
            .and_then(|m| m.as_object())
            .and_then(|o| o.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID))
            .and_then(|v| match v {
                serde_json::Value::String(s) => Some(s.clone()),
                serde_json::Value::Null => None,
                other => Some(other.to_string()),
            })
            .filter(|s| !s.trim().is_empty());
        if let Some(a2a) = a2a_task_id {
            // Java passes `new IllegalStateException(errorMessage != null ?
            // errorMessage : "U*d failed")`; rust `&str` is never null so the
            // "U*d failed" fallback is dead here — pass the message through.
            deferred_a2a_settle::fail(&a2a, Some(error_message));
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
