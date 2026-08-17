//! 迁移自 `TaskManagerTest.java`。
//!
//! Rust 侧被测对象：`openjiuwen_core::controller::modules::task_manager::AsyncTaskManager`
//! （内部为 `tokio::sync::Mutex<TaskManager>`，对应 Java 的 `TaskManager` +
//! `ReentrantLock`）。所有方法均为 async，测试用 `#[tokio::test]`。

use std::sync::Arc;
use std::collections::HashSet;

use futures::future::join_all;

use openjiuwen_core::controller::config::ControllerConfig;
use openjiuwen_core::controller::modules::task_manager::AsyncTaskManager;
use openjiuwen_core::controller::task::{Task, TaskFilter, TaskStatus};

fn make_task(
    session_id: &str,
    task_id: &str,
    task_type: &str,
    description: &str,
    priority: i32,
    status: TaskStatus,
) -> Task {
    let mut t = Task::new(session_id, task_id, task_type)
        .with_description(description)
        .with_priority(priority);
    t.status = status;
    t
}

fn sample_task() -> Task {
    make_task(
        "session1",
        "task1",
        "test_task",
        "Test task",
        1,
        TaskStatus::Submitted,
    )
}

fn sample_tasks() -> Vec<Task> {
    vec![
        make_task("session1", "task1", "test_task", "Task 1", 1, TaskStatus::Submitted),
        make_task("session1", "task2", "test_task", "Task 2", 2, TaskStatus::Working),
        make_task("session2", "task3", "test_task", "Task 3", 1, TaskStatus::Completed),
    ]
}

/// 收集一组 task 的 task_id 集合（用于集合断言）。
fn ids(tasks: &[Task]) -> HashSet<String> {
    tasks.iter().map(|t| t.task_id.clone()).collect()
}

// ==================== Add Task Tests ====================

#[tokio::test]
async fn test_add_single_task() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_task(sample_task()).await.unwrap();
    let result = mgr
        .get_task(&TaskFilter::by_task_id("task1"))
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].task_id, "task1");
}

#[tokio::test]
async fn test_add_multiple_tasks() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let all = mgr.get_all_tasks().await;
    assert_eq!(all.len(), 3);
}

#[tokio::test]
async fn test_add_task_with_parent() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent_task", "test_task", "Parent task", 1, TaskStatus::Submitted);
    mgr.add_task(parent).await.unwrap();

    let mut sample = sample_task();
    sample.set_parent_task_id(Some("parent_task"));
    mgr.add_task(sample).await.unwrap();

    let children = mgr.get_child_task("parent_task", false).await;
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].task_id, "task1");
}

#[tokio::test]
async fn test_add_duplicate_task_throws() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_task(sample_task()).await.unwrap();
    let duplicate = make_task("session1", "task1", "test_task", "Duplicate", 1, TaskStatus::Submitted);
    let result = mgr.add_task(duplicate).await;
    assert!(result.is_err());
}

// ==================== Get Task Tests ====================

#[tokio::test]
async fn test_get_task_by_id() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_task(sample_task()).await.unwrap();
    let result = mgr
        .get_task(&TaskFilter::by_task_id("task1"))
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].task_id, "task1");
}

#[tokio::test]
async fn test_get_task_by_id_list() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let result = mgr
        .get_task(&TaskFilter::by_task_ids(vec!["task1".into(), "task2".into()]))
        .await
        .unwrap();
    assert_eq!(result.len(), 2);
    assert_eq!(ids(&result), HashSet::from(["task1".to_string(), "task2".to_string()]));
}

#[tokio::test]
async fn test_get_task_by_session_id() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let result = mgr
        .get_task(&TaskFilter::by_session_id("session1"))
        .await
        .unwrap();
    assert_eq!(result.len(), 2);
    assert!(result.iter().all(|t| t.session_id == "session1"));
}

#[tokio::test]
async fn test_get_task_by_priority() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let filter = TaskFilter { priority: Some(1), ..Default::default() };
    let result = mgr.get_task(&filter).await.unwrap();
    assert_eq!(result.len(), 2);
    assert!(result.iter().all(|t| t.priority == 1));
}

#[tokio::test]
async fn test_get_task_by_status() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let result = mgr
        .get_task(&TaskFilter::by_status(TaskStatus::Submitted))
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].status, TaskStatus::Submitted);
}

