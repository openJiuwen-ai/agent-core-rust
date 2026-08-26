//! A2A client NAPI surface (M4): `A2aClient` bridge + transformer helpers.
//!
//! Mirrors `crates/openjiuwen-jni/src/jni_a2a.rs`, translated from JNI to NAPI.
//! ArkTS calls `a2aCreate(configJson)` → an i64 handle, then `a2aSendMessage`
//! /`a2aGetTask`/`a2aCancelTask`/`a2aDestroy` against it, plus the pull-mode
//! streaming trio (`a2aSendStreamingStart` → `a2aPollEvent` loop →
//! `a2aSendStreamingStop`). Ten transformer helpers (`a2aFetchAgentCard`,
//! `a2aMergeEvents`, …) sink the Java/SDK pure-function calls so ArkTS owns
//! only SDK type hydration.
//!
//! # Streaming: pull-mode, NOT M3 tsfn
//!
//! The M3 streaming bridge (`napi_stream`) pushes chunks from a tokio worker
//! to the ArkTS main thread via a `napi_threadsafe_function` (`call_js_cb`
//! runs on the main thread). That path is RIGHT for ReAct loop emission: the
//! loop owns the stream and the ArkTS `onChunk` is a passive sink.
//!
//! A2A streaming is different: the ArkTS caller is an active poller (it owns
//! the loop), and `A2aEventStream` items must cross without a callback slot.
//! So we use the JNI crate's pull-mode design: `send_streaming` yields an
//! `A2aEventStream` (`Pin<Box<dyn Stream + Send>>`); a background tokio task
//! drives it into an `mpsc` channel, and each `a2aPollEvent` does a bounded
//! `recv` with timeout. Only plain JSON strings cross the boundary — no
//! `napi_threadsafe_function` / persistent-ref needed.
//!
//! # Server surface DEFERRED (M5)
//!
//! `a2a_native_serve`/`shutdown`/`handleRequest`/`handleRequestPollEvent`/
//! `handleRequestStop`/`setTaskStore` are NOT ported here. They depend on
//! `RustA2aExecutor` (a controller/react dispatcher) + `axum` + optionally
//! `redis` (for `RedisA2aTaskStore`). `axum`/`redis` cross-compile for OHOS is
//! task 7.2 (M5); the A2A server's own design review is 7.5 (leaning defer).
//! The client surface stands alone with no `axum` dependency, so M4 ships it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
/// `Duration` is only referenced by the ohos-gated `a2a_poll_event_cb`
/// (`tokio::time::timeout`); `allow(dead_code)` on host where that surface
/// is compiled out.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use std::time::Duration;

#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use futures::StreamExt;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use tokio::sync::mpsc;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use tokio::task::JoinHandle;

#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::extension::a2a::{A2aClient, A2aClientConfig, A2aEvent, A2aEventStream};

// ============================================================
// Registry + pure-logic helpers (host-testable — no NAPI FFI)
// ============================================================

/// Monotonic handle counter for clients + stream slots (shared, like the jni
/// crate's single `NEXT_ID`). `AtomicU64` (no `Date`/random at init).
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

lazy_static::lazy_static! {
    /// Client registry: handle → `Arc<dyn A2aClient>`. Std `Mutex` (clone the
    /// Arc out, drop the lock before any `.await` — mirrors the crate's
    /// handle-registry convention; see `registry.rs` / `napi_mcp.rs`).
    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    static ref A2A_REGISTRY: Arc<std::sync::Mutex<HashMap<u64, Arc<dyn A2aClient>>>> =
        Arc::new(std::sync::Mutex::new(HashMap::new()));

    /// Pull-mode stream slots: stream-handle → `Arc<StreamSlot>`. Each slot
    /// owns the `mpsc::Receiver` + the driver `JoinHandle` (both `Option` so
    /// `a2aSendStreamingStop` can take them — dropping the receiver ends the
    /// driver; aborting the join halts it). Tokio `Mutex` because the guard is
    /// held across the `rx.recv().await` in `pollEvent` (the same two-stage
    /// locking the context-engine uses for its async context lock).
    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    static ref STREAM_REGISTRY: Arc<tokio::sync::Mutex<HashMap<u64, Arc<StreamSlot>>>> =
        Arc::new(tokio::sync::Mutex::new(HashMap::new()));
}

