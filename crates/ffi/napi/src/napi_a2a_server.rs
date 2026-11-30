//! A2A **server** NAPI surface (B02) — run an A2A endpoint from ArkTS, and let
//! ArkTS define the agent logic behind it.
//!
//! Mirrors `crates/ffi/jni/src/jni_a2a.rs` (server half) and
//! `crates/ffi/py/src/a2a_server.rs` (`A2aServer`), translated from
//! JNI/PyO3 to NAPI. Prefix `a2aServer` (spec §3: one prefix per core module;
//! bare `a2a` is the client face).
//!
//! # Two paths (same split as jni)
//!
//! 1. **axum path** — `a2aServerStart(cardJson, configJson)` binds a real TCP
//!    listener and serves `POST /a2a/jsonrpc/` (plus
//!    `GET /.well-known/agent-card.json`) via
//!    `a2a::server::serve_with_shutdown`. The executor behind it is either
//!    [`RustA2aExecutor`] (a Rust agent in the core registry, resolved by agent
//!    id) or a **host-callback executor** registered through
//!    `a2aServerRegisterHandler`. `a2aServerStop(handle)` ends it.
//! 2. **transport path** — `a2aServerRegisterExecutor` /
//!    `a2aServerSetTaskStoreInMemory|Redis` cache a `DefaultRequestHandler` per
//!    agent id, and `a2aServerHandleRequest(agentId, body, headersJson, onEvent)`
//!    dispatches one JSON-RPC body against it — for a host that owns its own
//!    HTTP transport (jni `nativeHandleRequest` + `nativeSetTaskStore`).
//!
//! # Streaming: form A only (spec §6.2 — **no new poll semantics**)
//!
//! `a2aPollEvent` is the spec's one sanctioned pull-mode exception; it is
//! **not** generalized here. Both server paths stream by **push**:
//!
//! - downstream (Rust → ArkTS): the transport path's `onEvent(type, payloadJson)`
//!   is a `napi_threadsafe_function`; each `JsonRpcResponse` becomes one
//!   `("a2a_event", <json>)` frame, then `("stream_end", "{}")` (spec §6.3).
//! - upstream (ArkTS → Rust): a host handler pushes result frames with
//!   `a2aServerEmitStreamFrame(sink, frameJson)` and closes with
//!   `a2aServerEmitStreamEnd(sink, errorMessage?)` — the callback-handle +
//!   dedup-key direction of spec §6.4.
//!
//! # Why `HostA2aBridge` is a trait
//!
//! Everything the drive loop needs from the host goes through
//! [`HostA2aBridge`], so [`HostA2aExecutor`] + [`drive_host`] + the whole
//! AgentResult → `StreamResponse` mapping compile and are **unit-tested on the
//! host toolchain** (a fake bridge stands in for ArkTS). Only the tsfn-backed
//! impl (`NapiHostBridge`) and the `extern "C"` callbacks sit behind
//! `#[cfg(target_env = "ohos")]` — see the crate note on the OHOS gate in
//! `lib.rs`.

// On the host toolchain nothing but the unit tests calls into this module — the
// FFI callbacks that use it are `#[cfg(target_env = "ohos")]` (see the crate
// note on the OHOS gate in `lib.rs`). Allow dead code for the module rather than
// annotating every item; under OHOS the attribute does not apply, so a genuinely
// unreachable item is still reported there.
#![cfg_attr(not(target_env = "ohos"), allow(dead_code))]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use openjiuwen_core::a2a::server::{
    append_aware_executor, A2AError, A2aRequestContext, AgentExecutor, Artifact,
    DefaultRequestHandler, ExecutorContext, InMemoryTaskStore, Message, Part, RedisA2aTaskStore,
    Role, RustA2aExecutor, StreamResponse, Task, TaskArtifactUpdateEvent, TaskState, TaskStatus,
};
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;

// ============================================================
// Registries + pure logic (host-testable — no NAPI FFI below this line)
// ============================================================

/// Monotonic handle counter for servers + host stream sinks (the crate's
/// `AtomicU64` convention for pure-resource handles, spec §5.1).
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

fn next_handle() -> u64 {
    NEXT_HANDLE.fetch_add(1, Ordering::SeqCst)
}

/// A running axum A2A server: the graceful-shutdown trigger + the serve task.
/// `shutdown_tx` is `Option` because stopping consumes the oneshot sender.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) struct ServerSlot {
    pub shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
    pub join: tokio::task::JoinHandle<()>,
}

/// One item on a host stream sink.
pub(crate) enum SinkItem {
    /// One result frame from the host (an AgentResult JSON — see
    /// [`map_agent_result`]).
    Frame(Value),
    /// Terminal frame: the producer is done. `Some(msg)` = it failed.
    End(Option<String>),
}

lazy_static::lazy_static! {
    /// Running axum servers: handle → [`ServerSlot`]. Std `Mutex` (clone out /
    /// never hold across `.await` — the crate's registry convention).
    pub(crate) static ref SERVER_REGISTRY: Arc<std::sync::Mutex<HashMap<u64, ServerSlot>>> =
        Arc::new(std::sync::Mutex::new(HashMap::new()));

    /// Cached request handlers for the **transport path**, keyed by the agent
    /// business id (spec §5.1). `DefaultRequestHandler` is not generic — it
    /// boxes its executor — so both a Rust-registry agent and a host handler
    /// live here.
    pub(crate) static ref EXECUTOR_REGISTRY: Arc<std::sync::Mutex<HashMap<String, Arc<DefaultRequestHandler>>>> =
        Arc::new(std::sync::Mutex::new(HashMap::new()));

    /// Host-callback A2A handlers, keyed by agent id (§6.4 dedup key: a second
    /// registration for the same id **replaces** the first).
    pub(crate) static ref HANDLER_REGISTRY: Arc<std::sync::Mutex<HashMap<String, Arc<dyn HostA2aBridge>>>> =
        Arc::new(std::sync::Mutex::new(HashMap::new()));

    /// In-flight host stream sinks: sink handle → the sender the drive loop
    /// reads. Removed by `a2aServerEmitStreamEnd` (or by env cleanup).
    pub(crate) static ref SINK_REGISTRY: Arc<std::sync::Mutex<HashMap<u64, mpsc::UnboundedSender<SinkItem>>>> =
        Arc::new(std::sync::Mutex::new(HashMap::new()));
}

/// Drain every A2A-server registry (env teardown, spec §8; also the test hook).
/// Drops the stored `Arc`s — a host bridge's `Drop` releases its tsfns.
pub(crate) fn clear_a2a_server_registries() -> usize {
    let mut n = 0;
    n += {
        let mut g = SERVER_REGISTRY.lock().unwrap();
        let k = g.len();
        g.clear();
        k
    };
    n += {
        let mut g = EXECUTOR_REGISTRY.lock().unwrap();
        let k = g.len();
        g.clear();
        k
    };
    n += {
        let mut g = HANDLER_REGISTRY.lock().unwrap();
        let k = g.len();
        g.clear();
        k
    };
    n += {
        let mut g = SINK_REGISTRY.lock().unwrap();
        let k = g.len();
        g.clear();
        k
    };
    n
}

/// Register a host stream sink; returns `(sink handle, receiver)`.
pub(crate) fn register_sink() -> (u64, mpsc::UnboundedReceiver<SinkItem>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let h = next_handle();
    SINK_REGISTRY.lock().unwrap().insert(h, tx);
    (h, rx)
}

/// Push one frame onto a host stream sink. `false` = the handle is gone (the
/// drive loop already finished, or the env was torn down).
pub(crate) fn push_sink_frame(handle: u64, frame: Value) -> bool {
    match SINK_REGISTRY.lock().unwrap().get(&handle) {
        Some(tx) => tx.send(SinkItem::Frame(frame)).is_ok(),
        None => false,
    }
}

