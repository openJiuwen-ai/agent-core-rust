//! Callback tool (M3): a Rust [`Tool`] whose execution calls back into an
//! ArkTS function as the "host" of the tool logic, then returns the result.
//!
//! Mirrors `crates/openjiuwen-jni/src/jni_callback_tool.rs`, but translated
//! from the JNI attach model to the NAPI thread-safe-function model. This is
//! the same reverse-wait (Rust waits for ArkTS) that the stream path uses in
//! the forward direction.
//!
//! # Return contract
//!
//! The ArkTS callback may return either:
//! - a **JSON string** (the original contract), consumed synchronously, or
//! - a **`Promise<string>`** — native `then(onFulfilled, onRejected)` handlers
//!   are attached and the awaiting `invoke` resolves when the promise settles.
//!
//! A promise only settles once the ArkTS event loop turns, so the D5 constraint
//! below still applies: this works on the asynchronous `stream` path, not on
//! the synchronous `invoke` path (where the main thread sits in `block_on`).
//!
//! # Why tsfn + oneshot (and what that means for the caller)
//!
//! JNI lets a worker thread `attach` to the JVM and synchronously call the
//! Java callback — Java code runs on that attached thread, so the JVM main
//! thread does not need to be idle for the callback to execute. NAPI has no
//! attach: to call the ArkTS function, native code must enqueue it on a
//! `napi_threadsafe_function`, whose `call_js_cb` runs **only on the ArkTS
//! main thread when it is idle**. So [`NapiCallbackTool::invoke`]:
//!
//! 1. enqueues its `inputs` + a `oneshot::Sender` on the tsfn,
//! 2. `await`s the oneshot receiver,
//! 3. on the main thread, `call_js_cb` invokes ArkTS `callback(inputsJson)`
//!    and sends the parsed result back through the oneshot,
//! 4. the awaiting `invoke` future resolves.
//!
//! The `await` in step 2 yields the current tokio worker (it does NOT pin it)
//! and relies on the ArkTS main thread being idle. **Deadlock constraint
//! (D5):** the main thread must not be blocked on the same agent when a tool
//! invoke is in flight. In the synchronous `invoke`/`configure` path the main
//! thread sits in `block_on` for the whole ReAct loop — so a callback tool in
//! that path would deadlock (tsfn callback can't run). Callback tools are for
//! the asynchronous `stream` path, where `stream` returns immediately and the
//! main thread is free to run `call_js_cb`. The same applies to the jni crate's
//! `spawn_blocking` reasoning (`jni_callback_tool.rs:74-80`), but more
//! strictly: NAPI has no non-main-thread callback path at all.

// `async_trait`/`Arc`/`StatusCode`/`build_error`/`Tool` are consumed only by
// the ohos-gated `napi_callback_tool_surface` (the `Tool` impl for
// `NapiCallbackTool`); the host build compiles that module out, so conditional
// allow. `BaseError` is used unconditionally (`ToolInvokePayload.tx`) and
// `ToolCard` unconditionally (`parse_callback_tool_card` return type).
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use async_trait::async_trait;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use std::sync::Arc;

use openjiuwen_core::common::exception::BaseError;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::common::exception::{StatusCode, build_error};
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::tools::Tool;
use openjiuwen_core::tools::ToolCard;

// ============================================================
// Pure-logic / host-testable pieces (no NAPI FFI)
// ============================================================

/// The payload handed to the tsfn `call_js_cb` for one `invoke`. The sender
/// carries the result back to the awaiting `invoke` future; the `inputs_json`
/// is the argument passed to the ArkTS callback. Heap-boxed and freed by
/// `call_js_cb` (single owner on the main thread).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) struct ToolInvokePayload {
    pub inputs_json: String,
    pub tx: tokio::sync::oneshot::Sender<Result<serde_json::Value, BaseError>>,
}

