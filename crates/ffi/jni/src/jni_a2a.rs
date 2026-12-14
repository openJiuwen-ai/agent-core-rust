//! JNI bridge for the Rust A2A client.
//!
//! Java `JniA2aClient` holds a `long handle` into `A2A_REGISTRY`; each method
//! calls the matching native here, which `block_on`s the async Rust method on
//! `TOKIO_RUNTIME`.
//!
//! `nativeCreate` dispatches to [`openjiuwen_core::a2a::build_client`],
//! which builds an `LfA2aClient` (a2a_client_lf-backed). The registry holds
//! `Arc<dyn A2aClient>`.
//!
//! JSON is the boundary format (mirrors jni_mcp): config JSON in
//! (`nativeCreate`), result JSON out (`nativeCancelTask` returns the cancelled
//! Task JSON).
//!
//! Usage today: the streaming hot path is pure Rust — the remote-agent facade
//! resolves the per-invoke endpoint via `A2ARemoteClient.resolveEndpointPair()`
//! and drives `LfA2aClient` in rust core (see `jni_streaming_remote_agent`).
//! This bridge remains for `A2ARemoteClient.cancelTask` (Java-first cancel),
//! well-known agent-card discovery, the card/URL wire-map conversions, and the
//! server transport dispatch (`nativeHandleRequest*` family).

use std::collections::HashMap;
#[cfg(any(feature = "l2", feature = "full"))]
use std::net::SocketAddr;
#[cfg(any(feature = "l2", feature = "full"))]
use std::sync::atomic::Ordering;
use std::sync::Arc;
#[cfg(any(feature = "l2", feature = "full"))]
use std::time::Duration;

#[cfg(any(feature = "l2", feature = "full"))]
use futures::StreamExt;
use jni::objects::{JClass, JString};
#[cfg(any(feature = "l2", feature = "full"))]
use jni::sys::jboolean;
use jni::sys::{jfloat, jlong, jstring};
use jni::JNIEnv;
use lazy_static::lazy_static;
#[cfg(any(feature = "l2", feature = "full"))]
use tokio::sync::mpsc;
#[cfg(any(feature = "l2", feature = "full"))]
use tokio::sync::oneshot;
use tokio::sync::Mutex;
#[cfg(any(feature = "l2", feature = "full"))]
use tokio::task::JoinHandle;

use openjiuwen_core::a2a::client::{A2aClient, A2aClientConfig};
#[cfg(any(feature = "l2", feature = "full"))]
use openjiuwen_core::a2a::server::json_rpc_transport_wrapper::{
    handle_jsonrpc_request, DispatchResult,
};
#[cfg(any(feature = "l2", feature = "full"))]
use openjiuwen_core::a2a::server::{
    append_aware_executor, build_card_from_json, serve_with_shutdown, DefaultRequestHandler,
    InMemoryTaskStore,
};

#[cfg(any(feature = "l2", feature = "full"))]
use openjiuwen_core::a2a::server::RustA2aExecutor;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniA2aClient";
#[cfg(any(feature = "l2", feature = "full"))]
const SERVER_CLASS_PATH: &str = "com/openjiuwen/jni/JniA2aServer";

/// Per-stream slot for the **server transport** pull-mode bridge (Chunk C).
/// Each item is one serialized `JsonRpcResponse` JSON value (the SSE `data:`
/// payload). Same pull-mode shape as the client `StreamSlot`, but carries the
/// wire-format `serde_json::Value`s that `json_rpc_transport_wrapper::handle_jsonrpc_request`
/// produces for `DispatchResult::Stream`.
#[cfg(any(feature = "l2", feature = "full"))]
struct ServerStreamSlot {
    rx: Mutex<Option<mpsc::Receiver<Result<serde_json::Value, String>>>>,
    join: Mutex<Option<JoinHandle<()>>>,
}

