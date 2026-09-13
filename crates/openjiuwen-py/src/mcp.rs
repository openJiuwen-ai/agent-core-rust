//! PyO3 bridge for the Rust MCP client — exposes `build_client` + the
//! `McpClient` trait to Python as the `PyMcpClient` pyclass.
//!
//! This is the Python-side analogue of `openjiuwen-jni/src/jni_mcp.rs` (which
//! bridges the same Rust core to Java via JNI). Both wrap
//! [`openjiuwen_core::foundation::tool::mcp::create_client`], which picks
//! `StdioMcpClient` or `StreamableHttpMcpClient` by `client_type`.
//!
//! ## Why sync methods (not `future_into_py` awaitables)
//!
//! jiuwen_sa's Rust ReAct loop calls `CallbackTool::invoke` (in the tokio
//! runtime context, via `block_in_place` + `with_gil`) → python `_rust_invoke`
//! → `_run_maybe_async` (`base.py`), which runs the tool's `async invoke`
//! coroutine on a **fresh event loop in a dedicated worker thread**. If
//! `PyMcpClient.call_tool` returned a `future_into_py` awaitable, that
//! awaitable is bound to pyo3_asyncio's `TaskLocals` (the main event loop);
//! `await`-ing it from the worker thread's bare loop cannot resolve the
//! tokio runtime → it would hang or error.
//!
//! The fix: **sync methods**. Each runs the underlying `McpClient` async
//! method via `pyo3_asyncio::tokio::get_runtime().block_on(...)`.
//! `get_runtime()` returns a process-global `&'static Runtime` (the same one
//! `future_into_py` futures and `PyReActAgent::stream`'s spawned task run on);
//! the worker thread is NOT inside a runtime context, so `block_on` is safe
//! (no "cannot start runtime from within runtime" panic). This mirrors how
//! `jni_mcp.rs` uses `crate::TOKIO_RUNTIME.block_on(...)` for Java.
//!
//! GIL: pyo3 sync `#[pymethods]` hold the GIL on entry; `block_on` here runs
//! pure-Rust futures (the `McpClient` impls do not call back into Python), so
//! there is no deadlock risk. We still release the GIL with `py.allow_threads`
//! during `block_on` so other Python threads can proceed while we wait on the
//! network/subprocess — same pattern as `PyResourceMgr::add_tool`.
//!
//! ## Lifecycle
//!
//! `PyMcpClient::new(config_json)` builds the client (no connect yet). Python
//! calls `connect(retry, timeout)` once, then `list_tools` to enumerate, then
//! `call_tool(name, args, timeout)` per invoke — all reusing the one
//! persistent session inside the `McpClient` (rmcp `RunningService` lives on
//! `get_runtime()`; streamable_http auto-reconnects on dead SSE sessions).
//! The `Arc<dyn McpClient>` is dropped when the `PyMcpClient` pyclass is GC'd
//! (and, for shared clients held by multiple `RustMcpTool`s, when the last
//! one is GC'd) → `StdioMcpClient`'s drop kills the child subprocess.

use std::sync::Arc;

use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;

use openjiuwen_core::foundation::tool::mcp::{McpClient, McpServerConfig, NO_TIMEOUT};

/// Python-facing MCP client handle.
///
/// Constructed from a `McpServerConfig` JSON string (same shape Java
/// `JniMcpClient.nativeCreate` takes): `{server_id, server_name, server_path,
/// client_type, params}`. `client_type` "stdio" → `StdioMcpClient`,
/// "streamable_http" → `StreamableHttpMcpClient` (reads `params.url`).
///
/// Held by Python `RustMcpTool` instances (typically shared across all tools
/// from one server — one persistent session per server, like Java's
/// `CLIENT_POOL`).
#[pyclass(name = "McpClient")]
pub struct PyMcpClient {
    client: Arc<dyn McpClient>,
    server_name: String,
}

#[pymethods]
impl PyMcpClient {
    /// `PyMcpClient(config_json)` — build a client via `create_client` (does NOT
    /// connect yet). `config_json` is the serialized `McpServerConfig`.
    #[new]
    fn new(config_json: &str) -> PyResult<Self> {
        let config: McpServerConfig = serde_json::from_str(config_json).map_err(|e| {
            PyRuntimeError::new_err(format!("PyMcpClient: parse config failed: {}", e))
        })?;
        let server_name = config.server_name.clone();
        let client = openjiuwen_core::foundation::tool::mcp::create_client(config)
            .map_err(|e| PyRuntimeError::new_err(format!("PyMcpClient: create_client failed: {}", e.message())))?;
        Ok(Self {
            client,
            server_name,
        })
    }

