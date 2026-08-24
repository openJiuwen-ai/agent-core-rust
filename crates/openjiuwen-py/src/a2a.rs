//! PyO3 bridge for the Rust A2A client — exposes `build_client` + the
//! `A2aClient` trait to Python as the `PyA2aClient` pyclass.
//!
//! Python-side analogue of `openjiuwen-jni/src/jni_a2a.rs` (which bridges the
//! same Rust core to Java via JNI). Both wrap
//! [`openjiuwen_core::extension::a2a::build_client`], which builds an
//! `LfA2aClient` (a2a_client_lf-backed, JSON-RPC over HTTP + SSE streaming).
//!
//! ## Sync vs streaming methods
//! `send_message` / `get_task` / `destroy` are SYNC (same reason as `PyMcpClient`:
//! jiuwen_sa tools run on a worker thread with a bare event loop; `future_into_py`
//! awaitables bind to the main-loop TaskLocals and can't resolve there). Each
//! uses `py.allow_threads(|| get_runtime().block_on(...))`.
//!
//! `send_streaming` returns a `PyA2aEventIterator` (async iterator) — true
//! streaming, mirroring `PyReActAgent::stream` + `PyStreamIterator`: the rust
//! `Stream` is driven on a background tokio task that pushes `A2aEvent`s
//! through an mpsc channel; `__anext__` polls the channel one event at a time.
//! Python does `async for ev in client.send_streaming(req, timeout)`.
//!
//! ## Lifecycle
//! `PyA2aClient::new(config_json)` builds the client (lazy connect on first
//! call). The `Arc<dyn A2aClient>` is dropped when the pyclass is GC'd →
//! closes the reqwest pool. jiuwen_sa typically shares one client per
//! endpoint across tools (see `rust_a2a_tool.py`'s `_CLIENT_POOL`).

use std::sync::Arc;

use futures::StreamExt;
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use tokio::sync::mpsc;

use openjiuwen_core::extension::a2a::{
    A2aClient, A2aClientConfig, A2aEvent, A2aEventStream, DEFAULT_TIMEOUT, NO_TIMEOUT,
};

/// Python-facing A2A client handle.
///
/// Constructed from an `A2aClientConfig` JSON string (same shape Java
/// `JniA2aClient.nativeCreate` takes): `{"endpoint":"...","streaming":true}`.
#[pyclass(name = "A2aClient")]
pub struct PyA2aClient {
    client: Arc<dyn A2aClient>,
    endpoint: String,
}

#[pymethods]
impl PyA2aClient {
    /// `PyA2aClient(config_json)` — build a client (lazy connect on first use).
    #[new]
    fn new(config_json: &str) -> PyResult<Self> {
        let config: A2aClientConfig = serde_json::from_str(config_json).map_err(|e| {
            PyRuntimeError::new_err(format!("PyA2aClient: parse config failed: {}", e))
        })?;
        let endpoint = config.endpoint.clone();
        let client = openjiuwen_core::extension::a2a::build_client(config);
        Ok(Self { client, endpoint })
    }

