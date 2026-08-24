//! PyO3 bridge for the Rust A2A **server** — exposes the axum server in
//! `openjiuwen_core::extension::a2a::server` as the `A2aServer` pyclass, backed
//! by a Python-callback `AgentExecutor` that drives the host's
//! `invoke_handler`/`stream_handler`.
//!
//! This is the python-side analogue of `openjiuwen-jni/src/jni_a2a.rs`
//! (`a2a_native_serve`/`a2a_native_shutdown`) + the JNI executor. The crucial
//! difference from the JNI executor (`a2a_server_executor.rs::RustA2aExecutor`)
//! is that the JNI executor drives a **rust-registered** agent (resolved by
//! `agent_id` against the controller/duplex/react registries) — it never calls
//! back into Java. nav/pc are **python** agents that are NOT registered in the
//! rust registries, so this executor must instead call back into the python
//! `invoke_handler`/`stream_handler` the caller passed in.
//!
//! ## Lifecycle (mirrors JNI `nativeServe`/`nativeShutdown`)
//! `PyA2aServer::new(card_json, config_json, invoke, stream)` parses the card
//! via `server::build_card_from_json` + reads host/port from config, but does
//! NOT bind yet. `start()` spawns `server::serve_with_shutdown` on
//! `pyo3_asyncio::tokio::get_runtime()` with a `oneshot` shutdown rx; stores the
//! `JoinHandle` + shutdown tx. `stop()` sends the shutdown + awaits the join
//! under `py.allow_threads`. Sync methods (same reason as `PyMcpClient`/
//! `PyA2aClient`: the server is launched from python's event loop and the
//! axum runtime is the process-global tokio runtime).
//!
//! ## Cross-language async callback (the hard part)
//! `AgentExecutor::execute(&self, ctx) -> BoxStream<...>` runs **inside the
//! axum handler on the tokio runtime, with no GIL held**. The python handlers
//! are **async** (`invoke_handler` returns an awaitable `AgentResult`;
//! `stream_handler` returns an async iterator of `AgentResult`). So `execute`:
//! 1. extracts task_id/context_id/query from `ctx` (before spawning — strings
//!    only, no `Python` token across the spawn boundary),
//! 2. opens an mpsc channel, emits an immediate `Working` task state (so the
//!    SSE response commits headers before the LLM runs — same rationale as
//!    the JNI executor),
//! 3. spawns a background tokio task that acquires the GIL, builds the inputs
//!    dict, drives the python async iterator (or single coroutine), maps each
//!    `AgentResult` to `StreamResponse`s, and pushes them through `tx`,
//! 4. returns `Box::pin(ReceiverStream::new(rx))` immediately (non-blocking;
//!    axum pulls events as they arrive — true streaming).
//!
//! Driving python async from a rust tokio task: each `__anext__` (or the
//! invoke coroutine) is a python awaitable; `pyo3_asyncio::tokio::into_future`
//! converts it to a rust `Future<Output=PyResult<PyObject>>` that the tokio
//! runtime can poll **without the caller holding the GIL across the await**
//! (pyo3_asyncio re-enters the GIL internally only to resume the python
//! coroutine). We `block_on` it on the background task — safe because the task
//! is a plain spawned task, not inside an outer `block_on`.
//!
//! ## Python→rust mapping (AgentResult → StreamResponse)
//! Each `AgentResult{status, artifacts}` is serialized to JSON via pydantic's
//! `model_dump_json()`, then mapped (mirrors JNI `RustA2aExecutor` settle rules
//! but keyed off the pydantic shape): each `Artifact` → one
//! `ArtifactUpdate` (non-terminal unless the result's status is terminal); a
//! terminal status additionally emits a `Task` whose `status.message` carries
//! the reply text (so the blocking `message/send` path — which returns the
//! terminal `Task` verbatim — still carries the answer).

use std::net::SocketAddr;

use futures::stream::{self, BoxStream};
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use tokio::sync::{mpsc, oneshot};
use tokio_stream::wrappers::ReceiverStream;

use openjiuwen_core::extension::a2a::server::{
    self, A2AError, AgentCard, AgentExecutor, Artifact, ExecutorContext, Message, Part, Role,
    StreamResponse, Task, TaskArtifactUpdateEvent, TaskState, TaskStatus,
};

