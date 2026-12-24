//! Agent 和独立模型请求各自持有调用期间的异常，互不淘汰。其余没有调用上下文的
//! 入口使用有界队列，防止被 Rust 消费但未交还 Python 的异常长期持有堆栈。

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use pyo3::prelude::*;
use serde_json::json;

use openjiuwen_core::agents::{RAIL_ERROR_KIND_CANCELLED, RAIL_ERROR_KIND_KEY};
use openjiuwen_core::common::exception::{build_error_full, BaseError, StatusCode};

/// side-channel 容量：只保留最近若干个未取走的异常对象。
const CAPACITY: usize = 32;

// 计数用于诊断生命周期，活对象只由各自的调用持有。
static ACTIVE_ERRORS: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct InvocationExceptions(Mutex<Option<HashMap<u64, PyObject>>>);

impl Default for InvocationExceptions {
    fn default() -> Self {
        Self(Mutex::new(Some(HashMap::new())))
    }
}

tokio::task_local! {
    pub(crate) static MODEL_EXCEPTIONS: Arc<InvocationExceptions>;
}

impl InvocationExceptions {
    fn insert(&self, id: u64, exception: PyObject) {
        let mut entries = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(entries) = entries.as_mut() {
            entries.insert(id, exception);
            ACTIVE_ERRORS.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(crate) fn take(&self, id: u64) -> Option<PyObject> {
        let mut entries = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let exception = entries.as_mut()?.remove(&id)?;
        ACTIVE_ERRORS.fetch_sub(1, Ordering::Relaxed);
        Some(exception)
    }

    /// 主异常交还调用方后立即释放已消费的重试异常。后台任务可能仍在退出，
    /// 此后到达的异常没有接收者，不能再次占住本次调用的异常表。
    pub(crate) fn close(&self) {
        let removed = self.0.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(entries) = removed {
            ACTIVE_ERRORS.fetch_sub(entries.len(), Ordering::Relaxed);
        }
    }
}

impl Drop for InvocationExceptions {
    fn drop(&mut self) {
        self.close();
    }
}

struct ExceptionChannel {
    next_id: AtomicU64,
    entries: Mutex<VecDeque<(u64, PyObject)>>,
}

fn channel() -> &'static ExceptionChannel {
    static CHANNEL: OnceLock<ExceptionChannel> = OnceLock::new();
    CHANNEL.get_or_init(|| ExceptionChannel {
        next_id: AtomicU64::new(1),
        entries: Mutex::new(VecDeque::new()),
    })
}

/// 暂存真实 Python 异常对象，返回 id（写进 `BaseError.details.python_exception.id`）。
pub fn stash_exception(err: &PyErr) -> u64 {
    Python::with_gil(|py| {
        let value = err.value_bound(py).clone().unbind().into_any();
        let id = channel().next_id.fetch_add(1, Ordering::Relaxed);
        if let Some(state) = crate::rail_bridge::active_invoke_state() {
            state.exceptions.insert(id, value);
            return id;
        }
        if let Ok(exceptions) = MODEL_EXCEPTIONS.try_with(Arc::clone) {
            exceptions.insert(id, value);
            return id;
        }
        let mut entries = channel()
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let evicted = (entries.len() >= CAPACITY).then(|| entries.pop_front());
        entries.push_back((id, value));
        drop(entries);
        drop(evicted);
        id
    })
}

/// 按 id 取回并移除暂存的异常对象。
pub fn take_exception(id: u64) -> Option<PyObject> {
    if let Ok(Some(exception)) = MODEL_EXCEPTIONS.try_with(|errors| errors.take(id)) {
        return Some(exception);
    }
    let mut entries = channel()
        .entries
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let index = entries.iter().position(|(entry_id, _)| *entry_id == id)?;
    entries.remove(index).map(|(_, value)| value)
}

/// 活动调用和有界队列中尚未取走的异常总数（诊断 / 测试用）。
pub fn pending_exceptions() -> usize {
    ACTIVE_ERRORS.load(Ordering::Relaxed)
        + channel()
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
}

/// Python 任务和跨线程 Future 均可能发出取消，不能作为普通失败进入重试。
pub(crate) fn is_python_cancelled(py: Python<'_>, err: &PyErr) -> bool {
    ["asyncio", "concurrent.futures"].iter().any(|module| {
        py.import_bound(*module)
            .and_then(|m| m.getattr("CancelledError"))
            .and_then(|class| err.value_bound(py).is_instance(&class))
            .unwrap_or(false)
    })
}

/// Python 异常 → core `BaseError`，保留类型名、消息、traceback 与异常对象 id。
pub fn py_err_to_base_error(err: &PyErr, status: StatusCode) -> BaseError {
    let id = stash_exception(err);
    let (kind, message, traceback, cancelled) = Python::with_gil(|py| {
        let value = err.value_bound(py);
        let kind = value
            .get_type()
            .qualname()
            .map(|name| name.to_string())
            .unwrap_or_else(|_| "Exception".to_string());
        let message = value
            .str()
            .map(|text| text.to_string_lossy().into_owned())
            .unwrap_or_default();
        let traceback = err
            .traceback_bound(py)
            .and_then(|tb| tb.format().ok())
            .unwrap_or_default();
        (kind, message, traceback, is_python_cancelled(py, err))
    });

    let mut details = json!({
        "python_exception": {
            "id": id,
            "type": kind,
            "message": message,
            "traceback": traceback,
        }
    });
    let mut params = HashMap::new();
    if cancelled {
        details[RAIL_ERROR_KIND_KEY] = json!(RAIL_ERROR_KIND_CANCELLED);
        params.insert("retriable".to_string(), json!(false));
    }
    build_error_full(status, format!("{kind}: {message}"), params, Some(details))
}

/// 按 id 取回暂存的原始 Python 异常对象（`None` 表示已被取走或被淘汰）。
#[pyfunction]
fn take_python_exception(py: Python<'_>, id: u64) -> Option<PyObject> {
    let _ = py;
    take_exception(id)
}

/// 活动调用和有界队列中尚未取走的异常总数（诊断 / 测试用）。
#[pyfunction]
fn pending_python_exceptions() -> usize {
    pending_exceptions()
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(take_python_exception, m)?)?;
    m.add_function(wrap_pyfunction!(pending_python_exceptions, m)?)?;
    Ok(())
}