/// Per-server slot for the JNI server bridge (Stage B-1). `shutdown_tx` fires
/// the axum graceful-shutdown signal; `join` awaits the serve task's exit.
/// `shutdown_tx` is `Option` so `nativeShutdown` can take it (oneshot consumes).
#[cfg(any(feature = "l2", feature = "full"))]
struct ServerSlot {
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

lazy_static! {
    static ref A2A_REGISTRY: Arc<Mutex<HashMap<u64, Arc<dyn A2aClient>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    static ref NEXT_ID: Arc<std::sync::atomic::AtomicU64> =
        Arc::new(std::sync::atomic::AtomicU64::new(1));
}

// Server 注册表只在 core 启用 a2a_server 的 L2 / Full 档位存在。
#[cfg(any(feature = "l2", feature = "full"))]
lazy_static! {
    static ref SERVER_REGISTRY: Arc<Mutex<HashMap<u64, ServerSlot>>> =
        Arc::new(Mutex::new(HashMap::new()));
    /// Chunk C: cached `DefaultRequestHandler<RustA2aExecutor, InMemoryTaskStore>`
    /// per `agent_id`, so the Java `JsonRpcTransportWrapper.handleRequest` thin
    /// shell can dispatch each request without rebuilding the handler. Built
    /// lazily on first `nativeHandleRequest` for an agent id.
    static ref SERVER_HANDLER_REGISTRY: Arc<Mutex<HashMap<String, Arc<DefaultRequestHandler>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    /// Chunk C: server-side stream slots for the pull-mode transport bridge —
    /// one per `DispatchResult::Stream`, drained by `nativeHandleRequestPollEvent`.
    static ref SERVER_STREAM_REGISTRY: Arc<Mutex<HashMap<u64, Arc<ServerStreamSlot>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

/// Insert a client, return its handle.
async fn register(client: Arc<dyn A2aClient>) -> u64 {
    let h = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    A2A_REGISTRY.lock().await.insert(h, client);
    h
}

/// Fetch a client Arc by handle.
async fn get(h: jlong) -> Option<Arc<dyn A2aClient>> {
    A2A_REGISTRY.lock().await.get(&(h as u64)).cloned()
}

/// Remove a client by handle.
async fn remove(h: jlong) -> bool {
    A2A_REGISTRY.lock().await.remove(&(h as u64)).is_some()
}

/// JniA2aClient.nativeCreate(configJson) -> long handle
/// Config JSON: `{"endpoint":"http://...","streaming":true}`. Does NOT connect
/// yet (lazy connect on first call, like the Rust client).
#[no_mangle]
pub extern "system" fn a2a_native_create(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jlong {
    let cfg_str: String = match env.get_string(&config_json) {
        Ok(s) => s.into(),
        Err(e) => {
            log::error!("JniA2aClient.nativeCreate: get_string failed: {}", e);
            return 0;
        }
    };
    let config: A2aClientConfig = match serde_json::from_str(&cfg_str) {
        Ok(c) => c,
        Err(e) => {
            log::error!("JniA2aClient.nativeCreate: parse config failed: {}", e);
            return 0;
        }
    };
    let client = openjiuwen_core::a2a::client::build_client(config);
    crate::TOKIO_RUNTIME.block_on(async { register(client).await }) as jlong
}

/// JniA2aClient.nativeCancelTask(handle, taskId, timeout) -> String (JSON Task)
/// Returns the cancelled Task JSON on success, or a JSON string error on
/// failure (e.g. task already terminal -> server returns TaskNotCancelableError,
/// surfaced as an error string the Java side maps to "already terminal").
#[no_mangle]
pub extern "system" fn a2a_native_cancel_task(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    task_id: JString,
    timeout: jfloat,
) -> jstring {
    let client = match crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        Some(c) => c,
        None => return jni_error_string(&mut env, "A2A client not found"),
    };
    let tid: String = match env.get_string(&task_id) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "taskId get_string failed"),
    };
    let result =
        crate::TOKIO_RUNTIME.block_on(async { client.cancel_task(&tid, timeout as f32).await });
    match result {
        Ok(task) => {
            let json = serde_json::to_string(&task).unwrap_or_else(|_| "null".to_string());
            match env.new_string(&json) {
                Ok(s) => s.into_raw(),
                Err(_) => std::ptr::null_mut(),
            }
        }
        Err(e) => jni_error_string(&mut env, &format!("cancelTask failed: {}", e.message())),
    }
}

/// JniA2aClient.nativeDestroy(handle) -> void
#[no_mangle]
pub extern "system" fn a2a_native_destroy(mut _env: JNIEnv, _class: JClass, handle: jlong) {
    if let Some(client) = crate::TOKIO_RUNTIME.block_on(async { get(handle).await }) {
        let _ = crate::TOKIO_RUNTIME.block_on(async { client.destroy().await });
    }
    let _ = crate::TOKIO_RUNTIME.block_on(async { remove(handle).await });
}