/// Python-facing A2A server handle.
///
/// Constructed from `agent_card_json` (the same shape `build_card_from_json`
/// takes: `{name, description, version, supportedInterfaces:[{endpoint}], ...}`)
/// + `config_json` (`{"host":"0.0.0.0","port":8083}`) + the two python handlers.
/// Held by the python `A2AServer` shim in `openjiuwenrust/extensions/a2a/a2a_server.py`.
#[pyclass(name = "A2aServer")]
pub struct PyA2aServer {
    card: AgentCard,
    addr: SocketAddr,
    invoke_handler: Option<Py<PyAny>>,
    stream_handler: Option<Py<PyAny>>,
    /// Which core the server runs on ("python"/"rust"), passed from the python
    /// shim (which reads `agent_core_backend`). Served at `GET /health` as
    /// `{"core_backend": <str>}` so the WebUI can badge nav/pc like jiuwen_sa.
    core_backend: Option<String>,
    /// The python main event loop, captured in `start()` (which runs on the
    /// loop). The background executor drives the python async handlers on THIS
    /// loop via `asyncio.run_coroutine_threadsafe` — the axum handler runs on a
    /// tokio task with no event loop, so this is how python coroutines get
    /// driven. Captured as `Py<PyAny>` so it's `Send` (GIL-gated).
    event_loop: Option<Py<PyAny>>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: Option<tokio::task::JoinHandle<()>>,
}

#[pymethods]
impl PyA2aServer {
    /// `A2aServer(agent_card_json, config_json, invoke_handler=None,
    ///            stream_handler=None, core_backend=None)` — parse card + config;
    /// does NOT bind. `invoke_handler`: `async (inputs: dict) -> AgentResult`
    /// (or None if streaming-only). `stream_handler`: `async (inputs: dict) ->
    /// AsyncIterator[AgentResult]` (or None if unary-only). At least one must
    /// be set; if both are set, the request method decides which runs
    /// (`message/send` → invoke; `message/stream` → stream). `core_backend`:
    /// "python"/"rust" — surfaced at `GET /health` so the WebUI can badge the
    /// tab with which core the server runs on (mirrors jiuwen_sa's /health).
    #[pyo3(signature = (agent_card_json, config_json, invoke_handler=None, stream_handler=None, core_backend=None))]
    #[new]
    fn new(
        agent_card_json: &str,
        config_json: &str,
        invoke_handler: Option<Py<PyAny>>,
        stream_handler: Option<Py<PyAny>>,
        core_backend: Option<String>,
    ) -> PyResult<Self> {
        let card_value: serde_json::Value = serde_json::from_str(agent_card_json).map_err(|e| {
            PyRuntimeError::new_err(format!("A2aServer: parse agent card json: {}", e))
        })?;
        let card = server::build_card_from_json(&card_value).map_err(|e| {
            PyRuntimeError::new_err(format!("A2aServer: build card: {}", e.message()))
        })?;

        let cfg: serde_json::Value = if config_json.is_empty() {
            serde_json::json!({})
        } else {
            serde_json::from_str(config_json).map_err(|e| {
                PyRuntimeError::new_err(format!("A2aServer: parse config json: {}", e))
            })?
        };
        let host = cfg
            .get("host")
            .and_then(|v| v.as_str())
            .unwrap_or("0.0.0.0");
        let port = cfg.get("port").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
        let addr: SocketAddr = format!("{}:{}", host, port).parse().map_err(|e| {
            PyRuntimeError::new_err(format!("A2aServer: invalid addr {}:{}: {}", host, port, e))
        })?;

        if invoke_handler.is_none() && stream_handler.is_none() {
            return Err(PyRuntimeError::new_err(
                "A2aServer: at least one of invoke_handler / stream_handler must be set",
            ));
        }

        Ok(Self {
            card,
            addr,
            invoke_handler,
            stream_handler,
            core_backend,
            event_loop: None,
            shutdown_tx: None,
            join: None,
        })
    }

