//! Duplex agent NAPI surface (B03) — the **base half** of `duplexagent`:
//! the main type + the agent registry + the process-level stream bridge.
//!
//! Mirrors `crates/openjiuwen-jni/src/duplex_react_agent.rs` (the create /
//! configure / invoke / stream / getConfig / getCard / addTool / destroy
//! subset), translated from JNI to NAPI. The interaction faces — matcher,
//! barge-cancel, deferred a2a settle, remote cancel, rail write-back — are
//! **B04** and land in a second file.
//!
//! Prefix `duplexAgent` (spec §3.2: one prefix per core module; the core
//! module is `duplexagent`, so the prefix is its camelCased full name — never
//! an abbreviation).
//!
//! # Why the **core** registry, not a napi-local one
//!
//! `single_agent` / `controller` have napi-local registries in
//! `napi_registry_react.rs` / `napi_registry_controller.rs`
//! (they were the first two surfaces and predate the sunk core registry). The
//! duplex agent registers into **core's** `duplexagent::agent_registry`
//! instead, for two reasons:
//!
//! 1. **jni parity** — jni's `duplex_native_create` calls
//!    `register_duplex_react_agent`, and the registry was *sunk* from
//!    `openjiuwen-jni/src/registry.rs` into core precisely so the A2A server
//!    executor could resolve agents through it.
//! 2. **It makes `a2aServerStart` serve ArkTS duplex agents** — the A2A server
//!    executor resolves an `agentId` through this same registry
//!    (`a2a/server/openjiuwen_a2a_agent_executor.rs:266`). So a
//!    `duplexAgentCreate` + `a2aServerStart({agentId})` pair works with no
//!    further wiring, exactly as in jni.
//!
//! # Byte-for-byte JSON protocols (spec §4)
//!
//! | method | success shape | not-found shape |
//! |---|---|---|
//! | `duplexAgentCreate` | the agent id (raw string) | — (create cannot NOT find) |
//! | `duplexAgentConfigure` | `{"configured":true}` | core-error dict |
//! | `duplexAgentGetConfig` | the `ReactRuntimeConfig` JSON | core-error dict (`120100`) |
//! | `duplexAgentGetCard` | `{"id","name","description"}` | `{}` (non-fatal) |
//! | `duplexAgentAddTool` | `{"added":"<name>"}` | core-error dict |
//! | `duplexAgentInvoke` | `{"output":…,"result_type":"answer"}` | core-error dict |
//! | `duplexAgentStream` | `{"result_type":"started"}` (then frames) | boundary error |
//! | `duplexAgentList` | `[{id,name,description}, …]` | — |
//! | `duplexAgentReleaseSession` / `duplexAgentDestroy` | `void` | `void` (idempotent) |
//!
//! `duplexAgentInvoke` returns the **reduced** `{output, result_type}` contract
//! (`ControllerOutputConverter::to_invoke_result`, the same conversion jni
//! applies), NOT the raw `ControllerOutput` that `controllerInvoke` returns.
//!
//! # Streaming: form A only (spec §6.2 — **no new poll semantics**)
//!
//! `duplexAgentStream(agentId, inputsJson, conversationId?, onChunk)` drains
//! `ParallelControllerStream` on a spawned tokio task and pushes **one frame
//! per chunk** through a threadsafe function: the frame type is the chunk's own
//! `type` field (core's `CONTROLLER_OUTPUT_TYPE = "controller_output"` for the
//! synthesized chunks), the payload is the whole `ControllerOutputChunk` JSON.
//! The terminal frame is `("stream_end", "{}")`; on failure it is
//! `("stream_end", {"code":…,"message":…,"result_type":"error"})` — so ArkTS
//! dispatches the terminal payload with the same §4.4 rule it uses everywhere
//! else. The tsfn is released by the worker after the terminal frame.
//!
//! # The process-level stream bridge (the 4 bridge faces)
//!
//! `duplexagent::remote_a2a_stream_bridge` is a **process-scoped** slot table:
//! the React tool-invoke site binds an emitter per `tool_call_id`, and an A2A
//! client poll loop on another thread forwards frames into it. Three of its
//! faces are host-driven and exposed here:
//!
//! * `duplexAgentSetLivePushHandler(cb?)` installs the optional SSE-style sink
//!   (`LivePushHandler`); passing `null`/no argument **clears** it and releases
//!   the threadsafe function wrapping the ArkTS callback.
//! * `duplexAgentForwardHostEvent(eventJson, toolName)` forwards one
//!   host-shaped A2A event into the bound tool column
//!   (`forward_host_event`).
//! * `duplexAgentFlushFinalOutput(resultJson, toolName)` emits the merged final
//!   `output`/`response` not already pushed as deltas (`flush_final_output`).
//!
//! `duplexAgentHasEmitter()` reports whether a live push handler is installed.
//! The remaining bridge faces (`bind` / `clear`) take an emitter the React loop
//! owns, so the host has no counterpart to supply — they stay core-internal.

// On the host toolchain nothing but the unit tests calls into this module — the
// FFI callbacks that use it are `#[cfg(target_env = "ohos")]` (see the crate
// note on the OHOS gate in `lib.rs`). Allow dead code for the module rather than
// annotating every item; under OHOS the attribute does not apply, so a genuinely
// unreachable item is still reported there.
#![cfg_attr(not(target_env = "ohos"), allow(dead_code))]

