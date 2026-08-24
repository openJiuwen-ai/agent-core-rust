use futures::StreamExt;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;

use crate::context_engine::engine::ContextEngine;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_queue::EventQueue;
use crate::controller::modules::task_executor::{
    TaskExecutor, TaskExecutorDependencies, TaskExecutorRegistry,
};
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::data_frame::DataFrame;
use crate::controller::schema::event::{
    ControllerEvent, TaskCompletionEvent, TaskFailedEvent, TaskInteractionEvent,
};
use crate::controller::task::{TaskFilter, TaskStatus};
use crate::session::session::Session;
use crate::single_agent::ability::BaseAbilityManager;
use crate::single_agent::agent_card::AgentCard;

/// TaskScheduler — background schedule loop with concurrent task execution.
///
/// Scans TaskManager for SUBMITTED tasks, creates TaskExecutor instances,
/// executes tasks concurrently, streams output, and sends completion signals.
pub struct TaskScheduler {
    config: Arc<Mutex<ControllerConfig>>,
    task_manager: Arc<AsyncTaskManager>,
    task_executor_registry: Arc<Mutex<TaskExecutorRegistry>>,
    sessions: Arc<Mutex<HashMap<String, Arc<Mutex<Session>>>>>,
    running_tasks: Arc<Mutex<HashMap<String, RunningTaskEntry>>>,
    running: Arc<Mutex<bool>>,
    scheduler_task: Arc<Mutex<Option<JoinHandle<()>>>>,
    submit_notify: Arc<Notify>,
    // Components injected into each TaskExecutor via TaskExecutorDependencies.
    ability_manager: Arc<Mutex<BaseAbilityManager>>,
    context_engine: Arc<Mutex<ContextEngine>>,
    event_queue: Arc<EventQueue>,
    card: AgentCard,
}

/// Tracks a running task's executor + spawn handle (mirrors java
/// `RunningTaskEntry { executor, taskThread }`). The executor is resolved
/// after the task is spawned (initially `None`, set once the scheduler
/// resolves the executor for the task type), so pause/cancel can negotiate
/// with it via `can_pause`/`pause` / `can_cancel`/`cancel` before aborting
/// the handle.
struct RunningTaskEntry {
    executor: Option<Arc<dyn TaskExecutor>>,
    handle: JoinHandle<()>,
}

impl RunningTaskEntry {
    fn new(handle: JoinHandle<()>) -> Self {
        Self {
            executor: None,
            handle,
        }
    }
}

impl TaskScheduler {
    pub fn new(
        card: AgentCard,
        config: ControllerConfig,
        task_manager: Arc<AsyncTaskManager>,
        ability_manager: Arc<Mutex<BaseAbilityManager>>,
        context_engine: Arc<Mutex<ContextEngine>>,
        event_queue: Arc<EventQueue>,
    ) -> Self {
        Self {
            config: Arc::new(Mutex::new(config)),
            task_manager,
            task_executor_registry: Arc::new(Mutex::new(TaskExecutorRegistry::new())),
            sessions: Arc::new(Mutex::new(HashMap::new())),
            running_tasks: Arc::new(Mutex::new(HashMap::new())),
            running: Arc::new(Mutex::new(false)),
            scheduler_task: Arc::new(Mutex::new(None)),
            submit_notify: Arc::new(Notify::new()),
            ability_manager,
            context_engine,
            event_queue,
            card,
        }
    }

    /// Provide a reference to the submit notify for TaskManager callback wiring.
    pub fn submit_notify(&self) -> Arc<Notify> {
        self.submit_notify.clone()
    }

    pub fn task_executor_registry(&self) -> &Arc<Mutex<TaskExecutorRegistry>> {
        &self.task_executor_registry
    }

    /// Register a session for task execution.
    pub async fn register_session(&self, session_id: &str, session: Session) {
        let mut sessions = self.sessions.lock().await;
        sessions.insert(session_id.to_string(), Arc::new(Mutex::new(session)));
    }