/// Close a host stream sink (removing it). `false` = already closed.
pub(crate) fn end_sink(handle: u64, error: Option<String>) -> bool {
    match SINK_REGISTRY.lock().unwrap().remove(&handle) {
        Some(tx) => tx.send(SinkItem::End(error)).is_ok(),
        None => false,
    }
}

// ------------------------------------------------------------
// Host-callback A2A executor
// ------------------------------------------------------------

/// What the A2A drive loop needs from the host language. The NAPI impl
/// (`NapiHostBridge`, ohos-gated) wraps the two ArkTS callbacks in tsfns; tests
/// use a fake.
#[async_trait]
pub(crate) trait HostA2aBridge: Send + Sync + 'static {
    /// Whether the host registered a **stream** handler as well as an invoke
    /// handler. When true the stream handler wins for every request (py
    /// `A2aServer` parity: it can emit `Working` chunks plus a terminal result).
    fn has_stream(&self) -> bool;

    /// One request/response round-trip against the host's invoke handler,
    /// resolving to the host's result JSON (an AgentResult shape — see
    /// [`map_agent_result`]).
    async fn invoke(&self, inputs: Value, context: Value) -> Result<Value, String>;

    /// Hand the host the request plus a sink handle. The host then pushes result
    /// frames with `a2aServerEmitStreamFrame` and closes with
    /// `a2aServerEmitStreamEnd`. Returns once the host has been **called** (not
    /// once it finished) — the drive loop reads the sink afterwards.
    fn stream_start(&self, inputs: Value, context: Value, sink: u64) -> Result<(), String>;
}

/// `AgentExecutor` over a host-callback bridge — the ArkTS-side twin of
/// `RustA2aExecutor`.
pub(crate) struct HostA2aExecutor {
    bridge: Arc<dyn HostA2aBridge>,
}

impl HostA2aExecutor {
    pub(crate) fn new(bridge: Arc<dyn HostA2aBridge>) -> Self {
        Self { bridge }
    }
}

/// Single monomorphization for `serve_with_shutdown` / `DefaultRequestHandler`:
/// wraps whichever `AgentExecutor` the config selected (a Rust-registry agent or
/// a host bridge), so the two FFI entry points stay branch-free.
pub(crate) struct ServeExecutor(pub Arc<dyn AgentExecutor>);

impl AgentExecutor for ServeExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> futures::stream::BoxStream<'static, Result<StreamResponse, A2AError>> {
        self.0.execute(ctx)
    }

    fn cancel(
        &self,
        ctx: ExecutorContext,
    ) -> futures::stream::BoxStream<'static, Result<StreamResponse, A2AError>> {
        self.0.cancel(ctx)
    }
}

impl AgentExecutor for HostA2aExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> futures::stream::BoxStream<'static, Result<StreamResponse, A2AError>> {
        let bridge = self.bridge.clone();
        let task_id = ctx.task_id.clone();
        let context_id = ctx.context_id.clone();
        let inputs = build_host_inputs(&ctx);
        let context = build_host_context(&ctx);

        let (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(64);
        // Emit Working immediately so the SSE response commits its headers
        // before the host even starts — same rationale as the py/jni executors.
        let _ = tx.try_send(Ok(task_state(TaskState::Working, &task_id, &context_id)));

        crate::TOKIO_RUNTIME.spawn(async move {
            let fail_tx = tx.clone();
            if let Err(e) = drive_host(bridge, inputs, context, &task_id, &context_id, tx).await {
                log::warn!("napi a2a host executor: drive failed: {e}");
                let _ = fail_tx
                    .send(Ok(task_state(TaskState::Failed, &task_id, &context_id)))
                    .await;
            }
        });

        Box::pin(tokio_stream::wrappers::ReceiverStream::new(rx))
    }

    fn cancel(
        &self,
        ctx: ExecutorContext,
    ) -> futures::stream::BoxStream<'static, Result<StreamResponse, A2AError>> {
        // The host has no cancel hook (py's `A2aServer` has none either): a
        // cancel just settles the task as Canceled.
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
        Box::pin(futures::stream::once(async move {
            Ok(StreamResponse::Task(task))
        }))
    }
}

/// The `inputsJson` handed to an ArkTS handler: the py-parity `query` /
/// `conversation_id` pair, plus the raw A2A message so the host can read parts
/// and metadata that the flat pair drops.
pub(crate) fn build_host_inputs(ctx: &ExecutorContext) -> Value {
    let query = ctx
        .message
        .as_ref()
        .and_then(|m| {
            m.parts
                .iter()
                .find_map(|p| p.as_text().map(str::to_string))
        })
        .unwrap_or_default();
    json!({
        "query": query,
        "conversation_id": ctx.context_id,
        "message": ctx.message.as_ref().and_then(|m| serde_json::to_value(m).ok()),
    })
}

/// The host-visible JSON view of an `A2aRequestContext` (task id / session id /
/// metadata / HTTP headers). This is the **same shape** an ArkTS handler
/// receives as `contextJson`, so a host can build one and see exactly what it
/// would have been handed.
pub(crate) fn context_json(rc: &A2aRequestContext) -> Value {
    json!({
        "taskId": rc.task_id(),
        "sessionId": rc.session_id(),
        "metadata": Value::Object(rc.metadata().clone()),
        "httpHeaders": rc.http_headers(),
    })
}

/// The `contextJson` handed to an ArkTS handler.
pub(crate) fn build_host_context(ctx: &ExecutorContext) -> Value {
    context_json(&A2aRequestContext::from_executor_context(ctx))
}

/// Drive one host request into the response channel: the stream handler when the
/// host registered one, else a single invoke round-trip. Always settles the task
/// — if the host produced no terminal response, a `Completed` task is appended
/// so the A2A client (a blocking `message/send` or an SSE reader) is not left
/// waiting.
pub(crate) async fn drive_host(
    bridge: Arc<dyn HostA2aBridge>,
    inputs: Value,
    context: Value,
    task_id: &str,
    context_id: &str,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) -> Result<(), String> {
    let mut terminal = false;

    if bridge.has_stream() {
        let (sink, mut rx) = register_sink();
        bridge.stream_start(inputs, context, sink)?;
        while let Some(item) = rx.recv().await {
            match item {
                SinkItem::Frame(frame) => {
                    let (responses, is_terminal) = map_agent_result(&frame, task_id, context_id);
                    terminal |= is_terminal;
                    for resp in responses {
                        if tx.send(Ok(resp)).await.is_err() {
                            return Ok(()); // client went away — stop reading
                        }
                    }
                }
                SinkItem::End(None) => break,
                SinkItem::End(Some(msg)) => {
                    let _ = tx
                        .send(Ok(task_state(TaskState::Failed, task_id, context_id)))
                        .await;
                    return Err(msg);
                }
            }
        }
    } else {
        let frame = bridge.invoke(inputs, context).await?;
        let (responses, is_terminal) = map_agent_result(&frame, task_id, context_id);
        terminal |= is_terminal;
        for resp in responses {
            if tx.send(Ok(resp)).await.is_err() {
                return Ok(());
            }
        }
    }

    if !terminal {
        let _ = tx
            .send(Ok(task_state(TaskState::Completed, task_id, context_id)))
            .await;
    }
    Ok(())
}

// ------------------------------------------------------------
// AgentResult JSON → StreamResponse (py `map_agent_result` parity)
// ------------------------------------------------------------