/// JniA2aServer.nativeServe(agentCardJson, configJson) -> long handle
///
/// Spawns the Rust axum A2A server (`server::serve_with_shutdown`) on the tokio
/// runtime, backed by a `RustA2aExecutor` that resolves `agent_id` against the
/// Rust agent registry. Non-blocking: returns immediately with a handle for
/// `nativeShutdown`. Returns 0 on any setup error (parse / bind).
///
/// `agentCardJson`: the agent card fields (name/description/version/endpoint/
/// skills/...) - see `server::build_card_from_json`.
/// `configJson`: `{"agent_id":"navi","host":"0.0.0.0","port":8083}`.
#[no_mangle]
#[cfg(any(feature = "l2", feature = "full"))]
pub extern "system" fn a2a_native_serve(
    mut env: JNIEnv,
    _class: JClass,
    agent_card_json: JString,
    config_json: JString,
) -> jlong {
    let card_str: String = match env.get_string(&agent_card_json) {
        Ok(s) => s.into(),
        Err(_) => return 0,
    };
    let card_value: serde_json::Value = match serde_json::from_str(&card_str) {
        Ok(v) => v,
        Err(e) => {
            log::error!(
                "JniA2aServer.nativeServe: parse agent card json failed: {}",
                e
            );
            return 0;
        }
    };
    let card = match build_card_from_json(&card_value) {
        Ok(c) => c,
        Err(e) => {
            log::error!(
                "JniA2aServer.nativeServe: build card failed: {}",
                e.message()
            );
            return 0;
        }
    };

    let cfg_str: String = match env.get_string(&config_json) {
        Ok(s) => s.into(),
        Err(_) => return 0,
    };
    let config: serde_json::Value = match serde_json::from_str(&cfg_str) {
        Ok(v) => v,
        Err(e) => {
            log::error!("JniA2aServer.nativeServe: parse config json failed: {}", e);
            return 0;
        }
    };
    let agent_id = match config.get("agent_id").and_then(|v| v.as_str()) {
        Some(s) => s.to_string(),
        None => {
            log::error!("JniA2aServer.nativeServe: config missing 'agent_id'");
            return 0;
        }
    };
    let host = config
        .get("host")
        .and_then(|v| v.as_str())
        .unwrap_or("0.0.0.0");
    let port = config.get("port").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
    let addr: SocketAddr = match format!("{}:{}", host, port).parse() {
        Ok(a) => a,
        Err(e) => {
            log::error!(
                "JniA2aServer.nativeServe: invalid addr {}:{}: {}",
                host,
                port,
                e
            );
            return 0;
        }
    };

    let executor = RustA2aExecutor::new(agent_id);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    log::info!("JniA2aServer.nativeServe: starting A2A server on {}", addr);
    let join = crate::TOKIO_RUNTIME.spawn(async move {
        let shutdown = async move {
            let _ = shutdown_rx.await;
        };
        // JNI path does not expose a WebUI /health badge; pass None.
        if let Err(e) = serve_with_shutdown(card, executor, addr, shutdown, None).await {
            log::error!("JniA2aServer native serve exited: {}", e.message());
        }
    });

    let h = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    crate::TOKIO_RUNTIME.block_on(async {
        SERVER_REGISTRY.lock().await.insert(
            h,
            ServerSlot {
                shutdown_tx: Some(shutdown_tx),
                join,
            },
        );
    });
    h as jlong
}

/// JniA2aServer.nativeShutdown(handle) -> void
///
/// Signals axum graceful-shutdown (drains in-flight requests) and awaits the
/// serve task's exit. Safe to call with an unknown / already-stopped handle.
#[no_mangle]
#[cfg(any(feature = "l2", feature = "full"))]
pub extern "system" fn a2a_native_shutdown(_env: JNIEnv, _class: JClass, handle: jlong) {
    let slot = crate::TOKIO_RUNTIME
        .block_on(async { SERVER_REGISTRY.lock().await.remove(&(handle as u64)) });
    if let Some(mut slot) = slot {
        if let Some(tx) = slot.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = crate::TOKIO_RUNTIME.block_on(async { slot.join.await });
        log::info!(
            "JniA2aServer.nativeShutdown: server handle {} stopped",
            handle
        );
    }
}

// ---------------------------------------------------------------------------
// Chunk C: server transport dispatch over JNI (no axum).
//
// `nativeHandleRequest` dispatches a JSON-RPC body against a cached
// `DefaultRequestHandler<RustA2aExecutor, InMemoryTaskStore>` for the given
// agent id, mirroring the SDK's axum `jsonrpc_router` but returning a wire
// envelope the Java thin shell branches on:
//   - unary:  `{"kind":"unary","response":<JsonRpcResponse>}`
//   - stream: `{"kind":"stream","handle":<streamHandle>}` then poll
//             `nativeHandleRequestPollEvent(streamHandle, timeoutMs)` for each
//             `JsonRpcResponse` JSON value (SSE `data:` payload), then
//             `nativeHandleRequestStop(streamHandle)`.
//
// This is the Rust counterpart of the Java `JsonRpcTransportWrapper.handleRequest`
// transport dispatch — the `OpenJiuwenA2aAgentExecutor` settle logic now lives
// in `RustA2aExecutor::execute` (`openjiuwen_a2a_agent_executor.rs`), so the host thin
// shell only handles wire (unary vs stream) + SSE framing.
// ---------------------------------------------------------------------------

/// Resolve the cached `DefaultRequestHandler` for `agent_id` (build it lazily
/// on first use). The handler wraps a `RustA2aExecutor` that drives the Rust
/// agent registry (controller first, then react — same lookup as
/// `runner_native_run_agent`), backed by an `InMemoryTaskStore`.
#[cfg(any(feature = "l2", feature = "full"))]
async fn get_or_build_handler(agent_id: &str) -> Arc<DefaultRequestHandler> {
    let mut reg = SERVER_HANDLER_REGISTRY.lock().await;
    if let Some(h) = reg.get(agent_id) {
        return h.clone();
    }
    let executor = RustA2aExecutor::new(agent_id);
    let handler = Arc::new(DefaultRequestHandler::new(
        append_aware_executor(executor),
        InMemoryTaskStore::default(),
    ));
    reg.insert(agent_id.to_string(), handler.clone());
    handler
}