#[tokio::test]
async fn test_get_task_by_user_id() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let mut sample = sample_task();
    sample.metadata = Some(serde_json::json!({"user_id": "user1"}));
    mgr.add_task(sample).await.unwrap();
    let result = mgr
        .get_task(&TaskFilter::by_user_id("user1"))
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].task_id, "task1");
}

#[tokio::test]
async fn test_get_root_tasks() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let mut child = make_task("session1", "child_task", "test_task", "Child task", 1, TaskStatus::Submitted);
    child.set_parent_task_id(Some("task1"));
    mgr.add_task(child).await.unwrap();

    let result = mgr.get_task(&TaskFilter::root_tasks()).await.unwrap();
    assert_eq!(result.len(), 3);
    assert!(!ids(&result).contains("child_task"));
}

#[tokio::test]
async fn test_get_task_with_children() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child1 = make_task("session1", "child1", "test_task", "Child 1", 1, TaskStatus::Submitted);
    child1.set_parent_task_id(Some("parent"));
    let mut child2 = make_task("session1", "child2", "test_task", "Child 2", 1, TaskStatus::Submitted);
    child2.set_parent_task_id(Some("parent"));
    mgr.add_tasks(vec![parent, child1, child2]).await.unwrap();

    let filter = TaskFilter { task_id: Some("parent".into()), with_children: true, ..Default::default() };
    let result = mgr.get_task(&filter).await.unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(ids(&result), HashSet::from([
        "parent".to_string(), "child1".to_string(), "child2".to_string(),
    ]));
}

#[tokio::test]
async fn test_get_task_with_recursive_children() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child = make_task("session1", "child", "test_task", "Child", 1, TaskStatus::Submitted);
    child.set_parent_task_id(Some("parent"));
    let mut grandchild = make_task("session1", "grandchild", "test_task", "Grandchild", 1, TaskStatus::Submitted);
    grandchild.set_parent_task_id(Some("child"));
    mgr.add_tasks(vec![parent, child, grandchild]).await.unwrap();

    let filter = TaskFilter { task_id: Some("parent".into()), with_children: true, ..Default::default() };
    let result = mgr.get_task(&filter).await.unwrap();
    assert_eq!(result.len(), 3);
    assert_eq!(ids(&result), HashSet::from([
        "parent".to_string(), "child".to_string(), "grandchild".to_string(),
    ]));
}

#[tokio::test]
async fn test_get_all_tasks() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let all = mgr.get_all_tasks().await;
    assert_eq!(all.len(), 3);
}

#[tokio::test]
async fn test_get_task_highest_priority_error() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let result = mgr.get_task(&TaskFilter::by_highest_priority()).await;
    assert!(result.is_err());
}

// ==================== Pop Task Tests ====================

#[tokio::test]
async fn test_pop_task_by_id() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_task(sample_task()).await.unwrap();
    let result = mgr
        .pop_task(&TaskFilter::by_task_id("task1"))
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].task_id, "task1");
    // Verify task is removed
    let remaining = mgr.get_all_tasks().await;
    assert!(remaining.is_empty());
}

#[tokio::test]
async fn test_pop_task_highest_priority() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let result = mgr
        .pop_task(&TaskFilter::by_highest_priority())
        .await
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].priority, 2);
}

#[tokio::test]
async fn test_pop_task_empty() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let result = mgr
        .pop_task(&TaskFilter::by_highest_priority())
        .await
        .unwrap();
    assert!(result.is_empty());
}

#[tokio::test]
async fn test_pop_task_none_filter_returns_empty() {
    // Java: popTask(null) 抛异常；Rust 无 null 过滤器，空 TaskFilter 返回空集合。
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let result = mgr.pop_task(&TaskFilter::default()).await.unwrap();
    assert!(result.is_empty());
}

// ==================== Update Task Tests ====================

#[tokio::test]
async fn test_update_task() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_task(sample_task()).await.unwrap();

    let mut updated = sample_task();
    updated.description = Some("Updated description".to_string());
    updated.status = TaskStatus::Working;
    let success = mgr.update_task(updated).await;
    assert!(success);

    let result = mgr
        .get_task(&TaskFilter::by_task_id("task1"))
        .await
        .unwrap();
    assert_eq!(result[0].description.as_deref(), Some("Updated description"));
    assert_eq!(result[0].status, TaskStatus::Working);
}