/// Map one host **AgentResult** JSON to `StreamResponse`s, returning them
/// together with whether a terminal one was produced.
///
/// Shape (what py's `A2aServer` handlers yield, and what ArkTS handlers should
/// return):
/// ```json
/// {"status": "completed",
///  "artifacts": [{"artifactId": "…", "parts": [{"text": "…"}]}]}
/// ```
/// Each artifact with non-empty text parts → one `ArtifactUpdate`
/// (`last_chunk` = terminal); a terminal `status` additionally emits a `Task`
/// whose `status.message` carries the reply text, so the blocking
/// `message/send` path returns the answer itself.
pub(crate) fn map_agent_result(
    value: &Value,
    task_id: &str,
    context_id: &str,
) -> (Vec<StreamResponse>, bool) {
    let Some(obj) = value.as_object() else {
        // Not an object → nothing usable; settle as Failed (py parity).
        return (vec![task_state(TaskState::Failed, task_id, context_id)], true);
    };

    let status_str = obj
        .get("status")
        // str-enum → a bare string; some encoders wrap it as {"value": …}.
        .and_then(|s| {
            s.as_str()
                .map(str::to_string)
                .or_else(|| s.get("value").and_then(|v| v.as_str()).map(str::to_string))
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

    let mut reply_text = String::new();
    let mut out = Vec::new();

    if let Some(arts) = obj.get("artifacts").and_then(|a| a.as_array()) {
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
        out.push(terminal_task(state, &reply_text, task_id, context_id));
    }
    (out, is_terminal)
}

/// Map a host status string to the A2A `TaskState` (py `parse_task_state`
/// parity — accepts both the wire `input-required` and the python
/// `input_required` spellings).
pub(crate) fn parse_task_state(s: &str) -> TaskState {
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

/// A terminal `Task` response, with the reply text copied into
/// `status.message` so the blocking `message/send` path carries the answer.
pub(crate) fn terminal_task(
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

/// A status-only `Task` response.
pub(crate) fn task_state(state: TaskState, task_id: &str, context_id: &str) -> StreamResponse {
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

// ------------------------------------------------------------
// Executor selection / handler caching (shared by both paths)
// ------------------------------------------------------------

/// The registered host bridge for `agent_id`, if any.
pub(crate) fn host_bridge(agent_id: &str) -> Option<Arc<dyn HostA2aBridge>> {
    HANDLER_REGISTRY.lock().unwrap().get(agent_id).cloned()
}

/// The executor behind an A2A endpoint for `agent_id`: the host bridge when one
/// is registered, else [`RustA2aExecutor`] (the core registry: controller →
/// duplex ReAct → ReAct).
pub(crate) fn executor_for(agent_id: &str) -> Arc<dyn AgentExecutor> {
    match host_bridge(agent_id) {
        Some(bridge) => Arc::new(HostA2aExecutor::new(bridge)),
        None => Arc::new(RustA2aExecutor::new(agent_id.to_string())),
    }
}

/// The executor for the **axum** path.
pub(crate) fn serve_executor(agent_id: &str) -> ServeExecutor {
    ServeExecutor(executor_for(agent_id))
}

/// A transport-path handler over an in-memory task store.
pub(crate) fn handler_in_memory(agent_id: &str) -> Arc<DefaultRequestHandler> {
    Arc::new(DefaultRequestHandler::new(
        append_aware_executor(serve_executor(agent_id)),
        InMemoryTaskStore::default(),
    ))
}

/// A transport-path handler over a Redis task store (cross-pod task resume).
pub(crate) fn handler_redis(
    agent_id: &str,
    store: RedisA2aTaskStore,
) -> Arc<DefaultRequestHandler> {
    Arc::new(DefaultRequestHandler::new(
        append_aware_executor(serve_executor(agent_id)),
        store,
    ))
}

/// Cache-or-build the transport-path handler for `agent_id` (jni
/// `get_or_build_handler` parity).
pub(crate) fn get_or_build_handler(agent_id: &str) -> Arc<DefaultRequestHandler> {
    {
        let reg = EXECUTOR_REGISTRY.lock().unwrap();
        if let Some(h) = reg.get(agent_id) {
            return h.clone();
        }
    }
    let handler = handler_in_memory(agent_id);
    EXECUTOR_REGISTRY
        .lock()
        .unwrap()
        .insert(agent_id.to_string(), handler.clone());
    handler
}

/// Replace the transport-path handler for `agent_id` (`a2aServerRegisterExecutor`
/// / `a2aServerSetTaskStore*`).
pub(crate) fn set_handler(agent_id: &str, handler: Arc<DefaultRequestHandler>) {
    EXECUTOR_REGISTRY
        .lock()
        .unwrap()
        .insert(agent_id.to_string(), handler);
}

/// Drop the cached transport-path handler for `agent_id` (so the next
/// `a2aServerHandleRequest` rebuilds over a fresh executor bridge).
pub(crate) fn drop_handler(agent_id: &str) {
    EXECUTOR_REGISTRY.lock().unwrap().remove(agent_id);
}

/// A `Map<String, Value>` from an optional JSON-object argument (empty /
/// non-object → empty map).
pub(crate) fn parse_object(s: &str) -> Map<String, Value> {
    if s.trim().is_empty() {
        return Map::new();
    }
    match serde_json::from_str::<Value>(s) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

/// A `HashMap<String, String>` from an optional JSON object of strings.
pub(crate) fn parse_string_map(s: &str) -> HashMap<String, String> {
    if s.trim().is_empty() {
        return HashMap::new();
    }
    serde_json::from_str::<HashMap<String, String>>(s).unwrap_or_default()
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_a2a_server_surface {
#![allow(dead_code)]

use super::*;
use crate::napi_helpers::{extract_string, napi_error_json, new_string};
use crate::napi_error_codes::{
    ERR_A2A, ERR_A2A_ENV, ERR_A2A_SERVER_START, ERR_A2A_TASK_STORE, ERR_INVALID_JSON,
};
use crate::{
    napi_callback_info, napi_create_string_utf8, napi_env, napi_status, napi_value,
    NapiThreadsafeFunction, NAPI_AUTO_LENGTH,
};
use std::os::raw::c_char;

/// Read up to `argv.len()` positional args from `info`; returns the arg count.
unsafe fn read_args(env: napi_env, info: napi_callback_info, argv: &mut [napi_value]) -> usize {
    let mut argc: usize = argv.len();
    if crate::napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    ) != napi_status::ok
    {
        return 0;
    }
    argc
}

/// An i64 returned as an ArkTS number.
unsafe fn int64_value(env: napi_env, n: i64) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_int64(env, n, &mut out);
    out
}

/// `undefined` — the NAPI convention for a `void` return.
unsafe fn undefined(env: napi_env) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut out);
    out
}

/// Serialize a `Value` to an ArkTS JSON string (boundary error JSON on failure).
unsafe fn ok_or_err(env: napi_env, v: &Value) -> napi_value {
    match serde_json::to_string(v) {
        Ok(s) => new_string(env, &s),
        Err(e) => napi_error_json(env, &format!("serialize: {e}"), ERR_A2A),
    }
}

/// An owning handle around a long-lived tsfn; releases it on drop (spec §6.3:
/// the producer releases once it has no more calls to make).
struct OwnedTsfn(NapiThreadsafeFunction);

impl OwnedTsfn {
    /// The raw `napi_threadsafe_function` pointer, to move across threads as an
    /// address when a call has to be retried on a queue-full (`enqueue` is the
    /// direct path and takes the newtype instead).
    fn raw(&self) -> crate::napi_threadsafe_function {
        (self.0).0
    }
}

impl Drop for OwnedTsfn {
    fn drop(&mut self) {
        // SAFETY: releasing a tsfn from any thread is legal (see the
        // `NapiThreadsafeFunction` safety note in lib.rs). `release` mode says
        // "no further calls from this thread" and drains queued calls first.
        unsafe {
            let _ = crate::napi_release_threadsafe_function(
                (self.0).0,
                crate::napi_threadsafe_function_release_mode::release,
            );
        }
    }
}

/// A raw pointer moved across threads as an integer address (the `SendPtr`
/// pattern from `napi_callback_tool`).
#[derive(Copy, Clone)]
struct SendPtr(*mut std::ffi::c_void);
unsafe impl Send for SendPtr {}

/// Create a long-lived tsfn wrapping an ArkTS callback (mirrors
/// `napi_callback_tool::create_tsfn`: `initial_thread_count = 1`, released by
/// the owning [`OwnedTsfn`]'s `Drop`).
unsafe fn create_tsfn(
    env: napi_env,
    callback: napi_value,
    name: &str,
    call_js: crate::napi_threadsafe_function_call_js,
) -> Option<NapiThreadsafeFunction> {
    let mut async_resource_name: napi_value = std::ptr::null_mut();
    let c_name = std::ffi::CString::new(name).ok()?;
    let _ = napi_create_string_utf8(
        env,
        c_name.as_ptr() as *const c_char,
        NAPI_AUTO_LENGTH,
        &mut async_resource_name,
    );
    let mut tsfn: crate::napi_threadsafe_function = std::ptr::null_mut();
    let st = crate::napi_create_threadsafe_function(
        env,
        callback,
        std::ptr::null_mut(),
        async_resource_name,
        0, // max_queue_size (unlimited)
        1, // initial_thread_count (this registration's lifetime)
        std::ptr::null_mut(),
        None, // thread_finalize_cb
        std::ptr::null_mut(),
        call_js,
        &mut tsfn,
    );
    (st == napi_status::ok).then_some(NapiThreadsafeFunction(tsfn))
}

/// Nonblocking enqueue; `false` = the queue is closed / the tsfn is gone.
unsafe fn enqueue(tsfn: NapiThreadsafeFunction, data: *mut std::ffi::c_void) -> bool {
    crate::napi_call_threadsafe_function(
        tsfn.0,
        data,
        crate::napi_threadsafe_function_call_mode::nonblocking,
    ) == napi_status::ok
}

/// Enqueue `(type, payload)` as two ArkTS string args. `false` = queue closed.
unsafe fn call_frame(tsfn: NapiThreadsafeFunction, type_: &str, payload: &str) -> bool {
    let boxed: Box<[String; 2]> = Box::new([type_.to_string(), payload.to_string()]);
    enqueue(tsfn, Box::into_raw(boxed) as *mut std::ffi::c_void)
}

/// Invoke an ArkTS fn with string args from the ArkTS main thread.
unsafe fn call_with_strings(env: napi_env, func: napi_value, args: &[String]) {
    let mut argv: Vec<napi_value> = args.iter().map(|s| new_string(env, s)).collect();
    let mut result: napi_value = std::ptr::null_mut();
    let mut global: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
    let _ = crate::napi_call_function(env, global, func, argv.len(), argv.as_mut_ptr(), &mut result);
}

/// One round-trip payload on the invoke tsfn.
struct InvokePayload {
    argv: Vec<String>,
    tx: tokio::sync::oneshot::Sender<Result<Value, String>>,
}

/// One fire-and-forget payload on the stream tsfn.
struct StreamPayload {
    argv: Vec<String>,
}

/// The invoke round-trip `call_js_cb` (runs on the ArkTS main thread): calls
/// `fn(inputsJson, contextJson)` and resolves the oneshot with the returned
/// JSON. Mirrors `napi_callback_tool::tool_call_js_cb`.
unsafe extern "C" fn invoke_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut std::ffi::c_void,
    data: *mut std::ffi::c_void,
) {
    let payload = Box::from_raw(data as *mut InvokePayload);
    let mut argv: Vec<napi_value> = payload.argv.iter().map(|s| new_string(env, s)).collect();
    let mut result: napi_value = std::ptr::null_mut();
    let mut global: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
    let call_st = crate::napi_call_function(
        env,
        global,
        js_callback,
        argv.len(),
        argv.as_mut_ptr(),
        &mut result,
    );
    let outcome = if call_st != napi_status::ok {
        Err("a2a handler callback threw / could not be called".to_string())
    } else {
        let raw = extract_string(env, result);
        serde_json::from_str::<Value>(&raw)
            .map_err(|e| format!("a2a handler returned invalid JSON: {e}"))
    };
    let _ = payload.tx.send(outcome);
}

/// The stream `call_js_cb`: calls `fn(inputsJson, contextJson, sinkHandle)`.
/// Fire-and-forget — frames come back through `a2aServerEmitStreamFrame` /
/// `a2aServerEmitStreamEnd`.
unsafe extern "C" fn stream_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut std::ffi::c_void,
    data: *mut std::ffi::c_void,
) {
    let payload = Box::from_raw(data as *mut StreamPayload);
    call_with_strings(env, js_callback, &payload.argv);
}

/// The transport path's `call_js_cb`: calls `onEvent(type, payloadJson)`.
unsafe extern "C" fn event_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut std::ffi::c_void,
    data: *mut std::ffi::c_void,
) {
    let frame = Box::from_raw(data as *mut [String; 2]);
    call_with_strings(env, js_callback, &frame[..]);
}

/// The NAPI-backed [`HostA2aBridge`]: one request/response tsfn plus an optional
/// fire-and-forget stream tsfn. `invoke` is a tsfn + oneshot round-trip (exactly
/// `napi_callback_tool`'s mechanism); `stream_start` hands the host a sink and
/// returns, and the host pushes frames back through the sink registry.
struct NapiHostBridge {
    agent_id: String,
    invoke_tsfn: OwnedTsfn,
    stream_tsfn: Option<OwnedTsfn>,
}

#[async_trait]
impl HostA2aBridge for NapiHostBridge {
    fn has_stream(&self) -> bool {
        self.stream_tsfn.is_some()
    }

    async fn invoke(&self, inputs: Value, context: Value) -> Result<Value, String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let payload = Box::new(InvokePayload {
            argv: vec![inputs.to_string(), context.to_string()],
            tx,
        });
        let (send_raw, tsfn_raw) = (
            SendPtr(Box::into_raw(payload) as *mut std::ffi::c_void),
            SendPtr(self.invoke_tsfn.raw() as *mut std::ffi::c_void),
        );
        // Nonblocking enqueue, retrying on queue-full — the box is consumed only
        // by a successful call (same ownership discipline as
        // `napi_callback_tool::invoke`).
        loop {
            let st = unsafe {
                crate::napi_call_threadsafe_function(
                    tsfn_raw.0 as crate::napi_threadsafe_function,
                    send_raw.0,
                    crate::napi_threadsafe_function_call_mode::nonblocking,
                )
            };
            if st == napi_status::ok {
                break;
            }
            tokio::task::yield_now().await;
        }
        rx.await.unwrap_or_else(|_| {
            Err("a2a handler: oneshot dropped before a result arrived".to_string())
        })
    }

    fn stream_start(&self, inputs: Value, context: Value, sink: u64) -> Result<(), String> {
        let Some(tsfn) = self.stream_tsfn.as_ref().map(|t| t.0) else {
            return Err("a2a handler: no stream callback registered".to_string());
        };
        let payload = Box::new(StreamPayload {
            argv: vec![inputs.to_string(), context.to_string(), sink.to_string()],
        });
        let ok = unsafe { enqueue(tsfn, Box::into_raw(payload) as *mut std::ffi::c_void) };
        if ok {
            Ok(())
        } else {
            Err(format!(
                "a2a handler for {}: could not enqueue the stream call",
                self.agent_id
            ))
        }
    }
}