/// Replace the cached `DefaultRequestHandler` for `agent_id` with one backed by
/// a `RedisA2aTaskStore` built from `redis_url` (cross-pod task resume).
///
/// Called by the Java `OpenJiuwenA2aServer` thin shell when the demo injects a
/// `RedisA2aTaskStore` via `builder.taskStore(...)`. The `DefaultRequestHandler`
/// holds its `task_store` as `Arc<dyn TaskStore>` (private field), so we can't
/// mutate it in place — we rebuild the handler with the same `RustA2aExecutor`
/// and the redis store, replacing the cached entry. Returns `Ok(())` on success
/// or an error message string (the Java side logs + falls back to in-memory).
#[cfg(any(feature = "l2", feature = "full"))]
async fn set_server_task_store(agent_id: &str, redis_url: &str) -> Result<(), String> {
    let store = openjiuwen_core::a2a::server::RedisA2aTaskStore::from_redis_url(redis_url)
        .map_err(|e| e.to_string())?;
    let mut reg = SERVER_HANDLER_REGISTRY.lock().await;
    let executor = RustA2aExecutor::new(agent_id);
    let handler = Arc::new(DefaultRequestHandler::new(
        append_aware_executor(executor),
        store,
    ));
    reg.insert(agent_id.to_string(), handler);
    log::info!("a2a task store set to redis for agent {agent_id} (cross-pod resume enabled)");
    Ok(())
}

/// Build an axum `HeaderMap` from a `headersJson` (a `Map<String,String>` from
/// the Spring `@RequestHeader`). Empty / null JSON → empty headers (the demo
/// passes no auth; this just preserves trace headers if present).
#[cfg(any(feature = "l2", feature = "full"))]
fn build_header_map(headers_json: &str) -> axum::http::HeaderMap {
    let mut map = axum::http::HeaderMap::new();
    if headers_json.trim().is_empty() {
        return map;
    }
    let parsed: std::collections::HashMap<String, String> = match serde_json::from_str(headers_json)
    {
        Ok(m) => m,
        Err(_) => return map,
    };
    for (k, v) in parsed {
        if let Ok(name) = axum::http::HeaderName::from_bytes(k.as_bytes()) {
            if let Ok(val) = axum::http::HeaderValue::from_str(&v) {
                map.insert(name, val);
            }
        }
    }
    map
}

/// Drive a `DispatchResult::Stream` into an mpsc channel on a background task,
/// returning the receiver + driver join (mirrors `spawn_stream_driver` but
/// for server-transport `JsonRpcResponse` JSON values).
#[cfg(any(feature = "l2", feature = "full"))]
fn spawn_server_stream_driver(
    stream: futures::stream::BoxStream<
        'static,
        Result<serde_json::Value, openjiuwen_core::common::exception::BaseError>,
    >,
) -> (
    mpsc::Receiver<Result<serde_json::Value, String>>,
    JoinHandle<()>,
) {
    let (tx, rx) = mpsc::channel::<Result<serde_json::Value, String>>(64);
    let join = crate::TOKIO_RUNTIME.spawn(async move {
        let mut stream = stream;
        use futures::StreamExt;
        while let Some(item) = stream.next().await {
            let mapped = item.map_err(|e| e.message().to_string());
            if tx.send(mapped).await.is_err() {
                break; // receiver dropped (stop called) - stop driving
            }
        }
    });
    (rx, join)
}

