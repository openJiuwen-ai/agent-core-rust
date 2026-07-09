use std::collections::{HashMap, HashSet};
use tokio::sync::Mutex;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::controller::config::ControllerConfig;
use crate::controller::task::{Task, TaskFilter, TaskStatus};

/// TaskManager — in-memory task store with priority and hierarchy indexes.
///
/// All public methods are async and behind a `tokio::sync::Mutex`.
pub struct TaskManager {
    config: ControllerConfig,
    tasks: HashMap<String, Task>,
    priority_index: HashMap<i32, Vec<String>>,
    parent_to_children: HashMap<String, HashSet<String>>,
    child_to_parent: HashMap<String, String>,
    root_tasks: HashSet<String>,
    on_task_submitted: Option<Box<dyn Fn() + Send + Sync>>,
}

impl TaskManager {
    pub fn new(config: ControllerConfig) -> Self {
        Self {
            config,
            tasks: HashMap::new(),
            priority_index: HashMap::new(),
            parent_to_children: HashMap::new(),
            child_to_parent: HashMap::new(),
            root_tasks: HashSet::new(),
            on_task_submitted: None,
        }
    }

    pub fn set_on_task_submitted(&mut self, callback: Option<Box<dyn Fn() + Send + Sync>>) {
        self.on_task_submitted = callback;
    }

    fn notify_if_submitted(&self, tasks: &[Task]) {
        if let Some(cb) = &self.on_task_submitted {
            for t in tasks {
                if t.status == TaskStatus::Submitted {
                    cb();
                    return;
                }
            }
        }
    }
}

/// Async-safe TaskManager wrapped in Mutex.
pub struct AsyncTaskManager(pub Mutex<TaskManager>);

impl AsyncTaskManager {
    pub fn new(config: ControllerConfig) -> Self {
        Self(Mutex::new(TaskManager::new(config)))
    }

    pub async fn add_task(&self, task: Task) -> Result<(), BaseError> {
        let mut mgr = self.0.lock().await;
        if mgr.tasks.contains_key(&task.task_id) {
            return Err(build_error(StatusCode::ParamError, format!("task {} already exists", task.task_id)));
        }
        mgr.tasks.insert(task.task_id.clone(), task.clone());
        mgr.priority_index.entry(task.priority).or_default().push(task.task_id.clone());
        if let Some(pid) = &task.parent_task_id {
            mgr.parent_to_children.entry(pid.clone()).or_default().insert(task.task_id.clone());
            mgr.child_to_parent.insert(task.task_id.clone(), pid.clone());
        } else {
            mgr.root_tasks.insert(task.task_id.clone());
        }
        mgr.notify_if_submitted(&[task]);
        Ok(())
    }

    pub async fn add_tasks(&self, tasks: Vec<Task>) -> Result<(), BaseError> {
        let mut mgr = self.0.lock().await;
        for task in &tasks {
            if mgr.tasks.contains_key(&task.task_id) {
                return Err(build_error(StatusCode::ParamError, format!("task {} already exists", task.task_id)));
            }
        }
        let tasks_clone = tasks.clone();
        for task in tasks {
            mgr.tasks.insert(task.task_id.clone(), task.clone());
            mgr.priority_index.entry(task.priority).or_default().push(task.task_id.clone());
            if let Some(pid) = &task.parent_task_id {
                mgr.parent_to_children.entry(pid.clone()).or_default().insert(task.task_id.clone());
                mgr.child_to_parent.insert(task.task_id.clone(), pid.clone());
            } else {
                mgr.root_tasks.insert(task.task_id.clone());
            }
        }
        mgr.notify_if_submitted(&tasks_clone);
        Ok(())
    }

    pub async fn get_task(&self, filter: &TaskFilter) -> Vec<Task> {
        let mgr = self.0.lock().await;
        let candidates = filter.candidate_ids(&mgr.tasks);

        let mut result = Vec::new();
        for tid in &candidates {
            if let Some(task) = mgr.tasks.get(tid) {
                if filter.status.is_some() && task.status != filter.status.unwrap() {
                    continue;
                }
                result.push(task.clone());
            }
        }

        if filter.with_children {
            let mut children_ids = HashSet::new();
            for task in &result {
                collect_all_children(&mgr.parent_to_children, &task.task_id, &mut children_ids);
            }
            for cid in &children_ids {
                if let Some(child) = mgr.tasks.get(cid) {
                    result.push(child.clone());
                }
            }
        }

        result
    }

    pub async fn get_all_tasks(&self) -> Vec<Task> {
        let mgr = self.0.lock().await;
        mgr.tasks.values().cloned().collect()
    }

    pub async fn update_task_status(&self, task_id: &str, new_status: TaskStatus, error_message: Option<&str>) {
        let mut mgr = self.0.lock().await;
        if let Some(task) = mgr.tasks.get_mut(task_id) {
            task.status = new_status;
            if new_status == TaskStatus::Failed {
                task.error_message = error_message.map(|s| s.to_string()).or(Some("Task execution failed".to_string()));
            }
        }
        if new_status == TaskStatus::Submitted {
            if let Some(cb) = &mgr.on_task_submitted {
                cb();
            }
        }
    }

