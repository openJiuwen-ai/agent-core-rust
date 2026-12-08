//! A2A client/server bindings (`openjiuwen.extensions.a2a`).

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use openjiuwen_core::a2a::client::{build_client, A2aClient, A2aClientConfig};
use openjiuwen_core::a2a::server::{build_card_from_json, serve_with_listener, RustA2aExecutor};

use crate::runtime::runtime;

fn parse_json(text: &str, label: &str) -> PyResult<Value> {
    serde_json::from_str(text).map_err(|e| PyValueError::new_err(format!("{label}: {e}")))
}

/// Python-facing A2A client.
#[pyclass(name = "A2aClient")]
pub struct PyA2aClient {
    inner: Arc<dyn A2aClient>,
    endpoint: String,
}

#[pymethods]
impl PyA2aClient {
    #[staticmethod]
    fn from_config(config_json: &str) -> PyResult<Self> {
        let config: A2aClientConfig = serde_json::from_str(config_json)
            .map_err(|e| PyValueError::new_err(format!("config_json: {e}")))?;
        let endpoint = config.endpoint.clone();
        Ok(Self {
            inner: build_client(config),
            endpoint,
        })
    }

    /// `client.send_message(request_json, timeout=-1.0) -> str`.
    #[pyo3(signature = (request_json, timeout = -1.0))]
    fn send_message(
        &self,
        py: Python<'_>,
        request_json: &str,
        timeout: f32,
    ) -> PyResult<String> {
        let request = parse_json(request_json, "request_json")?;
        let inner = self.inner.clone();
        py.allow_threads(|| runtime().block_on(inner.send_message(&request, timeout)))
            .map_err(|e| PyRuntimeError::new_err(format!("{e}")))
    }

    /// `client.get_task(task_id, timeout=-1.0) -> task_json`.
    #[pyo3(signature = (task_id, timeout = -1.0))]
    fn get_task(&self, py: Python<'_>, task_id: &str, timeout: f32) -> PyResult<String> {
        let inner = self.inner.clone();
        let task = py
            .allow_threads(|| runtime().block_on(inner.get_task(task_id, timeout)))
            .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
        serde_json::to_string(&task)
            .map_err(|e| PyValueError::new_err(format!("serialize task: {e}")))
    }

    /// `client.cancel_task(task_id, timeout=-1.0) -> task_json`.
    #[pyo3(signature = (task_id, timeout = -1.0))]
    fn cancel_task(&self, py: Python<'_>, task_id: &str, timeout: f32) -> PyResult<String> {
        let inner = self.inner.clone();
        let task = py
            .allow_threads(|| runtime().block_on(inner.cancel_task(task_id, timeout)))
            .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
        serde_json::to_string(&task)
            .map_err(|e| PyValueError::new_err(format!("serialize task: {e}")))
    }

    /// `client.destroy()`.
    fn destroy(&self, py: Python<'_>) -> PyResult<()> {
        let inner = self.inner.clone();
        py.allow_threads(|| runtime().block_on(inner.destroy()))
            .map_err(|e| PyRuntimeError::new_err(format!("{e}")))
    }

    /// Configured endpoint URL.
    fn endpoint(&self) -> String {
        self.endpoint.clone()
    }
}

/// Python-facing A2A server adapter.
///
/// `start()` spawns `serve_with_shutdown` on the shared runtime using
/// `RustA2aExecutor` (which resolves the agent id from the core registry);
/// `stop()` signals graceful shutdown.
#[pyclass(name = "A2aServerAdapter")]
pub struct PyA2aServerAdapter {
    card_json: String,
    agent_id: String,
    addr: SocketAddr,
    shutdown: Mutex<Option<oneshot::Sender<()>>>,
    running: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<String>>>,
    bound_addr: Mutex<Option<SocketAddr>>,
}