#[tokio::test]
async fn test_update_nonexistent_task() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let success = mgr.update_task(sample_task()).await;
    assert!(!success);
}

// ==================== Remove Task Tests ====================

#[tokio::test]
async fn test_remove_task_by_id() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_task(sample_task()).await.unwrap();
    mgr.remove_task(&TaskFilter::by_task_id("task1")).await.unwrap();
    let remaining = mgr.get_all_tasks().await;
    assert!(remaining.is_empty());
}

#[tokio::test]
async fn test_remove_task_with_children() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child = make_task("session1", "child", "test_task", "Child", 1, TaskStatus::Submitted);
    child.set_parent_task_id(Some("parent"));
    mgr.add_tasks(vec![parent, child]).await.unwrap();

    let filter = TaskFilter { task_id: Some("parent".into()), with_children: true, ..Default::default() };
    mgr.remove_task(&filter).await.unwrap();
    let remaining = mgr.get_all_tasks().await;
    assert!(remaining.is_empty());
}

#[tokio::test]
async fn test_remove_task_by_session_id() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    mgr.remove_task(&TaskFilter::by_session_id("session1")).await.unwrap();
    let remaining = mgr.get_all_tasks().await;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].task_id, "task3");
}

#[tokio::test]
async fn test_remove_task_by_status() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    mgr.remove_task(&TaskFilter::by_status(TaskStatus::Completed)).await.unwrap();
    let remaining = mgr.get_all_tasks().await;
    assert_eq!(remaining.len(), 2);
    assert!(!remaining.iter().any(|t| t.task_id == "task3"));
}

#[tokio::test]
async fn test_remove_task_none_filter_returns_empty() {
    // Java: removeTask(null) 抛异常；Rust 空 TaskFilter 返回空集合。
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let removed = mgr.remove_task(&TaskFilter::default()).await.unwrap();
    assert!(removed.is_empty());
}

#[tokio::test]
async fn test_remove_task_highest_priority_error() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let result = mgr.remove_task(&TaskFilter::by_highest_priority()).await;
    assert!(result.is_err());
}

// ==================== Get Child Task Tests ====================

#[tokio::test]
async fn test_get_child_task() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child1 = make_task("session1", "child1", "test_task", "Child 1", 1, TaskStatus::Submitted);
    child1.set_parent_task_id(Some("parent"));
    let mut child2 = make_task("session1", "child2", "test_task", "Child 2", 1, TaskStatus::Submitted);
    child2.set_parent_task_id(Some("parent"));
    mgr.add_tasks(vec![parent, child1, child2]).await.unwrap();

    let result = mgr.get_child_task("parent", false).await;
    assert_eq!(result.len(), 2);
    assert_eq!(ids(&result), HashSet::from([
        "child1".to_string(), "child2".to_string(),
    ]));
}

#[tokio::test]
async fn test_get_child_task_recursive() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child = make_task("session1", "child", "test_task", "Child", 1, TaskStatus::Submitted);
    child.set_parent_task_id(Some("parent"));
    let mut grandchild = make_task("session1", "grandchild", "test_task", "Grandchild", 1, TaskStatus::Submitted);
    grandchild.set_parent_task_id(Some("child"));
    mgr.add_tasks(vec![parent, child, grandchild]).await.unwrap();

    let result = mgr.get_child_task("parent", true).await;
    assert_eq!(result.len(), 2);
    assert_eq!(ids(&result), HashSet::from([
        "child".to_string(), "grandchild".to_string(),
    ]));
}

// ==================== Update Task Status Tests ====================

#[tokio::test]
async fn test_update_task_status() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_task(sample_task()).await.unwrap();
    mgr.update_task_status("task1", TaskStatus::Working, None).await;
    let result = mgr
        .get_task(&TaskFilter::by_task_id("task1"))
        .await
        .unwrap();
    assert_eq!(result[0].status, TaskStatus::Working);
}

#[tokio::test]
async fn test_update_task_status_with_children() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child = make_task("session1", "child", "test_task", "Child", 1, TaskStatus::Submitted);
    child.set_parent_task_id(Some("parent"));
    mgr.add_tasks(vec![parent, child]).await.unwrap();

    mgr.update_task_status_batch(&["parent".to_string()], TaskStatus::Working, true, false, None).await;

    let p = mgr.get_task(&TaskFilter::by_task_id("parent")).await.unwrap();
    let c = mgr.get_task(&TaskFilter::by_task_id("child")).await.unwrap();
    assert_eq!(p[0].status, TaskStatus::Working);
    assert_eq!(c[0].status, TaskStatus::Working);
}