use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgentConfig};
use openjiuwen_core::duplexagent::agent_registry::{
    list_duplex_react_agents, remove_duplex_react_agent,
};
// Named only by the ohos-gated callbacks; the host keeps the two above (the
// list + drain paths).
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::duplexagent::agent_registry::{
    get_duplex_react_agent, register_duplex_react_agent,
};
use openjiuwen_core::duplexagent::react::{BackgroundCompletionPolicy, ReactRuntimeConfig};
use openjiuwen_core::duplexagent::remote_a2a_stream_bridge;
use serde_json::{json, Value};

// The ohos-gated callbacks alone name these; the host tests below cover the
// pure helpers they feed instead.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::context::ContextEngineConfig;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::controller::ControllerOutputConverter;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::session::create_agent_session;

// B-class boundary codes (spec §7): the single home is `napi_error_codes`.
// `120101` / `120102` are frozen at the jni values (same condition ⇒ same
// number); `120500` / `120501` are napi-originated in the duplexAgent segment.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::napi_error_codes::{
    ERR_AGENT_NOT_FOUND, ERR_DUPLEX_CREATE, ERR_DUPLEX_PAYLOAD, ERR_DUPLEX_SESSION_ID,
    ERR_DUPLEX_STREAM, ERR_INVALID_JSON,
};

// ============================================================
// Pure logic (host-testable — no NAPI FFI below this line)
// ============================================================

/// Lenient config-JSON parse: a non-object / unparseable / empty argument
/// becomes an empty object (every field then takes its default). Mirrors jni
/// `duplex_native_create` / `duplex_native_configure`.
pub(crate) fn parse_config_json(config_str: &str) -> Value {
    if config_str.is_empty() {
        return Value::Object(serde_json::Map::new());
    }
    serde_json::from_str(config_str).unwrap_or_else(|_| Value::Object(serde_json::Map::new()))
}