/// Parse a tool-call JSON string into a `ToolCard` (shared shape with M2's
/// `napi_react_agent::parse_tool_card` — factored here so `addCallbackTool` and
/// `addTool` build cards identically). Field defaults mirror jni
/// `napi_react_agent.rs:449-456`: `name`→"", `id`→defaults to `name`,
/// `description`→"", `input_params`→`{}`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_callback_tool_card(tc_str: &str) -> ToolCard {
    let tc_value: serde_json::Value = serde_json::from_str(tc_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let tool_name = tc_value
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or("");
    let tool_id = tc_value
        .get("id")
        .and_then(|i| i.as_str())
        .unwrap_or(tool_name);
    let tool_desc = tc_value
        .get("description")
        .and_then(|d| d.as_str())
        .unwrap_or("");
    let params = tc_value
        .get("input_params")
        .cloned()
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let timeout_ms = tc_value.get("timeout_ms").and_then(|v| v.as_u64());
    let card = ToolCard::new(tool_id, tool_name, tool_desc).with_params(params);
    match timeout_ms {
        Some(ms) => card.with_timeout_ms(ms),
        None => card,
    }
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
pub(crate) mod napi_callback_tool_surface {
#![allow(dead_code)]

use super::*;
use crate::{
    napi_call_function, napi_call_threadsafe_function, napi_create_function,
    napi_create_threadsafe_function, napi_create_string_utf8, napi_get_cb_info,
    napi_get_global, napi_get_named_property, napi_get_undefined, napi_is_promise,
    napi_status, napi_threadsafe_function_call_mode, napi_value, napi_env, c_void,
    napi_release_threadsafe_function, napi_threadsafe_function_release_mode, napi_callback_info,
    NapiThreadsafeFunction, NAPI_AUTO_LENGTH,
};
use std::os::raw::c_char;

use crate::napi_helpers::{extract_string, napi_error_json, new_string};
use crate::napi_registry_react::get_react_agent;
// `ability_manager_mut` comes from the `BaseAgent` trait — must be in scope.
use openjiuwen_core::agents::BaseAgent;

/// `addCallbackTool(agentId, toolCardJson, arkTsCallback) -> "added_callback_{name}"`.
///
/// Wraps the ArkTS `arkTsCallback` function as a Rust [`Tool`] via
/// [`NapiCallbackTool`] and registers it on the agent's ability manager, so
/// the ReAct loop can call it (the tool's logic executes IN ArkTS). Mirrors
/// jni `native_add_callback_tool` (`react_agent.rs:434-476`).
///
/// Args: agentId, toolCardJson (the `{name,id?,description?,input_params?}`
/// JSON), and the ArkTS callback function (which the Rust side invokes as
/// `callback(inputsJson)` and awaits the result of).
///
/// Returns `"added_callback_{name}"`; on agent-not-found returns the standard
/// error JSON. Uses a long-lived tsfn.
pub unsafe extern "C" fn add_callback_tool_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let mut argc: usize = argv.len();
    let st = crate::napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if st != napi_status::ok || argc < 3 {
        return napi_error_json(
            env,
            "addCallbackTool requires (agentId, toolCardJson, callback)",
            120100,
        );
    }

    let agent_id = extract_string(env, argv[0]);
    let tc_str = extract_string(env, argv[1]);
    let callback = argv[2];

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            120100,
        );
    }
    let agent_arc = agent_arc.unwrap();

    let card = parse_callback_tool_card(&tc_str);
    let tool_name = card.name().to_string();

    // Create the long-lived tsfn wrapping the ArkTS callback.
    let Some(tsfn) = create_tsfn(env, callback) else {
        return napi_error_json(env, "Failed to create thread-safe function", 120100);
    };

    let cb_tool = NapiCallbackTool::new(card, tsfn);
    let mut agent = agent_arc.blocking_lock();
    agent.ability_manager_mut().add_tool(Arc::new(cb_tool));

    new_string(env, &format!("added_callback_{}", tool_name))
}

/// The tsfn `call_js_cb`: runs on the ArkTS main thread. Rebuilds the
/// `ToolInvokePayload` from `data`, calls ArkTS `callback(inputsJson)`, and
/// resolves the oneshot with the result. Frees the box (single owner).
///
/// The callback may return either a JSON string (the original contract) or a
/// `Promise<string>`. A promise is settled asynchronously: native handlers are
/// attached via `promise.then(...)` and the oneshot resolves when it settles,
/// so a long-running ArkTS callback does not need the Rust side to block.
unsafe extern "C" fn tool_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let ToolInvokePayload { inputs_json, tx } =
        *Box::from_raw(data as *mut ToolInvokePayload);

    // Build the inputs string arg.
    let inputs_val = make_string(env, &inputs_json);

    // Call ArkTS `callback(inputsJson)`. `recv` = global object.
    let mut global: napi_value = std::ptr::null_mut();
    let mut result: napi_value = std::ptr::null_mut();
    let _ = napi_get_global(env, &mut global);
    let argv = [inputs_val];
    let call_st = napi_call_function(env, global, js_callback, argv.len(), argv.as_ptr(), &mut result);

    if call_st != napi_status::ok || result.is_null() {
        let _ = tx.send(Ok(serde_json::Value::Null));
        return;
    }

    // Promise-returning callback: resolve the oneshot when it settles.
    let mut is_promise = false;
    if napi_is_promise(env, result, &mut is_promise) == napi_status::ok && is_promise {
        attach_promise_handlers(env, result, tx);
        return;
    }

    // Plain string-returning callback (the original contract).
    let result_str = crate::napi_helpers::extract_string(env, result);
    let result_value = serde_json::from_str(&result_str).unwrap_or(serde_json::Value::Null);
    let _ = tx.send(Ok(result_value));
}

