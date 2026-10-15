//! MCP client NAPI surface (M4): bridge ArkTS to the Rust `McpClient`.
//!
//! Mirrors `crates/openjiuwen-jni/src/jni_mcp.rs`, translated from JNI to
//! NAPI. ArkTS calls `mcpCreate(configJson)` → handle (i64), then
//! `mcpConnect`/`mcpDisconnect`/`mcpListTools`/`mcpCallTool`/
//! `mcpSendCustomRequest`/`mcpDestroy` against the handle. All runtime
//! methods are async; we drive them on `crate::TOKIO_RUNTIME` and block the
//! calling thread for a synchronous return (ArkTS callers are synchronous).
//!
//! `mcpCreate` dispatches to `openjiuwen_core::tools::create_client`,
//! which picks `StdioMcpClient` or `StreamableHttpMcpClient` by `client_type`.
//! The registry holds `Arc<dyn McpClient>` so both transports share one
//! handle table. JSON is the boundary format (config in, tool-list / call-
//! result JSON out) — the same `helpers` JSON protocol as `napi_sysop`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

// `McpClient`/`McpServerConfig` are consumed only by the ohos-gated surface
// (create/connect/...); host build compiles them out, so conditional allow.
// `NO_TIMEOUT` is a const f32 used inside the ohos callbacks via cast; it's
// imported for parity with jni_mcp but not directly referenced (timeouts are
// read as i32 from ArkTS then cast to f32).
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::tools::{McpClient, McpServerConfig};
// `task_support_from_tool_map` 是 core **`tools-mcp` 刀**的门面项（`tools.rs:57`
// 随该刀 `#[cfg]`）——**NB7 把 `toolGetTaskSupport` 从底座文件 `napi_tools.rs`
// 移到本文件**，正是因为底座不该带 `tools-mcp`（否则每一档都要背 MCP 栈）。
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::tools::task_support_from_tool_map;
// `McpTool` is consumed only by the ohos-gated `mcp_attach_to_agent_cb` to
// wrap each listed MCP tool as a `Tool` and register it on the agent.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::tools::McpTool;
// `Tool` is needed for the `Arc<dyn Tool>` the agent's `add_tool` consumes.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::tools::{Tool};
// `BaseAgent` brings `ability_manager_mut()` into scope on the ReAct agent.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::BaseAgent;
// `ReActAgent` names the concrete agent type behind the registry's
// `Arc<tokio::sync::Mutex<ReActAgent>>` — needed by the async-attach helper's
// signature (the sync path resolves it via registry's return type only).
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::ReActAgent;

// ============================================================
// Registry (host-testable — no NAPI FFI)
// ============================================================

lazy_static::lazy_static! {
    /// MCP client registry. Keyed by handle (the i64 returned by `mcpCreate`).
    /// One entry per live client; `mcpDestroy` removes it. Holds
    /// `Arc<dyn McpClient>` so stdio + streamable_http transports share one
    /// table (mirrors `crates/openjiuwen-jni/src/jni_mcp.rs:33-36`).
    ///
    /// A std `Mutex` (not tokio) is correct here: the lock is held only to
    /// clone the inner `Arc` out, then dropped — it never crosses an `.await`.
    /// The cloned `Arc` is used standalone inside `block_on`, so there's no
    /// held-while-awaiting hazard (unlike the agent registries, whose inner
    /// lock IS held across `.await`).
    static ref MCP_REGISTRY: Arc<Mutex<HashMap<u64, Arc<dyn McpClient>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

/// Next-handle counter (host-testable — pure atomic).
static NEXT_MCP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Insert a client, return its handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn mcp_store(client: Arc<dyn McpClient>) -> u64 {
    let h = NEXT_MCP_ID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    MCP_REGISTRY.lock().unwrap().insert(h, client);
    h
}

/// Fetch a client `Arc` by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn mcp_get(h: u64) -> Option<Arc<dyn McpClient>> {
    MCP_REGISTRY.lock().unwrap().get(&h).cloned()
}

/// Remove a client by handle. Returns true if an entry existed. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn mcp_remove(h: u64) -> bool {
    MCP_REGISTRY.lock().unwrap().remove(&h).is_some()
}