    /// `client.connect(retry_times, timeout) -> bool`.
    /// `timeout` of -1.0 means NO_TIMEOUT (default SDK sentinel).
    fn connect(&self, py: Python<'_>, retry_times: u32, timeout: f32) -> PyResult<bool> {
        let client = self.client.clone();
        let t = if timeout < 0.0 { NO_TIMEOUT } else { timeout };
        py.allow_threads(|| {
            let rt = pyo3_asyncio::tokio::get_runtime();
            match rt.block_on(async move { client.connect(retry_times, t).await }) {
                Ok(b) => Ok(b),
                Err(e) => {
                    log::warn!(
                        "PyMcpClient.connect: server='{}': {}",
                        self.server_name,
                        e.message()
                    );
                    Ok(false)
                }
            }
        })
    }

    /// `client.disconnect(timeout) -> bool`.
    fn disconnect(&self, py: Python<'_>, timeout: f32) -> PyResult<bool> {
        let client = self.client.clone();
        let t = if timeout < 0.0 { NO_TIMEOUT } else { timeout };
        py.allow_threads(|| {
            let rt = pyo3_asyncio::tokio::get_runtime();
            match rt.block_on(async move { client.disconnect(t).await }) {
                Ok(b) => Ok(b),
                Err(e) => {
                    log::warn!(
                        "PyMcpClient.disconnect: server='{}': {}",
                        self.server_name,
                        e.message()
                    );
                    Ok(false)
                }
            }
        })
    }

    /// `client.list_tools(timeout) -> str` (JSON array of McpToolCard).
    /// Shape: `[{"name","server_name","description","inputParams"}, ...]`
    /// (note `inputParams` is camelCase, matching the Java side).
    fn list_tools(&self, py: Python<'_>, timeout: f32) -> PyResult<String> {
        let client = self.client.clone();
        let t = if timeout < 0.0 { NO_TIMEOUT } else { timeout };
        let result = py.allow_threads(|| {
            let rt = pyo3_asyncio::tokio::get_runtime();
            rt.block_on(async move { client.list_tools(t).await })
        });
        match result {
            Ok(tools) => {
                let json = serde_json::to_string(&tools).unwrap_or_else(|_| "[]".to_string());
                log::debug!(
                    "PyMcpClient.list_tools: server='{}' {} tools",
                    self.server_name,
                    tools.len()
                );
                Ok(json)
            }
            Err(e) => Err(PyRuntimeError::new_err(format!(
                "list_tools failed for server '{}': {}",
                self.server_name,
                e.message()
            ))),
        }
    }

    /// `client.call_tool(tool_name, args_json, timeout) -> str` (JSON result).
    /// `args_json` is a JSON object of named params; returns a JSON-encoded
    /// `McpToolResult` (an untagged enum of `Text(String)|Other(String)` → a
    /// plain JSON string). Python `json.loads(raw)` yields the text.
    fn call_tool(
        &self,
        py: Python<'_>,
        tool_name: &str,
        args_json: &str,
        timeout: f32,
    ) -> PyResult<String> {
        let args: serde_json::Value = if args_json.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_str(args_json).unwrap_or(serde_json::Value::Null)
        };
        let client = self.client.clone();
        let name = tool_name.to_string();
        let t = if timeout < 0.0 { NO_TIMEOUT } else { timeout };
        let result = py.allow_threads(|| {
            let rt = pyo3_asyncio::tokio::get_runtime();
            rt.block_on(async move { client.call_tool(&name, &args, t).await })
        });
        match result {
            Ok(r) => {
                let json = serde_json::to_string(&r).unwrap_or_else(|_| "\"\"".to_string());
                Ok(json)
            }
            Err(e) => Err(PyRuntimeError::new_err(format!(
                "call_tool '{}' failed on server '{}': {}",
                tool_name,
                self.server_name,
                e.message()
            ))),
        }
    }

    /// Diagnostics: the server name this client was built for.
    #[getter]
    fn server_name(&self) -> &str {
        &self.server_name
    }
}