/// Build the `(ReactRuntimeConfig, ContextEngineConfig?)` pair a duplex agent is
/// constructed from, out of one lenient config JSON. Mirrors jni
/// `duplex_native_create`'s extraction verbatim, **minus** the three
/// Java-host-only strategy bridges (`background_completion_query_formatter` /
/// `in_flight_placeholder_formatter` / `session_history_loader` — jni resolves
/// those through `bindJavaHost` GlobalRefs; rust defaults stand in here).
///
/// `llm_streaming` follows jni's three-step fallback: the flat
/// `llm_streaming` key, then `react.streaming`, then `react_config.streaming`.
pub(crate) fn runtime_bundle(config: &Value) -> (ReactRuntimeConfig, Option<ContextEngineConfig>) {
    let react_config: ReActAgentConfig = config
        .get("react_config")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let system_prompt = config
        .get("system_prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let context_processors = config
        .get("context_processors")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let history_messages = config
        .get("history_messages")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let llm_streaming = config
        .get("llm_streaming")
        .and_then(|v| v.as_bool())
        .or_else(|| {
            config
                .pointer("/react/streaming")
                .and_then(|v| v.as_bool())
        })
        .or_else(|| {
            config
                .get("react_config")
                .and_then(|r| r.get("streaming"))
                .and_then(|v| v.as_bool())
        })
        .unwrap_or(false);

    let mut builder = ReactRuntimeConfig::builder()
        .react_config(react_config)
        .system_prompt(system_prompt)
        .context_processors(context_processors)
        .history_messages(history_messages)
        .llm_streaming(llm_streaming)
        .background_completion_system_prompt(
            config
                .get("background_completion_system_prompt")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        )
        .remote_delegation_progress_system_prompt(
            config
                .get("remote_delegation_progress_system_prompt")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        );

    // An absent key → the builder default (NONE); a present-but-invalid one is
    // dropped with the same effect (jni logs a warning and keeps the default).
    if let Some(policy) = config
        .get("background_completion_policy")
        .and_then(BackgroundCompletionPolicy::from_map)
    {
        builder = builder.background_completion_policy(policy);
    }
    if let Some(agent_id) = config.get("agent_id").and_then(|v| v.as_str()) {
        builder = builder.agent_id(agent_id);
    }

    let context_engine_config: Option<ContextEngineConfig> = config
        .get("context_engine_config")
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    (builder.build(), context_engine_config)
}

/// The `getCard` / `list` card shape `{"id","name","description"}`. Takes the
/// card (not the agent) so it is reachable from the host tests.
pub(crate) fn card_json_of(card: &AgentCard) -> Value {
    json!({
        "id": card.id(),
        "name": card.name(),
        "description": card.description(),
    })
}

/// Every duplex agent id currently registered (core registry → ids). Used by
/// `duplexAgentList` and by the env-cleanup drain.
pub(crate) fn agent_ids() -> Vec<String> {
    list_duplex_react_agents()
        .iter()
        .map(|a| a.card().id().to_string())
        .collect()
}

/// Parse a host-event JSON argument for `duplexAgentForwardHostEvent`: a
/// non-object (including JSON `null`) is "nothing to forward" → `None`.
pub(crate) fn forward_event_json(raw: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(raw).ok()?;
    if v.is_null() || !v.is_object() {
        return None;
    }
    Some(v)
}

/// The terminal stream frame payload on success — `{}` (spec §6.3).
pub(crate) fn end_payload() -> String {
    "{}".to_string()
}

/// The terminal stream frame payload on failure. Carries the §4.3 **boundary**
/// error shape, so ArkTS's normal §4.4 dispatch (「has `result_type` ⇒ error」)
/// reads the terminal frame without a second convention.
pub(crate) fn error_payload(code: i32, message: &str) -> String {
    json!({
        "code": code,
        "message": message,
        "result_type": "error",
    })
    .to_string()
}

/// Drop every duplex agent from the core registry + clear the process-level
/// live-push handler (env teardown, spec §8). Returns the number of agents
/// removed. Clearing the handler drops the closure that *owns* the threadsafe
/// function wrapping the ArkTS callback, so the release happens there.
pub(crate) fn clear_duplex_agent_state() -> usize {
    let mut n = 0;
    for id in agent_ids() {
        if remove_duplex_react_agent(&id) {
            n += 1;
        }
    }
    remote_a2a_stream_bridge::set_live_push_handler(None);
    n
}

// ============================================================
// NAPI callbacks (ohos-gated — reference libace_napi.z.so symbols)
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_duplex_surface {
#![allow(dead_code)]

use super::*;
use crate::napi_helpers::{
    extract_optional_string, extract_string, napi_error_json, napi_ok_json, napi_result_or_error,
    new_string,
};
use crate::{
    napi_callback_info, napi_env, napi_get_cb_info, napi_get_undefined, napi_status, napi_value,
    NapiThreadsafeFunction,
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

/// Return an undefined ArkTS value (the NAPI convention for void).
unsafe fn undefined(env: napi_env) -> napi_value {
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = napi_get_undefined(env, &mut undef);
    undef
}

/// Return a `number` (0/1) for a boolean — the crate's convention for the
/// `is`/`has`/`can` predicates (`runnerIsStarted`).
unsafe fn number(env: napi_env, n: i64) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_int64(env, n, &mut out);
    out
}

// ------------------------------------------------------------
// threadsafe-function plumbing (the B02 pattern, reused)
// ------------------------------------------------------------

/// A raw pointer moved across threads as an integer address.
#[derive(Copy, Clone)]
struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}

/// An owning handle around a long-lived tsfn; releases it on drop (spec §6.3:
/// the producer releases once it has no more calls to make). Auto-Send/Sync via
/// `NapiThreadsafeFunction`'s unsafe impls.
struct OwnedTsfn(NapiThreadsafeFunction);

impl OwnedTsfn {
    /// The raw `napi_threadsafe_function` pointer, to move across threads as an
    /// address when a call has to be retried on a queue-full.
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

/// Create a tsfn wrapping an ArkTS callback (mirrors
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
    let _ = crate::napi_create_string_utf8(
        env,
        c_name.as_ptr() as *const c_char,
        crate::NAPI_AUTO_LENGTH,
        &mut async_resource_name,
    );
    let mut tsfn: crate::napi_threadsafe_function = std::ptr::null_mut();
    let st = crate::napi_create_threadsafe_function(
        env,
        callback,
        std::ptr::null_mut(),
        async_resource_name,
        0, // max_queue_size (unlimited)
        1, // initial_thread_count (this surface's lifetime)
        std::ptr::null_mut(),
        None, // thread_finalize_cb
        std::ptr::null_mut(),
        call_js,
        &mut tsfn,
    );
    (st == napi_status::ok).then_some(NapiThreadsafeFunction(tsfn))
}

/// `napi_queue_full` — the crate mirrors only the HEAD of `napi_status`
/// (`lib.rs`: `ok = 0` … `cancelled = 11`), so the tail value is named here as
/// `napi_agent_stream.rs` documents it (js_native_api_types.h: queue_full = 25,
/// closing = 26).
const NAPI_STATUS_QUEUE_FULL: i32 = 25;

/// One stream frame in flight to ArkTS: `(type, payloadJson)`.
struct Frame {
    type_: String,
    payload: String,
}

/// Enqueue `(type, payload)` on the tsfn without blocking the worker: a
/// nonblocking call, retrying on a full queue after yielding. Ownership of the
/// heap box transfers only on a successful call (the `call_js_cb` frees it).
/// Returns `false` if the queue is closed (the consumer went away).
async fn enqueue_frame(tsfn: NapiThreadsafeFunction, frame: Frame) -> bool {
    let tsfn_raw = SendPtr(tsfn.0 as *mut c_void);
    let send_raw = SendPtr(Box::into_raw(Box::new(frame)) as *mut c_void);
    loop {
        let st = unsafe {
            crate::napi_call_threadsafe_function(
                tsfn_raw.0 as crate::napi_threadsafe_function,
                send_raw.0,
                crate::napi_threadsafe_function_call_mode::nonblocking,
            )
        };
        match st {
            // Queued: the box is now the tsfn machinery's (freed by the cb).
            napi_status::ok => return true,
            // Queue full — keep the box, let the main thread drain, retry.
            _ if st as i32 == NAPI_STATUS_QUEUE_FULL => tokio::task::yield_now().await,
            // Closing / invalid: nobody will consume it. Free it ourselves so
            // it cannot leak, and report the closed queue.
            _ => {
                unsafe {
                    drop(Box::from_raw(send_raw.0 as *mut Frame));
                }
                return false;
            }
        }
    }
}

/// The stream tsfn `call_js_cb`: rebuilds `(type, payloadJson)` from the heap
/// `*mut Frame` and calls ArkTS `onChunk(type, payloadJson)` on the main thread.
unsafe extern "C" fn frame_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let frame = Box::from_raw(data as *mut Frame);
    let type_val = crate::napi_helpers::new_string(env, &frame.type_);
    let payload_val = crate::napi_helpers::new_string(env, &frame.payload);
    let mut global: napi_value = std::ptr::null_mut();
    let mut result: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
    let argv = [type_val, payload_val];
    let _ = crate::napi_call_function(
        env,
        global,
        js_callback,
        argv.len(),
        argv.as_ptr(),
        &mut result,
    );
}

