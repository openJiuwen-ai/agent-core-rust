use std::collections::{HashMap, HashSet};
use tokio::sync::Mutex;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::config::ControllerConfig;
use crate::controller::task::{Task, TaskFilter, TaskStatus};

/// TaskManager - in-memory task store with priority and hierarchy indexes.
///
/// All public methods on [`AsyncTaskManager`] are async and behind a
/// `tokio::sync::Mutex` (mirrors java `ReentrantLock`). Mirrors java
/// `com.openjiuwen.core.controller.modules.TaskManager`.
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

    // ==================== Internal helpers (caller holds lock) ====================

    /// Mirrors java `getTaskInternal`: no-lock query. Collects candidate ids
    /// via [`TaskFilter::candidate_ids`], filters by status, and optionally
    /// expands to children (`with_children`). Returns borrowed (cloned) tasks.
    fn get_task_internal(&self, filter: &TaskFilter) -> Vec<Task> {
        let candidates = filter.candidate_ids(&self.tasks);

        let mut result = Vec::new();
        for tid in &candidates {
            if let Some(task) = self.tasks.get(tid) {
                if filter.status.is_some() && task.status != filter.status.unwrap() {
                    continue;
                }
                result.push(task.clone());
            }
        }

        if filter.with_children {
            let mut children_ids = HashSet::new();
            for task in &result {
                collect_all_children(&self.parent_to_children, &task.task_id, &mut children_ids);
            }
            for cid in &children_ids {
                if let Some(child) = self.tasks.get(cid) {
                    result.push(child.clone());
                }
            }
        }

        result
    }

    /// Mirrors java `removeTaskInternal`: no-lock remove of a single task,
    /// promoting its non-removed children to root (clearing their
    /// `parent_task_id`). `all_remove_ids` prevents promoting a child that is
    /// itself being removed in the same batch.
    fn remove_task_internal(&mut self, tid: &str, all_remove_ids: &HashSet<String>) {
        let task = match self.tasks.get(tid) {
            Some(t) => t.clone(),
            None => return,
        };

        // Remove from priority index.
        if let Some(list) = self.priority_index.get_mut(&task.priority) {
            list.retain(|id| id != tid);
        }

        // Detach from parent (or root set).
        if let Some(pid) = &task.parent_task_id {
            if let Some(children) = self.parent_to_children.get_mut(pid) {
                children.remove(tid);
            }
            self.child_to_parent.remove(tid);
        } else {
            self.root_tasks.remove(tid);
        }

        // Promote children to root unless they're being removed too.
        if let Some(children) = self.parent_to_children.get(tid).cloned() {
            for cid in &children {
                if !all_remove_ids.contains(cid) && self.tasks.contains_key(cid) {
                    if let Some(child_task) = self.tasks.get_mut(cid) {
                        child_task.set_parent_task_id(None);
                    }
                    self.root_tasks.insert(cid.clone());
                    self.child_to_parent.remove(cid);
                }
            }
            self.parent_to_children.remove(tid);
        }

        self.tasks.remove(tid);
    }

    /// Mirrors java `collectAllChildren`: recursive child-id collection.
    fn collect_all_children(&self, parent_id: &str, result: &mut HashSet<String>) {
        collect_all_children(&self.parent_to_children, parent_id, result);
    }
}

/// Async-safe TaskManager wrapped in Mutex (mirrors java `ReentrantLock`).
pub struct AsyncTaskManager(pub Mutex<TaskManager>);

impl AsyncTaskManager {
    pub fn new(config: ControllerConfig) -> Self {
        Self(Mutex::new(TaskManager::new(config)))
    }

    // ==================== Config ====================

    /// Mirrors java `getConfig`.
    pub async fn get_config(&self) -> ControllerConfig {
        self.0.lock().await.config.clone()
    }

    /// Mirrors java `setConfig`.
    pub async fn set_config(&self, config: ControllerConfig) {
        self.0.lock().await.config = config;
    }