    /// Remove a session, returning the owned session arc (so callers can flush
    /// per-session state before dropping it). `None` if the session wasn't
    /// registered.
    pub async fn remove_session(&self, session_id: &str) -> Option<Arc<Mutex<Session>>> {
        let mut sessions = self.sessions.lock().await;
        sessions.remove(session_id)
    }

    /// Wake up the scheduler when a new SUBMITTED task arrives.
    pub fn notify_task_submitted(&self) {
        self.submit_notify.notify_one();
    }

    /// Start the background schedule loop.
    pub async fn start(&self) {
        let mut running = self.running.lock().await;
        if *running {
            return;
        }
        *running = true;

        let config = self.config.clone();
        let task_manager = self.task_manager.clone();
        let task_executor_registry = self.task_executor_registry.clone();
        let sessions = self.sessions.clone();
        let running_tasks = self.running_tasks.clone();
        let running_flag = self.running.clone();
        let submit_notify = self.submit_notify.clone();
        let ability_manager = self.ability_manager.clone();
        let context_engine = self.context_engine.clone();
        let event_queue = self.event_queue.clone();
        let card = self.card.clone();

        let task = tokio::spawn(async move {
            log::info!("TaskScheduler schedule loop started");

            while *running_flag.lock().await {
                // 1. Get submitted tasks
                let submitted = task_manager
                    .get_task(&TaskFilter::by_status(TaskStatus::Submitted))
                    .await
                    .unwrap_or_default();

                // 2. Launch each submitted task that isn't already running,
                //    respecting max_concurrent_tasks.
                for task in &submitted {
                    log::info!(
                        "scheduler: picked submitted task {} (type={}, session={})",
                        task.task_id,
                        task.task_type,
                        task.session_id
                    );
                    // Concurrency cap + dedup check (locks held briefly).
                    {
                        let rt = running_tasks.lock().await;
                        let cfg = config.lock().await;
                        if cfg.max_concurrent_tasks > 0
                            && rt.len() >= cfg.max_concurrent_tasks as usize
                        {
                            break;
                        }
                        if rt.contains_key(&task.task_id) {
                            continue;
                        }
                    }

                    // Resolve the executor for this task type.
                    let deps = TaskExecutorDependencies {
                        config: config.lock().await.clone(),
                        ability_manager: ability_manager.clone(),
                        context_engine: context_engine.clone(),
                        task_manager: task_manager.clone(),
                        event_queue: event_queue.clone(),
                    };
                    let executor = {
                        let registry = task_executor_registry.lock().await;
                        registry.get_task_executor(&task.task_type, deps)
                    };
                    let executor = match executor {
                        Ok(e) => {
                            log::info!("scheduler: executor resolved for type {}", task.task_type);
                            // Registry returns Box<dyn TaskExecutor>; promote to Arc so
                            // the entry + spawn closure can share it (needed for
                            // pause/cancel executor negotiation via RunningTaskEntry).
                            Arc::from(e) as Arc<dyn TaskExecutor>
                        }
                        Err(e) => {
                            log::warn!(
                                "Task {} ({}) failed: no executor registered ({}); marking failed",
                                task.task_id,
                                task.task_type,
                                e.message()
                            );
                            task_manager
                                .update_task_status(
                                    &task.task_id,
                                    TaskStatus::Failed,
                                    Some(e.message()),
                                )
                                .await;
                            maybe_send_completion_signal(
                                config.clone(),
                                task_manager.clone(),
                                sessions.clone(),
                                &task.session_id,
                            )
                            .await;
                            continue;
                        }
                    };

                    // Resolve the session for this task's session_id.
                    let session_arc = sessions.lock().await.get(&task.session_id).cloned();
                    let session_arc =
                        match session_arc {
                            Some(s) => {
                                log::info!("scheduler: session found for {}", task.session_id);
                                s
                            }
                            None => {
                                log::warn!(
                                "Task {} ({}) failed: session {} not registered; marking failed",
                                task.task_id, task.task_type, task.session_id
                            );
                                task_manager
                                    .update_task_status(
                                        &task.task_id,
                                        TaskStatus::Failed,
                                        Some("session not registered"),
                                    )
                                    .await;
                                maybe_send_completion_signal(
                                    config.clone(),
                                    task_manager.clone(),
                                    sessions.clone(),
                                    &task.session_id,
                                )
                                .await;
                                continue;
                            }
                        };

                    // Mark Working and spawn the execution.
                    task_manager
                        .update_task_status(&task.task_id, TaskStatus::Working, None)
                        .await;
                    log::info!("scheduler: spawning executor for task {}", task.task_id);

                    let task_id = task.task_id.clone();
                    let session_id = task.session_id.clone();
                    let tm_exec = task_manager.clone();
                    let tm_outer = task_manager.clone();
                    let cfg_for_completion = config.clone();
                    let tm_for_completion = task_manager.clone();
                    let sessions_for_completion = sessions.clone();
                    let eq_clone = event_queue.clone();
                    let card_clone = card.clone();
                    let running_tasks_clone = running_tasks.clone();
                    let executor_for_entry = executor.clone();

                    let handle = tokio::spawn(async move {
                        // Drive the executor stream. Each chunk is written to the
                        // session stream; terminal payload types
                        // (task_completion / task_interaction / task_failed)
                        // update the task status and publish a task event, then
                        // break (mirrors java executeTask).
                        let execute_future = async {
                            let mut session = session_arc.lock().await;
                            let mut chunk_stream =
                                executor.execute_ability(&task_id, &mut session).await;
                            let mut terminal = false;
                            while let Some(chunk) = chunk_stream.next().await {
                                let _ = session.write_stream(chunk.to_output_schema()).await;
                                let payload_type = chunk.controller_payload.type_.as_str();
                                match payload_type {
                                    "task_completion" => {
                                        log::info!("Task {} completed", task_id);
                                        tm_exec
                                            .update_task_status(
                                                &task_id,
                                                TaskStatus::Completed,
                                                None,
                                            )
                                            .await;
                                        publish_task_event(
                                            eq_clone.clone(),
                                            card_clone.clone(),
                                            tm_exec.clone(),
                                            &task_id,
                                            &session_id,
                                            &chunk,
                                        )
                                        .await;
                                        terminal = true;
                                        break;
                                    }
                                    "task_interaction" => {
                                        log::info!("Task {} requires interaction", task_id);
                                        tm_exec
                                            .update_task_status(
                                                &task_id,
                                                TaskStatus::InputRequired,
                                                None,
                                            )
                                            .await;
                                        publish_task_event(
                                            eq_clone.clone(),
                                            card_clone.clone(),
                                            tm_exec.clone(),
                                            &task_id,
                                            &session_id,
                                            &chunk,
                                        )
                                        .await;
                                        terminal = true;
                                        break;
                                    }
                                    "task_failed" => {
                                        log::error!("Task {} failed", task_id);
                                        tm_exec
                                            .update_task_status(&task_id, TaskStatus::Failed, None)
                                            .await;
                                        publish_task_event(
                                            eq_clone.clone(),
                                            card_clone.clone(),
                                            tm_exec.clone(),
                                            &task_id,
                                            &session_id,
                                            &chunk,
                                        )
                                        .await;
                                        terminal = true;
                                        break;
                                    }
                                    _ => {} // "processing" -> continue
                                }
                            }
                            // Release the session lock before the completion
                            // check (which re-locks the sessions map + session).
                            drop(session);
                            terminal
                        };

                        // Wrap in a timeout watchdog if configured (mirrors java
                        // executeTaskWrapper). On timeout, mark FAILED + publish a
                        // task_failed event.
                        let timeout_secs = cfg_for_completion.lock().await.task_timeout;
                        let outcome = match timeout_secs {
                            Some(secs) if secs > 0.0 => {
                                match tokio::time::timeout(
                                    Duration::from_secs_f64(secs),
                                    execute_future,
                                )
                                .await
                                {
                                    Ok(terminal) => Ok(terminal),
                                    Err(_) => {
                                        let msg = format!("Task timeout after {} seconds", secs);
                                        log::error!("Task {} {}", task_id, msg);
                                        handle_task_execution_failure(
                                            eq_clone.clone(),
                                            card_clone.clone(),
                                            tm_outer.clone(),
                                            &task_id,
                                            &session_id,
                                            &msg,
                                        )
                                        .await;
                                        Err(())
                                    }
                                }
                            }
                            _ => Ok(execute_future.await),
                        };

                        // If the executor finished without emitting a terminal
                        // chunk, mark Completed (mirrors java's end-of-stream
                        // fallthrough).
                        if let Ok(false) = outcome {
                            tm_outer
                                .update_task_status(&task_id, TaskStatus::Completed, None)
                                .await;
                        }

                        // Remove from running_tasks (mirrors java
                        // executeTaskWrapper `finally { runningTasks.remove }`).
                        running_tasks_clone.lock().await.remove(&task_id);

                        // If this was the last active task for the session,
                        // emit the all_tasks_processed completion signal so
                        // Controller.stream unblocks.
                        maybe_send_completion_signal(
                            cfg_for_completion,
                            tm_for_completion,
                            sessions_for_completion,
                            &session_id,
                        )
                        .await;
                    });

                    let mut entry = RunningTaskEntry::new(handle);
                    entry.executor = Some(executor_for_entry);
                    running_tasks
                        .lock()
                        .await
                        .insert(task.task_id.clone(), entry);
                }

                // 3. Reap finished tasks so running_tasks doesn't grow unbounded.
                {
                    let mut rt = running_tasks.lock().await;
                    let done: Vec<String> = rt
                        .iter()
                        .filter(|(_, e)| e.handle.is_finished())
                        .map(|(k, _)| k.clone())
                        .collect();
                    for id in done {
                        rt.remove(&id);
                    }
                }

                // 4. Wait for notify or schedule interval timeout
                let cfg = config.lock().await;
                tokio::time::timeout(
                    tokio::time::Duration::from_secs_f64(cfg.schedule_interval),
                    submit_notify.notified(),
                )
                .await
                .ok();
            }

            log::info!("TaskScheduler schedule loop stopped");
        });

        let mut st = self.scheduler_task.lock().await;
        *st = Some(task);
    }