// ------------------------------------------------------------
// the live-push handler (ArkTS → core bridge sink)
// ------------------------------------------------------------

/// One live-push call in flight: the 5 `LivePushHandler` arguments.
struct LivePush {
    session_id: String,
    tool_call_id: String,
    tool_name: String,
    delta: String,
    display_style: Option<String>,
}

/// `call_js_cb` for the live-push tsfn: calls
/// `cb(sessionId, toolCallId, toolName, delta, displayStyle?)`. An absent
/// display style is passed as `undefined` (spec §4: optional params are `?`).
unsafe extern "C" fn live_push_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let push = Box::from_raw(data as *mut LivePush);
    let s = crate::napi_helpers::new_string(env, &push.session_id);
    let c = crate::napi_helpers::new_string(env, &push.tool_call_id);
    let n = crate::napi_helpers::new_string(env, &push.tool_name);
    let d = crate::napi_helpers::new_string(env, &push.delta);
    let style = match &push.display_style {
        Some(st) => crate::napi_helpers::new_string(env, st),
        None => {
            let mut u: napi_value = std::ptr::null_mut();
            let _ = napi_get_undefined(env, &mut u);
            u
        }
    };
    let mut global: napi_value = std::ptr::null_mut();
    let mut result: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
    let argv = [s, c, n, d, style];
    let _ = crate::napi_call_function(
        env,
        global,
        js_callback,
        argv.len(),
        argv.as_ptr(),
        &mut result,
    );
}

/// `duplexAgentCreate(agentId, name, description, configJson?) -> agentId`.
///
/// Builds the card + `ReactRuntimeConfig` from the lenient config JSON, awaits
/// `DuplexReActAgent::new`, and registers the result in **core's** registry
/// (see the module note). Returns the agent id (raw string, like
/// `agentCreate`). Mirrors jni `duplex_native_create`
/// (`duplex_react_agent.rs:205-370`).
pub unsafe extern "C" fn duplex_create_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "duplexAgentCreate requires (agentId, name, description, configJson?)",
            ERR_DUPLEX_CREATE,
        );
    }
    let id = extract_string(env, argv[0]);
    let name = extract_string(env, argv[1]);
    let desc = extract_string(env, argv[2]);
    let config_str = if argc >= 4 {
        extract_string(env, argv[3])
    } else {
        String::new()
    };
    let config = parse_config_json(&config_str);

    let card = AgentCard::new(&id, &name, &desc);
    let (runtime_config, context_engine_config) = runtime_bundle(&config);

    let created = crate::TOKIO_RUNTIME.block_on(async {
        openjiuwen_core::duplexagent::DuplexReActAgent::new(
            card,
            runtime_config,
            context_engine_config,
        )
        .await
    });

    match created {
        Ok(agent) => {
            let agent_id = agent.card().id().to_string();
            register_duplex_react_agent(&agent_id, agent);
            new_string(env, &agent_id)
        }
        // The core error is a domain error, but create has no result value to
        // fall back on — jni logs it as a boundary error with its own code, and
        // so do we (the A-class dict would be indistinguishable from success
        // here, since there is no id to return).
        Err(e) => napi_error_json(env, &e.message(), ERR_DUPLEX_CREATE),
    }
}

/// `duplexAgentConfigure(agentId, configJson) -> {"configured":true}`.
///
/// `configure_shared` writes the merged config under the agent's internal
/// `RwLock` — no `Arc::get_mut`, so it is safe while an invoke holds a shared
/// clone. Mirrors jni `duplex_native_configure` (`:583-612`).
pub unsafe extern "C" fn duplex_configure_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentConfigure requires (agentId, configJson)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let config = parse_config_json(&extract_string(env, argv[1]));

    let Some(arc) = get_duplex_react_agent(&agent_id) else {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            ERR_AGENT_NOT_FOUND,
        );
    };

    let result = crate::TOKIO_RUNTIME.block_on(async { arc.configure_shared(config).await });
    match result {
        Ok(()) => napi_ok_json(env, &json!({ "configured": true })),
        Err(e) => napi_result_or_error(env, Err(e)),
    }
}