/// JniA2aServer.nativeHandleRequest(agentId, body, headersJson) -> String
///
/// Returns a JSON envelope the Java thin shell branches on:
///   - `{"kind":"unary","response":<JsonRpcResponse>}` — write `response` as
///     the JSON-RPC response body (the shell wraps it as `A2AResponse`).
///   - `{"kind":"stream","handle":<streamHandle>}` — poll
///     `nativeHandleRequestPollEvent(handle, timeoutMs)` for each SSE event.
///
/// On internal error returns `{"kind":"error","message":"..."}`.
#[no_mangle]
#[cfg(any(feature = "l2", feature = "full"))]
pub extern "system" fn a2a_native_handle_request(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    body: JString,
    headers_json: JString,
) -> jstring {
    let agent_id: String = match env.get_string(&agent_id) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_envelope(&mut env, "agentId get_string failed"),
    };
    let body_str: String = match env.get_string(&body) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_envelope(&mut env, "body get_string failed"),
    };
    let headers_str: String = match env.get_string(&headers_json) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_envelope(&mut env, "headersJson get_string failed"),
    };
    let header_map = build_header_map(&headers_str);

    let handler = crate::TOKIO_RUNTIME.block_on(async { get_or_build_handler(&agent_id).await });

    let dispatch_result = crate::TOKIO_RUNTIME
        .block_on(async { handle_jsonrpc_request(&body_str, &header_map, handler).await });

    let envelope = match dispatch_result {
        DispatchResult::Unary(value) => serde_json::json!({
            "kind": "unary",
            "response": value,
        }),
        DispatchResult::Stream(stream) => {
            // Drive the stream into a channel, register a handle, return it.
            let stream_mapped = stream.map(|item| {
                // DispatchResult::Stream items are Result<Value, A2AError>;
                // collapse to Result<Value, BaseError> for spawn_server_stream_driver.
                item.map_err(|e| {
                    openjiuwen_core::common::exception::build_error(
                        openjiuwen_core::common::exception::StatusCode::SysOperationError,
                        e.to_jsonrpc_error().message,
                    )
                })
            });
            let (rx, join) = spawn_server_stream_driver(Box::pin(stream_mapped));
            let h = NEXT_ID.fetch_add(1, Ordering::SeqCst);
            crate::TOKIO_RUNTIME.block_on(async {
                SERVER_STREAM_REGISTRY.lock().await.insert(
                    h,
                    Arc::new(ServerStreamSlot {
                        rx: Mutex::new(Some(rx)),
                        join: Mutex::new(Some(join)),
                    }),
                );
            });
            serde_json::json!({ "kind": "stream", "handle": h })
        }
    };

    match serde_json::to_string(&envelope) {
        Ok(s) => match env.new_string(&s) {
            Ok(s) => s.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

/// JniA2aServer.nativeHandleRequestPollEvent(streamHandle, timeoutMs) -> String
///
/// Returns the next stream event as a serialized `JsonRpcResponse` JSON value
/// (the SSE `data:` payload — same shape the SDK's `sse_jsonrpc_stream`
/// produces). Contract with the Java poll loop:
/// - non-empty string → event payload
/// - empty string → poll idle timeout (caller must retry; stream still open)
/// - null → stream ended / unknown handle
///
/// Phase-3: idle timeout must NOT be conflated with stream end. The previous
/// `Err(_) => None` made a 30s gap before the DA's first LLM token look like
/// end-of-stream, so SA→DA streaming (e.g. carcontrol "打开空调") aborted
/// while the DA was still running.
#[no_mangle]
#[cfg(any(feature = "l2", feature = "full"))]
pub extern "system" fn a2a_native_handle_request_poll_event(
    mut env: JNIEnv,
    _class: JClass,
    stream_handle: jlong,
    timeout_ms: jlong,
) -> jstring {
    let slot = crate::TOKIO_RUNTIME.block_on(async {
        SERVER_STREAM_REGISTRY
            .lock()
            .await
            .get(&(stream_handle as u64))
            .cloned()
    });
    let slot = match slot {
        Some(s) => s,
        None => return std::ptr::null_mut(),
    };
    /// Outcome of one poll attempt (distinct from stream-end).
    enum PollOutcome {
        Event(Result<serde_json::Value, String>),
        IdleTimeout,
        StreamEnded,
    }
    let outcome = crate::TOKIO_RUNTIME.block_on(async {
        let mut guard = slot.rx.lock().await;
        let rx = match guard.as_mut() {
            Some(rx) => rx,
            None => return PollOutcome::StreamEnded,
        };
        // timeout_ms <= 0 → wait forever for the next event (no idle cut-off).
        if timeout_ms <= 0 {
            return match rx.recv().await {
                Some(item) => PollOutcome::Event(item),
                None => PollOutcome::StreamEnded,
            };
        }
        let dur = Duration::from_millis(timeout_ms as u64);
        match tokio::time::timeout(dur, rx.recv()).await {
            Ok(Some(item)) => PollOutcome::Event(item),
            Ok(None) => PollOutcome::StreamEnded,
            Err(_) => PollOutcome::IdleTimeout,
        }
    });
    match outcome {
        PollOutcome::Event(Ok(value)) => match serde_json::to_string(&value) {
            Ok(s) => match env.new_string(&s) {
                Ok(s) => s.into_raw(),
                Err(_) => std::ptr::null_mut(),
            },
            Err(_) => std::ptr::null_mut(),
        },
        PollOutcome::Event(Err(msg)) => jni_error_string(&mut env, &msg),
        PollOutcome::IdleTimeout => match env.new_string("") {
            Ok(s) => s.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        PollOutcome::StreamEnded => std::ptr::null_mut(),
    }
}

/// JniA2aServer.nativeHandleRequestStop(streamHandle) -> void
///
/// Aborts the stream driver task and drops the receiver. Safe to call with an
/// unknown / already-stopped handle.
#[no_mangle]
#[cfg(any(feature = "l2", feature = "full"))]
pub extern "system" fn a2a_native_handle_request_stop(
    mut _env: JNIEnv,
    _class: JClass,
    stream_handle: jlong,
) {
    let slot = crate::TOKIO_RUNTIME.block_on(async {
        SERVER_STREAM_REGISTRY
            .lock()
            .await
            .remove(&(stream_handle as u64))
    });
    if let Some(slot) = slot {
        crate::TOKIO_RUNTIME.block_on(async {
            if let Some(join) = slot.join.lock().await.take() {
                join.abort();
            }
            slot.rx.lock().await.take();
        });
    }
}

/// Helper: return a `{"kind":"error","message":...}` envelope (matches the
/// `nativeHandleRequest` contract so the Java shell handles all errors
/// uniformly by reading `kind`).
#[cfg(any(feature = "l2", feature = "full"))]
fn jni_error_envelope(env: &mut JNIEnv, msg: &str) -> jstring {
    let envelope = serde_json::json!({ "kind": "error", "message": msg });
    match serde_json::to_string(&envelope) {
        Ok(s) => match env.new_string(&s) {
            Ok(s) => s.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

/// JniA2aServer.nativeSetTaskStore(agentId, redisUrl) -> boolean
///
/// Swaps the cached `DefaultRequestHandler` for `agentId` to one backed by a
/// `RedisA2aTaskStore` (cross-pod task resume). Returns `true` on success,
/// `false` on error (the Java shell logs + keeps the in-memory default).
///
/// Called by `OpenJiuwenA2aServer` when the demo injects a `RedisA2aTaskStore`
/// via `builder.taskStore(...)` — the shell extracts the `redisUrl` and hands
/// it here so Rust owns the redis read/write behavior.
#[no_mangle]
#[cfg(any(feature = "l2", feature = "full"))]
pub extern "system" fn a2a_native_set_task_store(
    mut env: JNIEnv,
    _class: JClass,
    agent_id: JString,
    redis_url: JString,
) -> jboolean {
    let agent_id: String = match env.get_string(&agent_id) {
        Ok(s) => s.into(),
        Err(_) => return jni::sys::JNI_FALSE,
    };
    let redis_url: String = match env.get_string(&redis_url) {
        Ok(s) => s.into(),
        Err(_) => return jni::sys::JNI_FALSE,
    };
    let result =
        crate::TOKIO_RUNTIME.block_on(async { set_server_task_store(&agent_id, &redis_url).await });
    match result {
        Ok(()) => jni::sys::JNI_TRUE,
        Err(e) => {
            log::error!(
                "a2a_native_set_task_store: failed for agent {agent_id} redis={redis_url}: {e}; \
                 keeping InMemoryTaskStore"
            );
            jni::sys::JNI_FALSE
        }
    }
}

/// Register JniA2aServer native methods - called from JNI_OnLoad.
#[cfg(any(feature = "l2", feature = "full"))]
pub fn register_a2a_server_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeServe"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)J"),
            fn_ptr: a2a_native_serve as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeShutdown"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: a2a_native_shutdown as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeHandleRequest"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: a2a_native_handle_request as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeHandleRequestPollEvent"),
            sig: jni::strings::JNIString::from("(JJ)Ljava/lang/String;"),
            fn_ptr: a2a_native_handle_request_poll_event as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeHandleRequestStop"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: a2a_native_handle_request_stop as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSetTaskStore"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: a2a_native_set_task_store as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeBuildJsonRpcCard"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: a2a_native_build_json_rpc_card as *mut std::ffi::c_void,
        },
    ];
    env.register_native_methods(SERVER_CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniA2aServer native methods: {}", e));
}

/// Register JniA2aClient native methods - called from JNI_OnLoad.
pub fn register_a2a_methods(env: &mut JNIEnv) {
    let mut methods = vec![
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)J"),
            fn_ptr: a2a_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCancelTask"),
            sig: jni::strings::JNIString::from("(JLjava/lang/String;F)Ljava/lang/String;"),
            fn_ptr: a2a_native_cancel_task as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDestroy"),
            sig: jni::strings::JNIString::from("(J)V"),
            fn_ptr: a2a_native_destroy as *mut std::ffi::c_void,
        },
    ];
    // well-known 卡片拉取走 core `a2a/client/discovery` 的 HTTP 实现，而该 re-export
    // 折叠进 core 的 `a2a_remote`；标准 L1 只带 `a2a_client`，因此只在 L2 / Full 注册。
    #[cfg(any(feature = "l2", feature = "full"))]
    methods.push(jni::NativeMethod {
        name: jni::strings::JNIString::from("nativeFetchAgentCard"),
        sig: jni::strings::JNIString::from(
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J)Ljava/lang/String;",
        ),
        fn_ptr: a2a_native_fetch_agent_card as *mut std::ffi::c_void,
    });
    methods.extend([
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeResolveServiceBaseUrl"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: a2a_native_resolve_service_base_url as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeNormalizeJsonRpcUrl"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: a2a_native_normalize_json_rpc_url as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeFromAgentCard"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: a2a_native_from_agent_card as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeToA2aAgentCardMap"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: a2a_native_to_a2a_agent_card_map as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeAppendJsonRpcPath"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: a2a_native_append_json_rpc_path as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeMergeRawEvents"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: a2a_native_merge_raw_events as *mut std::ffi::c_void,
        },
    ]);

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| log::error!("Failed to register JniA2aClient native methods: {}", e));
}