#[tokio::test]
async fn test_update_task_status_recursive() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child = make_task("session1", "child", "test_task", "Child", 1, TaskStatus::Submitted);
    child.set_parent_task_id(Some("parent"));
    let mut grandchild = make_task("session1", "grandchild", "test_task", "Grandchild", 1, TaskStatus::Submitted);
    grandchild.set_parent_task_id(Some("child"));
    mgr.add_tasks(vec![parent, child, grandchild]).await.unwrap();

    mgr.update_task_status_batch(&["parent".to_string()], TaskStatus::Working, true, true, None).await;

    for id in ["parent", "child", "grandchild"] {
        let r = mgr.get_task(&TaskFilter::by_task_id(id)).await.unwrap();
        assert_eq!(r[0].status, TaskStatus::Working, "{} should have WORKING status", id);
    }
}

#[tokio::test]
async fn test_update_task_status_with_error_message() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_task(sample_task()).await.unwrap();
    mgr.update_task_status("task1", TaskStatus::Failed, Some("Something went wrong")).await;
    let result = mgr
        .get_task(&TaskFilter::by_task_id("task1"))
        .await
        .unwrap();
    assert_eq!(result[0].status, TaskStatus::Failed);
    assert_eq!(result[0].error_message.as_deref(), Some("Something went wrong"));
}

// ==================== Set Priority Tests ====================

#[tokio::test]
async fn test_set_priority() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_task(sample_task()).await.unwrap();
    mgr.set_priority("task1", 5, false, false).await;
    let result = mgr
        .get_task(&TaskFilter::by_task_id("task1"))
        .await
        .unwrap();
    assert_eq!(result[0].priority, 5);
}

#[tokio::test]
async fn test_set_priority_with_children() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child = make_task("session1", "child", "test_task", "Child", 1, TaskStatus::Submitted);
    child.set_parent_task_id(Some("parent"));
    mgr.add_tasks(vec![parent, child]).await.unwrap();

    mgr.set_priority("parent", 5, true, false).await;

    let p = mgr.get_task(&TaskFilter::by_task_id("parent")).await.unwrap();
    let c = mgr.get_task(&TaskFilter::by_task_id("child")).await.unwrap();
    assert_eq!(p[0].priority, 5);
    assert_eq!(c[0].priority, 5);
}

#[tokio::test]
async fn test_set_priority_recursive() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child = make_task("session1", "child", "test_task", "Child", 1, TaskStatus::Submitted);
    child.set_parent_task_id(Some("parent"));
    let mut grandchild = make_task("session1", "grandchild", "test_task", "Grandchild", 1, TaskStatus::Submitted);
    grandchild.set_parent_task_id(Some("child"));
    mgr.add_tasks(vec![parent, child, grandchild]).await.unwrap();

    mgr.set_priority("parent", 5, true, true).await;

    for id in ["parent", "child", "grandchild"] {
        let r = mgr.get_task(&TaskFilter::by_task_id(id)).await.unwrap();
        assert_eq!(r[0].priority, 5, "{} should have priority 5", id);
    }
}

// ==================== State Management Tests ====================

#[tokio::test]
async fn test_get_state() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let state = mgr.get_state().await;
    assert_eq!(state.tasks.len(), 3);
    assert!(!state.priority_index.is_empty());
    assert!(!state.root_tasks.is_empty());
}

#[tokio::test]
async fn test_load_state() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    let state = mgr.get_state().await;

    let new_manager = AsyncTaskManager::new(ControllerConfig::default());
    new_manager.load_state(state).await;
    let all = new_manager.get_all_tasks().await;
    assert_eq!(all.len(), 3);
    assert_eq!(ids(&all), HashSet::from([
        "task1".to_string(), "task2".to_string(), "task3".to_string(),
    ]));
}