    /// Stop the scheduler and cancel all running tasks.
    pub async fn stop(&self) {
        let mut running = self.running.lock().await;
        *running = false;
        self.submit_notify.notify_one();

        // Cancel all running tasks
        let mut rt = self.running_tasks.lock().await;
        for (_, entry) in rt.drain() {
            entry.handle.abort();
        }

        // Cancel scheduler loop
        let mut st = self.scheduler_task.lock().await;
        if let Some(handle) = st.take() {
            handle.abort();
        }
    }

    /// Check if all tasks for a session are done and send completion signal.
    pub async fn ensure_session_completion_signal(&self, session_id: &str) {
        maybe_send_completion_signal(
            self.config.clone(),
            self.task_manager.clone(),
            self.sessions.clone(),
            session_id,
        )
        .await;
    }

    /// Pause a running task. Mirrors java `pauseTask`: look up the task + its
    /// session, negotiate with the executor (`canPause` -> `pause`), then abort
    /// the spawn handle and mark PAUSED. Returns `false` if the task isn't
    /// running or the executor refuses the pause.
    pub async fn pause_task(&self, task_id: &str) -> bool {
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        let task = match tasks.into_iter().next() {
            Some(t) => t,
            None => {
                log::warn!("pause_task: task {} not found in TaskManager", task_id);
                return false;
            }
        };

        if !self.sessions.lock().await.contains_key(&task.session_id) {
            log::warn!(
                "pause_task: session {} not found for task {}",
                task.session_id,
                task_id
            );
            return false;
        }

        // Negotiate with the executor (no session lock needed - can_pause
        // takes session_id, avoiding deadlock with the running spawn which
        // holds the session lock during execute_ability).
        let executor = {
            let rt = self.running_tasks.lock().await;
            rt.get(task_id).and_then(|e| e.executor.clone())
        };
        if let Some(executor) = executor {
            let check = executor.can_pause(task_id, &task.session_id).await;
            if !check.can_pause {
                log::warn!(
                    "pause_task: task {} cannot be paused, reason: {}",
                    task_id,
                    check.reason
                );
                return false;
            }
            executor.pause(task_id, &task.session_id).await;
        }

        // Abort the spawn handle (mirrors java interrupting the task thread).
        let removed = {
            let mut rt = self.running_tasks.lock().await;
            rt.remove(task_id)
        };
        if let Some(entry) = removed {
            entry.handle.abort();
        } else {
            log::warn!("pause_task: task {} was already removed", task_id);
            return false;
        }

        self.task_manager
            .update_task_status(task_id, TaskStatus::Paused, None)
            .await;
        log::info!("pause_task: task {} paused successfully", task_id);
        true
    }