/// JniA2aClient.nativeFetchAgentCard(baseUrl, path, authHeadersJson, timeoutSecs)
/// -> String
///
/// Returns the raw agent-card JSON body (the Java shell rehydrates into the SDK
/// `AgentCard` via `JsonUtil.fromJson`), or a JSON-encoded error string on
/// failure (the Java side catches + throws). Mirrors the discovery sink:
/// Rust owns the HTTP fetch (`reqwest`), Java owns SDK type hydration.
///
/// 只在 L2 / Full 编译：core 的 `a2a/client/discovery` re-export 折叠进
/// `a2a_remote`，标准 L1 只有 `a2a_client`。
#[cfg(any(feature = "l2", feature = "full"))]
#[no_mangle]
pub extern "system" fn a2a_native_fetch_agent_card(
    mut env: JNIEnv,
    _class: JClass,
    base_url: JString,
    path: JString,
    auth_headers_json: JString,
    timeout_secs: jlong,
) -> jstring {
    let base: String = match env.get_string(&base_url) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "baseUrl get_string failed"),
    };
    let path: Option<String> = match env.get_string(&path) {
        Ok(s) => {
            let p: String = s.into();
            if p.is_empty() {
                None
            } else {
                Some(p)
            }
        }
        Err(_) => None,
    };
    let auth_headers: Option<serde_json::Value> = match env.get_string(&auth_headers_json) {
        Ok(s) => {
            let raw: String = s.into();
            if raw.trim().is_empty() {
                None
            } else if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                Some(v)
            } else {
                None
            }
        }
        Err(_) => None,
    };
    let result = crate::TOKIO_RUNTIME.block_on(async {
        openjiuwen_core::a2a::client::discovery::fetch_well_known_agent_card(
            &base,
            path.as_deref(),
            auth_headers.as_ref(),
            timeout_secs as u64,
        )
        .await
    });
    match result {
        Ok(body) => match env.new_string(&body) {
            Ok(s) => s.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(e) => jni_error_string(&mut env, &e.to_string()),
    }
}