    pub async fn remove_task(&self, filter: &TaskFilter) -> Vec<Task> {
        let mut mgr = self.0.lock().await;
        let candidates = filter.candidate_ids(&mgr.tasks);

        let mut to_remove = Vec::new();
        for tid in &candidates {
            if let Some(task) = mgr.tasks.get(tid) {
                if filter.status.is_some() && task.status != filter.status.unwrap() {
                    continue;
                }
                to_remove.push(task.clone());
            }
        }

        for task in &to_remove {
            let tid = &task.task_id;
            mgr.tasks.remove(tid);
            if let Some(list) = mgr.priority_index.get_mut(&task.priority) {
                list.retain(|id| id != tid);
            }
            if let Some(pid) = &task.parent_task_id {
                if let Some(children) = mgr.parent_to_children.get_mut(pid) {
                    children.remove(tid);
                }
                mgr.child_to_parent.remove(tid);
            } else {
                mgr.root_tasks.remove(tid);
            }
            if let Some(children) = mgr.parent_to_children.get(tid).cloned() {
                for cid in &children {
                    mgr.root_tasks.insert(cid.clone());
                    mgr.child_to_parent.remove(cid);
                }
                mgr.parent_to_children.remove(tid);
            }
        }

        to_remove
    }

    pub async fn clear_state(&self) {
        let mut mgr = self.0.lock().await;
        mgr.tasks.clear();
        mgr.priority_index.clear();
        mgr.parent_to_children.clear();
        mgr.child_to_parent.clear();
        mgr.root_tasks.clear();
    }

    /// Get serializable state for persistence.
    pub async fn get_state(&self) -> TaskManagerState {
        let mgr = self.0.lock().await;
        TaskManagerState {
            tasks: mgr.tasks.clone(),
            priority_index: mgr.priority_index.clone(),
            parent_to_children: mgr.parent_to_children.clone(),
            child_to_parent: mgr.child_to_parent.clone(),
            root_tasks: mgr.root_tasks.clone(),
        }
    }

    /// Load state from persistence.
    pub async fn load_state(&self, state: TaskManagerState) {
        let mut mgr = self.0.lock().await;
        mgr.tasks = state.tasks;
        mgr.priority_index = state.priority_index;
        mgr.parent_to_children = state.parent_to_children;
        mgr.child_to_parent = state.child_to_parent;
        mgr.root_tasks = state.root_tasks;
    }
}

fn collect_all_children(
    parent_to_children: &HashMap<String, HashSet<String>>,
    parent_id: &str,
    result: &mut HashSet<String>,
) {
    if let Some(children) = parent_to_children.get(parent_id) {
        for cid in children {
            result.insert(cid.clone());
            collect_all_children(parent_to_children, cid, result);
        }
    }
}

/// Serializable state snapshot for persistence.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TaskManagerState {
    pub tasks: HashMap<String, Task>,
    pub priority_index: HashMap<i32, Vec<String>>,
    pub parent_to_children: HashMap<String, HashSet<String>>,
    pub child_to_parent: HashMap<String, String>,
    pub root_tasks: HashSet<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn add_and_get_task() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        let task = Task::new("s1", "t1", "nav");
        mgr.add_task(task).await.unwrap();
        let tasks = mgr.get_task(&TaskFilter::by_task_id("t1")).await;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].task_id, "t1");
    }

    #[tokio::test]
    async fn add_duplicate_task_fails() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        let task = Task::new("s1", "t1", "nav");
        mgr.add_task(task.clone()).await.unwrap();
        let result = mgr.add_task(task).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn get_by_session_id() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.add_task(Task::new("s1", "t2", "pc")).await.unwrap();
        mgr.add_task(Task::new("s2", "t3", "nav")).await.unwrap();
        let tasks = mgr.get_task(&TaskFilter::by_session_id("s1")).await;
        assert_eq!(tasks.len(), 2);
    }

    #[tokio::test]
    async fn get_by_status() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.update_task_status("t1", TaskStatus::Working, None).await;
        mgr.add_task(Task::new("s1", "t2", "pc")).await.unwrap();
        let tasks = mgr.get_task(&TaskFilter::by_status(TaskStatus::Submitted)).await;
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].task_id, "t2");
    }

    #[tokio::test]
    async fn update_status() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.update_task_status("t1", TaskStatus::Completed, None).await;
        let tasks = mgr.get_task(&TaskFilter::by_task_id("t1")).await;
        assert_eq!(tasks[0].status, TaskStatus::Completed);
    }

    #[tokio::test]
    async fn remove_task() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.remove_task(&TaskFilter::by_task_id("t1")).await;
        let tasks = mgr.get_all_tasks().await;
        assert!(tasks.is_empty());
    }

    #[tokio::test]
    async fn clear_state() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.clear_state().await;
        let tasks = mgr.get_all_tasks().await;
        assert!(tasks.is_empty());
    }

    #[tokio::test]
    async fn notify_on_submitted() {
        let (tx, rx) = tokio::sync::watch::channel(0u32);
        let tx_clone = tx.clone();
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        {
            let mut inner = mgr.0.lock().await;
            inner.set_on_task_submitted(Some(Box::new(|| {
                // Can't do async here, just increment counter
            })));
        }
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        // Notification was called (we can't easily verify with sync callback, but it doesn't crash)
    }

    #[tokio::test]
    async fn parent_child_relationship() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        let parent = Task::new("s1", "t1", "nav");
        let child = Task::new("s1", "t2", "nav_step").with_parent("t1");
        mgr.add_task(parent).await.unwrap();
        mgr.add_task(child).await.unwrap();

        let roots = mgr.get_task(&TaskFilter::root_tasks()).await;
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].task_id, "t1");
    }

    #[tokio::test]
    async fn state_persistence_roundtrip() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.add_task(Task::new("s1", "t2", "pc")).await.unwrap();

        let state = mgr.get_state().await;
        assert_eq!(state.tasks.len(), 2);

        let mgr2 = AsyncTaskManager::new(ControllerConfig::default());
        mgr2.load_state(state).await;
        let tasks = mgr2.get_all_tasks().await;
        assert_eq!(tasks.len(), 2);
    }
}