    /// Cancel a task (submitted or running). Mirrors java `cancelTask`:
    /// submitted tasks are marked CANCELED directly; running tasks negotiate
    /// with the executor (`canCancel` -> `cancel`), then abort the handle and
    /// mark CANCELED. Terminal tasks are a no-op success.
    pub async fn cancel_task(&self, task_id: &str) -> bool {
        let tasks = self
            .task_manager
            .get_task(&TaskFilter::by_task_id(task_id))
            .await
            .unwrap_or_default();
        let task = match tasks.into_iter().next() {
            Some(t) => t,
            None => {
                log::warn!("cancel_task: task {} not found in TaskManager", task_id);
                return false;
            }
        };

        if task.status == TaskStatus::Submitted {
            self.task_manager
                .update_task_status(task_id, TaskStatus::Canceled, None)
                .await;
            return true;
        }
        if task.status.is_terminal() {
            return true;
        }

        if !self.sessions.lock().await.contains_key(&task.session_id) {
            log::warn!(
                "cancel_task: session {} not found for task {}",
                task.session_id,
                task_id
            );
            return false;
        }

        // Negotiate with the executor.
        let executor = {
            let rt = self.running_tasks.lock().await;
            rt.get(task_id).and_then(|e| e.executor.clone())
        };
        if let Some(executor) = executor {
            let check = executor.can_cancel(task_id, &task.session_id).await;
            if !check.can_cancel {
                log::warn!(
                    "cancel_task: task {} cannot be cancelled: {}",
                    task_id,
                    check.reason
                );
                return false;
            }
            executor.cancel(task_id, &task.session_id).await;
        }

        let removed = {
            let mut rt = self.running_tasks.lock().await;
            rt.remove(task_id)
        };
        if let Some(entry) = removed {
            entry.handle.abort();
        } else {
            log::warn!("cancel_task: task {} was already removed", task_id);
            return false;
        }

        self.task_manager
            .update_task_status(task_id, TaskStatus::Canceled, None)
            .await;
        log::info!("cancel_task: task {} cancelled successfully", task_id);
        true
    }