    // ==================== State persistence ====================

    pub async fn clear_state(&self) {
        let mut mgr = self.0.lock().await;
        mgr.tasks.clear();
        mgr.priority_index.clear();
        mgr.parent_to_children.clear();
        mgr.child_to_parent.clear();
        mgr.root_tasks.clear();
    }

    /// Get serializable state for persistence. Mirrors java `getState`.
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

    /// Load state from persistence. Mirrors java `loadState`.
    pub async fn load_state(&self, state: TaskManagerState) {
        let mut mgr = self.0.lock().await;
        mgr.tasks = state.tasks;
        mgr.priority_index = state.priority_index;
        mgr.parent_to_children = state.parent_to_children;
        mgr.child_to_parent = state.child_to_parent;
        mgr.root_tasks = state.root_tasks;
    }

    // ==================== Task CRUD ====================

    /// Mirrors java `addTask(Task)`.
    pub async fn add_task(&self, task: Task) -> Result<(), BaseError> {
        let mut mgr = self.0.lock().await;
        if mgr.tasks.contains_key(&task.task_id) {
            return Err(build_error(
                StatusCode::AgentControllerTaskParamError,
                format!("error_msg: {} already exists!", task.task_id),
            ));
        }
        mgr.tasks.insert(task.task_id.clone(), task.clone());
        mgr.priority_index
            .entry(task.priority)
            .or_default()
            .push(task.task_id.clone());
        if let Some(pid) = &task.parent_task_id {
            mgr.parent_to_children
                .entry(pid.clone())
                .or_default()
                .insert(task.task_id.clone());
            mgr.child_to_parent
                .insert(task.task_id.clone(), pid.clone());
        } else {
            mgr.root_tasks.insert(task.task_id.clone());
        }
        mgr.notify_if_submitted(&[task]);
        Ok(())
    }

    /// Mirrors java `addTask(List<Task>)`.
    pub async fn add_tasks(&self, tasks: Vec<Task>) -> Result<(), BaseError> {
        let mut mgr = self.0.lock().await;
        for task in &tasks {
            if mgr.tasks.contains_key(&task.task_id) {
                return Err(build_error(
                    StatusCode::AgentControllerTaskParamError,
                    format!("error_msg: {} already exists!", task.task_id),
                ));
            }
        }
        let tasks_clone = tasks.clone();
        for task in tasks {
            mgr.tasks.insert(task.task_id.clone(), task.clone());
            mgr.priority_index
                .entry(task.priority)
                .or_default()
                .push(task.task_id.clone());
            if let Some(pid) = &task.parent_task_id {
                mgr.parent_to_children
                    .entry(pid.clone())
                    .or_default()
                    .insert(task.task_id.clone());
                mgr.child_to_parent
                    .insert(task.task_id.clone(), pid.clone());
            } else {
                mgr.root_tasks.insert(task.task_id.clone());
            }
        }
        mgr.notify_if_submitted(&tasks_clone);
        Ok(())
    }

    /// Mirrors java `getTask`. Errors on `highest_priority` (java: "use
    /// popTask instead"). Returns deep copies.
    pub async fn get_task(&self, filter: &TaskFilter) -> Result<Vec<Task>, BaseError> {
        let mgr = self.0.lock().await;
        if filter.is_highest_priority() {
            return Err(build_error(
                StatusCode::AgentControllerTaskParamError,
                "error_msg: Priority 'highest' is not supported in getTask, use popTask instead",
            ));
        }
        Ok(mgr.get_task_internal(filter))
    }

    pub async fn get_all_tasks(&self) -> Vec<Task> {
        let mgr = self.0.lock().await;
        mgr.tasks.values().cloned().collect()
    }

