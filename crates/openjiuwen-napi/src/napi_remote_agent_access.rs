//! `remote_agent_access` NAPI surface (B11): the host-side remote agent handle.
//!
//! `remote_agent_access` is the layer-1 **bypass port** (spec §2 规则二) that
//! wraps a remote agent reachable over A2A / MQ. Its only real constructible
//! type is [`StreamingRemoteAgent`], which drives an A2A endpoint through a
//! per-invoke transport provider. jni exposes exactly six natives over it
//! (`crates/openjiuwen-jni/src/jni_streaming_remote_agent.rs`); this file is the
//! napi mirror of those six, so the two bindings stay in capability lockstep
//! (spec §10).
//!
//! # Faces (6)
//!
//! * `remoteAgentAccessCreate(agentId, streamingEnabled, clientConfigJson,
//!   baseUrl?) -> handle(number)` — build a `StreamingRemoteAgent` over a
//!   `RemoteClientConfig` JSON (an `A2aRemoteClient`), register it in core's
//!   remote-agent registry, return a handle. `0` on failure.
//! * `remoteAgentAccessInvoke(handle, inputsJson, timeoutSeconds) -> JSON` —
//!   `{"result_type":"ok","data":{...}}` or core's `BaseError::to_dict()`.
//! * `remoteAgentAccessInvokeStreaming(handle, inputsJson, onFrame) -> JSON` —
//!   **form A** (spawn + immediate `{"result_type":"started"}` ack). Each
//!   `RemoteStreamFrame` arrives via `onFrame(frameJson)`; a terminal
//!   `{"result_type":"stream_end","data":<envelope>}` frame closes the stream.
//! * `remoteAgentAccessCancel(handle, taskId) -> number(1/0)`.
//! * `remoteAgentAccessStop(handle) -> void`.
//! * `remoteAgentAccessDestroy(handle) -> void` (also unregisters from core).
//!
//! # Divergence from jni (recorded in 规范 §11)
//!
//! jni's `nativeCreate` takes a **Java** `A2ARemoteClient` and builds a
//! transport provider that calls `resolveEndpointPair()` back into Java **on the
//! calling thread**. NAPI has no per-thread host attach and no synchronous
//! host-callback channel, so this surface takes the **resolved endpoint as
//! data**: the host passes a `RemoteClientConfig` JSON (its `url`, auth headers,
//! TLS, card) plus an optional `baseUrl`, and the provider napi builds is a pure
//! Rust closure over that config — no host callback. Everything else (invoke /
//! stream / cancel / stop / destroy) maps one-to-one.
//!
//! # Deliberately **not** exposed (recorded in 规范 §11)
//!
//! * `register_remote_agent` / `get_remote_agent` — the registry is written by
//!   `remoteAgentAccessCreate` and read by core's direct-dispatch path; a host
//!   addresses agents by handle, not by registry key.
//! * `set_final_output_flush_hook` — takes an `Arc<dyn Fn…>`; in practice the
//!   host never calls it (`duplexagent::remote_a2a_stream_bridge` installs it
//!   internally, driven by the existing `duplexAgent*` stream faces).
//! * `RemoteClientFactory` / `RemoteClientProvider` — the only write path
//!   (`register`) takes `Arc<dyn RemoteClientProvider>`, so the read-only
//!   `has_provider` has no host-drivable purpose; the provider set is fixed to
//!   `a2a` / `mq` internally.
//! * `A2aRemoteClient` / `MqRemoteClient` direct construction — subsumed by
//!   `remoteAgentAccessCreate`'s config-driven provider.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openjiuwen_core::common::exception::BaseError;
// `get_remote_agent` / `unregister_remote_agent` / `RemoteStreamFrame` are
// consumed only by the ohos-gated surface and the tests.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::remote_agent_access::{
    get_remote_agent, register_remote_agent, unregister_remote_agent, A2aCapableRemoteAgent,
    A2aRemoteClient, A2aTransportProvider, RemoteClientConfig, RemoteStreamFrame, ResolvedTransport,
    StreamingRemoteAgent,
};