/// Clear every MCP client from the registry (env-teardown cleanup hook, 7.4).
/// Drops the stored `Arc<dyn McpClient>` values — the client's transport
/// (stdio/SSE) is released on drop. We do NOT call `disconnect()` here (that's
/// async; the cleanup hook must not `block_on` — see `napi_cleanup` safety
/// note). Returns the count cleared. Idempotent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn clear_mcp_registry() -> usize {
    let mut registry = MCP_REGISTRY.lock().unwrap();
    let n = registry.len();
    registry.clear();
    n
}

/// Build the boundary-error JSON string the MCP callbacks emit, so the ohos
/// surface returns a uniform shape. (Host-testable — the contract ArkTS parses.)
///
/// `code` is `ERR_MCP_HANDLE` (`121100`, the model/mcp/tool segment). **Before
/// B01 this helper hard-coded `120100`**, which aliased 「agent 句柄不存在」 —
/// the renumber recorded in spec §7.4 lives here, since every MCP error path
/// funnels through this one function.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn mcp_err_json(msg: &str) -> String {
    mcp_err_json_with(msg, crate::napi_error_codes::ERR_MCP_HANDLE)
}

/// [`mcp_err_json`] with an explicit B-class code — for the two MCP paths whose
/// failure is **agent**-domain (`mcpAttachToAgent` looking up the ReAct agent):
/// those must report `120100`, not the MCP segment's `121100`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn mcp_err_json_with(msg: &str, code: i32) -> String {
    let error = serde_json::json!({
        "code": code,
        "message": msg,
        "result_type": "error",
    });
    // Fallback mirrors the shape with the same code (serde on a flat object
    // cannot realistically fail, but the branch must not lie about the code).
    serde_json::to_string(&error)
        .unwrap_or_else(|_| format!(r#"{{"code":{code},"message":"","result_type":"error"}}"#))
}

/// The task-support mode an MCP tool map declares — core's own parser, whose
/// wire strings are `required` / `optional` / `forbidden`.
///
/// **NB7 移入本文件**（随 `tools` 刀）：它读的 `task_support_from_tool_map` 是
/// core 的 `tools-mcp` 面；留在底座 `napi_tools.rs` 会让**每一档**都必须带
/// core `tools-mcp`（`l0` 的语义是「不带 MCP」）。面名/签名不动，只换归属刀
/// （`surfaces.toml` 同步改 `toolGetTaskSupport = "tools"`）。
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn task_support_str(tool_map: &serde_json::Value) -> &'static str {
    task_support_from_tool_map(tool_map).as_str()
}

