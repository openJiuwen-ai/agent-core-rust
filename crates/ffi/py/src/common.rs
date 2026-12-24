//! Common bindings: logging context, `BaseError`, `LogManager`, and the
//! controller `TaskManager`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use serde_json::{json, Value};

use openjiuwen_core::common::exception::{build_error_full, BaseError, StatusCode};
use openjiuwen_core::common::logging::{LogLevel, LogManager, Logger};
use openjiuwen_core::controller::{
    AsyncTaskManager, ControllerConfig, Task, TaskFilter, TaskManagerState, TaskStatus,
};

use crate::util::{arg, arg_value, block, err, py_to_value, to_py, value_to_py};

fn task_manager() -> &'static Arc<AsyncTaskManager> {
    static MGR: OnceLock<Arc<AsyncTaskManager>> = OnceLock::new();
    MGR.get_or_init(|| Arc::new(AsyncTaskManager::new(ControllerConfig::default())))
}

std::thread_local! {
    static CTX: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

fn with_ctx<F, R>(f: F) -> R
where
    F: FnOnce(&mut HashMap<String, String>) -> R,
{
    CTX.with(|cell| f(&mut cell.borrow_mut()))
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
fn get_task_manager() -> PyTaskManager {
    PyTaskManager {
        inner: task_manager().clone(),
    }
}

/// Add a task from its JSON document (Python `create_task`).
#[pyfunction]
fn create_task(py: Python<'_>, task_json: &str) -> PyResult<String> {
    let task: Task = serde_json::from_str(task_json)
        .map_err(|e| PyValueError::new_err(format!("task_json: {e}")))?;
    let manager = task_manager().clone();
    block(py, manager.add_task(task.clone()))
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
    let tasks = block(py, manager.get_task(&filter))
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
    serde_json::to_string(&tasks)
        .map_err(|e| PyValueError::new_err(format!("serialize tasks: {e}")))
}

/// List every task currently tracked (Python `TaskManager.get_all_tasks`).
#[pyfunction]
fn list_tasks(py: Python<'_>) -> PyResult<String> {
    let manager = task_manager().clone();
    let tasks = block(py, manager.get_all_tasks());
    serde_json::to_string(&tasks)
        .map_err(|e| PyValueError::new_err(format!("serialize tasks: {e}")))
}

// ---------------------------------------------------------------- BaseError

fn snake_to_pascal(text: &str) -> String {
    text.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let lower = part.to_ascii_lowercase();
            let mut chars = lower.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// Resolve a status given as a `StatusCode` name (`"RUNNER_ERROR"`) or a Rust
/// variant name (`"RunnerError"`).
fn status_from_name(name: &str) -> PyResult<StatusCode> {
    let trimmed = name.trim();
    let mut candidates = vec![trimmed.to_string()];
    if trimmed.contains('_') || trimmed.chars().all(|c| !c.is_ascii_lowercase()) {
        candidates.insert(0, snake_to_pascal(trimmed));
    }
    for candidate in candidates {
        if let Ok(status) = serde_json::from_value::<StatusCode>(Value::String(candidate)) {
            return Ok(status);
        }
    }
    Err(PyValueError::new_err(format!("unknown StatusCode name: {name:?}")))
}

/// Python `BaseError` exception built from a core error (`to_map` document).
///
/// 若错误详情里带着暂存的原始 Python 异常（`details.python_exception.id`，由
/// `crate::errors::py_err_to_base_error` 写入），直接重抛该异常对象，保留原始
/// 类型、消息与堆栈（例如 rail `AbortError` 的 `cause`）。
/// 其余错误单独传递 `to_map` 未包含的 `fatal` 和 `recoverable` 标志。
pub fn base_error_to_py(error: &BaseError) -> PyErr {
    let document = error.to_map();
    if let Some(id) = document
        .get("details")
        .and_then(|details| details.get("python_exception"))
        .and_then(|info| info.get("id"))
        .and_then(|id| id.as_u64())
    {
        if let Some(exception) = crate::errors::take_exception(id) {
            return Python::with_gil(|py| PyErr::from_value_bound(exception.bind(py).clone()));
        }
    }
    let map = document.to_string();
    let fatal = error.is_fatal();
    let recoverable = error.is_recoverable();
    Python::with_gil(|py| {
        let built = py
            .import_bound("openjiuwen_py.common")
            .and_then(|module| module.getattr("BaseError"))
            .and_then(|cls| {
                let kwargs = PyDict::new_bound(py);
                kwargs.set_item("fatal", fatal)?;
                kwargs.set_item("recoverable", recoverable)?;
                cls.call_method("_from_map", (map.clone(),), Some(&kwargs))
            });
        match built {
            Ok(instance) => PyErr::from_value_bound(instance),
            // 构造失败时直接抛出 Python 侧返回的异常，避免把 `BaseError`
            // 静默降级为普通的 `PyRuntimeError`，从而破坏 `except BaseError`。
            Err(e) => e,
        }
    })
}

/// Build a core `BaseError` and return its full map plus `to_dict` /
/// `to_json` and the error class flags.
#[pyfunction]
#[pyo3(signature = (status, msg=None, params=None, details=None))]
fn error_to_map(
    py: Python<'_>,
    status: &str,
    msg: Option<&str>,
    params: Option<&Bound<'_, PyAny>>,
    details: Option<&Bound<'_, PyAny>>,
) -> PyResult<PyObject> {
    let status = status_from_name(status)?;
    let params: HashMap<String, Value> = match params {
        Some(obj) if !obj.is_none() => arg!(py, "params", obj)?,
        _ => HashMap::new(),
    };
    let details = match details {
        Some(obj) if !obj.is_none() => Some(py_to_value(py, obj)?),
        _ => None,
    };
    let error = build_error_full(status, msg.unwrap_or_default(), params, details);
    let doc = json!({
        "map": error.to_map(),
        "dict": error.to_dict(),
        "json": error.to_json(),
        "fatal": error.is_fatal(),
        "recoverable": error.is_recoverable(),
        "termination": error.is_termination(),
        "display": error.to_string(),
    });
    value_to_py(py, &doc)
}

/// `StatusCode` metadata: code, name, errmsg template and domain.
#[pyfunction]
fn status_code_info(py: Python<'_>, status: &str) -> PyResult<PyObject> {
    let status = status_from_name(status)?;
    value_to_py(
        py,
        &json!({
            "code": status.code(),
            "name": status.name(),
            "errmsg": status.errmsg(),
            "domain": status.domain(),
        }),
    )
}

// ---------------------------------------------------------------- logging

/// Map a Python logging level (`10/20/30/40/50` or a level name) to the core
/// level. Python `WARNING` is 30 and `ERROR` is 40 (the core `from_int` uses
/// the Java scale), so the mapping is done here.
fn log_level(level: &Bound<'_, PyAny>) -> PyResult<LogLevel> {
    if let Ok(number) = level.extract::<i64>() {
        return Ok(match number {
            n if n >= 40 => LogLevel::Error,
            n if n >= 30 => LogLevel::Warn,
            n if n >= 20 => LogLevel::Info,
            _ => LogLevel::Debug,
        });
    }
    let name: String = level.extract()?;
    match name.trim().to_ascii_uppercase().as_str() {
        "DEBUG" | "TRACE" => Ok(LogLevel::Debug),
        "INFO" => Ok(LogLevel::Info),
        "WARN" | "WARNING" => Ok(LogLevel::Warn),
        "ERROR" | "CRITICAL" | "FATAL" => Ok(LogLevel::Error),
        other => Err(PyValueError::new_err(format!("unknown log level: {other}"))),
    }
}

/// `LoggerProtocol` implementation backed by the core `Logger`.
#[pyclass(name = "Logger")]
pub struct PyLogger {
    inner: Logger,
}

#[pymethods]
impl PyLogger {
    #[new]
    fn new(name: &str) -> Self {
        Self {
            inner: Logger::new(name),
        }
    }

    #[getter]
    fn target(&self) -> String {
        self.inner.target().to_string()
    }

    fn debug(&self, msg: &str) {
        self.inner.debug(msg);
    }

    fn info(&self, msg: &str) {
        self.inner.info(msg);
    }

    fn warning(&self, msg: &str) {
        self.inner.warning(msg);
    }

    fn error(&self, msg: &str) {
        self.inner.error(msg);
    }

    fn critical(&self, msg: &str) {
        self.inner.critical(msg);
    }

    fn log(&self, level: &Bound<'_, PyAny>, msg: &str) -> PyResult<()> {
        self.inner.log(log_level(level)?, msg);
        Ok(())
    }

    fn set_level(&self, level: &Bound<'_, PyAny>) -> PyResult<()> {
        self.inner.set_level(log_level(level)?);
        Ok(())
    }

    fn get_config(&self, py: Python<'_>) -> PyResult<PyObject> {
        value_to_py(py, &self.inner.config())
    }

    fn __repr__(&self) -> String {
        format!("Logger(target={:?})", self.inner.target())
    }
}

/// `LogManager` (class-level API) backed by the core `LogManager`.
#[pyclass(name = "LogManager")]
pub struct PyLogManager;

#[pymethods]
impl PyLogManager {
    #[staticmethod]
    fn initialize() {
        LogManager::initialize();
    }

    #[staticmethod]
    fn get_logger(log_type: &str) -> PyLogger {
        PyLogger {
            inner: LogManager::get_logger(log_type),
        }
    }

    #[staticmethod]
    fn set_max_level(level: &Bound<'_, PyAny>) -> PyResult<()> {
        LogManager::set_max_level(log_level(level)?);
        Ok(())
    }

    #[staticmethod]
    fn reset() {
        LogManager::reset();
    }
}

// ---------------------------------------------------------------- controller TaskManager

/// Build a `TaskFilter` from a dict / JSON; `priority="highest"` maps onto
/// the core `highest_priority` flag.
fn task_filter_arg(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<TaskFilter> {
    let mut value = arg_value(py, "task_filter", obj)?;
    if !value.is_object() {
        return Err(PyValueError::new_err("task_filter must be a dict or JSON object"));
    }
    if let Some(map) = value.as_object_mut() {
        if map.get("priority").and_then(Value::as_str) == Some("highest") {
            map.remove("priority");
            map.insert("highest_priority".into(), Value::Bool(true));
        }
    }
    serde_json::from_value(value).map_err(|e| PyValueError::new_err(format!("task_filter: {e}")))
}

fn tasks_arg(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Vec<Task>> {
    if obj.downcast::<PyList>().is_ok() {
        return arg!(py, "tasks", obj);
    }
    let task: Task = arg!(py, "task", obj)?;
    Ok(vec![task])
}

fn ids_arg(obj: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    match obj.extract::<String>() {
        Ok(id) => Ok(vec![id]),
        Err(_) => obj.extract(),
    }
}

fn task_status(status: &str) -> PyResult<TaskStatus> {
    TaskStatus::from_str(status.trim())
        .ok_or_else(|| PyValueError::new_err(format!("unknown task status: {status:?}")))
}

/// `controller.TaskManager` backed by `controller::AsyncTaskManager`.
#[pyclass(name = "TaskManager")]
pub struct PyTaskManager {
    inner: Arc<AsyncTaskManager>,
}

#[pymethods]
impl PyTaskManager {
    #[new]
    #[pyo3(signature = (config=None))]
    fn new(py: Python<'_>, config: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let config: ControllerConfig = match config {
            Some(obj) if !obj.is_none() => arg!(py, "config", obj)?,
            _ => ControllerConfig::default(),
        };
        Ok(Self {
            inner: Arc::new(AsyncTaskManager::new(config)),
        })
    }

    #[getter]
    fn get_config(&self, py: Python<'_>) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let config = block(py, async move { inner.get_config().await });
        to_py!(py, &config)
    }

    #[setter]
    fn set_config(&self, py: Python<'_>, config: &Bound<'_, PyAny>) -> PyResult<()> {
        let config: ControllerConfig = arg!(py, "config", config)?;
        let inner = self.inner.clone();
        block(py, async move { inner.set_config(config).await });
        Ok(())
    }

    /// Add one task (dict) or a list of tasks.
    fn add_task(&self, py: Python<'_>, task: &Bound<'_, PyAny>) -> PyResult<()> {
        let tasks = tasks_arg(py, task)?;
        let inner = self.inner.clone();
        block(py, async move { inner.add_tasks(tasks).await }).map_err(err)
    }

    fn get_task(&self, py: Python<'_>, task_filter: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        let filter = task_filter_arg(py, task_filter)?;
        let inner = self.inner.clone();
        let tasks = block(py, async move { inner.get_task(&filter).await }).map_err(err)?;
        to_py!(py, &tasks)
    }

    fn get_all_tasks(&self, py: Python<'_>) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let tasks = block(py, async move { inner.get_all_tasks().await });
        to_py!(py, &tasks)
    }

    fn pop_task(&self, py: Python<'_>, task_filter: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        let filter = task_filter_arg(py, task_filter)?;
        let inner = self.inner.clone();
        let tasks = block(py, async move { inner.pop_task(&filter).await }).map_err(err)?;
        to_py!(py, &tasks)
    }

    fn update_task(&self, py: Python<'_>, task: &Bound<'_, PyAny>) -> PyResult<bool> {
        let tasks = tasks_arg(py, task)?;
        let inner = self.inner.clone();
        Ok(block(py, async move { inner.update_tasks(tasks).await }))
    }

    fn remove_task(&self, py: Python<'_>, task_filter: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        let filter = task_filter_arg(py, task_filter)?;
        let inner = self.inner.clone();
        let tasks = block(py, async move { inner.remove_task(&filter).await }).map_err(err)?;
        to_py!(py, &tasks)
    }

    #[pyo3(signature = (task_id, recursive=false))]
    fn get_child_task(&self, py: Python<'_>, task_id: &Bound<'_, PyAny>, recursive: bool) -> PyResult<PyObject> {
        let ids = ids_arg(task_id)?;
        let inner = self.inner.clone();
        let tasks = block(py, async move { inner.get_child_tasks(&ids, recursive).await });
        to_py!(py, &tasks)
    }

    #[pyo3(signature = (task_id, status, error_message=None, with_children=false, recursive=false))]
    fn update_task_status(
        &self,
        py: Python<'_>,
        task_id: &Bound<'_, PyAny>,
        status: &str,
        error_message: Option<String>,
        with_children: bool,
        recursive: bool,
    ) -> PyResult<()> {
        let ids = ids_arg(task_id)?;
        let status = task_status(status)?;
        let inner = self.inner.clone();
        block(py, async move {
            inner
                .update_task_status_batch(&ids, status, with_children, recursive, error_message.as_deref())
                .await
        });
        Ok(())
    }

    #[pyo3(signature = (task_id, new_priority, with_children=false, recursive=false))]
    fn set_priority(
        &self,
        py: Python<'_>,
        task_id: &Bound<'_, PyAny>,
        new_priority: i32,
        with_children: bool,
        recursive: bool,
    ) -> PyResult<()> {
        let ids = ids_arg(task_id)?;
        let inner = self.inner.clone();
        block(py, async move {
            inner.set_priorities(&ids, new_priority, with_children, recursive).await
        });
        Ok(())
    }

    fn get_state(&self, py: Python<'_>) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let state = block(py, async move { inner.get_state().await });
        to_py!(py, &state)
    }

    fn load_state(&self, py: Python<'_>, state: &Bound<'_, PyAny>) -> PyResult<()> {
        let state: TaskManagerState = arg!(py, "state", state)?;
        let inner = self.inner.clone();
        block(py, async move { inner.load_state(state).await });
        Ok(())
    }

    fn clear_state(&self, py: Python<'_>) {
        let inner = self.inner.clone();
        block(py, async move { inner.clear_state().await });
    }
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
    m.add_function(wrap_pyfunction!(error_to_map, m)?)?;
    m.add_function(wrap_pyfunction!(status_code_info, m)?)?;
    m.add_class::<PyLogger>()?;
    m.add_class::<PyLogManager>()?;
    m.add_class::<PyTaskManager>()?;
    Ok(())
}