// ============================================================
// Registry + pure helpers (host-testable — no NAPI FFI)
// ============================================================

lazy_static::lazy_static! {
    /// Live remote-agent handles (the `number` from `remoteAgentAccessCreate`).
    /// Holds `Arc<dyn A2aCapableRemoteAgent>` so both the a2a client and any
    /// future transport share one table (mirrors jni's opaque `Box<Arc<…>>`).
    static ref REMOTE_AGENT_REGISTRY: Arc<Mutex<HashMap<u64, Arc<dyn A2aCapableRemoteAgent>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

static NEXT_REMOTE_AGENT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Build the per-invoke transport provider over a **static** config (no host
/// callback — see the module divergence note). Each invoke resolves to a fresh
/// [`A2aRemoteClient`] built from the config captured here.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn build_transport_provider(
    cfg: RemoteClientConfig,
    base_url: Option<String>,
) -> A2aTransportProvider {
    Arc::new(move || {
        let client = A2aRemoteClient::new(cfg.clone())?;
        let client = match &base_url {
            Some(b) => client.with_base_url(b.clone()),
            None => client,
        };
        Ok(Some(ResolvedTransport {
            client: Arc::new(client),
            base_url: base_url.clone(),
        }))
    })
}

/// Build + register a `StreamingRemoteAgent` over the given config. Mirrors
/// jni's `nativeCreate` step 5 (register into core's registry so the direct-
/// dispatch path can look it up).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn build_remote_agent(
    agent_id: &str,
    streaming_enabled: bool,
    cfg: RemoteClientConfig,
    base_url: Option<String>,
) -> Arc<dyn A2aCapableRemoteAgent> {
    let provider = build_transport_provider(cfg, base_url);
    let agent: Arc<dyn A2aCapableRemoteAgent> = Arc::new(
        StreamingRemoteAgent::new_with_transport_provider(
            agent_id.to_string(),
            streaming_enabled,
            provider,
        ),
    );
    register_remote_agent(agent_id, agent.clone());
    agent
}

/// Insert an agent, return its handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn remote_agent_store(a: Arc<dyn A2aCapableRemoteAgent>) -> u64 {
    let h = NEXT_REMOTE_AGENT_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    REMOTE_AGENT_REGISTRY.lock().unwrap().insert(h, a);
    h
}

/// Fetch an agent by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn remote_agent_get(h: u64) -> Option<Arc<dyn A2aCapableRemoteAgent>> {
    REMOTE_AGENT_REGISTRY.lock().unwrap().get(&h).cloned()
}

/// Remove an agent by handle. Returns true if an entry existed. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn remote_agent_remove(h: u64) -> bool {
    REMOTE_AGENT_REGISTRY.lock().unwrap().remove(&h).is_some()
}

/// Clear the registry (env-teardown cleanup hook, spec §8.3). Dropping each
/// `Arc<dyn A2aCapableRemoteAgent>` releases the agent + its client. All sync
/// drops — no `block_on` here. Returns the count cleared. Idempotent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn clear_remote_agent_registry() -> usize {
    let mut g = REMOTE_AGENT_REGISTRY.lock().unwrap();
    let n = g.len();
    g.clear();
    n
}