// ============================================================
// Host tests — pure logic (registry roundtrip + error shape)
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A no-op `McpClient` impl so the registry roundtrip can run without a
    /// real MCP server. Only `McpClient`'s required methods are implemented.
    struct MockClient;

    #[async_trait::async_trait]
    impl McpClient for MockClient {
        async fn connect(&self, _retry: u32, _t: f32) -> Result<bool, openjiuwen_core::common::exception::BaseError> {
            Ok(true)
        }
        async fn disconnect(&self, _t: f32) -> Result<bool, openjiuwen_core::common::exception::BaseError> {
            Ok(true)
        }
        async fn list_tools(&self, _t: f32) -> Result<Vec<openjiuwen_core::tools::McpToolCard>, openjiuwen_core::common::exception::BaseError> {
            Ok(vec![])
        }
        async fn call_tool(&self, _n: &str, _a: &serde_json::Value, _t: f32) -> Result<openjiuwen_core::tools::McpToolResult, openjiuwen_core::common::exception::BaseError> {
            Ok(openjiuwen_core::tools::McpToolResult::Text("ok".to_string()))
        }
        fn server_path(&self) -> &str {
            "mock"
        }
    }

    #[test]
    fn mcp_registry_roundtrip() {
        // store → get → remove must be consistent, and a missing handle is None.
        let h = mcp_store(Arc::new(MockClient) as Arc<dyn McpClient>);
        assert!(mcp_get(h).is_some());
        assert!(mcp_remove(h));
        assert!(mcp_get(h).is_none());
    }

    #[test]
    fn mcp_remove_missing_is_idempotent_false() {
        assert!(!mcp_remove(u64::MAX));
    }

    #[test]
    fn mcp_err_json_has_three_keys() {
        let json = mcp_err_json("boom");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["code"], 121100);
        assert_eq!(v["result_type"], "error");
        assert_eq!(v["message"], "boom");
        assert_eq!(v.as_object().unwrap().len(), 3);
    }

    /// NB7 从 `napi_tools.rs` 随面搬来（同一组用例，判定不变）。
    #[test]
    fn task_support_reads_execution_task_support() {
        assert_eq!(
            task_support_str(&serde_json::json!({"execution": {"taskSupport": "optional"}})),
            "optional"
        );
        assert_eq!(
            task_support_str(&serde_json::json!({"execution": {"task_support": "REQUIRED"}})),
            "required"
        );
        // Blank / absent / nonsense all collapse to `forbidden` (core's rule).
        assert_eq!(task_support_str(&serde_json::json!({})), "forbidden");
        assert_eq!(
            task_support_str(&serde_json::json!({"execution": {"taskSupport": ""}})),
            "forbidden"
        );
        assert_eq!(
            task_support_str(&serde_json::json!({"execution": {"taskSupport": "weird"}})),
            "forbidden"
        );
    }
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_mcp_surface {
#![allow(dead_code)]

use super::*;
use std::os::raw::{c_char, c_void};
use crate::{
    napi_create_int64, napi_get_cb_info, napi_get_value_int32, napi_callback_info, napi_env,
    napi_value, napi_status,
};
use crate::napi_helpers::{extract_string, napi_error_json, napi_ok_json, new_string};
use crate::TOKIO_RUNTIME;

/// Standard payload error (missing / unusable argument) — tools-segment code
/// `121101`，与它原来的宿主 `napi_tools.rs` 同一码（NB7 随面搬来）。
unsafe fn payload_error(env: napi_env, message: &str) -> napi_value {
    napi_error_json(env, message, crate::napi_error_codes::ERR_TOOL_PAYLOAD)
}

/// Read up to `N` positional args from cb_info (same helper as sysop).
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

/// Read an i32 arg (best-effort: default 0 on parse failure).
unsafe fn get_i32(env: napi_env, v: napi_value) -> i32 {
    let mut out: i32 = 0;
    if napi_get_value_int32(env, v, &mut out) != napi_status::ok {
        return 0;
    }
    out
}

/// Build a JSON value from an ArkTS string arg (lenient: bad/empty → Null).
unsafe fn parse_json_arg(env: napi_env, v: napi_value) -> serde_json::Value {
    let s = extract_string(env, v);
    if s.is_empty() {
        return serde_json::Value::Null;
    }
    serde_json::from_str(&s).unwrap_or(serde_json::Value::Null)
}

/// Serialize a `serde_json::Value` to a JSON string ArkTS value.
unsafe fn json_to_string(env: napi_env, v: &serde_json::Value) -> napi_value {
    new_string(env, &serde_json::to_string(v).unwrap_or_else(|_| "null".to_string()))
}

/// `mcpCreate(configJson) -> handle(i64)`.
///
/// Parses a `McpServerConfig` and builds a client via `build_client` (does
/// NOT connect yet). Returns 0 on parse/build failure (caller treats 0 as
/// failure). Mirrors jni `nativeCreate` (`jni_mcp.rs:62-86`).
pub unsafe extern "C" fn mcp_create_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let mut out: napi_value = std::ptr::null_mut();
    if argc < 1 {
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    }
    let cfg_str = extract_string(env, argv[0]);
    let config: McpServerConfig = match serde_json::from_str(&cfg_str) {
        Ok(c) => c,
        Err(e) => {
            log::error!("mcpCreate: parse config failed: {}", e);
            let _ = napi_create_int64(env, 0, &mut out);
            return out;
        }
    };
    let client = match openjiuwen_core::tools::create_client(config) {
        Ok(c) => c,
        Err(e) => {
            log::error!("mcpCreate: create_client failed: {}", e.message());
            let _ = napi_create_int64(env, 0, &mut out);
            return out;
        }
    };
    let handle = mcp_store(client) as i64;
    let _ = napi_create_int64(env, handle, &mut out);
    out
}

/// `mcpConnect(handle, retryTimes, timeout) -> i32(1/0)`.
///
/// Drives `client.connect(retry as u32, timeout as f32)`. Returns 1 on
/// success-true, 0 otherwise (incl. handle-not-found / connect error).
/// Mirrors jni `nativeConnect` (`jni_mcp.rs:87-111`).
pub unsafe extern "C" fn mcp_connect_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    let mut out: napi_value = std::ptr::null_mut();
    if argc < 1 {
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    }
    let h = get_i32(env, argv[0]) as i64 as u64;
    let retry = if argc >= 2 { get_i32(env, argv[1]) } else { 0 } as u32;
    // NAPI has no f32 type: read timeout as i32 → cast to f32 (NO_TIMEOUT=-1.0
    // survives via a -1 int).
    let timeout = if argc >= 3 { get_i32(env, argv[2]) } else { 0 } as f32;

    let Some(client) = mcp_get(h) else {
        let _ = napi_create_int64(env, 0, &mut out);
        return out;
    };
    let result = TOKIO_RUNTIME.block_on(async { client.connect(retry, timeout).await });
    let ok = matches!(result, Ok(true));
    if let Err(e) = &result {
        log::warn!("mcpConnect: {}", e.message());
    }
    let _ = napi_create_int64(env, if ok { 1 } else { 0 }, &mut out);
    out
}

