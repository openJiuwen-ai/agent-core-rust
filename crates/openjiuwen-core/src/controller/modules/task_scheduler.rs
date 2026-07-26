use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;
use futures::StreamExt;

use crate::context_engine::engine::ContextEngine;
use crate::controller::config::ControllerConfig;
use crate::controller::modules::event_queue::EventQueue;
use crate::controller::modules::task_executor::{TaskExecutorDependencies, TaskExecutorRegistry};
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::{ControllerOutputChunk, ControllerOutputPayload};
use crate::controller::task::{TaskFilter, TaskStatus};
use crate::session::session::Session;
use crate::single_agent::ability::AbilityManager;

/// TaskScheduler — background schedule loop with concurrent task execution.
///
/// Scans TaskManager for SUBMITTED tasks, creates TaskExecutor instances,
/// executes tasks concurrently, streams output, and sends completion signals.
pub struct TaskScheduler {
    config: Arc<Mutex<ControllerConfig>>,
    task_manager: Arc<AsyncTaskManager>,
    task_executor_registry: Arc<Mutex<TaskExecutorRegistry>>,
    sessions: Arc<Mutex<HashMap<String, Arc<Mutex<Session>>>>>,
    running_tasks: Arc<Mutex<HashMap<String, JoinHandle<()>>>>,
    running: Arc<Mutex<bool>>,
    scheduler_task: Arc<Mutex<Option<JoinHandle<()>>>>,
    submit_notify: Arc<Notify>,
    // Components injected into each TaskExecutor via TaskExecutorDependencies.
    ability_manager: Arc<Mutex<AbilityManager>>,
    context_engine: Arc<Mutex<ContextEngine>>,
    event_queue: Arc<EventQueue>,
}

impl TaskScheduler {
    pub fn new(
        config: ControllerConfig,
        task_manager: Arc<AsyncTaskManager>,
        ability_manager: Arc<Mutex<AbilityManager>>,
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

        let task = tokio::spawn(async move {
            log::info!("TaskScheduler schedule loop started");

            while *running_flag.lock().await {
                // 1. Get submitted tasks
                let submitted = task_manager
                    .get_task(&TaskFilter::by_status(TaskStatus::Submitted))
                    .await;

                // 2. Launch each submitted task that isn't already running,
                //    respecting max_concurrent_tasks.
                for task in &submitted {
                    log::info!(
                        "scheduler: picked submitted task {} (type={}, session={})",
                        task.task_id, task.task_type, task.session_id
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
                            e
                        }
                        Err(e) => {
                            log::warn!(
                                "Task {} ({}) failed: no executor registered ({}); marking failed",
                                task.task_id, task.task_type, e.message()
                            );
                            task_manager
                                .update_task_status(&task.task_id, TaskStatus::Failed, Some(e.message()))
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
                    let session_arc = match session_arc {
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
                    let tm = task_manager.clone();
                    let cfg_for_completion = config.clone();
                    let tm_for_completion = task_manager.clone();
                    let sessions_for_completion = sessions.clone();

                    let handle = tokio::spawn(async move {
                        // Drive the executor stream and forward each chunk to
                        // the controller session stream.
                        let mut session = session_arc.lock().await;
                        let mut chunk_stream =
                            executor.execute_ability(&task_id, &mut session).await;
                        while let Some(chunk) = chunk_stream.next().await {
                            let _ = session.write_stream(chunk.to_output_schema()).await;
                        }
                        // Release the session lock before the completion
                        // check (which re-locks the sessions map + session).
                        drop(session);

                        // Mark the task Completed (the executor already
                        // emitted its task_completion/task_failed chunk).
                        tm.update_task_status(&task_id, TaskStatus::Completed, None).await;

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

                    running_tasks.lock().await.insert(task.task_id.clone(), handle);
                }

                // 3. Reap finished tasks so running_tasks doesn't grow unbounded.
                {
                    let mut rt = running_tasks.lock().await;
                    let done: Vec<String> = rt
                        .iter()
                        .filter(|(_, h)| h.is_finished())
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
        for (_, handle) in rt.drain() {
            handle.abort();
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

    /// Pause a running task.
    pub async fn pause_task(&self, task_id: &str) -> bool {
        let mut rt = self.running_tasks.lock().await;
        if !rt.contains_key(task_id) {
            return false;
        }
        if let Some(handle) = rt.remove(task_id) {
            handle.abort();
        }
        self.task_manager.update_task_status(task_id, TaskStatus::Paused, None).await;
        true
    }

    /// Cancel a task (submitted or running).
    pub async fn cancel_task(&self, task_id: &str) -> bool {
        let tasks = self.task_manager.get_task(&TaskFilter::by_task_id(task_id)).await;
        if tasks.is_empty() {
            return false;
        }
        let task = &tasks[0];

        if task.status == TaskStatus::Submitted {
            self.task_manager.update_task_status(task_id, TaskStatus::Canceled, None).await;
            return true;
        }

        if task.status.is_terminal() {
            return true;
        }

        let mut rt = self.running_tasks.lock().await;
        if let Some(handle) = rt.remove(task_id) {
            handle.abort();
        }
        self.task_manager.update_task_status(task_id, TaskStatus::Canceled, None).await;
        true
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
        let tasks = task_manager.get_task(&TaskFilter::by_session_id(session_id)).await;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::config::ContextEngineConfig;

    /// Build a TaskScheduler with throwaway ability/context/event-queue
    /// components (the execution path needs them, but these tests don't drive
    /// real executors).
    fn make_scheduler(
        config: ControllerConfig,
        task_manager: Arc<AsyncTaskManager>,
    ) -> TaskScheduler {
        let ability_manager = Arc::new(Mutex::new(AbilityManager::new()));
        let context_engine =
            Arc::new(Mutex::new(ContextEngine::new(ContextEngineConfig::default())));
        let event_queue = Arc::new(EventQueue::new(config.clone()));
        TaskScheduler::new(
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

        let tasks = task_manager.get_task(&TaskFilter::by_task_id("t1")).await;
        assert_eq!(tasks[0].status, TaskStatus::Canceled);
    }
}