/// Boundary-error JSON for the remote faces (`ERR_REMOTE_AGENT_HANDLE`,
/// segment `121200`–`121299`, spec §7.3).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn remote_err_json(msg: &str, code: i32) -> String {
    let error = serde_json::json!({
        "code": code,
        "message": msg,
        "result_type": "error",
    });
    serde_json::to_string(&error)
        .unwrap_or_else(|_| format!(r#"{{"code":{code},"message":"","result_type":"error"}}"#))
}

/// Serialize an `invoke` / `invoke_streaming` result into the boundary
/// envelope: `{"result_type":"ok","data":{...}}` on success, or
/// `{"result_type":"error", "code", "status", "message"}` on failure. The
/// `result_type` key is load-bearing (the ArkTS client dispatches on it); core's
/// `BaseError::to_dict()` supplies `code`/`status`/`message`, and we add the
/// `result_type` tag on top (mirrors jni's `nativeInvoke` error envelope).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn invoke_result_json(res: Result<HashMap<String, serde_json::Value>, BaseError>) -> String {
    match res {
        Ok(map) => serde_json::to_string(&serde_json::json!({
            "result_type": "ok",
            "data": map,
        }))
        .unwrap_or_else(|_| r#"{"result_type":"ok","data":{}}"#.to_string()),
        Err(e) => {
            let mut dict = e.to_dict();
            dict["result_type"] = serde_json::json!("error");
            serde_json::to_string(&dict).unwrap_or_else(|_| "{}".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::common::exception::{build_error, StatusCode};

    fn cfg_with_url(url: &str) -> RemoteClientConfig {
        let mut c = RemoteClientConfig::default();
        c.url = url.to_string();
        c
    }

    #[test]
    fn provider_builds_a_client_over_static_config() {
        let provider = build_transport_provider(cfg_with_url("http://example/a2a"), Some("http://base".into()));
        let t = provider().expect("provider ok").expect("some transport");
        assert_eq!(t.base_url.as_deref(), Some("http://base"));
        // No base_url → None (the client still builds).
        let provider2 = build_transport_provider(cfg_with_url("http://example/a2a"), None);
        assert!(provider2().unwrap().unwrap().base_url.is_none());
    }

    #[test]
    fn provider_errors_on_empty_url() {
        // `A2aRemoteClient::new` rejects an empty url — the provider propagates.
        let provider = build_transport_provider(cfg_with_url(""), None);
        assert!(provider().is_err());
    }

    #[test]
    fn invoke_result_json_shapes() {
        let mut m = HashMap::new();
        m.insert("output".to_string(), serde_json::json!("hi"));
        let ok = invoke_result_json(Ok(m));
        let v: serde_json::Value = serde_json::from_str(&ok).unwrap();
        assert_eq!(v["result_type"], "ok");
        assert_eq!(v["data"]["output"], "hi");

        let err = invoke_result_json(Err(build_error(StatusCode::RemoteAgentExecutionError, "boom")));
        let ev: serde_json::Value = serde_json::from_str(&err).unwrap();
        assert_eq!(ev["result_type"], "error");
        assert!(ev["message"].is_string());
    }

    #[test]
    fn remote_err_json_has_three_keys() {
        let s = remote_err_json("nope", crate::napi_error_codes::ERR_REMOTE_AGENT_HANDLE);
        let v: serde_json::Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["code"], crate::napi_error_codes::ERR_REMOTE_AGENT_HANDLE);
        assert_eq!(v["result_type"], "error");
        assert_eq!(v.as_object().unwrap().len(), 3);
    }

    /// Build + register + registry round-trip in a single test (core's
    /// remote-agent registry and ours are both global — avoid parallel races).
    #[test]
    fn build_register_and_registry_roundtrip() {
        let agent = build_remote_agent("t11", true, cfg_with_url("http://example/a2a"), None);
        assert_eq!(agent.agent_id(), "t11");
        assert!(agent.is_streaming_enabled());
        // core registry mirror populated by build_remote_agent.
        assert!(get_remote_agent("t11").is_some());

        let h = remote_agent_store(agent);
        assert!(remote_agent_get(h).is_some());
        assert!(remote_agent_remove(h));
        assert!(remote_agent_get(h).is_none());

        unregister_remote_agent("t11");
        assert!(get_remote_agent("t11").is_none());

        let (cleared, _) = (clear_remote_agent_registry(), ());
        let _ = cleared; // count is 0 here (we removed our entry); just prove no panic.
    }
}

// ============================================================
// OHOS-gated FFI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_remote_agent_access_surface {
#![allow(dead_code)]

use super::*;

use std::os::raw::{c_char, c_void};

use crate::napi_error_codes::ERR_REMOTE_AGENT_HANDLE;
use crate::{
    napi_callback_info, napi_create_int64, napi_create_threadsafe_function, napi_env,
    napi_get_cb_info, napi_get_value_bool, napi_get_value_double, napi_get_value_int64, napi_status,
    napi_threadsafe_function_call_mode, napi_threadsafe_function_release_mode, napi_value,
    NapiThreadsafeFunction, NAPI_AUTO_LENGTH,
};
use crate::napi_helpers::{extract_optional_string, extract_string, new_string};
use crate::TOKIO_RUNTIME;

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

unsafe fn undefined(env: napi_env) -> napi_value {
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

unsafe fn get_u64(env: napi_env, v: napi_value) -> u64 {
    let mut out: i64 = 0;
    if napi_get_value_int64(env, v, &mut out) != napi_status::ok {
        return 0;
    }
    out as u64
}

unsafe fn get_bool(env: napi_env, v: napi_value) -> bool {
    let mut b = false;
    if napi_get_value_bool(env, v, &mut b) != napi_status::ok {
        return false;
    }
    b
}

unsafe fn get_f64(env: napi_env, v: napi_value) -> f64 {
    let mut out: f64 = 0.0;
    if napi_get_value_double(env, v, &mut out) != napi_status::ok {
        return 0.0;
    }
    out
}

/// Parse an `inputsJson` arg into the `HashMap` core's `invoke` expects.
/// `None` when the arg is not a JSON object.
fn parse_inputs(json: &str) -> Option<HashMap<String, serde_json::Value>> {
    match serde_json::from_str::<serde_json::Value>(json) {
        Ok(serde_json::Value::Object(m)) => Some(m.into_iter().collect()),
        _ => None,
    }
}

// ---- tsfn push plumbing (frame stream) ----

struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}

/// Enqueue one boundary string on the tsfn without blocking the tokio worker:
/// nonblocking call, retry on `queue_full`. The heap box is freed by
/// `frame_js_cb` after a successful enqueue (single owner).
async fn enqueue_string(tsfn: &NapiThreadsafeFunction, s: String) {
    let tsfn_raw = SendPtr(tsfn.0 as *mut c_void);
    let payload = SendPtr(Box::into_raw(Box::new(s)) as *mut c_void);
    loop {
        let st = unsafe {
            crate::napi_call_threadsafe_function(
                tsfn_raw.0 as crate::napi_threadsafe_function,
                payload.0,
                napi_threadsafe_function_call_mode::nonblocking,
            )
        };
        if st == napi_status::ok {
            return;
        }
        tokio::task::yield_now().await;
    }
}

/// The tsfn `call_js_cb`: rebuilds the heap `String` frame, calls ArkTS
/// `onFrame(frameJson)`, then frees the box.
unsafe extern "C" fn frame_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let s = Box::from_raw(data as *mut String);
    let arg = new_string(env, &s);
    let mut global: napi_value = std::ptr::null_mut();
    let mut result: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
    let argv = [arg];
    let _ = crate::napi_call_function(env, global, js_callback, argv.len(), argv.as_ptr(), &mut result);
}

/// `remoteAgentAccessCreate(agentId, streamingEnabled, clientConfigJson,
/// baseUrl?) -> handle(number)` (`0` on failure).
pub unsafe extern "C" fn remote_agent_access_create_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    let mut out: napi_value = std::ptr::null_mut();
    if argc < 3 {
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    }
    let agent_id = extract_string(env, argv[0]);
    let streaming_enabled = get_bool(env, argv[1]);
    let cfg_json = extract_string(env, argv[2]);
    let base_url = if argc >= 4 {
        extract_optional_string(env, argv[3])
    } else {
        None
    };
    let cfg: RemoteClientConfig = match serde_json::from_str(&cfg_json) {
        Ok(c) => c,
        Err(e) => {
            log::error!("remoteAgentAccessCreate: parse clientConfigJson failed: {e}");
            let _ = napi_create_int64(env, 0, &mut out);
            return out;
        }
    };
    // Fail fast on an unusable config (empty url) rather than deferring to the
    // first invoke — the host supplied the endpoint as data, so we can check it.
    if let Err(e) = A2aRemoteClient::new(cfg.clone()) {
        log::error!("remoteAgentAccessCreate: invalid client config: {}", e.message());
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    }
    let agent = build_remote_agent(&agent_id, streaming_enabled, cfg, base_url);
    let h = remote_agent_store(agent) as i64;
    let _ = napi_create_int64(env, h, &mut out);
    out
}

/// `remoteAgentAccessInvoke(handle, inputsJson, timeoutSeconds) -> JSON`.
pub unsafe extern "C" fn remote_agent_access_invoke_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &remote_err_json("remoteAgentAccessInvoke: missing args", ERR_REMOTE_AGENT_HANDLE));
    }
    let h = get_u64(env, argv[0]);
    let inputs_json = extract_string(env, argv[1]);
    let timeout = if argc >= 3 { get_f64(env, argv[2]) } else { 0.0 };
    let Some(agent) = remote_agent_get(h) else {
        return new_string(env, &remote_err_json("remote agent handle not found", ERR_REMOTE_AGENT_HANDLE));
    };
    let Some(inputs) = parse_inputs(&inputs_json) else {
        return new_string(env, &remote_err_json("inputsJson must be a JSON object", ERR_REMOTE_AGENT_HANDLE));
    };
    let res = TOKIO_RUNTIME.block_on(async move { agent.invoke(inputs, timeout).await });
    new_string(env, &invoke_result_json(res))
}

