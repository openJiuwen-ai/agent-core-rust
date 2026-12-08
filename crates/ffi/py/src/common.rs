//! Common helpers: logging context and a simplified `build_error`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use serde_json::json;

use openjiuwen_core::controller::{AsyncTaskManager, ControllerConfig, Task, TaskFilter};

use crate::runtime::runtime;

fn task_manager() -> &'static Arc<AsyncTaskManager> {
    static MGR: OnceLock<Arc<AsyncTaskManager>> = OnceLock::new();
    MGR.get_or_init(|| Arc::new(AsyncTaskManager::new(ControllerConfig::default())))
}

static CTX: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn with_ctx<F, R>(f: F) -> R
where
    F: FnOnce(&mut HashMap<String, String>) -> R,
{
    let mut guard = CTX.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    f(map)
}

#[pyfunction]
fn get_member_id() -> String {
    with_ctx(|m| m.get("member_id").cloned().unwrap_or_default())
}

#[pyfunction]
fn set_member_id(member_id: &str) {
    with_ctx(|m| {
        m.insert("member_id".to_string(), member_id.to_string());
    });
}

#[pyfunction]
fn get_session_id() -> String {
    with_ctx(|m| m.get("session_id").cloned().unwrap_or_default())
}

#[pyfunction]
fn set_session_id(session_id: &str) {
    with_ctx(|m| {
        m.insert("session_id".to_string(), session_id.to_string());
    });
}

#[pyfunction]
fn get_task_group() -> String {
    with_ctx(|m| m.get("task_group").cloned().unwrap_or_else(|| "default".to_string()))
}

#[pyfunction]
fn set_task_group(group: &str) {
    with_ctx(|m| {
        m.insert("task_group".to_string(), group.to_string());
    });
}

#[pyfunction]
fn get_current_task_id() -> String {
    with_ctx(|m| m.get("task_id").cloned().unwrap_or_default())
}

#[pyfunction]
fn print_task_tree() -> String {
    json!({"task_group": get_task_group(), "task_id": get_current_task_id()}).to_string()
}

/// Process-global task manager handle (Python `get_task_manager`).
#[pyfunction]
fn get_task_manager() -> String {
    "default".to_string()
}

/// Add a task from its JSON document (Python `create_task`).
#[pyfunction]
fn create_task(py: Python<'_>, task_json: &str) -> PyResult<String> {
    let task: Task = serde_json::from_str(task_json)
        .map_err(|e| PyValueError::new_err(format!("task_json: {e}")))?;
    let manager = task_manager().clone();
    py.allow_threads(|| runtime().block_on(manager.add_task(task.clone())))
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
    serde_json::to_string(&task)
        .map_err(|e| PyValueError::new_err(format!("serialize task: {e}")))
}

/// Fetch one task by id (Python `TaskManager.get_task`).
#[pyfunction]
fn get_task(py: Python<'_>, task_id: &str) -> PyResult<String> {
    let filter = TaskFilter {
        task_id: Some(task_id.to_string()),
        ..Default::default()
    };
    let manager = task_manager().clone();
    let tasks = py
        .allow_threads(|| runtime().block_on(manager.get_task(&filter)))
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
    serde_json::to_string(&tasks)
        .map_err(|e| PyValueError::new_err(format!("serialize tasks: {e}")))
}

/// List every task currently tracked (Python `TaskManager.get_all_tasks`).
#[pyfunction]
fn list_tasks(py: Python<'_>) -> PyResult<String> {
    let manager = task_manager().clone();
    let tasks = py.allow_threads(|| runtime().block_on(manager.get_all_tasks()));
    serde_json::to_string(&tasks)
        .map_err(|e| PyValueError::new_err(format!("serialize tasks: {e}")))
}

/// Simplified `build_error`: returns the Python-visible error document.
///
/// The full `StatusCode` → exception-class mapping stays in the Rust core; the
/// FFI boundary carries the numeric status and message.
#[pyfunction]
#[pyo3(signature = (status_code, message))]
fn build_error(status_code: i64, message: &str) -> String {
    json!({"code": status_code, "message": message}).to_string()
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(get_member_id, m)?)?;
    m.add_function(wrap_pyfunction!(set_member_id, m)?)?;
    m.add_function(wrap_pyfunction!(get_session_id, m)?)?;
    m.add_function(wrap_pyfunction!(set_session_id, m)?)?;
    m.add_function(wrap_pyfunction!(get_task_group, m)?)?;
    m.add_function(wrap_pyfunction!(set_task_group, m)?)?;
    m.add_function(wrap_pyfunction!(get_current_task_id, m)?)?;
    m.add_function(wrap_pyfunction!(print_task_tree, m)?)?;
    m.add_function(wrap_pyfunction!(get_task_manager, m)?)?;
    m.add_function(wrap_pyfunction!(create_task, m)?)?;
    m.add_function(wrap_pyfunction!(get_task, m)?)?;
    m.add_function(wrap_pyfunction!(list_tasks, m)?)?;
    m.add_function(wrap_pyfunction!(build_error, m)?)?;
    Ok(())
}