/// `a2aServerStart(agentCardJson, configJson) -> number` (u64 handle).
///
/// `configJson`: `{"agentId"?:string, "host"?:string, "port"?:number,
/// "coreBackend"?:string}`. `agentId` selects the executor (a registered host
/// handler when present, else the core agent registry); it defaults to the
/// card's `name`. `coreBackend` mounts `GET /health` →
/// `{"core_backend": <value>}` (portal badge, py `A2aServer` parity).
///
/// The bind happens inside the spawned serve task, so a bind failure cannot be
/// reported here (jni `nativeServe` behaves the same) — it is logged, and the
/// handle simply never serves.
pub unsafe extern "C" fn a2a_server_start_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "a2aServerStart requires (agentCardJson, configJson)",
            ERR_A2A_SERVER_START,
        );
    }
    let card_json = extract_string(env, argv[0]);
    let config_json = if argc >= 2 {
        extract_string(env, argv[1])
    } else {
        String::new()
    };

    let card_value: Value = match serde_json::from_str(&card_json) {
        Ok(v) => v,
        Err(e) => {
            return napi_error_json(
                env,
                &format!("agentCardJson parse failed: {e}"),
                ERR_A2A_SERVER_START,
            )
        }
    };
    let card = match openjiuwen_core::a2a::server::build_card_from_json(&card_value) {
        Ok(c) => c,
        Err(e) => {
            return napi_error_json(
                env,
                &format!("agent card build failed: {}", e.message()),
                ERR_A2A_SERVER_START,
            )
        }
    };
    let config = parse_object(&config_json);
    let agent_id = config
        .get("agentId")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| card.name.clone());
    let host = config.get("host").and_then(|v| v.as_str()).unwrap_or("0.0.0.0");
    let port = config.get("port").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
    let addr: std::net::SocketAddr = match format!("{host}:{port}").parse() {
        Ok(a) => a,
        Err(e) => {
            return napi_error_json(
                env,
                &format!("invalid addr {host}:{port}: {e}"),
                ERR_A2A_SERVER_START,
            )
        }
    };
    let health = config
        .get("coreBackend")
        .and_then(|v| v.as_str())
        .map(|cb| json!({ "core_backend": cb }));

    let executor = serve_executor(&agent_id);
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let join = crate::TOKIO_RUNTIME.spawn(async move {
        let shutdown = async move {
            let _ = shutdown_rx.await;
        };
        if let Err(e) =
            openjiuwen_core::a2a::server::serve_with_shutdown(card, executor, addr, shutdown, health)
                .await
        {
            log::error!("napi a2aServerStart: serve exited: {}", e.message());
        }
    });

    let handle = next_handle();
    SERVER_REGISTRY.lock().unwrap().insert(
        handle,
        ServerSlot {
            shutdown_tx: Some(shutdown_tx),
            join,
        },
    );
    log::info!("napi a2aServerStart: serving {agent_id} on {addr}");
    int64_value(env, handle as i64)
}