/// `duplexAgentGetConfig(agentId) -> JSON string` — the `ReactRuntimeConfig`
/// serialization (`BaseAgent::get_config`). Mirrors jni
/// `duplex_native_get_config` (`:617-628`).
pub unsafe extern "C" fn duplex_get_config_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(env, "duplexAgentGetConfig requires (agentId)", ERR_AGENT_NOT_FOUND);
    }
    let agent_id = extract_string(env, argv[0]);
    let Some(arc) = get_duplex_react_agent(&agent_id) else {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            ERR_AGENT_NOT_FOUND,
        );
    };
    let config = arc.get_config();
    napi_ok_json(env, &config)
}

/// `duplexAgentGetCard(agentId) -> JSON string`. On not-found returns `{}`
/// (non-fatal, like `agentGetCard`).
pub unsafe extern "C" fn duplex_get_card_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return new_string(env, "{}");
    }
    let agent_id = extract_string(env, argv[0]);
    let Some(arc) = get_duplex_react_agent(&agent_id) else {
        return new_string(env, "{}");
    };
    napi_ok_json(env, &card_json_of(arc.card()))
}

/// `duplexAgentAddTool(agentId, toolCardJson) -> {"added":"<name>"}`.
///
/// Uses `add_tool_shared` (the `&self` entry — the duplex agent is stored as a
/// plain `Arc`, so no `Arc::get_mut` take is possible). The tool-card JSON
/// shape is the crate's one shared `parse_tool_card`. Mirrors jni
/// `duplex_native_add_tool` (`:640-678`).
pub unsafe extern "C" fn duplex_add_tool_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentAddTool requires (agentId, toolCardJson)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let card = crate::napi_react_agent::parse_tool_card(&extract_string(env, argv[1]));
    let tool_name = card.name().to_string();

    let Some(arc) = get_duplex_react_agent(&agent_id) else {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            ERR_AGENT_NOT_FOUND,
        );
    };

    let result = crate::TOKIO_RUNTIME.block_on(async { arc.add_tool_shared(card).await });
    match result {
        Ok(()) => napi_ok_json(env, &json!({ "added": tool_name })),
        Err(e) => napi_result_or_error(env, Err(e)),
    }
}

/// `duplexAgentInvoke(agentId, inputsJson, conversationId?) -> JSON string`.
///
/// Drives `invoke_controller` on the shared `Arc` (`&self`) and reduces via
/// `ControllerOutputConverter::to_invoke_result` — the same shape
/// `agentInvoke` returns. Mirrors jni `duplex_native_invoke` (`:376-401`).
pub unsafe extern "C" fn duplex_invoke_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentInvoke requires (agentId, inputsJson, conversationId?)",
            ERR_AGENT_NOT_FOUND,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let inputs: Value = serde_json::from_str(&extract_string(env, argv[1]))
        .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));
    let conv_id = if argc >= 3 {
        extract_optional_string(env, argv[2])
    } else {
        None
    };

    let Some(arc) = get_duplex_react_agent(&agent_id) else {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            ERR_AGENT_NOT_FOUND,
        );
    };

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let session = create_agent_session(conv_id.as_deref(), Some(&agent_id));
        let output = arc.invoke_controller(inputs, &session).await?;
        Ok(ControllerOutputConverter::to_invoke_result(Some(&output)))
    });
    napi_result_or_error(env, result)
}