/// Per-stream slot for the pull-mode streaming bridge (mirrors jni `StreamSlot`).
/// `rx`/`join` are `Option` so `a2aSendStreamingStop` can `take()` them.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
struct StreamSlot {
    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    rx: tokio::sync::Mutex<Option<mpsc::Receiver<Result<A2aEvent, String>>>>,
    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    join: tokio::sync::Mutex<Option<JoinHandle<()>>>,
}

/// Insert a client, return its handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
fn register(client: Arc<dyn A2aClient>) -> u64 {
    let h = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    A2A_REGISTRY.lock().unwrap().insert(h, client);
    h
}

/// Fetch a client `Arc` by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
fn get(h: u64) -> Option<Arc<dyn A2aClient>> {
    A2A_REGISTRY.lock().unwrap().get(&h).cloned()
}

/// Remove a client by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
fn remove(h: u64) -> bool {
    A2A_REGISTRY.lock().unwrap().remove(&h).is_some()
}

/// Clear every A2A client AND stream slot (env-teardown cleanup hook, 7.4).
/// Dropping a stream slot's `Arc<StreamSlot>` drops the inner
/// `Option<Receiver>`/`Option<JoinHandle>` only when the last clone goes —
/// but since the registry held the only clone, removing the map entry drops
/// the slot, which drops the receiver, which ends the driver task (its
/// `tx.send` returns `Err` → loop breaks → task completes). We do NOT call
/// `client.destroy()` here (async; the cleanup hook must not `block_on` —
/// see `napi_cleanup` safety note). The std-mutex client registry clears
/// cheaply; the tokio-mutex stream registry uses `blocking_lock()` (the
/// runtime is process-global, so this is safe from the sync cleanup context).
/// Returns the total count cleared. Idempotent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn clear_a2a_registries() -> usize {
    let mut clients = A2A_REGISTRY.lock().unwrap();
    let n_clients = clients.len();
    clients.clear();
    // STREAM_REGISTRY is tokio::sync::Mutex. `blocking_lock` parks the
    // calling thread until the guard is acquired — safe here because the
    // cleanup hook runs on an OS thread (not an async task) and the runtime
    // is process-global (not being driven by this thread).
    let mut streams = STREAM_REGISTRY.blocking_lock();
    let n_streams = streams.len();
    // For each slot, abort the driver task before dropping (cleaner than
    // relying on the receiver-drop side-effect alone).
    for slot in streams.values() {
        if let Some(join) = slot.join.blocking_lock().take() {
            join.abort();
        }
        let _ = slot.rx.blocking_lock().take();
    }
    streams.clear();
    n_clients + n_streams
}

/// Drive an `A2aEventStream` into an `mpsc` channel on a background tokio task.
/// Returns the receiver + the driver's `JoinHandle` (abort to stop early).
/// Mirrors jni `spawn_stream_driver`. (Runs under OHOS only — references
/// `crate::TOKIO_RUNTIME`.)
#[cfg(target_env = "ohos")]
fn spawn_stream_driver(
    stream: A2aEventStream,
) -> (mpsc::Receiver<Result<A2aEvent, String>>, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel::<Result<A2aEvent, String>>(16);
    let join = crate::TOKIO_RUNTIME.spawn(async move {
        let mut stream = stream;
        while let Some(item) = stream.next().await {
            if tx.send(item.map_err(|e| e.message().to_string())).await.is_err() {
                break; // receiver dropped (stop called) — stop driving
            }
        }
    });
    (rx, join)
}

/// Run an async future on `TOKIO_RUNTIME` without `Runtime::block_on` on the
/// caller thread. Mirrors jni `runtime_spawn_join`. Why not just `block_on`:
/// `a2aPollEvent` may run while a duplex `streamCb` drain also needs the
/// runtime; nested `block_on` from the poll path can starve session drain so
/// tool deltas only flush after `invoke` returns. Spawn + std mpsc keeps the
/// caller parked off-runtime.
#[cfg(target_env = "ohos")]
fn runtime_spawn_join<T: Send + 'static>(
    fut: impl std::future::Future<Output = T> + Send + 'static,
) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    crate::TOKIO_RUNTIME.spawn(async move {
        let _ = tx.send(fut.await);
    });
    match rx.recv() {
        Ok(v) => v,
        Err(_) => panic!("TOKIO_RUNTIME task exited without result (runtime_spawn_join)"),
    }
}