#[pymethods]
impl PyA2aServerAdapter {
    #[new]
    #[pyo3(signature = (card_json, agent_id, host = "127.0.0.1", port = 0))]
    fn new(card_json: &str, agent_id: &str, host: &str, port: u16) -> PyResult<Self> {
        let addr: SocketAddr = format!("{host}:{port}")
            .parse()
            .map_err(|e| PyValueError::new_err(format!("invalid address {host}:{port}: {e}")))?;
        Ok(Self {
            card_json: card_json.to_string(),
            agent_id: agent_id.to_string(),
            addr,
            shutdown: Mutex::new(None),
            running: Arc::new(AtomicBool::new(false)),
            last_error: Arc::new(Mutex::new(None)),
            bound_addr: Mutex::new(None),
        })
    }

    /// Start serving; returns `false` if already running.
    ///
    /// The listener is bound before the serve task is spawned, so bind
    /// failures (e.g. `EADDRINUSE`) are returned as `Err` instead of being
    /// lost. Runtime errors after the listener is up are stored in
    /// [`Self::last_error`].
    fn start(&self) -> PyResult<bool> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(false);
        }
        let card_value = parse_json(&self.card_json, "card_json")?;
        let card = build_card_from_json(&card_value)
            .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
        let executor = RustA2aExecutor::new(self.agent_id.clone());
        let listener = runtime()
            .block_on(TcpListener::bind(self.addr))
            .map_err(|e| PyRuntimeError::new_err(format!("bind {}: {e}", self.addr)))?;
        let bound = listener
            .local_addr()
            .map_err(|e| PyRuntimeError::new_err(format!("local_addr: {e}")))?;
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(false);
        }
        if let Ok(mut slot) = self.last_error.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = self.bound_addr.lock() {
            *slot = Some(bound);
        }
        let (tx, rx) = oneshot::channel();
        if let Ok(mut slot) = self.shutdown.lock() {
            *slot = Some(tx);
        }
        let running = self.running.clone();
        let last_error = self.last_error.clone();
        runtime().spawn(async move {
            let shutdown = async {
                let _ = rx.await;
            };
            if let Err(e) = serve_with_listener(card, executor, listener, shutdown, None).await {
                if let Ok(mut slot) = last_error.lock() {
                    *slot = Some(format!("{e}"));
                }
            }
            running.store(false, Ordering::SeqCst);
        });
        Ok(true)
    }

    /// Signal graceful shutdown; returns `false` if not running.
    fn stop(&self) -> bool {
        if let Ok(mut slot) = self.shutdown.lock() {
            if let Some(tx) = slot.take() {
                let _ = tx.send(());
                return true;
            }
        }
        false
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Most recent bind/start/runtime error, if any.
    fn last_error(&self) -> Option<String> {
        self.last_error
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
    }

    fn address(&self) -> String {
        self.bound_addr
            .lock()
            .ok()
            .and_then(|slot| *slot)
            .unwrap_or(self.addr)
            .to_string()
    }
}

/// `create_a2a_remote_client(config_json) -> A2aClient`.
#[pyfunction]
fn create_a2a_remote_client(config_json: &str) -> PyResult<PyA2aClient> {
    PyA2aClient::from_config(config_json)
}

/// `create_a2a_server_adapter(card_json, agent_id, host, port)`.
#[pyfunction]
#[pyo3(signature = (card_json, agent_id, host = "127.0.0.1", port = 0))]
fn create_a2a_server_adapter(
    card_json: &str,
    agent_id: &str,
    host: &str,
    port: u16,
) -> PyResult<PyA2aServerAdapter> {
    PyA2aServerAdapter::new(card_json, agent_id, host, port)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyA2aClient>()?;
    m.add_class::<PyA2aServerAdapter>()?;
    m.add_function(wrap_pyfunction!(create_a2a_remote_client, m)?)?;
    m.add_function(wrap_pyfunction!(create_a2a_server_adapter, m)?)?;
    Ok(())
}