/// `mcpDisconnect(handle, timeout) -> i32(1/0)`.
///
/// Mirrors jni `nativeDisconnect` (`jni_mcp.rs:112-130`): a missing handle
/// is treated as already-disconnected (returns 1).
pub unsafe extern "C" fn mcp_disconnect_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    let mut out: napi_value = std::ptr::null_mut();
    if argc < 1 {
        let _ = napi_create_int64(env, 1, &mut out);
        return out;
    }
    let h = get_i32(env, argv[0]) as i64 as u64;
    let timeout = if argc >= 2 { get_i32(env, argv[1]) } else { 0 } as f32;

    let Some(client) = mcp_get(h) else {
        // missing → already disconnected.
        let _ = napi_create_int64(env, 1, &mut out);
        return out;
    };
    let result = TOKIO_RUNTIME.block_on(async { client.disconnect(timeout).await });
    let ok = matches!(result, Ok(true));
    let _ = napi_create_int64(env, if ok { 1 } else { 0 }, &mut out);
    out
}

/// `mcpListTools(handle, timeout) -> JSON string` (array of `McpToolCard`).
///
/// Mirrors jni `nativeListTools` (`jni_mcp.rs:134-160`).
pub unsafe extern "C" fn mcp_list_tools_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return new_string(env, &mcp_err_json("mcpListTools requires (handle)"));
    }
    let h = get_i32(env, argv[0]) as i64 as u64;
    let timeout = if argc >= 2 { get_i32(env, argv[1]) } else { 0 } as f32;

    let Some(client) = mcp_get(h) else {
        return new_string(env, &mcp_err_json("MCP client not found"));
    };
    let result = TOKIO_RUNTIME.block_on(async { client.list_tools(timeout).await });
    match result {
        Ok(tools) => json_to_string(env, &serde_json::to_value(&tools).unwrap_or(serde_json::Value::Array(vec![]))),
        Err(e) => new_string(env, &mcp_err_json(&format!("listTools failed: {}", e.message()))),
    }
}

/// `mcpCallTool(handle, toolName, argsJson, timeout) -> JSON string`.
///
/// `argsJson` is a JSON object of named params; the result JSON is the
/// serialized `McpToolResult` (compact content: text or placeholder).
/// Mirrors jni `nativeCallTool` (`jni_mcp.rs:166-206`).
pub unsafe extern "C" fn mcp_call_tool_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &mcp_err_json("mcpCallTool requires (handle, toolName)"));
    }
    let h = get_i32(env, argv[0]) as i64 as u64;
    let name = extract_string(env, argv[1]);
    let args = if argc >= 3 { parse_json_arg(env, argv[2]) } else { serde_json::Value::Null };
    let timeout = if argc >= 4 { get_i32(env, argv[3]) } else { 0 } as f32;

    let Some(client) = mcp_get(h) else {
        return new_string(env, &mcp_err_json("MCP client not found"));
    };
    let result = TOKIO_RUNTIME.block_on(async { client.call_tool(&name, &args, timeout).await });
    match result {
        Ok(r) => json_to_string(env, &serde_json::to_value(&r).unwrap_or(serde_json::Value::Null)),
        Err(e) => new_string(env, &mcp_err_json(&format!("callTool '{}' failed: {}", name, e.message()))),
    }
}