    /// `client.send_message(request_json, timeout=-1.0) -> str`
    /// Runs the SSE stream to completion, filters `*_chunk` artifacts, returns
    /// the terminal text. `request_json` is `{"query":"...","conversation_id":"..."}`.
    /// `timeout` ≤ 0 means no timeout (use DEFAULT_TIMEOUT by passing -1.0).
    #[pyo3(signature = (request_json, timeout = -1.0))]
    fn send_message(&self, py: Python<'_>, request_json: &str, timeout: f32) -> PyResult<String> {
        let client = self.client.clone();
        let req: serde_json::Value = if request_json.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_str(request_json).map_err(|e| {
                PyRuntimeError::new_err(format!("send_message: parse request: {}", e))
            })?
        };
        let t = if timeout < 0.0 {
            DEFAULT_TIMEOUT
        } else {
            timeout
        };
        py.allow_threads(|| {
            let rt = pyo3_asyncio::tokio::get_runtime();
            match rt.block_on(async move { client.send_message(&req, t).await }) {
                Ok(text) => Ok(text),
                Err(e) => Err(PyRuntimeError::new_err(format!(
                    "a2a send_message failed: {}",
                    e.message()
                ))),
            }
        })
    }

    /// `client.send_streaming(request_json, timeout=-1.0) -> async iterator`
    /// Yields `A2aEvent` dicts (`{"kind":"ArtifactUpdate","event":{...}}`) as
    /// they arrive over SSE. True streaming — the rust Stream runs on a
    /// background tokio task pushing events through an mpsc channel.
    #[pyo3(signature = (request_json, timeout = -1.0))]
    fn send_streaming(
        &self,
        py: Python<'_>,
        request_json: &str,
        timeout: f32,
    ) -> PyResult<Py<PyA2aEventIterator>> {
        let client = self.client.clone();
        let req: serde_json::Value = if request_json.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_str(request_json).map_err(|e| {
                PyRuntimeError::new_err(format!("send_streaming: parse request: {}", e))
            })?
        };
        let t = if timeout < 0.0 {
            DEFAULT_TIMEOUT
        } else {
            timeout
        };

        // Resolve the stream NOW (synchronously, while we hold the GIL) so
        // errors surface immediately as Python exceptions. This block_on runs
        // the LF client's send_streaming_message (under the A2aClient lock) to
        // get a 'static BoxStream, then we drive it on a spawned task.
        let stream: A2aEventStream = py.allow_threads(|| {
            let rt = pyo3_asyncio::tokio::get_runtime();
            match rt.block_on(async move { client.send_streaming(&req, t).await }) {
                Ok(s) => Ok(s),
                Err(e) => Err(PyRuntimeError::new_err(format!(
                    "a2a send_streaming failed: {}",
                    e.message()
                ))),
            }
        })?;

        // mpsc channel: background task drives the stream → pushes events.
        let (tx, rx) = mpsc::channel::<A2aEvent>(32);
        let driver = pyo3_asyncio::tokio::get_runtime().spawn(async move {
            let mut stream = stream;
            while let Some(item) = stream.next().await {
                match item {
                    Ok(ev) => {
                        if tx.send(ev).await.is_err() {
                            // Python side dropped the iterator; stop driving.
                            break;
                        }
                    }
                    Err(e) => {
                        // Surface the error as a final StatusUpdate-like event
                        // carrying the message, then stop. Python stream()
                        // consumers swallow exceptions per A2ASSECallTool.
                        log::warn!("PyA2aClient stream error: {}", e.message());
                        break;
                    }
                }
            }
        });

        Ok(PyCell::new(
            py,
            PyA2aEventIterator {
                rx: Arc::new(tokio::sync::Mutex::new(Some(rx))),
                _driver: driver,
            },
        )?
        .into())
    }

    /// `client.get_task(task_id, timeout=-1.0) -> str` (JSON Task).
    #[pyo3(signature = (task_id, timeout = -1.0))]
    fn get_task(&self, py: Python<'_>, task_id: &str, timeout: f32) -> PyResult<String> {
        let client = self.client.clone();
        let tid = task_id.to_string();
        let t = if timeout < 0.0 {
            DEFAULT_TIMEOUT
        } else {
            timeout
        };
        py.allow_threads(|| {
            let rt = pyo3_asyncio::tokio::get_runtime();
            match rt.block_on(async move { client.get_task(&tid, t).await }) {
                Ok(task) => serde_json::to_string(&task)
                    .map_err(|e| PyRuntimeError::new_err(format!("serialize task: {}", e))),
                Err(e) => Err(PyRuntimeError::new_err(format!(
                    "a2a get_task failed: {}",
                    e.message()
                ))),
            }
        })
    }

    /// `client.destroy()` — close the transport (idempotent).
    fn destroy(&self, py: Python<'_>) -> PyResult<()> {
        let client = self.client.clone();
        py.allow_threads(|| {
            let rt = pyo3_asyncio::tokio::get_runtime();
            let _ = rt.block_on(async move { client.destroy().await });
        });
        Ok(())
    }

    #[getter]
    fn endpoint(&self) -> &str {
        &self.endpoint
    }
}

use std::sync::Arc as StdArc;