/// `a2aServerStop(handle) -> void`. Signals axum graceful shutdown, then awaits
/// the serve task. Safe on an unknown / already-stopped handle.
pub unsafe extern "C" fn a2a_server_stop_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return undefined(env);
    }
    let mut handle: i64 = 0;
    let _ = crate::napi_get_value_int64(env, argv[0], &mut handle);
    let slot = SERVER_REGISTRY.lock().unwrap().remove(&(handle as u64));
    if let Some(mut slot) = slot {
        if let Some(tx) = slot.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = crate::TOKIO_RUNTIME.block_on(async { slot.join.await });
        log::info!("napi a2aServerStop: handle {handle} stopped");
    }
    undefined(env)
}

/// `a2aServerIsRunning(handle) -> number` (1/0; ArkTS coerces, matching
/// `runnerIsStarted`).
pub unsafe extern "C" fn a2a_server_is_running_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return int64_value(env, 0);
    }
    let mut handle: i64 = 0;
    let _ = crate::napi_get_value_int64(env, argv[0], &mut handle);
    let running = SERVER_REGISTRY.lock().unwrap().contains_key(&(handle as u64));
    int64_value(env, if running { 1 } else { 0 })
}

/// `a2aServerRegisterHandler(agentId, invokeFn, streamFn?) -> "registered_<id>"`.
///
/// Registers the host callbacks that serve `agentId` over A2A — the ArkTS twin
/// of py's `A2aServer(invoke_handler=…, stream_handler=…)`. `invokeFn` is
/// `(inputsJson, contextJson) => resultJson`; the optional `streamFn` is
/// `(inputsJson, contextJson, sinkHandle) => void` and pushes frames through
/// `a2aServerEmitStreamFrame` / `a2aServerEmitStreamEnd`. Re-registering the
/// same `agentId` replaces the previous pair (spec §6.4 dedup key).
pub unsafe extern "C" fn a2a_server_register_handler_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "a2aServerRegisterHandler requires (agentId, invokeFn[, streamFn])",
            ERR_A2A_SERVER_START,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    if agent_id.is_empty() {
        return napi_error_json(
            env,
            "a2aServerRegisterHandler: agentId is required",
            ERR_A2A_SERVER_START,
        );
    }
    let Some(invoke_tsfn) = create_tsfn(env, argv[1], "openjiuwen_a2a_server_invoke", invoke_call_js_cb)
    else {
        return napi_error_json(
            env,
            "a2aServerRegisterHandler: could not wrap invokeFn in a threadsafe function",
            ERR_A2A_ENV,
        );
    };
    let stream_tsfn = if argc >= 3 {
        match create_tsfn(env, argv[2], "openjiuwen_a2a_server_stream", stream_call_js_cb) {
            Some(t) => Some(OwnedTsfn(t)),
            None => {
                return napi_error_json(
                    env,
                    "a2aServerRegisterHandler: could not wrap streamFn in a threadsafe function",
                    ERR_A2A_ENV,
                )
            }
        }
    } else {
        None
    };

    HANDLER_REGISTRY.lock().unwrap().insert(
        agent_id.clone(),
        Arc::new(NapiHostBridge {
            agent_id: agent_id.clone(),
            invoke_tsfn: OwnedTsfn(invoke_tsfn),
            stream_tsfn,
        }),
    );
    // Any cached transport handler predates this registration — drop it so the
    // next a2aServerHandleRequest rebuilds over the new bridge.
    drop_handler(&agent_id);
    new_string(env, &format!("registered_{agent_id}"))
}

/// `a2aServerUnregisterHandler(agentId) -> void`. Drops the callbacks (releasing
/// their tsfns). Symmetric with the register call (spec §6.4).
pub unsafe extern "C" fn a2a_server_unregister_handler_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let agent_id = extract_string(env, argv[0]);
        HANDLER_REGISTRY.lock().unwrap().remove(&agent_id);
        drop_handler(&agent_id);
    }
    undefined(env)
}

/// `a2aServerRegisterExecutor(agentId) -> "registered_<id>"`. Caches a
/// transport-path request handler backed by the core agent registry and a fresh
/// in-memory task store (jni `get_or_build_handler`, made explicit).
pub unsafe extern "C" fn a2a_server_register_executor_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "a2aServerRegisterExecutor requires (agentId)",
            ERR_A2A_SERVER_START,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    set_handler(&agent_id, handler_in_memory(&agent_id));
    new_string(env, &format!("registered_{agent_id}"))
}

/// `a2aServerSetTaskStoreInMemory(agentId) -> "memory_<id>"`. Rebuilds the
/// cached handler over a fresh in-memory task store.
pub unsafe extern "C" fn a2a_server_set_task_store_in_memory_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "a2aServerSetTaskStoreInMemory requires (agentId)",
            ERR_A2A_SERVER_START,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    set_handler(&agent_id, handler_in_memory(&agent_id));
    new_string(env, &format!("memory_{agent_id}"))
}