// ============================================================
// Host tests — pure logic (registry + pull-mode channel bridge)
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_roundtrip() {
        // Register/get/remove against a fresh counter — but the global
        // registry is shared across tests, so exercise the pure logic via
        // the helper fns + a stand-in client. We only assert the get/remove
        // contract (idempotent-remove returns false), not specific handles.
        // (Mirror of napi_mcp's registry test, which uses a MockClient.)
        // Since NEXT_ID is process-global, just assert remove of a never-
        // inserted handle is false (the idempotent contract).
        assert!(!remove(u64::MAX));
    }

    /// Verify the pull-mode channel bridge: a mock `A2aEventStream` (3 events
    /// then end) is driven into an mpsc channel, and polling yields the events
    /// in order followed by `None` (stream ended). Mirrors jni
    /// `spike_stream_channel_bridge_pull_mode` — the core behavioral test that
    /// proves the streaming design before the NAPI surface is wired.
    #[test]
    fn stream_channel_bridge_pull_mode() {
        use openjiuwen_core::common::exception::BaseError;
        use openjiuwen_core::extension::a2a::A2aEvent;
        use serde_json::json;

        // A mock driver loop identical to spawn_stream_driver's body, run on
        // the crate runtime so we don't need the ohos-gated wrapper here.
        let events: Vec<Result<A2aEvent, BaseError>> = vec![
            Ok(A2aEvent::Message {
                message: json!({ "parts": [{ "text": "a" }] }),
            }),
            Ok(A2aEvent::Message {
                message: json!({ "parts": [{ "text": "b" }] }),
            }),
            Ok(A2aEvent::Message {
                message: json!({ "parts": [{ "text": "c" }] }),
            }),
        ];
        let stream: A2aEventStream = Box::pin(futures::stream::iter(events));
        let (tx, mut rx) = mpsc::channel::<Result<A2aEvent, String>>(16);
        let join = crate::TOKIO_RUNTIME.spawn(async move {
            let mut stream = stream;
            while let Some(item) = stream.next().await {
                if tx.send(item.map_err(|e| e.message().to_string())).await.is_err() {
                    break;
                }
            }
        });

        crate::TOKIO_RUNTIME.block_on(async {
            let e1 = rx.recv().await.unwrap().unwrap();
            let e2 = rx.recv().await.unwrap().unwrap();
            let e3 = rx.recv().await.unwrap().unwrap();
            let end = rx.recv().await;
            assert!(end.is_none(), "stream should end after 3 events");
            let s1 = serde_json::to_string(&e1).unwrap();
            let s2 = serde_json::to_string(&e2).unwrap();
            let s3 = serde_json::to_string(&e3).unwrap();
            assert!(s1.contains("\"a\""), "first event text: {s1}");
            assert!(s2.contains("\"b\""), "second event text: {s2}");
            assert!(s3.contains("\"c\""), "third event text: {s3}");
            join.await.unwrap();
        });
    }
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_a2a_surface {
#![allow(dead_code)]

use super::*;
use crate::{
    napi_callback_info, napi_env, napi_get_cb_info, napi_get_value_double,
    napi_get_value_int64, napi_status, napi_value,
};
use crate::helpers::{extract_string, napi_error_json, new_string};
use crate::TOKIO_RUNTIME;

/// A2A boundary error code (matches the jni crate's client-error shape; the
/// napi crate uses one per subsystem — 120400 for A2A, continuing the 1201xx/
/// 1202xx/1203xx series).
const ERR_A2A: i32 = 120400;
/// `handleRequest` envelope error code (matches jni's
/// `{"kind":"error","message":...}` shape).
const ERR_A2A_ENV: i32 = 120401;

/// Read up to `N` positional args from cb_info.
unsafe fn read_args(env: napi_env, info: napi_callback_info, argv: &mut [napi_value]) -> usize {
    let mut argc: usize = argv.len();
    if napi_get_cb_info(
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

/// Parse a JSON arg, null/empty → `Value::Null`.
fn parse_json_value(s: &str) -> serde_json::Value {
    if s.trim().is_empty() {
        return serde_json::Value::Null;
    }
    serde_json::from_str(s).unwrap_or(serde_json::Value::Null)
}

/// Serialize a `Value` to an ArkTS JSON string, or an error JSON on failure.
unsafe fn ok_or_err(env: napi_env, v: &serde_json::Value) -> napi_value {
    match serde_json::to_string(v) {
        Ok(s) => new_string(env, &s),
        Err(e) => napi_error_json(env, &format!("serialize: {}", e), ERR_A2A),
    }
}

/// Return an i64 as an ArkTS number.
unsafe fn int64_value(env: napi_env, n: i64) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_int64(env, n, &mut out);
    out
}

/// `undefined` (the node-api convention for a no-value / null-pointer return).
unsafe fn undefined(env: napi_env) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut out);
    out
}