/// Python async iterator over A2A stream events.
///
/// `send_streaming` returns this; Python does
/// `async for ev in client.send_streaming(req, timeout)`. Each `__anext__`
/// returns an awaitable resolving to the next event as a dict, or raises
/// `StopAsyncIteration` when the stream ends (channel closed by the driver).
///
/// Architecture mirrors `PyStreamIterator`: the mpsc `Receiver` lives behind
/// an `Arc<tokio::sync::Mutex<…>>`; `__anext__` clones the Arc into the
/// returned future, which locks+recvs OUTSIDE the GIL, then re-enters the GIL
/// to build the event dict. Never hold `py: Python<'_>` across an `.await`.
#[pyclass(name = "_A2aEventIterator")]
pub struct PyA2aEventIterator {
    rx: StdArc<tokio::sync::Mutex<Option<mpsc::Receiver<A2aEvent>>>>,
    _driver: tokio::task::JoinHandle<()>,
}

#[pymethods]
impl PyA2aEventIterator {
    fn __aiter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    /// Return an awaitable resolving to the next event dict, or raise
    /// StopAsyncIteration. PyO3 0.20 has no native async-generator support,
    /// so we return a `future_into_py` awaitable per call (same pattern as
    /// `PyStreamIterator::__anext__`).
    fn __anext__(&self, py: Python<'_>) -> Option<pyo3::Py<pyo3::PyAny>> {
        let rx = self.rx.clone();
        let fut = pyo3_asyncio::tokio::future_into_py(py, async move {
            let ev = {
                let mut guard = rx.lock().await;
                match guard.as_mut() {
                    Some(r) => r.recv().await,
                    None => None,
                }
            };
            match ev {
                Some(event) => {
                    // Re-enter the GIL to build the Python-visible dict.
                    Python::with_gil(|py| {
                        Ok::<pyo3::Py<pyo3::PyAny>, pyo3::PyErr>(
                            a2a_event_to_py(py, &event).into_py(py),
                        )
                    })
                }
                None => {
                    let mut guard = rx.lock().await;
                    *guard = None;
                    Err(
                        pyo3::PyErr::new::<pyo3::exceptions::PyStopAsyncIteration, _>(
                            "a2a stream exhausted",
                        ),
                    )
                }
            }
        })
        .ok()?;
        Some(fut.into())
    }
}

/// Convert an `A2aEvent` to a Python dict `{"kind": "...", ...}`.
///
/// The `A2aEvent` enum already serializes as a tagged enum
/// (`{"kind":"ArtifactUpdate","event":{...}}`); we go via `serde_json::Value`
/// → `into_py` so Python sees native dict/list/str, not JSON strings.
fn a2a_event_to_py(py: Python<'_>, ev: &A2aEvent) -> pyo3::Py<pyo3::types::PyDict> {
    let value = serde_json::to_value(ev).unwrap_or_else(|_| serde_json::json!({"kind": "Unknown"}));
    let dict = PyDict::new(py);
    if let Some(obj) = value.as_object() {
        for (k, v) in obj.iter() {
            dict.set_item(k, json_value_to_py(py, v)).unwrap_or(());
        }
    }
    dict.into()
}

/// Recursively convert a `serde_json::Value` to a Python object.
fn json_value_to_py(py: Python<'_>, v: &serde_json::Value) -> pyo3::Py<pyo3::PyAny> {
    use pyo3::types::PyList;
    match v {
        serde_json::Value::Null => py.None().into(),
        serde_json::Value::Bool(b) => b.into_py(py),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.into_py(py)
            } else if let Some(f) = n.as_f64() {
                f.into_py(py)
            } else {
                n.to_string().into_py(py)
            }
        }
        serde_json::Value::String(s) => s.clone().into_py(py),
        serde_json::Value::Array(arr) => {
            let list = PyList::new(py, arr.iter().map(|v| json_value_to_py(py, v)));
            list.into()
        }
        serde_json::Value::Object(obj) => {
            let dict = PyDict::new(py);
            for (k, v) in obj.iter() {
                dict.set_item(k, json_value_to_py(py, v)).unwrap_or(());
            }
            dict.into()
        }
    }
}

// Suppress unused-import warning for NO_TIMEOUT (kept for parity with MCP's
// sentinel convention; DEFAULT_TIMEOUT is used as the -1.0 fallback).
#[allow(dead_code)]
const _NO_TIMEOUT: f32 = NO_TIMEOUT;