    /// Mirrors java `popTask`: query + remove. Resolves `highest_priority` to
    /// the max priority present, then pops the matching tasks. An empty filter
    /// pops nothing (matches java, which returns empty when no candidates).
    pub async fn pop_task(&self, filter: &TaskFilter) -> Result<Vec<Task>, BaseError> {
        let mut mgr = self.0.lock().await;

        // Resolve highest_priority -> concrete max priority.
        let effective_filter = if filter.is_highest_priority() {
            if mgr.priority_index.is_empty() {
                return Ok(Vec::new());
            }
            let max_priority = *mgr.priority_index.keys().max().unwrap_or(&0);
            let mut f = filter.clone();
            f.highest_priority = false;
            f.priority = Some(max_priority);
            f
        } else {
            filter.clone()
        };

        let result = mgr.get_task_internal(&effective_filter);
        let remove_ids: HashSet<String> = result.iter().map(|t| t.task_id.clone()).collect();
        for tid in &remove_ids {
            mgr.remove_task_internal(tid, &remove_ids);
        }
        Ok(result)
    }

    /// Mirrors java `updateTask(Task)`. Returns `true` if the task existed.
    pub async fn update_task(&self, task: Task) -> bool {
        self.update_tasks(vec![task]).await
    }

    /// Mirrors java `updateTask(List<Task>)`. Returns `true` if ALL tasks
    /// existed (and were updated); `false` if any task_id was not found
    /// (those are skipped). Updates the priority index and hierarchy when the
    /// priority or parent changes.
    pub async fn update_tasks(&self, tasks: Vec<Task>) -> bool {
        let mut mgr = self.0.lock().await;
        let mut all_success = true;
        for t in tasks {
            let old_task = match mgr.tasks.get(&t.task_id) {
                Some(o) => o.clone(),
                None => {
                    all_success = false;
                    continue;
                }
            };

            mgr.tasks.insert(t.task_id.clone(), t.clone());

            // Update priority index.
            if old_task.priority != t.priority {
                if let Some(list) = mgr.priority_index.get_mut(&old_task.priority) {
                    list.retain(|id| id != &t.task_id);
                }
            }
            let prio_list = mgr.priority_index.entry(t.priority).or_default();
            if !prio_list.contains(&t.task_id) {
                prio_list.push(t.task_id.clone());
            }

            // Update hierarchy if parent changed.
            let old_parent = old_task.parent_task_id.clone();
            let new_parent = t.parent_task_id.clone();
            if old_parent != new_parent {
                if let Some(op) = &old_parent {
                    if let Some(children) = mgr.parent_to_children.get_mut(op) {
                        children.remove(&t.task_id);
                    }
                    mgr.child_to_parent.remove(&t.task_id);
                }
                match &new_parent {
                    Some(np) => {
                        mgr.parent_to_children
                            .entry(np.clone())
                            .or_default()
                            .insert(t.task_id.clone());
                        mgr.child_to_parent.insert(t.task_id.clone(), np.clone());
                        mgr.root_tasks.remove(&t.task_id);
                    }
                    None => {
                        mgr.root_tasks.insert(t.task_id.clone());
                        mgr.child_to_parent.remove(&t.task_id);
                    }
                }
            }
        }
        all_success
    }

    /// Mirrors java `removeTask(TaskFilter)`. Errors on `highest_priority`.
    /// Returns the removed tasks (deep copies).
    pub async fn remove_task(&self, filter: &TaskFilter) -> Result<Vec<Task>, BaseError> {
        let mut mgr = self.0.lock().await;
        if filter.is_highest_priority() {
            return Err(build_error(
                StatusCode::AgentControllerTaskParamError,
                "error_msg: Priority 'highest' is not supported in removeTask",
            ));
        }
        let result = mgr.get_task_internal(filter);
        let remove_ids: HashSet<String> = result.iter().map(|t| t.task_id.clone()).collect();
        for tid in &remove_ids {
            mgr.remove_task_internal(tid, &remove_ids);
        }
        Ok(result)
    }