#[tokio::test]
async fn test_state_persistence() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    let parent = make_task("session1", "parent", "test_task", "Parent", 1, TaskStatus::Submitted);
    let mut child = make_task("session1", "child", "test_task", "Child", 2, TaskStatus::Working);
    child.set_parent_task_id(Some("parent"));
    mgr.add_tasks(vec![parent, child]).await.unwrap();
    let state = mgr.get_state().await;

    let new_manager = AsyncTaskManager::new(ControllerConfig::default());
    new_manager.load_state(state).await;
    let all = new_manager.get_all_tasks().await;
    assert_eq!(all.len(), 2);
    let ids_set = ids(&all);
    assert!(ids_set.contains("parent"));
    assert!(ids_set.contains("child"));
}

#[tokio::test]
async fn test_clear_state() {
    let mgr = AsyncTaskManager::new(ControllerConfig::default());
    mgr.add_tasks(sample_tasks()).await.unwrap();
    mgr.clear_state().await;
    let all = mgr.get_all_tasks().await;
    assert!(all.is_empty());
}

// ==================== Parallel/Concurrent Operations Tests ====================

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_parallel_add_tasks() {
    let mgr = Arc::new(AsyncTaskManager::new(ControllerConfig::default()));
    let num_tasks = 50;
    let mut handles = Vec::new();
    for i in 0..num_tasks {
        let m = mgr.clone();
        handles.push(tokio::spawn(async move {
            let task = make_task(
                &format!("session{}", i % 5),
                &format!("task_{}", i),
                "test_task",
                &format!("Task {}", i),
                i as i32 % 10,
                TaskStatus::Submitted,
            );
            let _ = m.add_task(task).await;
        }));
    }
    join_all(handles).await;
    let all = mgr.get_all_tasks().await;
    assert_eq!(all.len(), num_tasks);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_parallel_get_and_update() {
    let mgr = Arc::new(AsyncTaskManager::new(ControllerConfig::default()));
    mgr.add_tasks(sample_tasks()).await.unwrap();

    let m1 = mgr.clone();
    let h1 = tokio::spawn(async move {
        let tasks = m1.get_task(&TaskFilter::by_task_id("task1")).await.unwrap();
        if let Some(mut t) = tasks.into_iter().next() {
            t.status = TaskStatus::Working;
            m1.update_task(t).await;
        }
    });
    let m2 = mgr.clone();
    let h2 = tokio::spawn(async move {
        let tasks = m2.get_task(&TaskFilter::by_task_id("task2")).await.unwrap();
        if let Some(mut t) = tasks.into_iter().next() {
            t.status = TaskStatus::Completed;
            m2.update_task(t).await;
        }
    });
    let m3 = mgr.clone();
    let h3 = tokio::spawn(async move {
        let tasks = m3.get_task(&TaskFilter::by_task_id("task3")).await.unwrap();
        if let Some(mut t) = tasks.into_iter().next() {
            t.status = TaskStatus::Failed;
            t.error_message = Some("test failure".to_string());
            m3.update_task(t).await;
        }
    });
    join_all(vec![h1, h2, h3]).await;

    assert_eq!(
        mgr.get_task(&TaskFilter::by_task_id("task1")).await.unwrap()[0].status,
        TaskStatus::Working
    );
    assert_eq!(
        mgr.get_task(&TaskFilter::by_task_id("task2")).await.unwrap()[0].status,
        TaskStatus::Completed
    );
    assert_eq!(
        mgr.get_task(&TaskFilter::by_task_id("task3")).await.unwrap()[0].status,
        TaskStatus::Failed
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_parallel_status_updates() {
    let mgr = Arc::new(AsyncTaskManager::new(ControllerConfig::default()));
    mgr.add_tasks(sample_tasks()).await.unwrap();

    let mut handles = Vec::new();
    for id in ["task1", "task2", "task3"] {
        let m = mgr.clone();
        let id = id.to_string();
        handles.push(tokio::spawn(async move {
            for _ in 0..10 {
                m.update_task_status(&id, TaskStatus::Working, None).await;
                m.update_task_status(&id, TaskStatus::Completed, None).await;
            }
        }));
    }
    join_all(handles).await;

    let all = mgr.get_all_tasks().await;
    for t in &all {
        assert_eq!(t.status, TaskStatus::Completed);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_parallel_add_and_remove() {
    let mgr = Arc::new(AsyncTaskManager::new(ControllerConfig::default()));
    let num_tasks = 30;
    for i in 0..num_tasks {
        let task = make_task(
            "session1",
            &format!("task_{}", i),
            "test_task",
            &format!("Task {}", i),
            i % 5,
            TaskStatus::Submitted,
        );
        mgr.add_task(task).await.unwrap();
    }

    let mut handles = Vec::new();
    for i in (0..num_tasks).step_by(2) {
        let m = mgr.clone();
        let task_id = format!("task_{}", i);
        handles.push(tokio::spawn(async move {
            let _ = m.remove_task(&TaskFilter::by_task_id(&task_id)).await;
        }));
    }
    join_all(handles).await;

    let remaining = mgr.get_all_tasks().await;
    assert_eq!(remaining.len() as i32, num_tasks / 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_parallel_priority_updates() {
    let mgr = Arc::new(AsyncTaskManager::new(ControllerConfig::default()));
    mgr.add_tasks(sample_tasks()).await.unwrap();

    let m1 = mgr.clone();
    let h1 = tokio::spawn(async move { m1.set_priority("task1", 10, false, false).await });
    let m2 = mgr.clone();
    let h2 = tokio::spawn(async move { m2.set_priority("task2", 20, false, false).await });
    let m3 = mgr.clone();
    let h3 = tokio::spawn(async move { m3.set_priority("task3", 30, false, false).await });
    join_all(vec![h1, h2, h3]).await;

    assert_eq!(
        mgr.get_task(&TaskFilter::by_task_id("task1")).await.unwrap()[0].priority,
        10
    );
    assert_eq!(
        mgr.get_task(&TaskFilter::by_task_id("task2")).await.unwrap()[0].priority,
        20
    );
    assert_eq!(
        mgr.get_task(&TaskFilter::by_task_id("task3")).await.unwrap()[0].priority,
        30
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_parallel_pop_operations() {
    let mgr = Arc::new(AsyncTaskManager::new(ControllerConfig::default()));
    for i in 0..20 {
        let task = make_task(
            "session1",
            &format!("task_{}", i),
            "test_task",
            &format!("Task {}", i),
            i % 5,
            TaskStatus::Submitted,
        );
        mgr.add_task(task).await.unwrap();
    }

    let mut handles = Vec::new();
    for _ in 0..5 {
        let m = mgr.clone();
        handles.push(tokio::spawn(async move {
            m.pop_task(&TaskFilter::by_highest_priority()).await.unwrap()
        }));
    }
    let popped_sets: Vec<Vec<Task>> =
        join_all(handles).await.into_iter().map(|r| r.unwrap()).collect();
    let mut all_popped: Vec<Task> = Vec::new();
    for set in popped_sets {
        all_popped.extend(set);
    }

    if !all_popped.is_empty() {
        let max_priority = all_popped.iter().map(|t| t.priority).max().unwrap_or(0);
        assert!(all_popped.iter().all(|t| t.priority == max_priority));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_parallel_get_operations() {
    let mgr = Arc::new(AsyncTaskManager::new(ControllerConfig::default()));
    mgr.add_tasks(sample_tasks()).await.unwrap();

    let mut handles = Vec::new();
    for _ in 0..10 {
        let m = mgr.clone();
        handles.push(tokio::spawn(async move { m.get_all_tasks().await }));
    }
    let results: Vec<Vec<Task>> =
        join_all(handles).await.into_iter().map(|r| r.unwrap()).collect();
    for result in &results {
        assert_eq!(result.len(), 3);
        assert_eq!(ids(result), HashSet::from([
            "task1".to_string(), "task2".to_string(), "task3".to_string(),
        ]));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_parallel_mixed_operations() {
    let mgr = Arc::new(AsyncTaskManager::new(ControllerConfig::default()));
    mgr.add_tasks(sample_tasks()).await.unwrap();

    let mut handles = Vec::new();
    for i in 0..5 {
        let m = mgr.clone();
        handles.push(tokio::spawn(async move {
            // Get tasks
            let _ = m.get_task(&TaskFilter::by_session_id("session1")).await;
            // Add a new task
            let new_task = make_task(
                "session1",
                &format!("new_task_{}", i),
                "test_task",
                &format!("New task {}", i),
                5,
                TaskStatus::Submitted,
            );
            let _ = m.add_task(new_task).await;
        }));
    }
    join_all(handles).await;

    let all = mgr.get_all_tasks().await;
    assert!(all.len() >= 3, "Should have at least original 3 tasks, got {}", all.len());
}