/// `a2aServerSetTaskStoreRedis(agentId, redisUrl) -> "redis_<id>"`. Rebuilds the
/// cached handler over a `RedisA2aTaskStore` (cross-pod task resume; jni
/// `nativeSetTaskStore`). A bad url / unreachable redis is a boundary error and
/// leaves any previous handler untouched.
pub unsafe extern "C" fn a2a_server_set_task_store_redis_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "a2aServerSetTaskStoreRedis requires (agentId, redisUrl)",
            ERR_A2A_SERVER_START,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let redis_url = extract_string(env, argv[1]);
    match RedisA2aTaskStore::from_redis_url(&redis_url) {
        Ok(store) => {
            set_handler(&agent_id, handler_redis(&agent_id, store));
            new_string(env, &format!("redis_{agent_id}"))
        }
        Err(e) => napi_error_json(
            env,
            &format!("a2aServerSetTaskStoreRedis: {}", e.message()),
            ERR_A2A_TASK_STORE,
        ),
    }
}

/// `a2aServerHandleRequest(agentId, body, headersJson, onEvent?) -> JSON`.
///
/// Dispatches one JSON-RPC body against the cached handler for `agentId` (jni
/// `nativeHandleRequest`), returning
/// `{"kind":"unary","response":<JsonRpcResponse>}` for a unary method. For a
/// streaming method (`message/stream`) `onEvent(type, payloadJson)` is
/// **required** — every `JsonRpcResponse` is pushed as
/// `("a2a_event", <json>)` followed by `("stream_end", "{}")`, and the call
/// returns `{"kind":"stream","started":true}` immediately. There is no poll
/// variant (spec §6.2).
pub unsafe extern "C" fn a2a_server_handle_request_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "a2aServerHandleRequest requires (agentId, body[, headersJson[, onEvent]])",
            ERR_A2A,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let body = extract_string(env, argv[1]);
    let headers_json = if argc >= 3 {
        extract_string(env, argv[2])
    } else {
        String::new()
    };
    let mut header_map = axum::http::HeaderMap::new();
    for (k, v) in parse_string_map(&headers_json) {
        if let (Ok(name), Ok(value)) = (
            axum::http::HeaderName::from_bytes(k.as_bytes()),
            axum::http::HeaderValue::from_str(&v),
        ) {
            header_map.insert(name, value);
        }
    }

    let handler = get_or_build_handler(&agent_id);
    let dispatched = crate::TOKIO_RUNTIME.block_on(async {
        openjiuwen_core::a2a::server::json_rpc_transport_wrapper::handle_jsonrpc_request(
            &body,
            &header_map,
            handler,
        )
        .await
    });

    match dispatched {
        openjiuwen_core::a2a::server::json_rpc_transport_wrapper::DispatchResult::Unary(value) => {
            ok_or_err(env, &json!({ "kind": "unary", "response": value }))
        }
        openjiuwen_core::a2a::server::json_rpc_transport_wrapper::DispatchResult::Stream(stream) => {
            if argc < 4 {
                return napi_error_json(
                    env,
                    "a2aServerHandleRequest: a streaming method needs the onEvent callback (form A push; there is no poll variant)",
                    ERR_A2A,
                );
            }
            let Some(tsfn) = create_tsfn(env, argv[3], "openjiuwen_a2a_server_event", event_call_js_cb)
            else {
                return napi_error_json(
                    env,
                    "a2aServerHandleRequest: could not wrap onEvent in a threadsafe function",
                    ERR_A2A_ENV,
                );
            };
            let owned = OwnedTsfn(tsfn);
            let mut stream = stream;
            // Push each wire event as a frame, then the terminal frame, then
            // release the tsfn (spec §6.3).
            crate::TOKIO_RUNTIME.spawn(async move {
                use futures::StreamExt;
                while let Some(item) = stream.next().await {
                    let payload = match item {
                        Ok(v) => v,
                        Err(e) => json!({
                            "jsonrpc": "2.0",
                            "id": Value::Null,
                            "error": { "code": -32603, "message": e.to_string() },
                        }),
                    };
                    if !call_frame(owned.0, "a2a_event", &payload.to_string()) {
                        return; // queue closed (env teardown)
                    }
                }
                let _ = call_frame(owned.0, "stream_end", "{}");
                drop(owned);
            });
            ok_or_err(env, &json!({ "kind": "stream", "started": true }))
        }
    }
}

/// `a2aServerEmitStreamFrame(sinkHandle, frameJson) -> void` — one result frame
/// from an ArkTS stream handler.
pub unsafe extern "C" fn a2a_server_emit_stream_frame_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return undefined(env);
    }
    let mut handle: i64 = 0;
    let _ = crate::napi_get_value_int64(env, argv[0], &mut handle);
    let raw = extract_string(env, argv[1]);
    match serde_json::from_str::<Value>(&raw) {
        Ok(frame) => {
            push_sink_frame(handle as u64, frame);
        }
        Err(e) => log::warn!("napi a2aServerEmitStreamFrame: frameJson parse failed: {e}"),
    }
    undefined(env)
}

/// `a2aServerEmitStreamEnd(sinkHandle, errorMessage?) -> void` — closes an ArkTS
/// stream. Without it the A2A stream stays open (the drive loop keeps reading
/// the sink).
pub unsafe extern "C" fn a2a_server_emit_stream_end_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return undefined(env);
    }
    let mut handle: i64 = 0;
    let _ = crate::napi_get_value_int64(env, argv[0], &mut handle);
    let error = if argc >= 2 {
        let msg = extract_string(env, argv[1]);
        (!msg.is_empty()).then_some(msg)
    } else {
        None
    };
    end_sink(handle as u64, error);
    undefined(env)
}

/// `a2aServerBuildJsonRpcCard(inputsJson) -> JSON string`. The 8-key input map
/// (name / description / version / jsonRpcUrl / inputModes / outputModes /
/// skills / capabilities) → the full SDK agent-card wire map (jni
/// `nativeBuildJsonRpcCard`).
pub unsafe extern "C" fn a2a_server_build_json_rpc_card_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "a2aServerBuildJsonRpcCard requires (inputsJson)",
            ERR_INVALID_JSON,
        );
    }
    let raw = extract_string(env, argv[0]);
    let inputs: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            return napi_error_json(env, &format!("inputsJson parse failed: {e}"), ERR_INVALID_JSON)
        }
    };
    match openjiuwen_core::a2a::server::build_json_rpc_card_from_json(&inputs) {
        // The builder hands back the card's field map, not a `Value`.
        Ok(card) => ok_or_err(env, &Value::Object(card)),
        Err(e) => napi_error_json(env, &e.message(), ERR_A2A),
    }
}

/// `a2aServerConvertMessage(messageJson, taskId, contextId) -> JSON string`. The
/// A2A wire message → the agent `inputs` map the executors hand down (jni
/// `ServerMessageConvertUtil.messageToInputs`).
pub unsafe extern "C" fn a2a_server_convert_message_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "a2aServerConvertMessage requires (messageJson, taskId, contextId)",
            ERR_INVALID_JSON,
        );
    }
    let raw = extract_string(env, argv[0]);
    let message: Message = match serde_json::from_str(&raw) {
        Ok(m) => m,
        Err(e) => {
            return napi_error_json(env, &format!("messageJson parse failed: {e}"), ERR_INVALID_JSON)
        }
    };
    let task_id = if argc >= 2 {
        extract_string(env, argv[1])
    } else {
        String::new()
    };
    let context_id = if argc >= 3 {
        extract_string(env, argv[2])
    } else {
        String::new()
    };
    let inputs = openjiuwen_core::a2a::server::server_message_convert_util::message_to_inputs(
        &message,
        &task_id,
        &context_id,
    );
    ok_or_err(env, &inputs)
}