// ------------------------------------------------------------
// Client lifecycle: a2aCreate / a2aDestroy
// ------------------------------------------------------------

/// `a2aCreate(configJson) -> i64 handle`.
/// Config JSON: `{"endpoint":"http://...","streaming":true}`. Does NOT connect
/// yet (lazy connect on first call). Returns 0 on parse failure.
/// Mirrors jni `a2a_native_create`.
pub unsafe extern "C" fn a2a_create_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let cfg_str = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let config: A2aClientConfig = match serde_json::from_str(&cfg_str) {
        Ok(c) => c,
        Err(e) => {
            log::error!("a2aCreate: parse config failed: {}", e);
            return int64_value(env, 0);
        }
    };
    let client = openjiuwen_core::extension::a2a::build_client(config);
    int64_value(env, register(client) as i64)
}

/// `a2aDestroy(handle) -> undefined`. Destroys the client transport then
/// removes the handle. Idempotent.
pub unsafe extern "C" fn a2a_destroy_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let mut h: i64 = 0;
        if napi_get_value_int64(env, argv[0], &mut h) == napi_status::ok {
            if let Some(client) = get(h as u64) {
                let _ = TOKIO_RUNTIME.block_on(async { client.destroy().await });
            }
            let _ = remove(h as u64);
        }
    }
    undefined(env)
}

// ------------------------------------------------------------
// Unary client ops: a2aSendMessage / a2aGetTask / a2aCancelTask
// ------------------------------------------------------------

/// `a2aSendMessage(handle, requestJson, timeout) -> JSON string`.
/// Returns `{"output":"<final text>"}` on success, or a boundary-error JSON
/// on failure. Mirrors jni `a2a_native_send_message`.
pub unsafe extern "C" fn a2a_send_message_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "a2aSendMessage requires (handle, requestJson[, timeout])", ERR_A2A);
    }
    let mut h: i64 = 0;
    if napi_get_value_int64(env, argv[0], &mut h) != napi_status::ok {
        return napi_error_json(env, "a2aSendMessage: invalid handle", ERR_A2A);
    }
    let req_str = extract_string(env, argv[1]);
    let req = parse_json_value(&req_str);
    let mut t: f64 = 0.0;
    if argc >= 3 {
        let _ = napi_get_value_double(env, argv[2], &mut t);
    }
    let Some(client) = get(h as u64) else {
        return napi_error_json(env, "a2aSendMessage: client not found", ERR_A2A);
    };
    let result = TOKIO_RUNTIME.block_on(async { client.send_message(&req, t as f32).await });
    match result {
        Ok(text) => {
            // {"output": text} — matches Java A2aEventResultMerger's output field.
            let v = serde_json::json!({ "output": text });
            crate::helpers::napi_ok_json(env, &v)
        }
        Err(e) => napi_error_json(env, &format!("sendMessage failed: {}", e.message()), ERR_A2A),
    }
}

