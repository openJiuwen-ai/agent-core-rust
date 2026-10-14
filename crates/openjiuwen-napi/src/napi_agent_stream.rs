//! Agent stream NAPI surface (M3): the true streaming bridge — Rust pushes
//! `OutputSchema` chunks into ArkTS
//! incrementally via a `napi_threadsafe_function`, instead of collecting them
//! all and returning once (M2's `invoke` style).
//!
//! Mirrors `crates/openjiuwen-jni/src/react_agent.rs:222-294` (native_stream_cb)
//! and `crates/openjiuwen-jni/src/jni_stream_callback.rs`, translated from the
//! JNI attach model to the NAPI thread-safe-function model.
//!
//! # Why tsfn, and why NOT `block_on` on the ArkTS thread
//!
//! JNI lets a native worker thread `attach_current_thread_permanently` to the
//! JVM and call back into Java itself. NAPI has no per-thread attach — the ONLY
//! legal way for a native thread to call an ArkTS function is to enqueue work
//! on a `napi_threadsafe_function`, whose `call_js_cb` runs **on the ArkTS main
//! thread when it is idle**. The main thread is idle only when native code is
//! NOT blocking on it. If `stream` ran `TOKIO_RUNTIME.block_on(...)` to drain
//! the channel (the M2 `invoke` pattern), the main thread would sit in
//! `block_on` and never return to the event loop — so `call_js_cb` would never
//! fire, and the worker task would block forever on a full queue. Deadlock.
//!
//! So `stream` is **asynchronous**: it creates the tsfn, spawns the ReAct loop
//! on a tokio worker via `TOKIO_RUNTIME.spawn`, and returns a "started"
//! confirmation immediately. The main thread returns to the event loop; as
//! chunks arrive, the worker enqueues them (`napi_call_threadsafe_function`,
//! nonblocking) and the main thread invokes ArkTS `onChunk(type, payload)`
//! inside `call_js_cb`.
//!
//! # Protocol to ArkTS
//!
//! `stream(agentId, inputsJson, conversationId?, onChunk) -> "started"` returns
//! immediately. Each ReAct step/token then arrives via `onChunk(type, payloadJson)`:
//!
//! - `type` is the `OutputSchema.type_` (e.g. `"llm_output"`, `"tool_call"`,
//!   `"answer"`, …).
//! - `payloadJson` is `OutputSchema.payload.to_string()` — a JSON object string
//!   the ArkTS side `JSON.parse`s (mirrors jni `JniStreamCallback::send_chunk`,
//!   `jni_stream_callback.rs:313-315`).
//!
//! When the ReAct loop finishes (agent_task completes + channel drains), the
//! worker pushes a terminal `{type:"stream_end", payload:{}}` frame, then
//! `napi_release_threadsafe_function` (release mode) so the tsfn finalizes and
//! the ArkTS callback ref is dropped. ArkTS treats `type == "stream_end"` as
//! completion (the NAPI analogue of jni's `{"result_type":"streamed"}` return).
//!
//! # Concurrency
//!
//! - tsfn is created in `stream_cb` (ArkTS thread), `initial_thread_count=1`.
//! - The worker (tokio) is the single consumer: it locks the agent, runs
//!   `react_loop_stream`, drains `session.take_stream_rx()`, and per chunk
//!   enqueues a heap-`Box`ed `StreamChunk`. `call_js_cb` frees the box.
//! - On loop end the worker calls `napi_release_threadsafe_function(tsfn,
//!   napi_tsfn_release)` — matching the `initial_thread_count` reference, so
//!   the tsfn finalizes after any still-queued chunks drain.

// `c_char` is used only by the ohos-gated property-descriptor/string helpers.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use std::os::raw::c_char;

// `create_agent_session` is consumed only by the ohos-gated `stream_cb`.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::session::create_agent_session;
// `OutputSchema` is consumed unconditionally (StreamChunk::from_schema + tests).
use openjiuwen_core::session::OutputSchema;

// `extract_*`/`new_string`/`napi_error_json` are consumed only by the
// ohos-gated `stream_cb`; the host build compiles them out, so conditional
// allow. `get_react_agent` is likewise only in the ohos-gated surface.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::napi_helpers::{extract_optional_string, extract_string, napi_error_json, new_string};
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::napi_registry_react::get_react_agent;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::TOKIO_RUNTIME;

// ============================================================
// Pure-logic helpers (host-testable — no NAPI FFI)
// ============================================================