/// `duplexAgentStream(agentId, inputsJson, conversationId?, onChunk) -> JSON`.
///
/// Form A (spec §6.2): spawns the drain on `TOKIO_RUNTIME` and pushes one frame
/// per `ControllerOutputChunk` through the tsfn; returns
/// `{"result_type":"started"}` immediately. See the module note for the frame
/// protocol. The worker releases the tsfn after the terminal frame.
pub unsafe extern "C" fn duplex_stream_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "duplexAgentStream requires (agentId, inputsJson, conversationId?, onChunk)",
            ERR_DUPLEX_STREAM,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let inputs_str = extract_string(env, argv[1]);
    // conversation_id is optional: with 4 args it is argv[2] and onChunk is
    // argv[3]; with 3 args the caller omitted it and onChunk is argv[2] (the
    // same dual-arity handling as `agentStream`).
    let (conv_id, on_chunk) = if argc >= 4 {
        (extract_optional_string(env, argv[2]), argv[3])
    } else {
        (None, argv[2])
    };

    let Some(arc) = get_duplex_react_agent(&agent_id) else {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            ERR_AGENT_NOT_FOUND,
        );
    };

    let inputs: Value = serde_json::from_str(&inputs_str)
        .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));

    let Some(tsfn) = create_tsfn(env, on_chunk, "openjiuwen_duplex_stream", frame_call_js_cb)
    else {
        return napi_error_json(
            env,
            "failed to create the duplex stream callback (threadsafe function)",
            ERR_DUPLEX_STREAM,
        );
    };

    let agent_id_for_session = agent_id.clone();
    crate::TOKIO_RUNTIME.spawn(async move {
        let session = create_agent_session(conv_id.as_deref(), Some(&agent_id_for_session));

        // Drain the controller stream, pushing each chunk as it arrives. The
        // `ParallelControllerStream` is a `pub(crate)` core type, so it is
        // bound by inference and never named here.
        let outcome: Result<(), String> = match arc.stream_via_controller(inputs, &session, None).await
        {
            Ok(mut stream) => {
                let mut err: Option<String> = None;
                loop {
                    match stream.next().await {
                        Ok(Some(chunk)) => {
                            let frame = Frame {
                                type_: chunk.type_.clone(),
                                payload: serde_json::to_string(&chunk)
                                    .unwrap_or_else(|_| "{}".to_string()),
                            };
                            if !enqueue_frame(tsfn, frame).await {
                                // The ArkTS side is gone; stop draining.
                                break;
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            err = Some(e.message().to_string());
                            break;
                        }
                    }
                }
                match err {
                    None => Ok(()),
                    Some(m) => Err(m),
                }
            }
            Err(e) => Err(e.message().to_string()),
        };

        let terminal = match outcome {
            Ok(()) => Frame {
                type_: "stream_end".to_string(),
                payload: end_payload(),
            },
            Err(message) => Frame {
                type_: "stream_end".to_string(),
                payload: error_payload(ERR_DUPLEX_STREAM, &message),
            },
        };
        enqueue_frame(tsfn, terminal).await;

        // Release: the producer has no further calls to make. `release` (not
        // `abort`) lets anything still queued drain first.
        unsafe {
            let _ = crate::napi_release_threadsafe_function(
                tsfn.0,
                crate::napi_threadsafe_function_release_mode::release,
            );
        }
    });

    new_string(env, r#"{"result_type":"started"}"#)
}

/// `duplexAgentReleaseSession(agentId, sessionId) -> void`.
///
/// Unsubscribes the controller's event queue for this (agent, session) pair and
/// releases the persisted session state (`DuplexReActAgent::release_session`).
/// The napi-duplex analogue of `runnerRelease`; returns void because the core
/// fn has no result (failures are logged inside core).
pub unsafe extern "C" fn duplex_release_session_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentReleaseSession requires (agentId, sessionId)",
            ERR_DUPLEX_SESSION_ID,
        );
    }
    let agent_id = extract_string(env, argv[0]);
    let session_id = extract_string(env, argv[1]);
    if session_id.is_empty() {
        return napi_error_json(env, "sessionId is required", ERR_DUPLEX_SESSION_ID);
    }
    if let Some(arc) = get_duplex_react_agent(&agent_id) {
        crate::TOKIO_RUNTIME.block_on(async { arc.release_session(&session_id).await });
    }
    undefined(env)
}

/// `duplexAgentList() -> JSON array` of `{id,name,description}` cards — every
/// duplex agent currently in the registry.
pub unsafe extern "C" fn duplex_list_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 0] = [];
    let _ = read_args(env, info, &mut argv);
    let cards: Vec<Value> = list_duplex_react_agents()
        .iter()
        .map(|a| card_json_of(a.card()))
        .collect();
    napi_ok_json(env, &Value::Array(cards))
}

/// `duplexAgentDestroy(agentId) -> void`. Removes the agent from the registry —
/// idempotent (the bool is discarded). Mirrors jni `duplex_native_destroy`.
pub unsafe extern "C" fn duplex_destroy_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let agent_id = extract_string(env, argv[0]);
        let _ = remove_duplex_react_agent(&agent_id);
    }
    undefined(env)
}

/// `duplexAgentHasEmitter() -> number` (0/1) — is a live-push handler
/// installed? (Whether *any* tool column is bound is core-internal and not
/// asked here.)
pub unsafe extern "C" fn duplex_has_emitter_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 0] = [];
    let _ = read_args(env, info, &mut argv);
    number(
        env,
        if remote_a2a_stream_bridge::has_emitter() {
            1
        } else {
            0
        },
    )
}

/// `duplexAgentSetLivePushHandler(cb?) -> void`.
///
/// Installs the process-wide `LivePushHandler`: each accepted A2A delta is
/// pushed to ArkTS as `cb(sessionId, toolCallId, toolName, delta, displayStyle?)`
/// and core uses the returned boolean as "accepted". Passing no argument (or
/// `null`/`undefined`) **clears** the handler and releases the tsfn.
///
/// The handler is wrapped in an [`OwnedTsfn`] *captured by the closure*, so the
/// release happens when core drops the stored `Arc<dyn Fn>` — either on a later
/// `set`/clear or at env teardown.
pub unsafe extern "C" fn duplex_set_live_push_handler_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    // No argument, or a non-string/non-function value, clears the handler.
    if argc < 1 || argv[0].is_null() {
        remote_a2a_stream_bridge::set_live_push_handler(None);
        return undefined(env);
    }
    let Some(tsfn) = create_tsfn(env, argv[0], "openjiuwen_duplex_live_push", live_push_call_js_cb)
    else {
        return napi_error_json(
            env,
            "failed to create the live-push callback (threadsafe function)",
            ERR_DUPLEX_STREAM,
        );
    };

    // The closure owns the tsfn guard; core stores the `Arc` until it is
    // replaced or the env is torn down.
    let guard = OwnedTsfn(tsfn);
    let handler: remote_a2a_stream_bridge::LivePushHandler = std::sync::Arc::new(
        move |session_id: &str,
              tool_call_id: &str,
              tool_name: &str,
              delta: &str,
              display_style: Option<&str>|
              -> bool {
            let push = LivePush {
                session_id: session_id.to_string(),
                tool_call_id: tool_call_id.to_string(),
                tool_name: tool_name.to_string(),
                delta: delta.to_string(),
                display_style: display_style.map(str::to_string),
            };
            let send_raw = SendPtr(Box::into_raw(Box::new(push)) as *mut c_void);
            // Nonblocking: this runs on whatever thread core forwards from
            // (often a tokio worker inside an A2A poll loop, where blocking is
            // not an option). A full/closed queue reports "not accepted".
            let st = crate::napi_call_threadsafe_function(
                guard.raw(),
                send_raw.0,
                crate::napi_threadsafe_function_call_mode::nonblocking,
            );
            if st == napi_status::ok {
                true
            } else {
                // Not consumed — take it back so it is not leaked.
                drop(Box::from_raw(send_raw.0 as *mut LivePush));
                false
            }
        },
    );
    remote_a2a_stream_bridge::set_live_push_handler(Some(handler));
    undefined(env)
}