/// JniA2aClient.nativeResolveServiceBaseUrl(cardJson) -> String
///
/// Sinks `A2aClientSpecMapper.resolveServiceBaseUrl`: derive the service base
/// URL (scheme + host + port, JSON-RPC path stripped) from the resolved
/// JSON-RPC endpoint in the card. Returns {@code null} when the card has no
/// resolvable url (the Java shell treats null as "not resolvable").
#[no_mangle]
pub extern "system" fn a2a_native_resolve_service_base_url(
    mut env: JNIEnv,
    _class: JClass,
    card_json: JString,
) -> jstring {
    let raw: String = match env.get_string(&card_json) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    let card: serde_json::Value = if raw.trim().is_empty() {
        serde_json::Value::Null
    } else {
        match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(_) => return std::ptr::null_mut(),
        }
    };
    match openjiuwen_core::a2a::transformer::resolve_service_base_url(&card) {
        Ok(base) => match env.new_string(&base) {
            Ok(s) => s.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

/// JniA2aClient.nativeNormalizeJsonRpcUrl(url) -> String
///
/// Sinks `A2aUrlUtils.normalizeJsonRpcUrl` (and `A2aClientSpecMapper
/// .normalizeJsonRpcUrl`): normalize a raw JSON-RPC endpoint URL. Always returns
/// a non-null string (mirrors the Rust pure function).
#[no_mangle]
pub extern "system" fn a2a_native_normalize_json_rpc_url(
    mut env: JNIEnv,
    _class: JClass,
    url: JString,
) -> jstring {
    let raw: String = match env.get_string(&url) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    let normalized = openjiuwen_core::a2a::transformer::normalize_json_rpc_url(&raw);
    match env.new_string(&normalized) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// JniA2aClient.nativeFromAgentCard(cardJson) -> String
///
/// Sinks `A2aClientSpecMapper.fromAgentCard`: convert a parsed agent card into
/// the openjiuwen wire-map form. Returns a JSON object string, or a JSON-encoded
/// error string on failure.
#[no_mangle]
pub extern "system" fn a2a_native_from_agent_card(
    mut env: JNIEnv,
    _class: JClass,
    card_json: JString,
) -> jstring {
    let raw: String = match env.get_string(&card_json) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "cardJson get_string failed"),
    };
    let card: serde_json::Value = if raw.trim().is_empty() {
        return jni_error_string(&mut env, "agent card must not be empty");
    } else {
        match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => return jni_error_string(&mut env, &format!("cardJson parse failed: {e}")),
        }
    };
    // from_agent_card expects an a2a::AgentCard (typed). The host passes a
    // wire-map, so round-trip via to_agent_card first when needed. Most callers
    // already hold a typed card JSON (SDK serialize), which to_agent_card parses.
    let typed = match openjiuwen_core::a2a::transformer::to_agent_card(&card) {
        Ok(c) => c,
        Err(e) => return jni_error_string(&mut env, &e.to_string()),
    };
    let map = openjiuwen_core::a2a::transformer::from_agent_card(&typed);
    let out = match serde_json::to_string(&map) {
        Ok(s) => s,
        Err(e) => {
            return jni_error_string(&mut env, &format!("from_agent_card serialize failed: {e}"))
        }
    };
    match env.new_string(&out) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// JniA2aClient.nativeToA2aAgentCardMap(cardJson, endpoint) -> String
///
/// Sinks the Java-gold `A2AAgentCardAdapter.toA2aAgentCard` path: convert a
/// native openjiuwen
/// AgentCard (camelCase `inputParams`/`outputParams`) into the A2A agent card
/// JSON the wire client consumes. Rust `openjiuwen_agent_card_to_a2a` is the
/// single conversion point — JNI only passes data through. Returns the serialized
/// A2A card JSON, or a JSON-encoded error string on failure.
#[no_mangle]
pub extern "system" fn a2a_native_to_a2a_agent_card_map(
    mut env: JNIEnv,
    _class: JClass,
    card_json: JString,
    endpoint: JString,
) -> jstring {
    let raw: String = match env.get_string(&card_json) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "cardJson get_string failed"),
    };
    let endpoint: String = match env.get_string(&endpoint) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "endpoint get_string failed"),
    };
    let card: serde_json::Value = if raw.trim().is_empty() {
        return jni_error_string(&mut env, "agent card must not be empty");
    } else {
        match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => return jni_error_string(&mut env, &format!("cardJson parse failed: {e}")),
        }
    };
    let a2a_card =
        match openjiuwen_core::a2a::transformer::openjiuwen_agent_card_to_a2a(&card, &endpoint) {
            Some(c) => c,
            None => return jni_error_string(&mut env, "toA2aAgentCard: no agent card built"),
        };
    let out = match serde_json::to_string(&a2a_card) {
        Ok(s) => s,
        Err(e) => {
            return jni_error_string(&mut env, &format!("toA2aAgentCard serialize failed: {e}"))
        }
    };
    match env.new_string(&out) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// 为 A2A Server 构建 AgentCard，供 L2 / Full 的服务端桥接类调用。