/// The opaque payload handed across the tsfn boundary. `call_js_cb` receives it
/// as `data`, rebuilds the two ArkTS string args, calls ArkTS `onChunk`, then
/// drops the box (freeing the heap allocation). Kept outside the ohos gate so a
/// host test can pin the frame shape.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StreamChunk {
    pub type_: String,
    pub payload_json: String,
}

// `from_schema`/`stream_end` are consumed by the ohos-gated enqueue path; on a
// host build (`cargo check`, no test cfg) they'd warn as dead despite the tests
// using them — conditional allow keeps `cargo check` clean.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
impl StreamChunk {
    /// Build a frame from an `OutputSchema` chunk. `payload_json` is
    /// `payload.to_string()` (the JSON object string the ArkTS side parses).
    /// Mirrors jni `JniStreamCallback::send_chunk` (`jni_stream_callback.rs:313-315`).
    pub fn from_schema(schema: &OutputSchema) -> Self {
        Self {
            type_: schema.type_.clone(),
            payload_json: schema.payload.to_string(),
        }
    }

    /// Terminal frame pushed when the ReAct loop + channel drain complete.
    /// This is the NAPI analogue of jni's `{"result_type":"streamed"}` return.
    pub fn stream_end() -> Self {
        Self {
            type_: "stream_end".to_string(),
            payload_json: "{}".to_string(),
        }
    }
}

/// Parse the `stream`/`invoke` inputs JSON `{"query":"..."}` and return the
/// query string. Lenient — bad JSON → empty object, missing `query` → `""`.
/// (Shared shape with `napi_react_agent::parse_query`; kept here so the stream path
/// is self-contained. Mirrors jni `react_agent.rs:249-251`.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_stream_query(inputs_str: &str) -> String {
    let inputs_value: serde_json::Value = serde_json::from_str(inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    inputs_value
        .get("query")
        .and_then(|q| q.as_str())
        .unwrap_or("")
        .to_string()
}