/// `mcpSendCustomRequest(handle, method, paramsJson, timeout) -> JSON string`.
///
/// Sends an arbitrary MCP JSON-RPC request and returns the raw response JSON.
/// Core does NOT interpret task semantics — the host builds `params` per the
/// MCP spec and parses the returned JSON itself. Mirrors jni
/// `nativeSendCustomRequest` (`jni_mcp.rs:224-262`).
pub unsafe extern "C" fn mcp_send_custom_request_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &mcp_err_json("mcpSendCustomRequest requires (handle, method)"));
    }
    let h = get_i32(env, argv[0]) as i64 as u64;
    let method = extract_string(env, argv[1]);
    let params = if argc >= 3 { parse_json_arg(env, argv[2]) } else { serde_json::Value::Null };
    let timeout = if argc >= 4 { get_i32(env, argv[3]) } else { 0 } as f32;

    let Some(client) = mcp_get(h) else {
        return new_string(env, &mcp_err_json("MCP client not found"));
    };
    let result = TOKIO_RUNTIME.block_on(async {
        client.send_custom_request(&method, &params, timeout).await
    });
    match result {
        Ok(v) => json_to_string(env, &v),
        Err(e) => new_string(env, &mcp_err_json(&format!("sendCustomRequest '{}' failed: {}", method, e.message()))),
    }
}

/// `mcpDestroy(handle) -> void`. Drops the client (StdioMcpClient's Drop
/// disconnects/kills the child). Mirrors jni `nativeDestroy` (`jni_mcp.rs:208-212`).
pub unsafe extern "C" fn mcp_destroy_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let h = get_i32(env, argv[0]) as i64 as u64;
        let _ = mcp_remove(h);
    }
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

/// `mcpAttachToAgent(handle, agentId, retryTimes?, timeout?) -> JSON string`.
///
/// The one-shot wiring path for MCP tools in the demo app. Given an MCP client
/// handle (from `mcpCreate`) and a ReAct agent id, this:
///  1. connects the client (retry 0 unless passed, timeout as i32→f32),
///  2. lists the server's tools,
///  3. for each `McpToolCard`, builds an `McpTool` (the `Tool` impl whose
///     `invoke` proxies to `McpClient::call_tool`) and registers it on the
///     agent via `ability_manager.add_tool(Arc<dyn Tool>)` — so
///     `list_tool_info` exposes it to the LLM AND `execute` resolves it.
///
/// Returns JSON: `{"server_id":"...","attached":[{"name":"...","description":"..."}...],"skipped":0}`
/// on success, or the three-key error JSON on any failure (connect/list/agent
/// lookup). No `build_error`/`add_tool` failure aborts the whole call — we
/// attach what we can and count skips, mirroring Java's fault-tolerant
/// `McpToolRegistrar`.
///
/// The async connect+list_tools runs on `TOKIO_RUNTIME`; the agent mutation
/// uses `blocking_lock()` (tokio mutex, same pattern as `add_tool_cb`).
pub unsafe extern "C" fn mcp_attach_to_agent_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return new_string(env, &mcp_err_json("mcpAttachToAgent requires (handle, agentId)"));
    }
    let h = get_i32(env, argv[0]) as i64 as u64;
    let agent_id = extract_string(env, argv[1]);
    let retry = if argc >= 3 { get_i32(env, argv[2]) } else { 0 } as u32;
    let timeout = if argc >= 4 { get_i32(env, argv[3]) } else { 0 } as f32;

    let Some(client) = mcp_get(h) else {
        return new_string(env, &mcp_err_json("MCP client not found"));
    };
    let Some(agent_arc) = crate::napi_registry_react::get_react_agent(&agent_id) else {
        return new_string(
            env,
            &mcp_err_json_with(
                &format!("Agent {} not found", agent_id),
                crate::napi_error_codes::ERR_AGENT_NOT_FOUND,
            ),
        );
    };

    // Phase 1 (async, on the runtime): connect + list tools. We collect the
    // cards here so the agent lock is never held across an `.await`.
    let client_for_connect = Arc::clone(&client);
    let (server_id, cards) = TOKIO_RUNTIME.block_on(async move {
        if let Err(e) = client_for_connect.connect(retry, timeout).await {
            log::warn!("mcpAttachToAgent: connect failed: {}", e.message());
            return (String::new(), Vec::new());
        }
        match client_for_connect.list_tools(timeout).await {
            Ok(tools) => (client_for_connect.server_path().to_string(), tools),
            Err(e) => {
                log::warn!("mcpAttachToAgent: list_tools failed: {}", e.message());
                (client_for_connect.server_path().to_string(), Vec::new())
            }
        }
    });
    if cards.is_empty() {
        return new_string(
            env,
            &mcp_err_json(&format!(
                "mcpAttachToAgent: no tools listed (connect/list failed for server {})",
                if server_id.is_empty() { "(unknown)" } else { &server_id }
            )),
        );
    }

    // Phase 2 (sync, agent lock): build an McpTool per card and register it.
    // `add_tool` overwrites silently if a tool of the same name exists (no-op
    // churn on re-attach). tool_id mirrors Java ToolMgr: server_id.server_name.tool_name
    // — but the card's `server_id` may be empty (streamable_http servers often
    // leave it blank); fall back to server_name so the composite id is stable.
    let mut attached: Vec<serde_json::Value> = Vec::new();
    for card in cards {
        let sid = if !card.server_id.is_empty() {
            card.server_id.clone()
        } else {
            card.server_name.clone()
        };
        let tool_id = format!("{}.{}.{}", sid, card.server_name, card.name());
        let mcp_tool = McpTool::new(Arc::clone(&client), card.clone(), tool_id, None);
        let mut agent = agent_arc.blocking_lock();
        agent.ability_manager_mut().add_tool(Arc::new(mcp_tool) as Arc<dyn Tool>);
        drop(agent);
        attached.push(serde_json::json!({
            "name": card.name(),
            "description": card.description(),
        }));
    }

    let summary = serde_json::json!({
        "server_id": server_id,
        "attached": attached,
    });
    json_to_string(env, &summary)
}

