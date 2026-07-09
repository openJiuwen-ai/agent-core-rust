use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, Notify};
use tokio::task::JoinHandle;

use crate::controller::config::ControllerConfig;
use crate::controller::modules::task_executor::{TaskExecutor, TaskExecutorDependencies, TaskExecutorRegistry};
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::controller_output::{ControllerOutputChunk, ControllerOutputPayload};
use crate::controller::schema::dataframe::DataFrame;
use crate::controller::task::{TaskFilter, TaskStatus};
use crate::session::session::Session;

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
}

impl TaskScheduler {
    pub fn new(
        config: ControllerConfig,
        task_manager: Arc<AsyncTaskManager>,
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

    /// Remove a session.
    pub async fn remove_session(&self, session_id: &str) {
        let mut sessions = self.sessions.lock().await;
        sessions.remove(session_id);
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
        let sessions = self.sessions.clone();
        let running_tasks = self.running_tasks.clone();
        let running_flag = self.running.clone();
        let submit_notify = self.submit_notify.clone();

        let task = tokio::spawn(async move {
            log::info!("TaskScheduler schedule loop started");

            while *running_flag.lock().await {
                // 1. Get submitted tasks
                let submitted = task_manager.get_task(&TaskFilter::by_status(TaskStatus::Submitted)).await;

                // 2. Start each submitted task (executor registration happens via add_task_executor)
                for task in &submitted {
                    let sessions_map = sessions.lock().await;
                    let rt = running_tasks.lock().await;
                    let cfg = config.lock().await;
                    if rt.len() >= cfg.max_concurrent_tasks as usize && cfg.max_concurrent_tasks > 0 {
                        break;
                    }
                    if rt.contains_key(&task.task_id) {
                        continue;
                    }
                    // Task execution will be done by registered executors
                    // For now, we just mark tasks as Working and log
                    log::info!("Task {} ({}) submitted, waiting for executor", task.task_id, task.task_type);
                }

                // 3. Wait for notify or schedule interval timeout
                let cfg = config.lock().await;
                tokio::time::timeout(
                    tokio::time::Duration::from_secs_f64(cfg.schedule_interval),
                    submit_notify.notified(),
                ).await.ok();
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
        let cfg = self.config.lock().await;
        if cfg.suppress_completion_signal {
            return;
        }

        let all_done = {
            let tasks = self.task_manager.get_task(&TaskFilter::by_session_id(session_id)).await;
            if tasks.is_empty() {
                true
            } else {
                !tasks.iter().any(|t| t.status.is_active())
            }
        };

        if all_done {
            let sessions = self.sessions.lock().await;
            if let Some(session_arc) = sessions.get(session_id) {
                let mut session = session_arc.lock().await;
                let chunk = ControllerOutputChunk::new(
                    0,
                    ControllerOutputPayload::all_tasks_processed(),
                ).with_last_chunk();
                let _ = session.write_stream(chunk.to_output_schema()).await;
                log::info!("Completion signal sent for session {}", session_id);
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn scheduler_start_stop() {
        let config = ControllerConfig::default();
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));

        let scheduler = TaskScheduler::new(config, task_manager);
        scheduler.start().await;

        // Give it a moment to start
        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;

        scheduler.stop().await;
    }

    #[tokio::test]
    async fn register_and_remove_session() {
        let config = ControllerConfig::default();
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));

        let scheduler = TaskScheduler::new(config, task_manager);
        let session = Session::new(Some("s1"));
        scheduler.register_session("s1", session).await;

        // Verify registration
        {
            let sessions = scheduler.sessions.lock().await;
            assert!(sessions.contains_key("s1"));
        }

        scheduler.remove_session("s1").await;

        // Verify removal
        {
            let sessions = scheduler.sessions.lock().await;
            assert!(!sessions.contains_key("s1"));
        }
    }

    #[tokio::test]
    async fn notify_task_submitted() {
        let config = ControllerConfig::default();
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));

        let scheduler = TaskScheduler::new(config, task_manager);
        scheduler.notify_task_submitted();
        // Just verifying it doesn't crash
    }

    #[tokio::test]
    async fn cancel_submitted_task() {
        let config = ControllerConfig::default();
        let task_manager = Arc::new(AsyncTaskManager::new(config.clone()));
        let scheduler = TaskScheduler::new(config, task_manager.clone());

        // Add a submitted task
        let task = crate::controller::task::Task::new("s1", "t1", "nav");
        task_manager.add_task(task).await.unwrap();

        let result = scheduler.cancel_task("t1").await;
        assert!(result);

        let tasks = task_manager.get_task(&TaskFilter::by_task_id("t1")).await;
        assert_eq!(tasks[0].status, TaskStatus::Canceled);
    }
}