/// `a2aGetTask(handle, taskId, timeout) -> JSON string` (raw Task JSON).
pub unsafe extern "C" fn a2a_get_task_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "a2aGetTask requires (handle, taskId[, timeout])", ERR_A2A);
    }
    let mut h: i64 = 0;
    if napi_get_value_int64(env, argv[0], &mut h) != napi_status::ok {
        return napi_error_json(env, "a2aGetTask: invalid handle", ERR_A2A);
    }
    let tid = extract_string(env, argv[1]);
    let mut t: f64 = 0.0;
    if argc >= 3 {
        let _ = napi_get_value_double(env, argv[2], &mut t);
    }
    let Some(client) = get(h as u64) else {
        return napi_error_json(env, "a2aGetTask: client not found", ERR_A2A);
    };
    let result = TOKIO_RUNTIME.block_on(async { client.get_task(&tid, t as f32).await });
    match result {
        Ok(task) => ok_or_err(env, &task),
        Err(e) => napi_error_json(env, &format!("getTask failed: {}", e.message()), ERR_A2A),
    }
}

/// `a2aCancelTask(handle, taskId, timeout) -> JSON string` (cancelled Task).
pub unsafe extern "C" fn a2a_cancel_task_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "a2aCancelTask requires (handle, taskId[, timeout])", ERR_A2A);
    }
    let mut h: i64 = 0;
    if napi_get_value_int64(env, argv[0], &mut h) != napi_status::ok {
        return napi_error_json(env, "a2aCancelTask: invalid handle", ERR_A2A);
    }
    let tid = extract_string(env, argv[1]);
    let mut t: f64 = 0.0;
    if argc >= 3 {
        let _ = napi_get_value_double(env, argv[2], &mut t);
    }
    let Some(client) = get(h as u64) else {
        return napi_error_json(env, "a2aCancelTask: client not found", ERR_A2A);
    };
    let result = TOKIO_RUNTIME.block_on(async { client.cancel_task(&tid, t as f32).await });
    match result {
        Ok(task) => ok_or_err(env, &task),
        Err(e) => napi_error_json(env, &format!("cancelTask failed: {}", e.message()), ERR_A2A),
    }
}

// ------------------------------------------------------------
// Pull-mode streaming: a2aSendStreamingStart / a2aPollEvent / a2aSendStreamingStop
// ------------------------------------------------------------

/// `a2aSendStreamingStart(handle, requestJson, timeout) -> i64 streamHandle`.
/// Starts a streaming send; returns a stream handle (>0), or 0 on error.
/// Mirrors jni `a2a_native_send_streaming_start`.
pub unsafe extern "C" fn a2a_send_streaming_start_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return int64_value(env, 0);
    }
    let mut h: i64 = 0;
    if napi_get_value_int64(env, argv[0], &mut h) != napi_status::ok {
        return int64_value(env, 0);
    }
    let req_str = extract_string(env, argv[1]);
    let req = parse_json_value(&req_str);
    let mut t: f64 = 0.0;
    if argc >= 3 {
        let _ = napi_get_value_double(env, argv[2], &mut t);
    }
    let Some(client) = get(h as u64) else {
        return int64_value(env, 0);
    };
    let stream = match TOKIO_RUNTIME.block_on(async { client.send_streaming(&req, t as f32).await })
    {
        Ok(s) => s,
        Err(e) => {
            log::error!("a2aSendStreamingStart: send_streaming failed: {}", e.message());
            return int64_value(env, 0);
        }
    };
    let (rx, join) = spawn_stream_driver(stream);
    let sid = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    TOKIO_RUNTIME.block_on(async {
        STREAM_REGISTRY.lock().await.insert(
            sid,
            Arc::new(StreamSlot {
                rx: tokio::sync::Mutex::new(Some(rx)),
                join: tokio::sync::Mutex::new(Some(join)),
            }),
        );
    });
    int64_value(env, sid as i64)
}