/// `a2aServerBuildRequestContext(taskId, sessionId, metadataJson, headersJson)
/// -> JSON string`. Builds the host-visible request-context view (the same shape
/// the ArkTS handlers receive as `contextJson`), so a host can inspect or
/// forward it. `A2aRequestContext` reader surface.
pub unsafe extern "C" fn a2a_server_build_request_context_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "a2aServerBuildRequestContext requires (taskId, sessionId[, metadataJson[, headersJson]])",
            ERR_INVALID_JSON,
        );
    }
    let task_id = extract_string(env, argv[0]);
    let session_id = if argc >= 2 {
        extract_string(env, argv[1])
    } else {
        String::new()
    };
    let metadata_json = if argc >= 3 {
        extract_string(env, argv[2])
    } else {
        String::new()
    };
    let headers_json = if argc >= 4 {
        extract_string(env, argv[3])
    } else {
        String::new()
    };
    let rc = A2aRequestContext::builder()
        .task_id(task_id)
        .session_id(session_id)
        .metadata(parse_object(&metadata_json))
        .http_headers(parse_string_map(&headers_json))
        .build();
    ok_or_err(env, &context_json(&rc))
}

/// `a2aServerCancelTaskExecution(taskId) -> number` (1/0). Cancels the in-flight
/// A2A execution registered for `taskId`
/// (`a2a::server::a2a_task_execution_registry::cancel`).
pub unsafe extern "C" fn a2a_server_cancel_task_execution_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return int64_value(env, 0);
    }
    let task_id = extract_string(env, argv[0]);
    let cancelled = openjiuwen_core::a2a::server::a2a_task_execution_registry::cancel(&task_id);
    int64_value(env, if cancelled { 1 } else { 0 })
}
} // end mod napi_a2a_server_surface (ohos-gated)

/// Build the A2A **server** property descriptors so `module_init` can register
/// them. Only meaningful under OHOS.
#[cfg(target_env = "ohos")]
pub fn a2a_server_property_descriptors() -> Vec<crate::napi_property_descriptor> {
    use std::os::raw::c_char;
    macro_rules! method {
        ($name_lit:literal, $cb:expr) => {
            crate::napi_property_descriptor {
                utf8name: concat!($name_lit, "\0").as_ptr() as *const c_char,
                name: std::ptr::null_mut(),
                method: Some($cb),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0,
                data: std::ptr::null_mut(),
            }
        };
    }
    vec![
        // axum path: start / stop / probe.
        method!("a2aServerStart", napi_a2a_server_surface::a2a_server_start_cb),
        method!("a2aServerStop", napi_a2a_server_surface::a2a_server_stop_cb),
        method!(
            "a2aServerIsRunning",
            napi_a2a_server_surface::a2a_server_is_running_cb
        ),
        // Host-callback executor (ArkTS defines the agent).
        method!(
            "a2aServerRegisterHandler",
            napi_a2a_server_surface::a2a_server_register_handler_cb
        ),
        method!(
            "a2aServerUnregisterHandler",
            napi_a2a_server_surface::a2a_server_unregister_handler_cb
        ),
        method!(
            "a2aServerEmitStreamFrame",
            napi_a2a_server_surface::a2a_server_emit_stream_frame_cb
        ),
        method!(
            "a2aServerEmitStreamEnd",
            napi_a2a_server_surface::a2a_server_emit_stream_end_cb
        ),
        // transport path: cached handlers + task stores + dispatch.
        method!(
            "a2aServerRegisterExecutor",
            napi_a2a_server_surface::a2a_server_register_executor_cb
        ),
        method!(
            "a2aServerSetTaskStoreInMemory",
            napi_a2a_server_surface::a2a_server_set_task_store_in_memory_cb
        ),
        method!(
            "a2aServerSetTaskStoreRedis",
            napi_a2a_server_surface::a2a_server_set_task_store_redis_cb
        ),
        method!(
            "a2aServerHandleRequest",
            napi_a2a_server_surface::a2a_server_handle_request_cb
        ),
        method!(
            "a2aServerCancelTaskExecution",
            napi_a2a_server_surface::a2a_server_cancel_task_execution_cb
        ),
        // Pure helpers (card build / request context / message conversion).
        method!(
            "a2aServerBuildJsonRpcCard",
            napi_a2a_server_surface::a2a_server_build_json_rpc_card_cb
        ),
        method!(
            "a2aServerBuildRequestContext",
            napi_a2a_server_surface::a2a_server_build_request_context_cb
        ),
        method!(
            "a2aServerConvertMessage",
            napi_a2a_server_surface::a2a_server_convert_message_cb
        ),
    ]
}