// ---- async attach (non-blocking) ----

/// tsfn `call_js_cb` for `mcpAttachToAgentAsync`: runs on the ArkTS main
/// thread. Rebuilds the heap `Box<String>` summary JSON and calls the ArkTS
/// `onDone(summaryJson)` callback, then frees the box. Mirrors the stream
/// path's `stream_call_js_cb` (single-owner heap box freed here).
unsafe extern "C" fn mcp_attach_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut std::os::raw::c_void,
    data: *mut std::os::raw::c_void,
) {
    if data.is_null() {
        return;
    }
    let summary = Box::from_raw(data as *mut String);
    let summary_str = &*summary;

    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_string_utf8(
        env,
        std::ffi::CString::new(summary_str.as_str()).unwrap_or_default().as_ptr(),
        crate::NAPI_AUTO_LENGTH,
        &mut out,
    );
    let mut global: napi_value = std::ptr::null_mut();
    let mut result: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
    let argv = [out];
    let _ = crate::napi_call_function(env, global, js_callback, argv.len(), argv.as_ptr(), &mut result);
}

/// `mcpAttachToAgentAsync(handle, agentId, retry?, timeout?, onDone) -> "started"`.
///
/// Non-blocking variant of `mcpAttachToAgent` for the init path: spawns a
/// tokio worker that does connect + list_tools + per-tool `McpTool`
/// registration on the agent (via an async mutex lock, NOT blocking_lock, so
/// the ArkTS main thread is never held). When done, the summary JSON string
/// is delivered to `onDone(summaryJson)` via a tsfn (one-shot: release after
/// enqueueing). Returns `{"result_type":"started"}` immediately.
///
/// This exists because the synchronous `mcpAttachToAgent` blocks the ArkTS
/// main thread for the connect+list HTTP round-trips per server; chaining 5
/// of them crosses the OHOS THREAD_BLOCK_6S ANR threshold and the system
/// kills the app. The async variant holds no thread.
pub unsafe extern "C" fn mcp_attach_to_agent_async_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 5] = [std::ptr::null_mut(); 5];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return new_string(env, &mcp_err_json("mcpAttachToAgentAsync requires (handle, agentId, onDone)"));
    }
    let h = get_i32(env, argv[0]) as i64 as u64;
    let agent_id = extract_string(env, argv[1]);
    let on_done = argv[argc - 1]; // last positional arg is the callback
    let retry = if argc >= 4 { get_i32(env, argv[2]) } else { 0 } as u32;
    let timeout = if argc >= 5 { get_i32(env, argv[3]) } else { 0 } as f32;

    let Some(client) = mcp_get(h) else {
        // Still deliver the error via onDone so the caller's promise resolves.
        let err = mcp_err_json("MCP client not found");
        let _ = crate::napi_call_function(
            env,
            {
                let mut g: napi_value = std::ptr::null_mut();
                let _ = crate::napi_get_global(env, &mut g);
                g
            },
            on_done,
            1,
            [new_string(env, &err)].as_ptr(),
            std::ptr::null_mut(),
        );
        return new_string(env, r#"{"result_type":"started"}"#);
    };
    let Some(agent_arc) = crate::napi_registry_react::get_react_agent(&agent_id) else {
        let err = mcp_err_json_with(
            &format!("Agent {} not found", agent_id),
            crate::napi_error_codes::ERR_AGENT_NOT_FOUND,
        );
        let _ = crate::napi_call_function(
            env,
            {
                let mut g: napi_value = std::ptr::null_mut();
                let _ = crate::napi_get_global(env, &mut g);
                g
            },
            on_done,
            1,
            [new_string(env, &err)].as_ptr(),
            std::ptr::null_mut(),
        );
        return new_string(env, r#"{"result_type":"started"}"#);
    };

    // Create a one-shot tsfn wrapping `onDone`.
    let mut tsfn: crate::napi_threadsafe_function = std::ptr::null_mut();
    let mut async_resource_name: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_string_utf8(
        env,
        b"openjiuwen_mcp_attach\0".as_ptr() as *const c_char,
        crate::NAPI_AUTO_LENGTH,
        &mut async_resource_name,
    );
    let create_st = crate::napi_create_threadsafe_function(
        env,
        on_done,
        std::ptr::null_mut(),
        async_resource_name,
        0,
        1,
        std::ptr::null_mut(),
        None,
        std::ptr::null_mut(),
        mcp_attach_call_js_cb,
        &mut tsfn,
    );
    if create_st != crate::napi_status::ok {
        return new_string(env, &mcp_err_json("Failed to create thread-safe function for onDone"));
    }
    let tsfn = crate::NapiThreadsafeFunction(tsfn);

    // Spawn the worker. It owns `client` + `agent_arc` clones (both Send+Sync).
    // Uses async `lock().await` so no thread is blocked — critical to stay off
    // the OHOS ANR threshold. The tsfn handle is `Copy` + `Send`; it crosses the
    // `.await` boundary ONLY via the `deliver_mcp_summary` helper (which wraps
    // the raw pointer in a `SendPtr`, exactly like `napi_agent_stream::enqueue_nonblock-
    // ing`), so the spawn future stays `Send`. The raw `tsfn.0` is touched solely
    // in the non-`await` release call below (mirrors the stream path).
    crate::TOKIO_RUNTIME.spawn(async move {
        let summary = attach_mcp_tools_async(client, agent_arc, retry, timeout).await;
        // Deliver the summary JSON string to `onDone` via the tsfn (one-shot).
        deliver_mcp_summary(tsfn, summary).await;
        // One-shot: release so the tsfn finalizes after the queue drains.
        let _ = crate::napi_release_threadsafe_function(
            tsfn.0,
            crate::napi_threadsafe_function_release_mode::release,
        );
    });

    new_string(env, r#"{"result_type":"started"}"#)
}

/// Deliver the summary JSON to `onDone` via the tsfn without blocking the
/// worker: nonblocking call, retry on queue-full (yields to let the main
/// thread drain). Mirrors `napi_agent_stream::enqueue_nonblocking` (the only legal
/// way to touch a raw tsfn pointer across an `.await` is to wrap it in a
/// `Send` newtype like `SendPtr`). The heap `Box<String>` transfers to the
/// tsfn machinery on success (freed by `mcp_attach_call_js_cb`); on queue-full
/// we keep the pointer and retry with the same box.
#[cfg(target_env = "ohos")]
async fn deliver_mcp_summary(tsfn: crate::NapiThreadsafeFunction, summary: String) {
    let tsfn_raw = SendPtr(tsfn.0 as *mut c_void);
    let send_raw = SendPtr(Box::into_raw(Box::new(summary)) as *mut c_void);
    loop {
        let st = unsafe {
            crate::napi_call_threadsafe_function(
                tsfn_raw.0 as crate::napi_threadsafe_function,
                send_raw.0,
                crate::napi_threadsafe_function_call_mode::nonblocking,
            )
        };
        match st {
            // Success: the box was consumed (freed by mcp_attach_call_js_cb).
            crate::napi_status::ok => return,
            // queue_full / closing / … — the box was NOT consumed; keep it,
            // yield to let the main thread drain, then retry.
            _ => {
                tokio::task::yield_now().await;
            }
        }
    }
}

/// `Send` wrapper around a raw pointer that is the sole owner of a `Box`ed
/// `String` in-flight to the tsfn. The pointer is moved into the tsfn machinery
/// on a successful `napi_call_threadsafe_function` (freed by
/// `mcp_attach_call_js_cb`); until then it stays privately owned and may cross
/// an `.await` in the retry loop. Mirrors `napi_agent_stream::SendPtr`.
#[cfg(target_env = "ohos")]
struct SendPtr(*mut c_void);
#[cfg(target_env = "ohos")]
unsafe impl Send for SendPtr {}

/// Pure-async helper (no NAPI symbols): connect → list_tools → register each
/// `McpTool` on the agent via an async mutex lock. Returns the summary JSON
/// string the onDone callback receives. Kept as a free fn so the logic is
/// readable outside the FFI boilerplate.
async fn attach_mcp_tools_async(
    client: Arc<dyn McpClient>,
    agent_arc: std::sync::Arc<tokio::sync::Mutex<ReActAgent>>,
    retry: u32,
    timeout: f32,
) -> String {
    let server_id = client.server_path().to_string();
    if let Err(e) = client.connect(retry, timeout).await {
        log::warn!("mcpAttachAsync: connect failed: {}", e.message());
        return mcp_err_json(&format!("connect failed: {}", e.message()));
    }
    let cards = match client.list_tools(timeout).await {
        Ok(c) => c,
        Err(e) => {
            log::warn!("mcpAttachAsync: list_tools failed: {}", e.message());
            return mcp_err_json(&format!("list_tools failed: {}", e.message()));
        }
    };
    if cards.is_empty() {
        return mcp_err_json("no tools listed");
    }
    let mut attached: Vec<serde_json::Value> = Vec::new();
    for card in cards {
        let sid = if !card.server_id.is_empty() {
            card.server_id.clone()
        } else {
            card.server_name.clone()
        };
        let tool_id = format!("{}.{}.{}", sid, card.server_name, card.name());
        let mcp_tool = McpTool::new(Arc::clone(&client), card.clone(), tool_id, None);
        // Async lock — does NOT block any thread (vs the sync path's
        // blocking_lock, which would freeze the ArkTS main thread).
        let mut agent = agent_arc.lock().await;
        agent.ability_manager_mut().add_tool(Arc::new(mcp_tool) as Arc<dyn Tool>);
        drop(agent);
        attached.push(serde_json::json!({
            "name": card.name(),
            "description": card.description(),
        }));
    }
    let summary = serde_json::json!({ "server_id": server_id, "attached": attached });
    serde_json::to_string(&summary).unwrap_or_else(|_| "{}".to_string())
}

/// `toolGetTaskSupport(toolMapJson) -> "required"|"optional"|"forbidden"`.
///
/// Reads the `execution.taskSupport` an MCP server declares for a tool, using
/// core's parser (which also accepts the `task_support` spelling and the
/// `_meta.execution` nesting). A blank / absent / unrecognized value yields
/// `"forbidden"`, exactly as core does.
///
/// **NB7 从 `napi_tools.rs` 移入**（面名与签名不变，归属刀由底座改为 `tools`）。
pub unsafe extern "C" fn tool_get_task_support_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "toolGetTaskSupport requires (toolMapJson)");
    }
    let raw = extract_string(env, argv[0]);
    let Ok(tool_map) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return payload_error(env, "toolGetTaskSupport: toolMapJson is not valid JSON");
    };
    napi_ok_json(env, &serde_json::Value::String(task_support_str(&tool_map).to_string()))
}
} // end mod napi_mcp_surface (ohos-gated)

/// Build the MCP property descriptors so `module_init` can register them.
/// Only meaningful under OHOS (the callbacks reference NAPI symbols).
#[cfg(target_env = "ohos")]
pub fn mcp_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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
        method!("mcpCreate", napi_mcp_surface::mcp_create_cb),
        method!("mcpConnect", napi_mcp_surface::mcp_connect_cb),
        method!("mcpDisconnect", napi_mcp_surface::mcp_disconnect_cb),
        method!("mcpListTools", napi_mcp_surface::mcp_list_tools_cb),
        method!("mcpCallTool", napi_mcp_surface::mcp_call_tool_cb),
        method!("mcpSendCustomRequest", napi_mcp_surface::mcp_send_custom_request_cb),
        method!("mcpDestroy", napi_mcp_surface::mcp_destroy_cb),
        method!("mcpAttachToAgent", napi_mcp_surface::mcp_attach_to_agent_cb),
        method!("mcpAttachToAgentAsync", napi_mcp_surface::mcp_attach_to_agent_async_cb),
        // NB7：本面随 `tools` 刀从 `napi_tools.rs`（底座）搬来。
        method!(
            "toolGetTaskSupport",
            napi_mcp_surface::tool_get_task_support_cb
        ),
    ]
}