/// `a2aPollEvent(streamHandle, timeoutMs) -> JSON string | null`.
/// Returns the next event as a normalized wire-map JSON (`{"task"|"message"|
/// "status_update"|"artifact_update"}` via `transformer::client_event_to_map`),
/// or `null` (stream ended / timeout / unknown handle).
///
/// Phase-3 idle-vs-end contract (mirrors jni): a timeout must NOT be conflated
/// with stream end. We return an explicit idle marker string `""` on idle
/// timeout so the ArkTS poll loop can retry; `null` means stream ended /
/// unknown handle. (The jni crate learned this the hard way: a 30s gap before
/// the first LLM token looked like end-of-stream and aborted SA→DA streaming.)
pub unsafe extern "C" fn a2a_poll_event_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return std::ptr::null_mut();
    }
    let mut sh: i64 = 0;
    if napi_get_value_int64(env, argv[0], &mut sh) != napi_status::ok {
        return std::ptr::null_mut();
    }
    let mut tms: i64 = 0;
    if argc >= 2 {
        let _ = napi_get_value_int64(env, argv[1], &mut tms);
    }
    let handle = sh as u64;
    // Look up the slot off-runtime (runtime_spawn_join) so a concurrent
    // streamCb drain isn't starved by a nested block_on.
    let slot = runtime_spawn_join(async move { STREAM_REGISTRY.lock().await.get(&handle).cloned() });
    let Some(slot) = slot else {
        return std::ptr::null_mut();
    };
    /// Outcome of one poll attempt (distinct from stream-end).
    enum PollOutcome {
        Event(Result<A2aEvent, String>),
        IdleTimeout,
        StreamEnded,
    }
    let outcome = runtime_spawn_join(async move {
        let mut guard = slot.rx.lock().await;
        let rx = match guard.as_mut() {
            Some(rx) => rx,
            None => return PollOutcome::StreamEnded,
        };
        if tms <= 0 {
            return match rx.recv().await {
                Some(item) => PollOutcome::Event(item),
                None => PollOutcome::StreamEnded,
            };
        }
        let dur = Duration::from_millis(tms as u64);
        match tokio::time::timeout(dur, rx.recv()).await {
            Ok(Some(item)) => PollOutcome::Event(item),
            Ok(None) => PollOutcome::StreamEnded,
            Err(_) => PollOutcome::IdleTimeout,
        }
    });
    match outcome {
        PollOutcome::Event(Ok(ev)) => {
            // Normalize to the wire map ArkTS consumes via
            // transformer::client_event_to_map (so ArkTS doesn't need the
            // SDK's ClientEvent mapper — the native poll already returns the
            // mapped form).
            let mapped = openjiuwen_core::extension::a2a::transformer::client_event_to_map(&ev);
            ok_or_err(env, &mapped)
        }
        PollOutcome::Event(Err(msg)) => napi_error_json(env, &msg, ERR_A2A),
        // Idle timeout → empty string (NOT null). The ArkTS poll loop reads
        // empty string as "retry, stream still open".
        PollOutcome::IdleTimeout => new_string(env, ""),
        PollOutcome::StreamEnded => std::ptr::null_mut(),
    }
}

/// `a2aSendStreamingStop(streamHandle) -> undefined`.
/// Aborts the driver task and drops the receiver. Idempotent.
pub unsafe extern "C" fn a2a_send_streaming_stop_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let mut sh: i64 = 0;
        if napi_get_value_int64(env, argv[0], &mut sh) == napi_status::ok {
            let slot = TOKIO_RUNTIME
                .block_on(async { STREAM_REGISTRY.lock().await.remove(&(sh as u64)) });
            if let Some(slot) = slot {
                TOKIO_RUNTIME.block_on(async {
                    if let Some(join) = slot.join.lock().await.take() {
                        join.abort();
                    }
                    slot.rx.lock().await.take(); // drop receiver
                });
            }
        }
    }
    undefined(env)
}

// ------------------------------------------------------------
// Transformer / URL helpers (sink the Java/SDK pure-function calls)
// ------------------------------------------------------------

/// `a2aFetchAgentCard(baseUrl, path, authHeadersJson, timeoutSecs) -> JSON string`.
/// Returns the raw agent-card JSON body. Mirrors jni `a2a_native_fetch_agent_card`.
pub unsafe extern "C" fn a2a_fetch_agent_card_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(env, "a2aFetchAgentCard requires (baseUrl)", ERR_A2A);
    }
    let base = extract_string(env, argv[0]);
    let path = if argc >= 2 {
        let p = extract_string(env, argv[1]);
        if p.is_empty() { None } else { Some(p) }
    } else {
        None
    };
    let auth_headers = if argc >= 3 {
        let raw = extract_string(env, argv[2]);
        if raw.trim().is_empty() {
            None
        } else {
            serde_json::from_str::<serde_json::Value>(&raw).ok()
        }
    } else {
        None
    };
    let mut tsecs: i64 = 0;
    if argc >= 4 {
        let _ = napi_get_value_int64(env, argv[3], &mut tsecs);
    }
    let result = TOKIO_RUNTIME.block_on(async {
        openjiuwen_core::extension::a2a::discovery::fetch_well_known_agent_card(
            &base,
            path.as_deref(),
            auth_headers.as_ref(),
            tsecs as u64,
        )
        .await
    });
    match result {
        Ok(body) => {
            // `body` is a raw JSON string; hand it back as-is (already JSON).
            new_string(env, &body)
        }
        Err(e) => napi_error_json(env, &e.to_string(), ERR_A2A),
    }
}