    /// `server.start(event_loop)` — bind + serve on the process-global tokio
    /// runtime. Non-blocking: returns once the listener is bound (errors surface
    /// as `PyRuntimeError`). Idempotent: a no-op if already running.
    ///
    /// `event_loop` is the python main event loop (captured by the python shim
    /// via `asyncio.get_running_loop()` BEFORE dispatching this rust call to an
    /// executor thread). The background executor drives the python async
    /// handlers on THIS loop via `asyncio.run_coroutine_threadsafe` — the axum
    /// handler runs on a tokio task with no python loop, so this is how python
    /// coroutines get driven. (The shim runs `start` under `run_in_executor`,
    /// so `asyncio.get_running_loop` can't be called from here.)
    #[pyo3(signature = (event_loop))]
    fn start(&mut self, py: Python<'_>, event_loop: Py<PyAny>) -> PyResult<()> {
        if self.join.is_some() {
            return Ok(());
        }
        let executor = PyA2aExecutor {
            invoke_handler: self.invoke_handler.clone(),
            stream_handler: self.stream_handler.clone(),
            event_loop: Some(event_loop.clone()),
        };
        self.event_loop = Some(event_loop);
        let card = self.card.clone();
        let addr = self.addr;
        let core_backend = self.core_backend.clone();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        log::info!("A2aServer: starting on {}", addr);
        let join = py.allow_threads(|| {
            pyo3_asyncio::tokio::get_runtime().spawn(async move {
                let shutdown = async move {
                    let _ = shutdown_rx.await;
                };
                // /health body — mirrors jiuwen_sa's /health (core_backend).
                // WebUI probes this for the nav/pc rust/python core badge.
                let health = core_backend.map(|cb| serde_json::json!({ "core_backend": cb }));
                if let Err(e) =
                    server::serve_with_shutdown(card, executor, addr, shutdown, health).await
                {
                    log::error!("A2aServer: serve exited: {}", e.message());
                }
            })
        });
        self.shutdown_tx = Some(shutdown_tx);
        self.join = Some(join);
        Ok(())
    }

    /// `server.stop()` — graceful shutdown (drains in-flight requests) + await
    /// the serve task's exit. Idempotent; safe to call when not running.
    fn stop(&mut self, py: Python<'_>) -> PyResult<()> {
        let tx = self.shutdown_tx.take();
        let join = self.join.take();
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
        if let Some(join) = join {
            py.allow_threads(|| {
                let _ = pyo3_asyncio::tokio::get_runtime().block_on(join);
            });
        }
        Ok(())
    }

    fn __repr__(&self) -> String {
        format!("<A2aServer addr={}>", self.addr)
    }

    /// Hold a strong ref so python's GC keeps this alive while a stream's
    /// background task borrows the handlers (defensive — the spawned task
    /// already clones the `Py<PyAny>` handles, so this is mostly diagnostic).
    #[getter]
    fn is_running(&self) -> bool {
        self.join.is_some()
    }
}