// ============================================================
// Host tests — pure logic only (frame shape + query parsing)
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::session::OutputSchema;

    fn schema_with(type_: &str, payload: serde_json::Value) -> OutputSchema {
        OutputSchema {
            type_: type_.to_string(),
            index: 0,
            payload,
        }
    }

    #[test]
    fn stream_chunk_from_schema_uses_type_and_payload() {
        let schema = schema_with("llm_output", serde_json::json!({"content": "hello"}));
        let chunk = StreamChunk::from_schema(&schema);
        assert_eq!(chunk.type_, "llm_output");
        // payload_json is the payload's string form (JSON object string).
        let parsed: serde_json::Value = serde_json::from_str(&chunk.payload_json).unwrap();
        assert_eq!(parsed["content"], "hello");
    }

    #[test]
    fn stream_chunk_end_frame_has_stream_end_type() {
        let chunk = StreamChunk::stream_end();
        assert_eq!(chunk.type_, "stream_end");
        assert_eq!(chunk.payload_json, "{}");
    }

    #[test]
    fn parse_stream_query_reads_query_field() {
        assert_eq!(parse_stream_query(r#"{"query":"hi there"}"#), "hi there");
        assert_eq!(parse_stream_query(r#"{"no":"query"}"#), "");
        assert_eq!(parse_stream_query("not json"), "");
    }
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod agent_stream_surface {
#![allow(dead_code)]

use super::*;
use crate::{
    napi_call_function, napi_call_threadsafe_function, napi_create_threadsafe_function,
    napi_get_cb_info, napi_get_global, napi_release_threadsafe_function,
    napi_status, napi_threadsafe_function_call_mode, napi_threadsafe_function_release_mode,
    napi_callback_info, napi_env, napi_value, NapiThreadsafeFunction, NAPI_AUTO_LENGTH,
};
use std::os::raw::{c_char, c_void};

/// Read up to `N` positional args from cb_info (same helper as react_agent).
unsafe fn read_args(env: napi_env, info: napi_callback_info, argv: &mut [napi_value]) -> usize {
    let mut argc: usize = argv.len();
    let st = napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if st != napi_status::ok {
        return 0;
    }
    argc
}

/// Create a NAPI string value (thin wrapper — returns null on failure).
unsafe fn make_string(env: napi_env, s: &str) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    // NAPI_AUTO_LENGTH lets the runtime compute length from the NUL terminator;
    // `s` may contain interior NULs only if it's not a valid CString, which we
    // guard below by using CString::new (which appends the terminator).
    let cstr = std::ffi::CString::new(s).unwrap_or_default();
    let _ = crate::napi_create_string_utf8(env, cstr.as_ptr(), NAPI_AUTO_LENGTH, &mut out);
    out
}

/// The tsfn `call_js_cb`: runs on the ArkTS main thread when it is idle.
/// Rebuilds `(type, payloadJson)` from the heap `*mut StreamChunk`, calls ArkTS
/// `onChunk(type, payloadJson)`, then frees the box.
///
/// The callback value (`js_callback`) is the `napi_value` captured at
/// `napi_create_threadsafe_function` time — a callable on this env. `context`
/// is whatever we passed at create (null here); `data` is the heap box.
unsafe extern "C" fn stream_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    // Reconstruct the box and free it on the main thread (single owner). If
    // data is null (shouldn't happen — we always pass Some box), bail out.
    if data.is_null() {
        return;
    }
    let chunk = Box::from_raw(data as *mut StreamChunk);
    let chunk = &*chunk;

    // Build the two string args.
    let type_val = make_string(env, &chunk.type_);
    let payload_val = make_string(env, &chunk.payload_json);

    // Call ArkTS `onChunk(type, payloadJson)`. `recv` = global object.
    let mut global: napi_value = std::ptr::null_mut();
    let mut result: napi_value = std::ptr::null_mut();
    let _ = napi_get_global(env, &mut global);
    let argv = [type_val, payload_val];
    let _ = napi_call_function(env, global, js_callback, argv.len(), argv.as_ptr(), &mut result);
    // Result ignored — onChunk returns void on the ArkTS side.
}

#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub unsafe extern "C" fn stream_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "stream requires (agentId, inputsJson, conversationId?, onChunk)",
            120100,
        );
    }

    let agent_id = extract_string(env, argv[0]);
    let inputs_str = extract_string(env, argv[1]);
    // conversation_id optional (argv[2]); onChunk is argv[3] (or argv[2] if
    // the caller omitted conversation_id — handle both by checking argc).
    let (conv_id, on_chunk_idx) = if argc >= 4 {
        // agentId, inputsJson, conversationId?, onChunk
        if let Some(c) = extract_optional_string(env, argv[2]) {
            (c, 3)
        } else {
            // argv[2] empty → no conversation_id; onChunk is the 4th arg.
            (String::new(), 3)
        }
    } else {
        // Only 3 args: agentId, inputsJson, onChunk (no conversation_id).
        (String::new(), 2)
    };
    let on_chunk = argv[on_chunk_idx];

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            120100,
        );
    }
    let agent_arc = agent_arc.unwrap();

    let query = parse_stream_query(&inputs_str);

    // Create the tsfn wrapping ArkTS `onChunk`.
    let mut tsfn: crate::napi_threadsafe_function = std::ptr::null_mut();
    let mut async_resource_name: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_string_utf8(
        env,
        b"openjiuwen_stream\0".as_ptr() as *const c_char,
        NAPI_AUTO_LENGTH,
        &mut async_resource_name,
    );
    let create_st = napi_create_threadsafe_function(
        env,
        on_chunk,
        std::ptr::null_mut(), // async_resource (null = default)
        async_resource_name,
        0,      // max_queue_size (unlimited — stream bursts of chunks)
        1,      // initial_thread_count (the single worker below)
        std::ptr::null_mut(), // thread_finalize_data
        None,   // thread_finalize_cb
        std::ptr::null_mut(), // context
        stream_call_js_cb,
        &mut tsfn,
    );
    if create_st != napi_status::ok {
        return napi_error_json(env, "Failed to create thread-safe function", 120100);
    }

    // Wrap the raw tsfn pointer so it can move into the spawned worker
    // (a `napi_threadsafe_function` is reference-counted and thread-safe by
    // design; the newtype asserts Send+Sync).
    let tsfn = NapiThreadsafeFunction(tsfn);
    let query_for_stream = query.clone();
    let agent_arc_work = agent_arc.clone();
    let conv_id_for_stream = if conv_id.is_empty() { None } else { Some(conv_id) };
    TOKIO_RUNTIME.spawn(async move {
        let agent_id_for_session = agent_id.clone();
        let mut session = create_agent_session(conv_id_for_stream.as_deref(), Some(&agent_id_for_session));

        let rx = session.take_stream_rx().unwrap_or_else(|| {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });

        // Run the loop; it writes OutputSchema chunks into the channel.
        let agent_task = tokio::spawn(async move {
            let mut agent = agent_arc_work.lock().await;
            let _ = agent.react_loop_stream(&mut session, &query_for_stream).await;
        });

        // Drain the channel, enqueueing each chunk to the tsfn (nonblocking,
        // retry on queue-full). Ownership of the heap box transfers to the
        // tsfn machinery only on a successful call (it is freed by
        // `stream_call_js_cb`); on `napi_queue_full` the box stays ours.
        use futures::StreamExt;
        let mut stream = tokio_stream::wrappers::ReceiverStream::new(rx);
        while let Some(schema) = stream.next().await {
            let chunk = StreamChunk::from_schema(&schema);
            enqueue_nonblocking(tsfn, chunk).await;
        }

        // Wait for the ReAct loop to finish (channel drains when the agent task
        // drops the sender).
        let _ = agent_task.await;

        // Push the terminal frame, then release the tsfn. release mode lets any
        // still-queued chunks drain before finalize (abort would drop them).
        enqueue_nonblocking(tsfn, StreamChunk::stream_end()).await;
        let _ = unsafe {
            napi_release_threadsafe_function(tsfn.0, napi_threadsafe_function_release_mode::release)
        };
    });

    // Return "started" immediately — the return value carries NO stream data;
    // all data flows through onChunk.
    new_string(env, r#"{"result_type":"started"}"#)
}