/// `a2aMergeEvents(eventsJson) -> JSON string`.
/// Merges a `List<Map>` of raw wire-map events into a single openjiuwen result
/// map. Mirrors jni `a2a_native_merge_events`.
pub unsafe extern "C" fn a2a_merge_events_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let raw = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let events: Vec<serde_json::Value> = if raw.trim().is_empty() {
        Vec::new()
    } else {
        match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                return napi_error_json(env, &format!("eventsJson parse failed: {e}"), ERR_A2A)
            }
        }
    };
    let merged = openjiuwen_core::extension::a2a::transformer::merge_raw_events(&events);
    ok_or_err(env, &merged)
}

/// `a2aFromA2aResponse(responseJson) -> JSON string`.
/// Converts a raw A2A response wire-map into the openjiuwen result format.
/// Mirrors jni `a2a_native_from_a2a_response`.
pub unsafe extern "C" fn a2a_from_a2a_response_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let raw = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let value = parse_json_value(&raw);
    let result = openjiuwen_core::extension::a2a::transformer::from_a2a_response(&value);
    ok_or_err(env, &result)
}

/// `a2aResolveServiceBaseUrl(cardJson) -> string | null`.
/// Derives the service base URL (scheme+host+port, JSON-RPC path stripped)
/// from the card's resolved JSON-RPC endpoint. Mirrors jni
/// `a2a_native_resolve_service_base_url`.
pub unsafe extern "C" fn a2a_resolve_service_base_url_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let raw = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let card = parse_json_value(&raw);
    match openjiuwen_core::extension::a2a::transformer::resolve_service_base_url(&card) {
        Ok(base) => new_string(env, &base),
        Err(_) => std::ptr::null_mut(),
    }
}

/// `a2aNormalizeJsonRpcUrl(url) -> string`.
/// Normalizes a raw JSON-RPC endpoint URL. Always returns a non-null string.
/// Mirrors jni `a2a_native_normalize_json_rpc_url`.
pub unsafe extern "C" fn a2a_normalize_json_rpc_url_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let raw = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let normalized = openjiuwen_core::extension::a2a::transformer::normalize_json_rpc_url(&raw);
    new_string(env, &normalized)
}

/// `a2aFromAgentCard(cardJson) -> JSON string`.
/// Converts a parsed agent card into the openjiuwen wire-map form. Mirrors jni
/// `a2a_native_from_agent_card`.
pub unsafe extern "C" fn a2a_from_agent_card_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let raw = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    if raw.trim().is_empty() {
        return napi_error_json(env, "agent card must not be empty", ERR_A2A);
    }
    let card = match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(v) => v,
        Err(e) => return napi_error_json(env, &format!("cardJson parse failed: {e}"), ERR_A2A),
    };
    let typed = match openjiuwen_core::extension::a2a::transformer::to_agent_card(&card) {
        Ok(c) => c,
        Err(e) => return napi_error_json(env, &e.to_string(), ERR_A2A),
    };
    let map = openjiuwen_core::extension::a2a::transformer::from_agent_card(&typed);
    ok_or_err(env, &map)
}

/// `a2aBuildSendMessageRequest(inputsJson) -> JSON string`.
/// Builds the A2A `message/send` request wire-map from openjiuwen inputs.
/// Mirrors jni `a2a_native_build_send_message_request`.
pub unsafe extern "C" fn a2a_build_send_message_request_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let raw = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let inputs = if raw.trim().is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                return napi_error_json(env, &format!("inputsJson parse failed: {e}"), ERR_A2A)
            }
        }
    };
    match openjiuwen_core::extension::a2a::transformer::build_send_message_request_map(&inputs) {
        Ok(map) => ok_or_err(env, &map),
        Err(e) => napi_error_json(env, &e.to_string(), ERR_A2A),
    }
}