/// `remoteAgentAccessInvokeStreaming(handle, inputsJson, onFrame) -> JSON`
/// (form A: `{"result_type":"started"}` immediately; frames via `onFrame`).
pub unsafe extern "C" fn remote_agent_access_invoke_streaming_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return new_string(
            env,
            &remote_err_json(
                "remoteAgentAccessInvokeStreaming requires (handle, inputsJson, onFrame)",
                ERR_REMOTE_AGENT_HANDLE,
            ),
        );
    }
    let h = get_u64(env, argv[0]);
    let inputs_json = extract_string(env, argv[1]);
    let on_frame = argv[2];
    let Some(agent) = remote_agent_get(h) else {
        return new_string(env, &remote_err_json("remote agent handle not found", ERR_REMOTE_AGENT_HANDLE));
    };
    let Some(inputs) = parse_inputs(&inputs_json) else {
        return new_string(env, &remote_err_json("inputsJson must be a JSON object", ERR_REMOTE_AGENT_HANDLE));
    };

    // Create the tsfn wrapping ArkTS `onFrame` (initial_thread_count = 1: the
    // single forwarder worker below releases it on completion).
    let mut tsfn_raw: crate::napi_threadsafe_function = std::ptr::null_mut();
    let mut async_resource_name: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_string_utf8(
        env,
        b"openjiuwen_remote_agent_stream\0".as_ptr() as *const c_char,
        NAPI_AUTO_LENGTH,
        &mut async_resource_name,
    );
    let create_st = napi_create_threadsafe_function(
        env,
        on_frame,
        std::ptr::null_mut(),
        async_resource_name,
        0, // max_queue_size (unlimited)
        1, // initial_thread_count
        std::ptr::null_mut(),
        None,
        std::ptr::null_mut(),
        frame_js_cb,
        &mut tsfn_raw,
    );
    if create_st != napi_status::ok {
        return new_string(env, &remote_err_json("failed to create thread-safe function", ERR_REMOTE_AGENT_HANDLE));
    }
    let tsfn = NapiThreadsafeFunction(tsfn_raw);

    TOKIO_RUNTIME.spawn(async move {
        use futures::StreamExt;
        let (tx, mut rx) = futures::channel::mpsc::channel::<RemoteStreamFrame>(64);
        let (res_tx, res_rx) = tokio::sync::oneshot::channel::<String>();

        // Forwarder: drain frames → onFrame; then push the terminal frame and
        // release the tsfn. It owns the tsfn (moved in) for the stream's life.
        let forward = tokio::spawn(async move {
            while let Some(frame) = rx.next().await {
                let s = serde_json::to_string(&frame).unwrap_or_else(|_| "{}".to_string());
                enqueue_string(&tsfn, s).await;
            }
            // rx closed → invoke_streaming returned; the result envelope follows.
            let envelope = res_rx.await.unwrap_or_else(|_| "{}".to_string());
            let data = serde_json::from_str::<serde_json::Value>(&envelope)
                .unwrap_or(serde_json::Value::Null);
            let terminal = serde_json::json!({ "result_type": "stream_end", "data": data });
            enqueue_string(&tsfn, serde_json::to_string(&terminal).unwrap_or_else(|_| "{}".to_string())).await;
            unsafe {
                let _ = crate::napi_release_threadsafe_function(
                    tsfn.0,
                    napi_threadsafe_function_release_mode::release,
                );
            }
        });

        let res = agent.invoke_streaming(inputs, tx).await;
        let _ = res_tx.send(invoke_result_json(res));
        let _ = forward.await;
    });

    new_string(env, r#"{"result_type":"started"}"#)
}