/// Heap payload shared by the two Promise settlement handlers. A Promise
/// settles exactly once, so exactly one handler runs and reclaims this box.
struct PromiseCompletion {
    tx: tokio::sync::oneshot::Sender<Result<serde_json::Value, BaseError>>,
}

/// Attach native `then(onFulfilled, onRejected)` handlers to `promise`.
///
/// If attaching fails, the box is still ours: reclaim it and resolve the
/// sender with an error, so the awaiting `invoke` never hangs.
unsafe fn attach_promise_handlers(
    env: napi_env,
    promise: napi_value,
    tx: tokio::sync::oneshot::Sender<Result<serde_json::Value, BaseError>>,
) {
    let completion = Box::into_raw(Box::new(PromiseCompletion { tx }));

    let mut on_ok: napi_value = std::ptr::null_mut();
    let mut on_err: napi_value = std::ptr::null_mut();
    let created_ok = napi_create_function(
        env,
        b"openjiuwenOnFulfilled\0".as_ptr() as *const c_char,
        NAPI_AUTO_LENGTH,
        promise_on_fulfilled,
        completion as *mut c_void,
        &mut on_ok,
    );
    let created_err = napi_create_function(
        env,
        b"openjiuwenOnRejected\0".as_ptr() as *const c_char,
        NAPI_AUTO_LENGTH,
        promise_on_rejected,
        completion as *mut c_void,
        &mut on_err,
    );

    let mut then_fn: napi_value = std::ptr::null_mut();
    let got_then = napi_get_named_property(
        env,
        promise,
        b"then\0".as_ptr() as *const c_char,
        &mut then_fn,
    );

    let attached = created_ok == napi_status::ok
        && created_err == napi_status::ok
        && got_then == napi_status::ok
        && {
            let mut ignored: napi_value = std::ptr::null_mut();
            let args = [on_ok, on_err];
            napi_call_function(env, promise, then_fn, args.len(), args.as_ptr(), &mut ignored)
                == napi_status::ok
        };

    if !attached {
        // Neither handler can run; we still own the box.
        let recovered = Box::from_raw(completion);
        let _ = recovered.tx.send(Err(build_error(
            StatusCode::ToolExecutionError,
            "Callback tool: failed to attach promise handlers",
        )));
    }
}

/// `promise.then` onFulfilled: parse the resolved JSON string and resolve the
/// awaiting `invoke`. Reclaims the shared completion box.
unsafe extern "C" fn promise_on_fulfilled(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let (data, argv, argc) = read_callback_args(env, info, 1);
    if data.is_null() {
        return undefined_value(env);
    }
    let completion = Box::from_raw(data as *mut PromiseCompletion);
    let value = if argc >= 1 && !argv[0].is_null() {
        let resolved = crate::napi_helpers::extract_string(env, argv[0]);
        serde_json::from_str(&resolved).unwrap_or(serde_json::Value::Null)
    } else {
        serde_json::Value::Null
    };
    let _ = completion.tx.send(Ok(value));
    undefined_value(env)
}