/// `a2aFromA2aMessage(messageJson) -> JSON string`.
/// Converts an inbound A2A message wire-map to openjiuwen agent inputs.
/// Mirrors jni `a2a_native_from_a2a_message`.
pub unsafe extern "C" fn a2a_from_a2a_message_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let raw = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let message = if raw.trim().is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                return napi_error_json(env, &format!("messageJson parse failed: {e}"), ERR_A2A)
            }
        }
    };
    match openjiuwen_core::extension::a2a::transformer::from_a2a_message(&message) {
        Ok(inputs) => ok_or_err(env, &inputs),
        Err(e) => napi_error_json(env, &e.to_string(), ERR_A2A),
    }
}

/// `a2aExtractTextFromParts(valueJson) -> string`.
/// Extracts text from a parts value (bare string → itself; array of
/// `{text|TEXT|content}` parts joined by `\n`). Returns the extracted text
/// (possibly empty). Mirrors jni `a2a_native_extract_text_from_parts`.
pub unsafe extern "C" fn a2a_extract_text_from_parts_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let raw = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    // Parse leniently: a bare JSON string or array. On parse failure, treat the
    // raw input itself as a bare string.
    let value: serde_json::Value = if raw.trim().is_empty() {
        serde_json::Value::Null
    } else if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
        v
    } else {
        serde_json::Value::String(raw.clone())
    };
    match openjiuwen_core::extension::a2a::transformer::extract_text_from_parts_pub(&value) {
        Some(text) => new_string(env, &text),
        None => new_string(env, ""),
    }
}

/// `a2aAppendJsonRpcPath(baseUrl) -> string`.
/// Appends the `/a2a/jsonrpc` path if missing. Always returns a non-null
/// string. Mirrors jni `a2a_native_append_json_rpc_path`.
pub unsafe extern "C" fn a2a_append_json_rpc_path_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let raw = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let out = openjiuwen_core::extension::a2a::transformer::append_json_rpc_path(&raw);
    new_string(env, &out)
}
} // end mod napi_a2a_surface (ohos-gated)

/// Build the A2A property descriptors so `module_init` can register them.
/// Only meaningful under OHOS.
#[cfg(target_env = "ohos")]
pub fn a2a_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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
        // Client lifecycle + unary ops.
        method!("a2aCreate", napi_a2a_surface::a2a_create_cb),
        method!("a2aDestroy", napi_a2a_surface::a2a_destroy_cb),
        method!("a2aSendMessage", napi_a2a_surface::a2a_send_message_cb),
        method!("a2aGetTask", napi_a2a_surface::a2a_get_task_cb),
        method!("a2aCancelTask", napi_a2a_surface::a2a_cancel_task_cb),
        // Pull-mode streaming trio.
        method!("a2aSendStreamingStart", napi_a2a_surface::a2a_send_streaming_start_cb),
        method!("a2aPollEvent", napi_a2a_surface::a2a_poll_event_cb),
        method!("a2aSendStreamingStop", napi_a2a_surface::a2a_send_streaming_stop_cb),
        // Transformer / URL helpers.
        method!("a2aFetchAgentCard", napi_a2a_surface::a2a_fetch_agent_card_cb),
        method!("a2aMergeEvents", napi_a2a_surface::a2a_merge_events_cb),
        method!("a2aFromA2aResponse", napi_a2a_surface::a2a_from_a2a_response_cb),
        method!("a2aResolveServiceBaseUrl", napi_a2a_surface::a2a_resolve_service_base_url_cb),
        method!("a2aNormalizeJsonRpcUrl", napi_a2a_surface::a2a_normalize_json_rpc_url_cb),
        method!("a2aFromAgentCard", napi_a2a_surface::a2a_from_agent_card_cb),
        method!("a2aBuildSendMessageRequest", napi_a2a_surface::a2a_build_send_message_request_cb),
        method!("a2aFromA2aMessage", napi_a2a_surface::a2a_from_a2a_message_cb),
        method!("a2aExtractTextFromParts", napi_a2a_surface::a2a_extract_text_from_parts_cb),
        method!("a2aAppendJsonRpcPath", napi_a2a_surface::a2a_append_json_rpc_path_cb),
    ]
}