/// `remoteAgentAccessCancel(handle, taskId) -> number(1/0)`.
pub unsafe extern "C" fn remote_agent_access_cancel_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    let mut out: napi_value = std::ptr::null_mut();
    if argc < 2 {
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    }
    let h = get_u64(env, argv[0]);
    let task_id = extract_string(env, argv[1]);
    let Some(agent) = remote_agent_get(h) else {
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    };
    let res = TOKIO_RUNTIME.block_on(async move { agent.cancel_remote_task(&task_id).await });
    let ok = matches!(res, Ok(true));
    let _ = napi_create_int64(env, if ok { 1 } else { 0 }, &mut out);
    out
}

/// `remoteAgentAccessStop(handle) -> void`.
pub unsafe extern "C" fn remote_agent_access_stop_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        if let Some(agent) = remote_agent_get(get_u64(env, argv[0])) {
            let _ = TOKIO_RUNTIME.block_on(async move { agent.stop().await });
        }
    }
    undefined(env)
}

/// `remoteAgentAccessDestroy(handle) -> void` (also unregisters from core).
pub unsafe extern "C" fn remote_agent_access_destroy_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let h = get_u64(env, argv[0]);
        if let Some(agent) = remote_agent_get(h) {
            let id = agent.agent_id().to_string();
            let _ = remote_agent_remove(h);
            unregister_remote_agent(&id);
            let _ = agent; // drop the Arc here
        }
    }
    undefined(env)
}
} // end mod napi_remote_agent_access_surface (ohos-gated)

/// Build the `remoteAgentAccess` property descriptors so `module_init` can
/// register them. Only meaningful under OHOS.
#[cfg(target_env = "ohos")]
pub fn remote_agent_access_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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
        method!(
            "remoteAgentAccessCreate",
            napi_remote_agent_access_surface::remote_agent_access_create_cb
        ),
        method!(
            "remoteAgentAccessInvoke",
            napi_remote_agent_access_surface::remote_agent_access_invoke_cb
        ),
        method!(
            "remoteAgentAccessInvokeStreaming",
            napi_remote_agent_access_surface::remote_agent_access_invoke_streaming_cb
        ),
        method!(
            "remoteAgentAccessCancel",
            napi_remote_agent_access_surface::remote_agent_access_cancel_cb
        ),
        method!(
            "remoteAgentAccessStop",
            napi_remote_agent_access_surface::remote_agent_access_stop_cb
        ),
        method!(
            "remoteAgentAccessDestroy",
            napi_remote_agent_access_surface::remote_agent_access_destroy_cb
        ),
    ]
}