    /// Write an [`OutputSchema`] chunk to a registered session's stream
    /// (mirrors java `AgentSessionApi.writeStream`). Used by event handlers
    /// that need to push data to the session without holding the session
    /// directly. Returns `Err` if the session is not registered.
    pub async fn write_stream(
        &self,
        session_id: &str,
        schema: crate::session::stream::OutputSchema,
    ) -> Result<(), String> {
        let session_arc = self.sessions.lock().await.get(session_id).cloned();
        match session_arc {
            Some(session_arc) => {
                let session = session_arc.lock().await;
                session.write_stream(schema).await
            }
            None => Err(format!("session {} not found", session_id)),
        }
    }

    /// Mirrors java `getConfig`.
    pub async fn get_config(&self) -> ControllerConfig {
        self.config.lock().await.clone()
    }

    /// Mirrors java `setConfig` - updates the config snapshot used by the
    /// scheduler loop and newly-spawned executors. Already-running tasks
    /// keep their resolved executor/config (java has the same behavior).
    pub async fn set_config(&self, config: ControllerConfig) {
        *self.config.lock().await = config;
    }

    /// Mirrors java `getSessions` - returns the registered session ids.
    pub async fn get_sessions(&self) -> Vec<String> {
        self.sessions.lock().await.keys().cloned().collect()
    }

    /// Mirrors java `getTaskManager`.
    pub fn task_manager(&self) -> Arc<AsyncTaskManager> {
        self.task_manager.clone()
    }