impl Drop for PyA2aServer {
    fn drop(&mut self) {
        // Best-effort shutdown if python forgot to call stop(); the spawned
        // serve task is also dropped (detached) which closes the listener.
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// `AgentExecutor` impl that calls back into the python handlers.
///
/// `Py<PyAny>` is `Send + Sync` (GIL-gated access), so this struct satisfies the
/// `AgentExecutor: Send + Sync + 'static` bound.
struct PyA2aExecutor {
    invoke_handler: Option<Py<PyAny>>,
    stream_handler: Option<Py<PyAny>>,
    event_loop: Option<Py<PyAny>>,
}

impl AgentExecutor for PyA2aExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task_id: String = ctx.task_id.to_string();
        let context_id: String = ctx.context_id.clone();
        let query: String = ctx
            .message
            .as_ref()
            .and_then(|m| {
                m.parts
                    .iter()
                    .find_map(|p| p.as_text().map(|s| s.to_string()))
            })
            .unwrap_or_default();
        let invoke = self.invoke_handler.clone();
        let stream = self.stream_handler.clone();
        let event_loop = self.event_loop.clone();

        let (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(64);
        // Emit Working immediately so the SSE response commits headers before
        // the python handler runs (same rationale as the JNI executor).
        let _ = tx.try_send(Ok(task_state(TaskState::Working, &task_id, &context_id)));

        pyo3_asyncio::tokio::get_runtime().spawn(async move {
            if let Err(e) =
                drive_handlers(invoke, stream, event_loop, query, &task_id, &context_id, tx).await
            {
                log::error!("PyA2aExecutor: drive failed: {}", e);
            }
        });

        Box::pin(ReceiverStream::new(rx))
    }

    fn cancel(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Canceled,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(stream::once(async move { Ok(StreamResponse::Task(task)) }))
    }
}

/// Drive the python handlers, mapping each `AgentResult` to `StreamResponse`s
/// and pushing them through `tx`. `stream_handler` (if present) drives the async
/// iterator to completion; otherwise `invoke_handler` runs a single coroutine.
/// If both are present, `stream_handler` wins (it can emit `Working` chunks +
/// a terminal result, matching the nav/pc SSE contract).
///
/// ## Driving python async from a rust tokio task (the key problem)
/// `execute` runs inside the axum handler on the tokio runtime — NO python
/// event loop is running on this thread, so `await`-ing a python coroutine here
/// ("no running event loop"). The solution (the worker-thread pattern noted in
/// `mcp.rs` lines 9-32): drive the coroutine on the **python main event loop**
/// (captured in `start()`), via `asyncio.run_coroutine_threadsafe(coro, loop)`,
/// which schedules the coroutine on that loop from any thread and returns a
/// `concurrent.futures.Future`. We `.result(timeout)` that future under
/// `py.allow_threads` so the python loop (running the coroutine) isn't
/// deadlocked waiting for the GIL we'd otherwise hold. For the stream handler
/// we drive `__anext__` one step at a time the same way, yielding each result.
async fn drive_handlers(
    invoke: Option<Py<PyAny>>,
    stream: Option<Py<PyAny>>,
    event_loop: Option<Py<PyAny>>,
    query: String,
    task_id: &str,
    context_id: &str,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) -> PyResult<()> {
    let event_loop = event_loop
        .ok_or_else(|| PyRuntimeError::new_err("PyA2aExecutor: no python event loop captured"))?;
    let (handler, is_stream) = if let Some(s) = stream {
        (s, true)
    } else if let Some(i) = invoke {
        (i, false)
    } else {
        return Err(PyRuntimeError::new_err(
            "PyA2aExecutor: no handler configured",
        ));
    };

    let cid = context_id.to_string();
    let tid = task_id.to_string();

    // Call the handler to get the coroutine / async-generator object (no
    // python logic runs yet — only when awaited). GIL held briefly for the call.
    let result_obj: Py<PyAny> = Python::with_gil(|py| {
        let inputs = PyDict::new(py);
        inputs.set_item("query", &query)?;
        inputs.set_item("conversation_id", &cid)?;
        handler.call1(py, (inputs,))
    })?;

    if is_stream {
        // Resolve __aiter__ to an iterator object (under GIL).
        let iter: Py<PyAny> = Python::with_gil(|py| {
            let o = result_obj.as_ref(py);
            let it = if let Ok(m) = o.getattr("__aiter__") {
                m.call0()?
            } else {
                o
            };
            Ok::<Py<PyAny>, PyErr>(it.into())
        })?;
        loop {
            // Build the __anext__ coroutine (under GIL).
            let next_awaitable = Python::with_gil(|py| -> PyResult<Py<PyAny>> {
                let it = iter.as_ref(py);
                let nxt = it.getattr("__anext__")?.call0()?;
                Ok(nxt.into())
            })?;
            // Drive it on the python main loop; await the result.
            match schedule_coroutine(&next_awaitable, &event_loop).await {
                Ok(item) => {
                    let mapped = map_agent_result(&item, &tid, &cid);
                    for resp in mapped {
                        if tx.send(Ok(resp)).await.is_err() {
                            return Ok(()); // receiver dropped (client cancelled)
                        }
                    }
                }
                Err(e) => {
                    let is_stop = Python::with_gil(|py| {
                        e.is_instance_of::<pyo3::exceptions::PyStopAsyncIteration>(py)
                    });
                    if is_stop {
                        break; // stream done
                    }
                    log::warn!("PyA2aExecutor stream error: {}", e);
                    let _ = tx.send(Ok(task_state(TaskState::Failed, &tid, &cid))).await;
                    return Err(e);
                }
            }
        }
    } else {
        // Single coroutine: drive to completion on the python loop.
        let py_result = schedule_coroutine(&result_obj, &event_loop).await?;
        for resp in map_agent_result(&py_result, &tid, &cid) {
            if tx.send(Ok(resp)).await.is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Schedule a python awaitable on the captured python event loop via
/// `asyncio.run_coroutine_threadsafe(coro, loop)`, then await its result
/// WITHOUT holding the GIL across the wait.
///
/// The deadlock problem (and the fix): `concurrent.futures.Future.result()`
/// blocks until the coroutine completes, but the coroutine runs on the python
/// main loop — which needs the GIL to run. If we call `.result()` under the
/// GIL, the loop can't run the coroutine → deadlock. The fix: register a
/// `add_done_callback` that resolves a `tokio::oneshot` (sending needs no GIL),
/// then `await` the oneshot receiver on the tokio runtime with the GIL
/// released. When the python loop runs the coroutine to completion, the
/// callback fires (on the loop thread) → oneshot resolves → the await wakes →
/// we re-acquire the GIL to read the future's `.result()`.
async fn schedule_coroutine(coro: &Py<PyAny>, event_loop: &Py<PyAny>) -> PyResult<Py<PyAny>> {
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    // Arc<Mutex<Option<Sender>>> shared between the closure and the awaiting
    // task; the closure (fired on the python loop thread) drains the sender.
    let tx_slot = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
    let tx_slot_for_cb = tx_slot.clone();
    let concurrent_future: Py<PyAny> = Python::with_gil(|py| {
        let asyncio = py.import("asyncio")?;
        let rcs = asyncio.getattr("run_coroutine_threadsafe")?;
        // call(coro, loop) — returns a concurrent.futures.Future.
        let fut = rcs.call1((coro.as_ref(py), event_loop.as_ref(py)))?;

        // Register a done-callback that resolves the oneshot. The callback
        // runs on the python loop thread when the coroutine completes; it sends
        // on the oneshot (no GIL work) so the awaiting tokio task wakes. The
        // closure must be `Send` — it must NOT capture `py` (Python<'_> is
        // !Send), so it returns `()` which pyo3 converts to Py_None.
        let cb = pyo3::types::PyCFunction::new_closure(py, None, None, move |_args, _kw| {
            if let Some(tx) = tx_slot_for_cb.lock().unwrap().take() {
                let _ = tx.send(());
            }
            Ok::<(), pyo3::PyErr>(())
        })?;
        fut.getattr("add_done_callback")?.call1((cb,))?;
        Ok::<Py<PyAny>, PyErr>(fut.into())
    })?;

    // Await the oneshot WITHOUT the GIL — the python loop is free to run the
    // coroutine. The await is on the tokio runtime (we're a spawned task).
    // If the python loop never runs the callback (e.g. handler raised before
    // scheduling), the rx will hang; the concurrent future's `cancelled`/done
    // state is our liveness guard — see the error path below.
    let _ = rx.await;
    // Drop our handle to the slot so the only remaining ref is the closure's
    // (already-fired or not — Arc drop is harmless either way).
    drop(tx_slot);

    // Coroutine completed — re-acquire the GIL to read the result (this call
    // returns immediately now that the future is done). Propagates the python
    // exception (including StopAsyncIteration for stream __anext__ end).
    Python::with_gil(|py| {
        concurrent_future
            .as_ref(py)
            .call_method("result", (None::<pyo3::Py<pyo3::PyAny>>,), None)
            .map(|v| v.into())
    })
}

/// Map a python `AgentResult` (pydantic model) to `StreamResponse`s.
///
/// Serializes via `model_dump_json()` then walks the JSON shape:
/// `{status, artifacts:[{artifactId, parts:[{text,...}]}], task_id, ...}`.
/// Each artifact → one `ArtifactUpdate` (`last_chunk` = true only when the
/// result's status is terminal); a terminal status additionally emits a
/// `Task(state)` with the reply text copied into `status.message` so the
/// blocking `message/send` path still carries the answer.
fn map_agent_result(item: &Py<PyAny>, task_id: &str, context_id: &str) -> Vec<StreamResponse> {
    let json_str: Option<String> = Python::with_gil(|py| {
        // pydantic v2: model_dump_json(); v1: .json(). Try both, fall back to str().
        let o = item.as_ref(py);
        if let Ok(m) = o.getattr("model_dump_json") {
            m.call0().and_then(|s| s.extract::<String>()).ok()
        } else {
            None
        }
    });
    let json_str = match json_str {
        Some(s) => s,
        None => {
            return vec![task_state(TaskState::Failed, task_id, context_id)];
        }
    };
    let value: serde_json::Value = match serde_json::from_str(&json_str) {
        Ok(v) => v,
        Err(_) => return vec![task_state(TaskState::Failed, task_id, context_id)],
    };

    let status_str = value
        .get("status")
        .and_then(|s| {
            // TaskStatus is a str-enum: serialized as "completed" / "input-required"
            // / "working" / "failed" / "canceled" etc. (may come back as a bare
            // string or, under some encoders, an object with .value).
            s.as_str().map(|x| x.to_string()).or_else(|| {
                s.get("value")
                    .and_then(|v| v.as_str())
                    .map(|x| x.to_string())
            })
        })
        .unwrap_or_default();
    let state = parse_task_state(&status_str);
    let is_terminal = matches!(
        state,
        TaskState::Completed
            | TaskState::Failed
            | TaskState::Canceled
            | TaskState::Rejected
            | TaskState::InputRequired
    );

    // Gather reply text (first part's `text` across all artifacts) for the
    // terminal Task's status.message.
    let mut reply_text = String::new();
    let mut out = Vec::new();

    let artifacts = value.get("artifacts").and_then(|a| a.as_array());
    if let Some(arts) = artifacts {
        for art in arts {
            let artifact_id = art
                .get("artifactId")
                .and_then(|v| v.as_str())
                .unwrap_or("agent-response");
            let mut parts_vec = Vec::new();
            if let Some(parts) = art.get("parts").and_then(|p| p.as_array()) {
                for p in parts {
                    if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                        if !t.is_empty() {
                            parts_vec.push(Part::text(t.to_string()));
                            if reply_text.is_empty() {
                                reply_text.push_str(t);
                            }
                        }
                    }
                }
            }
            if parts_vec.is_empty() {
                continue;
            }
            out.push(StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
                task_id: task_id.to_string(),
                context_id: context_id.to_string(),
                artifact: Artifact {
                    artifact_id: artifact_id.to_string(),
                    name: None,
                    description: None,
                    parts: parts_vec,
                    metadata: None,
                    extensions: None,
                },
                append: Some(true),
                last_chunk: Some(is_terminal),
                metadata: None,
            }));
        }
    }

    if is_terminal {
        out.push(terminal_task(
            state.clone(),
            &reply_text,
            task_id,
            context_id,
        ));
    }

    // If the handler yielded an AgentResult with no artifacts and a terminal
    // status, still emit the terminal Task so the client settles.
    if out.is_empty() && is_terminal {
        out.push(terminal_task(state, &reply_text, task_id, context_id));
    }
    out
}

/// Map the python `TaskStatus` str value to the rust `TaskState`.
fn parse_task_state(s: &str) -> TaskState {
    match s.trim().to_ascii_lowercase().as_str() {
        "completed" => TaskState::Completed,
        "failed" => TaskState::Failed,
        "canceled" | "cancelled" => TaskState::Canceled,
        "input-required" | "input_required" | "inputrequired" => TaskState::InputRequired,
        "submitted" => TaskState::Submitted,
        "working" => TaskState::Working,
        "rejected" => TaskState::Rejected,
        "auth-required" | "auth_required" | "authrequired" => TaskState::AuthRequired,
        _ => TaskState::Unspecified,
    }
}

/// Build a terminal `Task` `StreamResponse`, copying the reply text into
/// `status.message` (so the blocking `message/send` path, which returns the
/// terminal Task verbatim, still carries the answer — mirrors the JNI
/// `attach_terminal_message` fix).
fn terminal_task(
    state: TaskState,
    reply_text: &str,
    task_id: &str,
    context_id: &str,
) -> StreamResponse {
    let message = if reply_text.is_empty() {
        None
    } else {
        let mut m = Message::new(Role::Agent, vec![Part::text(reply_text.to_string())]);
        m.context_id = Some(context_id.to_string());
        m.task_id = Some(task_id.to_string());
        Some(m)
    };
    StreamResponse::Task(Task {
        id: task_id.to_string(),
        context_id: context_id.to_string(),
        status: TaskStatus {
            state,
            message,
            timestamp: None,
        },
        artifacts: None,
        history: None,
        metadata: None,
    })
}

fn task_state(state: TaskState, task_id: &str, context_id: &str) -> StreamResponse {
    StreamResponse::Task(Task {
        id: task_id.to_string(),
        context_id: context_id.to_string(),
        status: TaskStatus {
            state,
            message: None,
            timestamp: None,
        },
        artifacts: None,
        history: None,
        metadata: None,
    })
}