/// Enqueue a chunk on the tsfn without blocking the tokio worker: nonblocking
/// call, and on `napi_queue_full` yield to the runtime and retry. The heap box
/// is freed by `stream_call_js_cb` after a successful enqueue (single owner).
///
/// Ownership: `Box::into_raw` hands the box to the tsfn machinery ONLY on a
/// successful (queued) call — `call_js_cb` then frees it. On `napi_queue_full`
/// the raw pointer is NOT consumed, so we keep it and retry with the SAME
/// pointer (we never drop it mid-loop). This is an async helper so it can
/// `await yield_now` between retries to let the main thread drain the queue.
#[cfg(target_env = "ohos")]
async fn enqueue_nonblocking(tsfn: NapiThreadsafeFunction, chunk: StreamChunk) {
    // The tsfn pointer (a `napi_threadsafe_function`, i.e. `*mut …`) is
    // reference-counted and legal to move across threads, but a bare `*mut`
    // isn't `Send` — wrap it so the retry loop's `await` keeps the future
    // `Send`. Same for the heap `Box`ed chunk pointer below (sole owner).
    let tsfn_raw = SendPtr(tsfn.0 as *mut c_void);
    let send_raw = SendPtr(Box::into_raw(Box::new(chunk)) as *mut c_void);
    loop {
        let st = unsafe {
            napi_call_threadsafe_function(
                tsfn_raw.0 as crate::napi_threadsafe_function,
                send_raw.0,
                napi_threadsafe_function_call_mode::nonblocking,
            )
        };
        match st {
            // Success: the box was consumed (freed by stream_call_js_cb).
            napi_status::ok => return,
            // Anything else (queue_full=25, closing=26, …) — the box was NOT
            // consumed; keep it, yield to let the main thread drain, retry.
            _ => {
                tokio::task::yield_now().await;
                // `send_raw` is unchanged; loop retries with the same pointer.
            }
        }
    }
}

/// A `Send` wrapper around a raw pointer that is the sole owner of a
/// `Box`ed `StreamChunk` in-flight to the tsfn. The pointer is moved into the
/// tsfn machinery on a successful `napi_call_threadsafe_function` (freed by
/// `stream_call_js_cb`); until then it stays privately owned and may cross an
/// `.await` in the retry loop.
///
/// SAFETY: the wrapped pointer is either exclusively ours or already handed
/// to the tsfn (in which case it is no longer referenced here). Moving the
/// handle itself between threads is safe — it is just an address.
struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}
} // end mod agent_stream_surface (ohos-gated)

/// Build the `napi_property_descriptor` for `stream` so `module_init` can
/// register it alongside the M2 methods. Only meaningful under OHOS (the
/// callback references NAPI symbols).
#[cfg(target_env = "ohos")]
pub fn stream_property_descriptor() -> crate::napi_property_descriptor {
    crate::napi_property_descriptor {
        // B01: `stream` → `agentStream` (spec §3: `single_agent` 门面域前缀 `agent`).
        utf8name: b"agentStream\0".as_ptr() as *const c_char,
        name: std::ptr::null_mut(),
        method: Some(agent_stream_surface::stream_cb),
        getter: None,
        setter: None,
        value: std::ptr::null_mut(),
        attributes: 0, // napi_default
        data: std::ptr::null_mut(),
    }
}