    /// The controller card id (used as the event-queue agent id when
    /// publishing task events, mirroring java `card.getId()`).
    pub fn card_id(&self) -> &str {
        self.card.id()
    }
}

/// Emit the `all_tasks_processed` completion signal for a session if (and only
/// if) every task for that session is in a non-active status.
///
/// Free function (not a method) so it can be invoked from the scheduler's
/// background execution tasks, which only hold clones of the scheduler's Arc
/// fields - not a `&self` reference. The method
/// [`TaskScheduler::ensure_session_completion_signal`] delegates here.
///
/// `tasks.is_empty() => all_done` mirrors the original behavior: a session with
/// no tasks is considered complete (this path is short-circuited in
/// `Controller.stream` by submitting the default task *before* the first
/// completion check, so an active session always has at least one active task
/// until execution finishes).
async fn maybe_send_completion_signal(
    config: Arc<Mutex<ControllerConfig>>,
    task_manager: Arc<AsyncTaskManager>,
    sessions: Arc<Mutex<HashMap<String, Arc<Mutex<Session>>>>>,
    session_id: &str,
) {
    if config.lock().await.suppress_completion_signal {
        return;
    }

    let all_done = {
        let tasks = task_manager
            .get_task(&TaskFilter::by_session_id(session_id))
            .await
            .unwrap_or_default();
        tasks.is_empty() || !tasks.iter().any(|t| t.status.is_active())
    };
    if !all_done {
        return;
    }

    // Clone the session arc out before locking it, so we never hold the
    // sessions-map lock while awaiting the per-session lock (avoids lock-order
    // deadlock with other paths that lock a session then touch the map).
    let session_arc = sessions.lock().await.get(session_id).cloned();
    if let Some(session_arc) = session_arc {
        let session = session_arc.lock().await;
        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::all_tasks_processed(
                "All tasks have been successfully processed",
            ),
        )
        .with_last_chunk();
        let _ = session.write_stream(chunk.to_output_schema()).await;
        log::info!("Completion signal sent for session {}", session_id);
    }
}

/// Build a task event from a terminal [`ControllerOutputChunk`] and publish it
/// to the event queue (mirrors java `publishTaskEvent`). The chunk's payload
/// type determines the event variant: `task_completion` ->
/// [`TaskCompletionEvent`], `task_interaction` -> [`TaskInteractionEvent`],
/// `task_failed` -> [`TaskFailedEvent`] (carrying the error message from the
/// first text data frame). The originating task is fetched from the
/// [`AsyncTaskManager`] and attached to the event.
///
/// Free function so it can be called from the scheduler's background spawn
/// (which holds clones of the scheduler's Arc fields, not `&self`).
async fn publish_task_event(
    event_queue: Arc<EventQueue>,
    card: AgentCard,
    task_manager: Arc<AsyncTaskManager>,
    task_id: &str,
    session_id: &str,
    chunk: &ControllerOutputChunk,
) {
    let payload_type = chunk.controller_payload.type_.as_str();
    if payload_type.is_empty() {
        log::error!(
            "publish_task_event: invalid chunk for task {}: missing payload type",
            task_id
        );
        return;
    }

    let task = match task_manager
        .get_task(&TaskFilter::by_task_id(task_id))
        .await
        .unwrap_or_default()
        .into_iter()
        .next()
    {
        Some(t) => t,
        None => {
            log::error!(
                "publish_task_event: task {} not found in TaskManager",
                task_id
            );
            return;
        }
    };

    let payload_data: Vec<DataFrame> = chunk.controller_payload.data.clone();
    let payload_metadata = chunk.controller_payload.metadata.clone();

    let event: ControllerEvent = match payload_type {
        "task_completion" => {
            let mut ev = TaskCompletionEvent::new(payload_data).with_task(task);
            ev.base.metadata = payload_metadata;
            ControllerEvent::TaskCompletion(ev)
        }
        "task_interaction" => {
            let mut ev = TaskInteractionEvent::new(payload_data).with_task(task);
            ev.base.metadata = payload_metadata;
            ControllerEvent::TaskInteraction(ev)
        }
        "task_failed" => {
            let error_msg = payload_data
                .first()
                .and_then(|df| df.as_text())
                .unwrap_or("Unknown error")
                .to_string();
            let mut task = task;
            task.error_message = Some(error_msg.clone());
            let ev = TaskFailedEvent::new(&error_msg).with_task(task);
            ControllerEvent::TaskFailed(ev)
        }
        other => {
            log::error!("publish_task_event: unsupported payload type: {}", other);
            return;
        }
    };

    if let Err(e) = event_queue
        .publish_event(card.id(), session_id, event)
        .await
    {
        log::error!(
            "publish_task_event: publish {} for task {} failed: {}",
            payload_type,
            task_id,
            e.message()
        );
    } else {
        log::info!(
            "publish_task_event: published {} for task {}",
            payload_type,
            task_id
        );
    }
}