// ============================================================
// Tests — the drive loop + the mapping run on the host toolchain
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake host: one result JSON (invoke), or a list of frames then an end
    /// (stream).
    struct FakeBridge {
        stream: bool,
        result: Value,
        frames: Vec<Value>,
        fail_end: Option<String>,
    }

    #[async_trait]
    impl HostA2aBridge for FakeBridge {
        fn has_stream(&self) -> bool {
            self.stream
        }

        async fn invoke(&self, _inputs: Value, _context: Value) -> Result<Value, String> {
            Ok(self.result.clone())
        }

        fn stream_start(&self, _inputs: Value, _context: Value, sink: u64) -> Result<(), String> {
            for f in &self.frames {
                push_sink_frame(sink, f.clone());
            }
            end_sink(sink, self.fail_end.clone());
            Ok(())
        }
    }

    /// The invoke path emits the artifact update then the terminal task, with the
    /// reply text copied into `status.message`.
    #[tokio::test]
    async fn invoke_path_maps_to_artifact_then_terminal_task() {
        let bridge: Arc<dyn HostA2aBridge> = Arc::new(FakeBridge {
            stream: false,
            result: json!({
                "status": "completed",
                "artifacts": [{ "artifactId": "agent-response", "parts": [{ "text": "hello" }] }],
            }),
            frames: Vec::new(),
            fail_end: None,
        });
        let (tx, mut rx) = mpsc::channel(8);
        drive_host(bridge, json!({}), json!({}), "t1", "c1", tx)
            .await
            .expect("drive ok");

        match rx.recv().await.expect("artifact update") {
            Ok(StreamResponse::ArtifactUpdate(ev)) => {
                assert_eq!(ev.task_id, "t1");
                assert_eq!(ev.last_chunk, Some(true));
                assert_eq!(ev.artifact.artifact_id, "agent-response");
            }
            other => panic!("expected an ArtifactUpdate, got {other:?}"),
        }
        match rx.recv().await.expect("terminal task") {
            Ok(StreamResponse::Task(t)) => {
                assert_eq!(t.status.state, TaskState::Completed);
                let msg = t.status.message.expect("reply text on the terminal task");
                assert_eq!(msg.parts[0].as_text(), Some("hello"));
            }
            other => panic!("expected a Task, got {other:?}"),
        }
        assert!(rx.recv().await.is_none(), "channel must close after settle");
    }

    /// A non-terminal host result leaves the task open — the drive loop appends a
    /// `Completed` task so the A2A client is never left waiting.
    #[tokio::test]
    async fn non_terminal_result_is_settled_with_completed() {
        let bridge: Arc<dyn HostA2aBridge> = Arc::new(FakeBridge {
            stream: false,
            result: json!({
                "status": "working",
                "artifacts": [{ "artifactId": "chunk", "parts": [{ "text": "partial" }] }],
            }),
            frames: Vec::new(),
            fail_end: None,
        });
        let (tx, mut rx) = mpsc::channel(8);
        drive_host(bridge, json!({}), json!({}), "t1", "c1", tx)
            .await
            .expect("drive ok");

        let mut states = Vec::new();
        while let Some(item) = rx.recv().await {
            if let Ok(StreamResponse::Task(t)) = item {
                states.push(t.status.state);
            }
        }
        assert_eq!(states, vec![TaskState::Completed]);
    }

    /// The stream path consumes frames from the sink registry and settles on
    /// `EmitStreamEnd`.
    #[tokio::test]
    async fn stream_path_consumes_sink_frames() {
        let bridge: Arc<dyn HostA2aBridge> = Arc::new(FakeBridge {
            stream: true,
            result: Value::Null,
            frames: vec![
                json!({ "status": "working", "artifacts": [{ "artifactId": "c", "parts": [{ "text": "a" }] }] }),
                json!({ "status": "completed", "artifacts": [{ "artifactId": "c", "parts": [{ "text": "b" }] }] }),
            ],
            fail_end: None,
        });
        let (tx, mut rx) = mpsc::channel(8);
        drive_host(bridge, json!({}), json!({}), "t1", "c1", tx)
            .await
            .expect("drive ok");

        let mut kinds = Vec::new();
        let mut terminal_seen = false;
        while let Some(item) = rx.recv().await {
            match item.expect("ok item") {
                StreamResponse::ArtifactUpdate(_) => kinds.push("artifact"),
                StreamResponse::Task(t) => {
                    kinds.push("task");
                    if t.status.state == TaskState::Completed {
                        terminal_seen = true;
                    }
                }
                _ => kinds.push("other"),
            }
        }
        assert_eq!(kinds, vec!["artifact", "artifact", "task"]);
        assert!(terminal_seen, "the terminal frame must settle the task");
    }

    /// A failing `EmitStreamEnd` surfaces as a `Failed` task plus an `Err`.
    #[tokio::test]
    async fn stream_end_with_error_fails_the_task() {
        let bridge: Arc<dyn HostA2aBridge> = Arc::new(FakeBridge {
            stream: true,
            result: Value::Null,
            frames: vec![],
            fail_end: Some("host blew up".to_string()),
        });
        let (tx, mut rx) = mpsc::channel(8);
        let err = drive_host(bridge, json!({}), json!({}), "t1", "c1", tx)
            .await
            .expect_err("drive must report the host error");
        assert_eq!(err, "host blew up");
        match rx.recv().await.expect("failed task") {
            Ok(StreamResponse::Task(t)) => assert_eq!(t.status.state, TaskState::Failed),
            other => panic!("expected a Failed task, got {other:?}"),
        }
    }

    /// `map_agent_result` on a non-object settles as Failed (py parity).
    #[test]
    fn non_object_result_fails() {
        let (out, terminal) = map_agent_result(&json!("nope"), "t1", "c1");
        assert!(terminal);
        assert_eq!(out.len(), 1);
        match &out[0] {
            StreamResponse::Task(t) => assert_eq!(t.status.state, TaskState::Failed),
            other => panic!("expected a Failed task, got {other:?}"),
        }
    }

    /// An artifact with no text parts produces nothing (the terminal task alone
    /// still settles the request).
    #[test]
    fn empty_artifact_is_skipped() {
        let (out, terminal) = map_agent_result(
            &json!({ "status": "completed", "artifacts": [{ "artifactId": "x", "parts": [] }] }),
            "t1",
            "c1",
        );
        assert!(terminal);
        assert_eq!(out.len(), 1, "only the terminal task survives");
    }

    /// Status spellings: the A2A wire form (`input-required`) and the python form
    /// (`input_required`) both land on the same state.
    #[test]
    fn task_state_spellings_match() {
        assert_eq!(parse_task_state("input-required"), TaskState::InputRequired);
        assert_eq!(parse_task_state("input_required"), TaskState::InputRequired);
        assert_eq!(parse_task_state("CANCELLED"), TaskState::Canceled);
        assert_eq!(parse_task_state("auth-required"), TaskState::AuthRequired);
        assert_eq!(parse_task_state("???"), TaskState::Unspecified);
    }

    /// The host inputs carry the py-parity pair plus the raw message.
    #[test]
    fn host_inputs_carry_query_and_raw_message() {
        let ctx = ExecutorContext {
            message: Some(Message::new(Role::User, vec![Part::text("hi there")])),
            task_id: "t1".to_string(),
            stored_task: None,
            context_id: "c1".to_string(),
            metadata: None,
            user: None,
            service_params: HashMap::new(),
            tenant: None,
        };
        let inputs = build_host_inputs(&ctx);
        assert_eq!(inputs["query"], "hi there");
        assert_eq!(inputs["conversation_id"], "c1");
        assert_eq!(inputs["message"]["parts"][0]["text"], "hi there");

        let context = build_host_context(&ctx);
        assert_eq!(context["taskId"], "t1");
        assert_eq!(context["sessionId"], "c1");
    }

    /// `context_json` is the same view the handler receives, and the builder
    /// round-trips it (`a2aServerBuildRequestContext`).
    #[test]
    fn request_context_json_round_trips() {
        let rc = A2aRequestContext::builder()
            .task_id("t1")
            .session_id("s1")
            .metadata(parse_object(r#"{"k":"v"}"#))
            .http_headers(parse_string_map(r#"{"x-trace":"abc"}"#))
            .build();
        let v = context_json(&rc);
        assert_eq!(v["taskId"], "t1");
        assert_eq!(v["sessionId"], "s1");
        assert_eq!(v["metadata"]["k"], "v");
        assert_eq!(v["httpHeaders"]["x-trace"], "abc");
    }

    /// `parse_object` / `parse_string_map` tolerate empty + malformed input.
    #[test]
    fn arg_parsing_is_tolerant() {
        assert!(parse_object("").is_empty());
        assert!(parse_object("[]").is_empty());
        assert!(parse_object("{oops").is_empty());
        assert_eq!(parse_object(r#"{"a":1}"#).get("a"), Some(&json!(1)));

        assert!(parse_string_map("").is_empty());
        assert!(parse_string_map(r#"{"a":1}"#).is_empty(), "non-string value");
        assert_eq!(
            parse_string_map(r#"{"Authorization":"Bearer x"}"#).get("Authorization"),
            Some(&"Bearer x".to_string())
        );
    }

    /// A second registration for one agent id replaces the first, the transport
    /// handler cache is keyed by agent id, and cleanup drains every table.
    #[test]
    fn registry_dedup_and_cleanup() {
        struct NoopBridge;
        #[async_trait]
        impl HostA2aBridge for NoopBridge {
            fn has_stream(&self) -> bool {
                false
            }
            async fn invoke(&self, _i: Value, _c: Value) -> Result<Value, String> {
                Ok(Value::Null)
            }
            fn stream_start(&self, _i: Value, _c: Value, _s: u64) -> Result<(), String> {
                Ok(())
            }
        }

        HANDLER_REGISTRY
            .lock()
            .unwrap()
            .insert("a1".to_string(), Arc::new(NoopBridge));
        HANDLER_REGISTRY
            .lock()
            .unwrap()
            .insert("a1".to_string(), Arc::new(NoopBridge));
        assert_eq!(HANDLER_REGISTRY.lock().unwrap().len(), 1);
        assert!(host_bridge("a1").is_some());
        // A registered bridge is what both paths pick up.
        let _ = serve_executor("a1");
        let _ = executor_for("a1");

        // The transport handler cache builds once, then serves from cache.
        let first = get_or_build_handler("a2");
        let second = get_or_build_handler("a2");
        assert!(Arc::ptr_eq(&first, &second), "second call must hit the cache");
        drop_handler("a2");
        let third = get_or_build_handler("a2");
        assert!(
            !Arc::ptr_eq(&first, &third),
            "dropping the cache entry must force a rebuild"
        );

        let (sink, _rx) = register_sink();
        assert!(push_sink_frame(sink, json!({})));
        assert!(end_sink(sink, None));

        let drained = clear_a2a_server_registries();
        assert_eq!(
            drained, 2,
            "the handler registration + the executor cache entry are drained \
             (the sink was already closed by end_sink)"
        );
        assert!(host_bridge("a1").is_none());
        assert!(!push_sink_frame(sink, json!({})));
    }
}