/// `duplexAgentForwardHostEvent(eventJson, toolName) -> void`.
///
/// Forwards one host-shaped A2A event into the tool column bound for that tool
/// (`remote_a2a_stream_bridge::forward_host_event`). A non-object / `null`
/// event is ignored. Errors are not signalled back: core logs a miss when no
/// column is bound, and a void return is the jni contract for this push face.
pub unsafe extern "C" fn duplex_forward_host_event_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentForwardHostEvent requires (eventJson, toolName)",
            ERR_INVALID_JSON,
        );
    }
    let event_raw = extract_string(env, argv[0]);
    let tool_name = extract_string(env, argv[1]);
    if let Some(event) = forward_event_json(&event_raw) {
        remote_a2a_stream_bridge::forward_host_event(&event, &tool_name);
    }
    undefined(env)
}

/// `duplexAgentFlushFinalOutput(resultJson, toolName) -> void`.
///
/// Emits the merged final `output`/`response` (whatever did not already stream
/// as deltas) into the tool column — the tail of the A2A settlement
/// (`remote_a2a_stream_bridge::flush_final_output`). Non-objects and a blank
/// output are no-ops.
pub unsafe extern "C" fn duplex_flush_final_output_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentFlushFinalOutput requires (resultJson, toolName)",
            ERR_INVALID_JSON,
        );
    }
    let result_raw = extract_string(env, argv[0]);
    let tool_name = extract_string(env, argv[1]);
    let result: Value = serde_json::from_str(&result_raw)
        .unwrap_or_else(|_| Value::Object(serde_json::Map::new()));
    remote_a2a_stream_bridge::flush_final_output(&result, &tool_name);
    undefined(env)
}
} // end mod napi_duplex_surface (ohos-gated)

/// The property descriptor table for the fourteen B03 methods. Only meaningful
/// under OHOS (the callbacks reference NAPI symbols).
#[cfg(target_env = "ohos")]
pub fn duplex_agent_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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
                attributes: 0, // napi_default
                data: std::ptr::null_mut(),
            }
        };
    }

    vec![
        // 主类型（create / configure / invoke / stream / getCard / destroy）
        method!("duplexAgentCreate", napi_duplex_surface::duplex_create_cb),
        method!(
            "duplexAgentConfigure",
            napi_duplex_surface::duplex_configure_cb
        ),
        method!(
            "duplexAgentGetConfig",
            napi_duplex_surface::duplex_get_config_cb
        ),
        method!(
            "duplexAgentGetCard",
            napi_duplex_surface::duplex_get_card_cb
        ),
        method!(
            "duplexAgentAddTool",
            napi_duplex_surface::duplex_add_tool_cb
        ),
        method!(
            "duplexAgentInvoke",
            napi_duplex_surface::duplex_invoke_cb
        ),
        method!(
            "duplexAgentStream",
            napi_duplex_surface::duplex_stream_cb
        ),
        method!(
            "duplexAgentReleaseSession",
            napi_duplex_surface::duplex_release_session_cb
        ),
        method!("duplexAgentList", napi_duplex_surface::duplex_list_cb),
        method!(
            "duplexAgentDestroy",
            napi_duplex_surface::duplex_destroy_cb
        ),
        // 进程级流桥（4）
        method!(
            "duplexAgentHasEmitter",
            napi_duplex_surface::duplex_has_emitter_cb
        ),
        method!(
            "duplexAgentSetLivePushHandler",
            napi_duplex_surface::duplex_set_live_push_handler_cb
        ),
        method!(
            "duplexAgentForwardHostEvent",
            napi_duplex_surface::duplex_forward_host_event_cb
        ),
        method!(
            "duplexAgentFlushFinalOutput",
            napi_duplex_surface::duplex_flush_final_output_cb
        ),
    ]
}