/// Mark a task FAILED and publish a `task_failed` event for it (mirrors java
/// `handleTaskExecutionFailure`). Used by the timeout watchdog and unexpected
/// execution failures.
async fn handle_task_execution_failure(
    event_queue: Arc<EventQueue>,
    card: AgentCard,
    task_manager: Arc<AsyncTaskManager>,
    task_id: &str,
    session_id: &str,
    error_msg: &str,
) {
    task_manager
        .update_task_status(task_id, TaskStatus::Failed, Some(error_msg))
        .await;
    let failed_chunk =
        ControllerOutputChunk::new(0, ControllerOutputPayload::task_failed(error_msg));
    publish_task_event(
        event_queue,
        card,
        task_manager,
        task_id,
        session_id,
        &failed_chunk,
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context_engine_config::ContextEngineConfig;

    /// Build a TaskScheduler with throwaway ability/context/event-queue
    /// components (the execution path needs them, but these tests don't drive
    /// real executors).
    fn make_scheduler(
        config: ControllerConfig,
        task_manager: Arc<AsyncTaskManager>,
    ) -> TaskScheduler {
        let ability_manager = Arc::new(Mutex::new(BaseAbilityManager::new()));
        let context_engine = Arc::new(Mutex::new(ContextEngine::new(
            ContextEngineConfig::default(),
        )));
        let event_queue = Arc::new(EventQueue::new(config.clone()));
        let card = AgentCard::new("sched-test", "TaskScheduler", "test scheduler");
        TaskScheduler::new(
            card,
            config,
            task_manager,
            ability_manager,
            context_engine,
            event_queue,
        )
    }

    #[tokio::test]
    async fn scheduler_start_stop() {
        let config = ControllerConfig::default();
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));

        let scheduler = make_scheduler(config, task_manager);
        scheduler.start().await;

        // Give it a moment to start
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;

        scheduler.stop().await;
    }

    #[tokio::test]
    async fn register_and_remove_session() {
        let config = ControllerConfig::default();
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));

        let scheduler = make_scheduler(config, task_manager);
        let session = Session::new(Some("s1"));
        scheduler.register_session("s1", session).await;

        // Verify registration
        {
            let sessions = scheduler.sessions.lock().await;
            assert!(sessions.contains_key("s1"));
        }

        scheduler.remove_session("s1").await;

        // Verify removal (remove_session returns the dropped arc).
        {
            let removed = scheduler.remove_session("s1").await;
            assert!(removed.is_none());
            let sessions = scheduler.sessions.lock().await;
            assert!(!sessions.contains_key("s1"));
        }
    }

    #[tokio::test]
    async fn notify_task_submitted() {
        let config = ControllerConfig::default();
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));

        let scheduler = make_scheduler(config, task_manager);
        scheduler.notify_task_submitted();
        // Just verifying it doesn't crash
    }

    #[tokio::test]
    async fn cancel_submitted_task() {
        let config = ControllerConfig::default();
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));
        let scheduler = make_scheduler(config, task_manager.clone());

        // Add a submitted task
        let task = crate::controller::task::Task::new("s1", "t1", "nav");
        task_manager.add_task(task).await.unwrap();

        let result = scheduler.cancel_task("t1").await;
        assert!(result);

        let tasks = task_manager
            .get_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        assert_eq!(tasks[0].status, TaskStatus::Canceled);
    }
}