///
/// Sinks rust `sdk_agent_card_factory::build_json_rpc_card_from_json`: the Java
/// shell serializes the 8-key input map (name/description/version/jsonRpcUrl/
/// inputModes/outputModes/skills/capabilities) to JSON; Rust builds the SDK
/// `AgentCard` with the shared defaults and returns the full wire map for Java
/// SDK-record rehydration. On failure a JSON-encoded error string is returned.
#[no_mangle]
#[cfg(any(feature = "l2", feature = "full"))]
pub extern "system" fn a2a_native_build_json_rpc_card(
    mut env: JNIEnv,
    _class: JClass,
    inputs_json: JString,
) -> jstring {
    let raw: String = match env.get_string(&inputs_json) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "inputsJson get_string failed"),
    };
    let inputs: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => return jni_error_string(&mut env, &format!("inputsJson parse failed: {e}")),
    };
    let card = match openjiuwen_core::a2a::server::build_json_rpc_card_from_json(&inputs) {
        Ok(m) => m,
        Err(e) => return jni_error_string(&mut env, &e.to_string()),
    };
    match serde_json::to_string(&card) {
        Ok(s) => match env.new_string(&s) {
            Ok(js) => js.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(e) => jni_error_string(&mut env, &format!("serialize failed: {e}")),
    }
}

/// JniA2aClient.nativeAppendJsonRpcPath(baseUrl) -> String
///
/// Sinks `A2aUrlUtils.appendJsonRpcPath`: append the `/a2a/jsonrpc` path if
/// missing. Always returns a non-null string.
#[no_mangle]
pub extern "system" fn a2a_native_append_json_rpc_path(
    mut env: JNIEnv,
    _class: JClass,
    base_url: JString,
) -> jstring {
    let raw: String = match env.get_string(&base_url) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    let out = openjiuwen_core::a2a::transformer::append_json_rpc_path(&raw);
    match env.new_string(&out) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// JniA2aClient.nativeMergeRawEvents(eventsJson) -> String
///
/// Sinks the Java-gold `A2aEventResultMerger.merge`: the Java shell serializes
/// the wire-event list (`{"task":..}` / `{"status_update":..}` /
/// `{"artifact_update":..}` maps) to a JSON array; Rust runs the full merge
/// pipeline (route hints → event walk → build → `MergedA2aResult.toMap`) and
/// returns the merged host result map as a JSON object string. On failure a
/// JSON-encoded error string is returned.
#[no_mangle]
pub extern "system" fn a2a_native_merge_raw_events(
    mut env: JNIEnv,
    _class: JClass,
    events_json: JString,
) -> jstring {
    let raw: String = match env.get_string(&events_json) {
        Ok(s) => s.into(),
        Err(_) => return jni_error_string(&mut env, "eventsJson get_string failed"),
    };
    let events: Vec<serde_json::Value> = if raw.trim().is_empty() {
        Vec::new()
    } else {
        match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => return jni_error_string(&mut env, &format!("eventsJson parse failed: {e}")),
        }
    };
    let merged = openjiuwen_core::a2a::client::merge_raw_events(&events);
    let out = match serde_json::to_string(&merged) {
        Ok(s) => s,
        Err(e) => return jni_error_string(&mut env, &format!("merge serialize failed: {e}")),
    };
    match env.new_string(&out) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn jni_error_string(env: &mut JNIEnv, msg: &str) -> jstring {
    // Return the error message as a JSON string so the Java side parses it
    // uniformly (it expects a JSON value). Matches jni_mcp convention.
    let json = serde_json::to_string(msg).unwrap_or_else(|_| "\"\"".to_string());
    match env.new_string(&json) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}