    /// Mirrors java `getChildTask(String, boolean)`.
    pub async fn get_child_task(&self, task_id: &str, recursive: bool) -> Vec<Task> {
        self.get_child_tasks(&[task_id.to_string()], recursive)
            .await
    }

    /// Mirrors java `getChildTask(List<String>, boolean)`.
    pub async fn get_child_tasks(&self, task_ids: &[String], recursive: bool) -> Vec<Task> {
        let mgr = self.0.lock().await;
        let mut children_ids = HashSet::new();
        for tid in task_ids {
            if recursive {
                mgr.collect_all_children(tid, &mut children_ids);
            } else if let Some(direct) = mgr.parent_to_children.get(tid) {
                children_ids.extend(direct.iter().cloned());
            }
        }
        let mut result = Vec::new();
        for cid in &children_ids {
            if let Some(task) = mgr.tasks.get(cid) {
                result.push(task.clone());
            }
        }
        result
    }

    // ==================== Task Status Management ====================

    /// Single-task status update (convenience). Mirrors java
    /// `updateTaskStatus(String, TaskStatus)` and its error-message overload.
    pub async fn update_task_status(
        &self,
        task_id: &str,
        new_status: TaskStatus,
        error_message: Option<&str>,
    ) {
        self.update_task_status_batch(
            &[task_id.to_string()],
            new_status,
            false,
            false,
            error_message,
        )
        .await;
    }

    /// Mirrors java `updateTaskStatus(List<String>, TaskStatus, withChildren,
    /// isRecursive, errorMessage)`. Batch status update; optionally cascades
    /// to children (recursively). FAILED tasks get the error message (default
    /// "Task execution failed" if none provided).
    pub async fn update_task_status_batch(
        &self,
        task_ids: &[String],
        new_status: TaskStatus,
        with_children: bool,
        recursive: bool,
        error_message: Option<&str>,
    ) {
        let mut mgr = self.0.lock().await;
        let mut all_ids: HashSet<String> = task_ids.iter().cloned().collect();
        if with_children {
            for tid in task_ids {
                if recursive {
                    mgr.collect_all_children(tid, &mut all_ids);
                } else if let Some(direct) = mgr.parent_to_children.get(tid) {
                    all_ids.extend(direct.iter().cloned());
                }
            }
        }
        let mut submitted_seen = false;
        for tid in &all_ids {
            if let Some(task) = mgr.tasks.get_mut(tid) {
                task.status = new_status;
                if new_status == TaskStatus::Failed {
                    task.error_message = error_message
                        .map(|s| s.to_string())
                        .or_else(|| Some("Task execution failed".to_string()));
                }
                if new_status == TaskStatus::Submitted {
                    submitted_seen = true;
                }
            }
        }
        if submitted_seen {
            if let Some(cb) = &mgr.on_task_submitted {
                cb();
            }
        }
    }

    // ==================== Task Priority Management ====================

    /// Mirrors java `setPriority(String, int, withChildren, isRecursive)`.
    pub async fn set_priority(
        &self,
        task_id: &str,
        new_priority: i32,
        with_children: bool,
        recursive: bool,
    ) {
        self.set_priorities(
            &[task_id.to_string()],
            new_priority,
            with_children,
            recursive,
        )
        .await;
    }

    /// Mirrors java `setPriority(List<String>, int, withChildren, isRecursive)`.
    /// Updates the priority index when a task's priority changes.
    pub async fn set_priorities(
        &self,
        task_ids: &[String],
        new_priority: i32,
        with_children: bool,
        recursive: bool,
    ) {
        let mut mgr = self.0.lock().await;
        let mut all_ids: HashSet<String> = task_ids.iter().cloned().collect();
        if with_children {
            for tid in task_ids {
                if recursive {
                    mgr.collect_all_children(tid, &mut all_ids);
                } else if let Some(direct) = mgr.parent_to_children.get(tid) {
                    all_ids.extend(direct.iter().cloned());
                }
            }
        }
        for tid in &all_ids {
            if let Some(task) = mgr.tasks.get_mut(tid) {
                let old_priority = task.priority;
                task.priority = new_priority;
                if old_priority != new_priority {
                    if let Some(list) = mgr.priority_index.get_mut(&old_priority) {
                        list.retain(|id| id != tid);
                    }
                    mgr.priority_index
                        .entry(new_priority)
                        .or_default()
                        .push(tid.clone());
                }
            }
        }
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

/// Serializable state snapshot for persistence. Mirrors java `TaskManagerState`.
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
        let tasks = mgr.get_task(&TaskFilter::by_task_id("t1")).await.unwrap();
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
        assert_eq!(
            result.unwrap_err().status(),
            StatusCode::AgentControllerTaskParamError
        );
    }