/// `promise.then` onRejected: surface the rejection as a tool execution error
/// so the awaiting `invoke` fails instead of hanging.
unsafe extern "C" fn promise_on_rejected(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let (data, argv, argc) = read_callback_args(env, info, 1);
    if data.is_null() {
        return undefined_value(env);
    }
    let completion = Box::from_raw(data as *mut PromiseCompletion);
    let mut message = String::new();
    if argc >= 1 && !argv[0].is_null() {
        // A string rejection is used verbatim; an `Error` object is not a
        // string, so fall back to its `message` property.
        message = crate::napi_helpers::extract_string(env, argv[0]);
        if message.is_empty() {
            let mut message_val: napi_value = std::ptr::null_mut();
            let got_message = napi_get_named_property(
                env,
                argv[0],
                b"message\0".as_ptr() as *const c_char,
                &mut message_val,
            );
            if got_message == napi_status::ok && !message_val.is_null() {
                message = crate::napi_helpers::extract_string(env, message_val);
            }
        }
    }
    if message.is_empty() {
        message = "ArkTS callback promise rejected".to_string();
    }
    let _ = completion
        .tx
        .send(Err(build_error(StatusCode::ToolExecutionError, message)));
    undefined_value(env)
}

/// Read `(data, argv, argc)` out of a NAPI callback invocation.
unsafe fn read_callback_args(
    env: napi_env,
    info: napi_callback_info,
    max_args: usize,
) -> (*mut c_void, Vec<napi_value>, usize) {
    let mut data: *mut c_void = std::ptr::null_mut();
    let mut argv: Vec<napi_value> = vec![std::ptr::null_mut(); max_args];
    let mut argc: usize = max_args;
    let mut this_arg: napi_value = std::ptr::null_mut();
    let _ = napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        &mut this_arg,
        &mut data,
    );
    (data, argv, argc)
}

/// Return the JS `undefined` value (callback handlers must return something).
unsafe fn undefined_value(env: napi_env) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = napi_get_undefined(env, &mut out);
    out
}

/// Create a NAPI string value (thin wrapper — returns null on failure).
unsafe fn make_string(env: napi_env, s: &str) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let cstr = std::ffi::CString::new(s).unwrap_or_default();
    let _ = napi_create_string_utf8(env, cstr.as_ptr(), NAPI_AUTO_LENGTH, &mut out);
    out
}

/// Create the long-lived tsfn wrapping the ArkTS `callback` function. Called
/// from `addCallbackTool` (ArkTS thread). `initial_thread_count = 1` (the
/// single `init` reference for the tool's lifetime; released in `Drop`).
///
/// Returns the wrapped tsfn, or `None` on NAPI failure.
pub(crate) fn create_tsfn(env: napi_env, callback: napi_value) -> Option<NapiThreadsafeFunction> {
    let mut tsfn: crate::napi_threadsafe_function = std::ptr::null_mut();
    let mut async_resource_name: napi_value = std::ptr::null_mut();
    let _ = unsafe {
        napi_create_string_utf8(
            env,
            b"openjiuwen_callback_tool\0".as_ptr() as *const c_char,
            NAPI_AUTO_LENGTH,
            &mut async_resource_name,
        )
    };
    let st = unsafe {
        napi_create_threadsafe_function(
            env,
            callback,
            std::ptr::null_mut(),
            async_resource_name,
            0,      // max_queue_size (unlimited)
            1,      // initial_thread_count (this tool's lifetime)
            std::ptr::null_mut(),
            None,   // thread_finalize_cb
            std::ptr::null_mut(),
            tool_call_js_cb,
            &mut tsfn,
        )
    };
    if st == napi_status::ok {
        Some(NapiThreadsafeFunction(tsfn))
    } else {
        None
    }
}

/// `NapiCallbackTool` — wraps an ArkTS function as a Rust `Tool`. The ArkTS
/// function is the tool's executor; the Rust `invoke` forwards the inputs and
/// awaits the ArkTS result via the tsfn + oneshot round-trip.
///
/// `card` is the tool's identity, mirrored the same as the card the ArkTS
/// side declared (the agent's ability manager records the card for tool
/// discovery; the ArkTS fn is the runtime).
pub struct NapiCallbackTool {
    card: ToolCard,
    /// The long-lived tsfn wrapping the ArkTS callback function.
    tsfn: NapiThreadsafeFunction,
}

impl NapiCallbackTool {
    /// Create a new callback tool. `tsfn` must wrap the ArkTS `callback` fn
    /// (built via [`create_tsfn`]). `card` is the tool's declared card.
    pub fn new(card: ToolCard, tsfn: NapiThreadsafeFunction) -> Self {
        Self { card, tsfn }
    }
}

impl Drop for NapiCallbackTool {
    fn drop(&mut self) {
        // Release the tsfn's initial-thread reference. `release` mode drains
        // any queued calls then finalizes (abort would drop them mid-flight).
        // Called from whichever thread drops the tool — tsfn release is
        // thread-safe.
        let _ = unsafe {
            napi_release_threadsafe_function(
                self.tsfn.0,
                napi_threadsafe_function_release_mode::release,
            )
        };
    }
}