// ============================================================
// Host tests — pure logic only (no NAPI symbols).
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_config_takes_defaults() {
        let (cfg, ce) = runtime_bundle(&parse_config_json(""));
        assert_eq!(cfg.system_prompt(), "");
        assert!(!cfg.is_llm_streaming());
        assert_eq!(cfg.agent_id(), None);
        assert!(ce.is_none());
        assert!(cfg.context_processors().is_empty());
        assert!(cfg.history_messages().is_empty());
    }

    #[test]
    fn bad_config_json_is_an_empty_object() {
        // Lenient: garbage is not an error, every field falls back to default.
        let v = parse_config_json("not json at all");
        assert!(v.is_object());
        assert!(v.as_object().unwrap().is_empty());
        let (cfg, _) = runtime_bundle(&v);
        assert_eq!(cfg.system_prompt(), "");
    }

    #[test]
    fn config_fields_reach_the_runtime_config() {
        // Raw literals in tests stay SINGLE-LINE: the naming gate's `#[cfg(test)]`
        // block-skipper tracks string state per line, so a multi-line raw string
        // would desync its brace accounting and leak this module's tests into the
        // scanned production surface.
        let raw = r#"{"system_prompt":"you are navi","llm_streaming":true,"agent_id":"navi-1","react_config":{"max_iterations":7}}"#;
        let (cfg, _) = runtime_bundle(&parse_config_json(raw));
        assert_eq!(cfg.system_prompt(), "you are navi");
        assert!(cfg.is_llm_streaming());
        assert_eq!(cfg.agent_id(), Some("navi-1"));
        assert_eq!(cfg.react_config().max_iterations, 7);
    }

    #[test]
    fn llm_streaming_falls_back_to_react_then_react_config() {
        // Step 2 of jni's fallback chain: `react.streaming`.
        let (cfg, _) = runtime_bundle(&parse_config_json(r#"{"react":{"streaming":true}}"#));
        assert!(cfg.is_llm_streaming());
        // Step 3: `react_config.streaming`.
        let (cfg, _) = runtime_bundle(&parse_config_json(r#"{"react_config":{"streaming":true}}"#));
        assert!(cfg.is_llm_streaming());
    }

    #[test]
    fn flat_llm_streaming_wins_over_the_fallbacks() {
        // The flat key is consulted FIRST (jni order): an explicit `false`
        // must not be overridden by `react.streaming: true`.
        let raw = r#"{"llm_streaming": false, "react": {"streaming": true}}"#;
        let (cfg, _) = runtime_bundle(&parse_config_json(raw));
        assert!(!cfg.is_llm_streaming());
    }

    #[test]
    fn context_engine_config_is_optional_and_lenient() {
        // Absent → None (the agent builds its own default engine).
        let (_, ce) = runtime_bundle(&parse_config_json(r#"{"system_prompt":"x"}"#));
        assert!(ce.is_none());
        // Present but not deserializable → None, never a panic.
        let (_, ce) = runtime_bundle(&parse_config_json(r#"{"context_engine_config": 5}"#));
        assert!(ce.is_none());
    }

    #[test]
    fn bad_background_completion_policy_is_dropped() {
        // Present-but-invalid keeps the builder default (jni logs + defaults).
        let raw = r#"{"background_completion_policy": 5}"#;
        let (cfg, _) = runtime_bundle(&parse_config_json(raw));
        // Still a usable config — the point is that it did not panic.
        assert_eq!(cfg.system_prompt(), "");
    }

    #[test]
    fn card_json_has_three_keys() {
        let card = AgentCard::new("d1", "DuplexAgent", "a duplex agent");
        let json = card_json_of(&card);
        assert_eq!(json["id"], "d1");
        assert_eq!(json["name"], "DuplexAgent");
        assert_eq!(json["description"], "a duplex agent");
        assert_eq!(json.as_object().unwrap().len(), 3);
    }

    #[test]
    fn forward_event_json_rejects_nulls_and_scalars() {
        assert!(forward_event_json("null").is_none());
        assert!(forward_event_json("42").is_none());
        assert!(forward_event_json(r#""text""#).is_none());
        assert!(forward_event_json("not json").is_none());
        // An object is forwarded as-is.
        let v = forward_event_json(r#"{"output":"hi"}"#).expect("object is forwarded");
        assert_eq!(v["output"], "hi");
    }

    #[test]
    fn terminal_payloads_are_the_documented_shapes() {
        // Success: the bare empty object (spec §6.3).
        assert_eq!(end_payload(), "{}");
        // Failure: the §4.3 boundary-error shape, so ArkTS's §4.4 dispatch
        // reads it with no second convention.
        let err: Value = serde_json::from_str(&error_payload(ERR_DUPLEX_STREAM, "boom"))
            .expect("terminal error payload is JSON");
        assert_eq!(err["code"], ERR_DUPLEX_STREAM);
        assert_eq!(err["message"], "boom");
        assert_eq!(err["result_type"], "error");
        assert!(err.get("status").is_none());
    }

    #[test]
    fn agent_ids_reads_the_core_registry() {
        // Nothing registers a duplex agent on a host build (construction is
        // async and needs a card + runtime config — the core registry test
        // notes the same), so the lookup contract is what can be pinned here.
        assert!(!agent_ids().contains(&"no-such-duplex-agent".to_string()));
    }

    #[test]
    fn clear_state_is_idempotent_on_an_empty_registry() {
        // Env teardown must not fail on a process that never created one.
        assert_eq!(clear_duplex_agent_state(), 0);
        assert_eq!(clear_duplex_agent_state(), 0);
        // The live-push slot is a core global: after clearing there is none.
        assert!(!remote_a2a_stream_bridge::has_emitter());
    }
}