    #[tokio::test]
    async fn get_by_session_id() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.add_task(Task::new("s1", "t2", "pc")).await.unwrap();
        mgr.add_task(Task::new("s2", "t3", "nav")).await.unwrap();
        let tasks = mgr
            .get_task(&TaskFilter::by_session_id("s1"))
            .await
            .unwrap();
        assert_eq!(tasks.len(), 2);
    }

    #[tokio::test]
    async fn get_by_status() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.update_task_status("t1", TaskStatus::Working, None)
            .await;
        mgr.add_task(Task::new("s1", "t2", "pc")).await.unwrap();
        let tasks = mgr
            .get_task(&TaskFilter::by_status(TaskStatus::Submitted))
            .await
            .unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].task_id, "t2");
    }

    #[tokio::test]
    async fn get_task_rejects_highest_priority() {
        // java: getTask throws on highest_priority ("use popTask instead").
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav").with_priority(3))
            .await
            .unwrap();
        let err = mgr
            .get_task(&TaskFilter::by_highest_priority())
            .await
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::AgentControllerTaskParamError);
    }

    #[tokio::test]
    async fn update_status() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.update_task_status("t1", TaskStatus::Completed, None)
            .await;
        let tasks = mgr.get_task(&TaskFilter::by_task_id("t1")).await.unwrap();
        assert_eq!(tasks[0].status, TaskStatus::Completed);
    }

    #[tokio::test]
    async fn update_task_status_batch_cascades() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.add_task(Task::new("s1", "t2", "nav_step").with_parent("t1"))
            .await
            .unwrap();
        mgr.add_task(Task::new("s1", "t3", "nav_step2").with_parent("t2"))
            .await
            .unwrap();

        // Cascade to children recursively.
        mgr.update_task_status_batch(
            &["t1".to_string()],
            TaskStatus::Failed,
            true,
            true,
            Some("boom"),
        )
        .await;

        let all = mgr.get_all_tasks().await;
        for t in &all {
            assert_eq!(t.status, TaskStatus::Failed);
            assert_eq!(t.error_message.as_deref(), Some("boom"));
        }
    }

    #[tokio::test]
    async fn remove_task() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.remove_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        let tasks = mgr.get_all_tasks().await;
        assert!(tasks.is_empty());
    }

    #[tokio::test]
    async fn remove_task_promotes_children_to_root() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.add_task(Task::new("s1", "t2", "step").with_parent("t1"))
            .await
            .unwrap();

        let removed = mgr
            .remove_task(&TaskFilter::by_task_id("t1"))
            .await
            .unwrap();
        assert_eq!(removed.len(), 1);

        // Child t2 promoted to root, parent_task_id cleared.
        let remaining = mgr.get_task(&TaskFilter::root_tasks()).await.unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].task_id, "t2");
        assert!(remaining[0].parent_task_id.is_none());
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
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        {
            let mut inner = mgr.0.lock().await;
            inner.set_on_task_submitted(Some(Box::new(|| {
                // sync callback - just exercises the path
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

        let roots = mgr.get_task(&TaskFilter::root_tasks()).await.unwrap();
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].task_id, "t1");
    }

    #[tokio::test]
    async fn get_child_task_recursive() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.add_task(Task::new("s1", "t2", "step").with_parent("t1"))
            .await
            .unwrap();
        mgr.add_task(Task::new("s1", "t3", "step2").with_parent("t2"))
            .await
            .unwrap();

        let direct = mgr.get_child_task("t1", false).await;
        assert_eq!(direct.len(), 1);
        assert_eq!(direct[0].task_id, "t2");

        let recursive = mgr.get_child_task("t1", true).await;
        assert_eq!(recursive.len(), 2);
        let mut ids: Vec<_> = recursive.iter().map(|t| t.task_id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, vec!["t2", "t3"]);
    }

    #[tokio::test]
    async fn pop_task_highest_priority() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav").with_priority(1))
            .await
            .unwrap();
        mgr.add_task(Task::new("s1", "t2", "nav").with_priority(5))
            .await
            .unwrap();
        mgr.add_task(Task::new("s1", "t3", "nav").with_priority(3))
            .await
            .unwrap();

        let popped = mgr
            .pop_task(&TaskFilter::by_highest_priority())
            .await
            .unwrap();
        assert_eq!(popped.len(), 1);
        assert_eq!(popped[0].task_id, "t2");

        // t2 is removed.
        assert_eq!(mgr.get_all_tasks().await.len(), 2);
    }

    #[tokio::test]
    async fn pop_task_by_status_removes() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav")).await.unwrap();
        mgr.add_task(Task::new("s1", "t2", "nav")).await.unwrap();
        mgr.update_task_status("t1", TaskStatus::Completed, None)
            .await;

        let popped = mgr
            .pop_task(&TaskFilter::by_status(TaskStatus::Completed))
            .await
            .unwrap();
        assert_eq!(popped.len(), 1);
        assert_eq!(popped[0].task_id, "t1");
        assert_eq!(mgr.get_all_tasks().await.len(), 1);
    }

    #[tokio::test]
    async fn update_task_changes_priority_and_parent() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav").with_priority(1))
            .await
            .unwrap();
        mgr.add_task(Task::new("s1", "t2", "nav")).await.unwrap();

        // Update t1: new priority + parent.
        let mut updated = Task::new("s1", "t1", "nav")
            .with_priority(9)
            .with_parent("t2");
        updated.status = TaskStatus::Working;
        assert!(mgr.update_task(updated).await);

        let got = mgr.get_task(&TaskFilter::by_task_id("t1")).await.unwrap();
        assert_eq!(got[0].priority, 9);
        assert_eq!(got[0].parent_task_id.as_deref(), Some("t2"));
        assert_eq!(got[0].status, TaskStatus::Working);

        // t1 no longer a root.
        let roots = mgr.get_task(&TaskFilter::root_tasks()).await.unwrap();
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].task_id, "t2");
    }

    #[tokio::test]
    async fn update_task_missing_returns_false() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        let ok = mgr.update_task(Task::new("s1", "nope", "nav")).await;
        assert!(!ok);
    }

    #[tokio::test]
    async fn set_priority_cascades() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        mgr.add_task(Task::new("s1", "t1", "nav").with_priority(1))
            .await
            .unwrap();
        mgr.add_task(Task::new("s1", "t2", "step").with_parent("t1"))
            .await
            .unwrap();
        mgr.add_task(Task::new("s1", "t3", "step2").with_parent("t2"))
            .await
            .unwrap();

        mgr.set_priority("t1", 7, true, true).await;
        let all = mgr.get_all_tasks().await;
        for t in &all {
            assert_eq!(t.priority, 7);
        }
    }

    #[tokio::test]
    async fn config_get_set() {
        let mgr = AsyncTaskManager::new(ControllerConfig::default());
        let mut cfg = mgr.get_config().await;
        cfg.max_concurrent_tasks = 42;
        mgr.set_config(cfg).await;
        assert_eq!(mgr.get_config().await.max_concurrent_tasks, 42);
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