#[async_trait]
impl Tool for NapiCallbackTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        // Enqueue the call on the tsfn and wait for the main thread to invoke
        // ArkTS. `await` on the oneshot yields the current tokio worker (does
        // NOT pin it) — this is the reverse direction of the stream path.
        let inputs_json = serde_json::to_string(&inputs).unwrap_or_default();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let payload = ToolInvokePayload { inputs_json, tx };
        let raw = Box::into_raw(Box::new(payload));
        // The `Box::into_raw` pointer is the sole owner of the box and is safe
        // to move across threads (the box's content is Send); a `*mut c_void`
        // isn't, so wrap it in a Send newtype for the retry loop that awaits.
        // Same for the tsfn handle (a `napi_threadsafe_function` raw pointer),
        // held across the `yield_now` awaits below.
        let send_raw = SendPtr(raw as *mut c_void);
        let tsfn_raw = SendPtr(self.tsfn.0 as *mut c_void);

        // Nonblocking enqueue, retry on queue-full (same ownership discipline
        // as the stream path: the box is consumed only on a successful call).
        loop {
            let st = unsafe {
                napi_call_threadsafe_function(
                    tsfn_raw.0 as crate::napi_threadsafe_function,
                    send_raw.0,
                    napi_threadsafe_function_call_mode::nonblocking,
                )
            };
            if st == napi_status::ok {
                break;
            }
            // queue_full/closing — box still ours; yield and retry.
            tokio::task::yield_now().await;
        }

        rx.await.map_err(|_| {
            build_error(
                StatusCode::ToolExecutionError,
                "Callback tool: oneshot sender dropped before sending a result (tsfn closed?)",
            )
        })?
    }
}

/// A `Send` wrapper around a raw pointer that is the sole owner of a
/// `Box`ed `ToolInvokePayload` in-flight to the tsfn. The pointer is moved
/// into the tsfn machinery on a successful `napi_call_threadsafe_function`
/// (freed by `tool_call_js_cb`); until then it stays privately owned and may
/// cross an `.await` in the retry loop.
///
/// SAFETY: the wrapped pointer is either exclusively ours or already handed
/// to the tsfn (in which case it is no longer referenced here). Moving the
/// handle itself between threads is safe — it is just an address.
struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}
} // end mod napi_callback_tool_surface (ohos-gated)

/// Build the `napi_property_descriptor` for `addCallbackTool` so `module_init`
/// can register it alongside the M2/M3 methods. Only meaningful under OHOS.
#[cfg(target_env = "ohos")]
pub fn add_callback_tool_property_descriptor() -> crate::napi_property_descriptor {
    crate::napi_property_descriptor {
        // B01: `addCallbackTool` → `agentAddCallbackTool` (spec §3, `agent` 域).
        utf8name: b"agentAddCallbackTool\0".as_ptr() as *const std::os::raw::c_char,
        name: std::ptr::null_mut(),
        method: Some(napi_callback_tool_surface::add_callback_tool_cb),
        getter: None,
        setter: None,
        value: std::ptr::null_mut(),
        attributes: 0, // napi_default
        data: std::ptr::null_mut(),
    }
}

// ============================================================
// Host tests — pure logic only (card parsing, payload)
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_callback_tool_card_reads_all_fields() {
        let card = parse_callback_tool_card(
            r#"{"name":"askUser","id":"ask-user","description":"ask the user","input_params":{"q":{"type":"string"}}}"#,
        );
        assert_eq!(card.name(), "askUser");
        assert_eq!(card.id(), "ask-user");
        assert_eq!(card.description(), "ask the user");
        assert!(card.input_params.is_object());
    }

    #[test]
    fn parse_callback_tool_card_id_defaults_to_name() {
        let card = parse_callback_tool_card(r#"{"name":"confirm","description":"confirm"}"#);
        assert_eq!(card.name(), "confirm");
        assert_eq!(card.id(), "confirm");
    }

    #[test]
    fn parse_callback_tool_card_bad_json_uses_defaults() {
        let card = parse_callback_tool_card("not json");
        assert_eq!(card.name(), "");
        assert_eq!(card.id(), "");
        assert_eq!(card.description(), "");
    }
}
