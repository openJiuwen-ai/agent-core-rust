//! B04 — `duplexagent` **交互面**（openjiuwen-napi 接口规范 §3 / §4 / §6 / §7）。
//!
//! B03（`napi_duplex_agent.rs`）落地了 duplexagent 的**基座**：主类型 + 进程级流桥。
//! 本模块补上计划 §3.4 ② 的余下几组——门控工具登记表 / 延迟结算 / 远程取消 /
//! 写回槽 / 工具暴露策略 / 异步任务。它们**都不需要宿主回调**，因此能在 NAPI 上表达。
//!
//! # 为什么只有这些（B04 的实质收窄，判据只一条）
//!
//! jni 能从任意 worker 线程 `AttachCurrentThread` + `call_method` **同步**取回宿主的
//! 返回值；napi 没有 `AttachCurrentThread` 等价物——Rust→host 只有 **tsfn 火忘推送**
//! 一条路。于是计划 §3.4 ② 里**需要「活回调 + 取回值」**的三组被划为 C 类（§11），
//! **不在本模块**：
//!
//! * 任务匹配（`matcher::TaskMatcher`：`match` / `buildToolCalls` 同步取回 JSON）；
//! * rail 写回（`JniCallbackRail` 的 `dispatchCallback…String` 同步取回写值）；
//! * 后台完成 query formatter（`BackgroundCompletionQueryFormatter` 同步取回文本）。
//!
//! 而**纯 host→rust**（字符串进出）与 **Rust→host 只推不取**（`Fn(&str…)` 无返回）
//! 两类照常暴露——正是本模块的全部内容。
//!
//! # 面（25 方法）
//!
//! | 组 | 方法 | core 面 |
//! |---|---|---|
//! | 门控登记表（15） | `SetGatedReleaseTimeoutMs` / `ParkGatedToolCall` / `ApproveGatedToolCall` / `MarkGatedToolCallBackground` / `CompleteGatedToolCall` / `GetGatedToolCall` / `ListResumableGatedToolCalls` / `IsGatedToolCall` / `IsGatedToolCallWaiting` / `IsGatedToolCallApproved` / `CanExecuteGatedToolCall` / `HasGatedWaitingForHost` / `ListGatedWaitingForHost` / `ListGatedApprovedForHost` / `ClearGatedSession` | `schema::default_registry()`（进程级 `GatedToolCallRegistry`）+ `GatedToolCallKeys::set_release_timeout_override_ms` |
//! | 延迟结算（2） | `SetDeferredHandoffTimeoutSeconds` / `GetDeferredHandoffTimeoutSeconds` | `schema::deferred_a2a_handoff_settle` |
//! | 远程取消（1） | `SetRemoteA2aCancelHandler` | `delegation::set_remote_a2a_cancel_handler` |
//! | 写回槽（2） | `SetReplyIdBindHandler` / `SetStreamTaskBindHandler` | `stream::agent_stream_session_support` |
//! | 工具暴露策略（1） | `ResolveToolExposurePolicy` | `react::ToolExposurePolicy::from_map` |
//! | 异步任务（4） | `CancelAsyncTask` / `ResolveAsyncTaskProgress` / `EmitAsyncTaskProgressSettled` / `SetAsyncTaskDelegationId` | `async_tasks::{McpAsyncTaskContext, resolve_progress_payload, after_progress_settled}` |
//!
//! # JSON 边界协议（§4）
//!
//! * **门控工具登记表**：`GatedToolCallRegistry` 的**类型名对外不可命名**
//!   （`gated_tool_call_registry` 是 `pub(crate) mod`，只 `pub use` 了 `default_registry`），
//!   故本模块**不命名其类型**，一律方法链式调用；`GatedToolCall` 则是**公开且
//!   `Serialize` + `Deserialize`** 的，所以宿主以 `callJson` 传入、以 JSON 取回
//!   （`GatedToolCallStatus` 同样不可命名，但它的 serde 派生使 JSON 往返无需命名）。
//! * **谓词**返回 `number`（0/1），与全局既有约定一致（`runnerIsStarted`）。
//! * **进程级 handler 槽**（远程取消 / 两个写回槽）沿用 B03 `SetLivePushHandler`
//!   的口径：**省略入参即清除**，闭包自带 [`OwnedTsfn`] 守卫，替换 / 清除时释放。
//!
//! # 交付口径（规范 §10.3）
//!
//! 所有 FFI 回调为 `#[cfg(target_env = "ohos")]`；host 上本模块只编译纯逻辑助手 +
//! 测试。类型检查须借**私有 cfg** 临时放开本模块的两处门控
//! （`cargo check -p openjiuwen-napi --cfg napi_ohos_typecheck`）。

#![cfg_attr(not(target_env = "ohos"), allow(dead_code, unused_imports))]

use serde_json::{json, Value};

use openjiuwen_core::duplexagent::async_tasks::{
    after_progress_settled, resolve_progress_payload, McpAsyncTaskContext,
};
use openjiuwen_core::duplexagent::delegation::set_remote_a2a_cancel_handler;
use openjiuwen_core::duplexagent::react::{ToolExposureMode, ToolExposurePolicy};
use openjiuwen_core::duplexagent::schema::{
    default_registry, deferred_a2a_handoff_settle, GatedToolCall, GatedToolCallKeys,
};
use openjiuwen_core::duplexagent::stream::agent_stream_session_support::{
    set_reply_id_bind_handler, set_stream_task_bind_handler,
};

// ============================================================
// 纯逻辑助手（host 可测；不引用 NAPI 符号）
// ============================================================

/// 从宿主 `callJson` 反序列化一个 `GatedToolCall`。core 侧 `park` 收的是**值**
/// （`GatedToolCall`），而 `GatedToolCall` 公开派生 `Deserialize`，故宿主传 JSON、
/// 这里反序列化即可——不必（也无法）命名 `GatedToolCallStatus`。
pub(crate) fn gated_call_from_json(raw: &str) -> Option<GatedToolCall> {
    serde_json::from_str::<GatedToolCall>(raw).ok()
}

/// 单个 `GatedToolCall` → JSON（`None` → `null`）。`status` 借 `Serialize` 派生
/// 以 `"WAITING"` / `"APPROVED"` / `"BACKGROUND"` 出现在 JSON 里。
pub(crate) fn gated_call_json(item: Option<GatedToolCall>) -> Value {
    match item {
        Some(g) => serde_json::to_value(g).unwrap_or(Value::Null),
        None => Value::Null,
    }
}

/// `Vec<GatedToolCall>` → JSON 数组（`list_resumable` / `list_*_for_host` 的返回）。
pub(crate) fn gated_calls_json(items: Vec<GatedToolCall>) -> Value {
    Value::Array(
        items
            .into_iter()
            .filter_map(|g| serde_json::to_value(g).ok())
            .collect(),
    )
}

/// `ToolExposurePolicy::from_map` 的**规范化**出口：把宿主给的策略 JSON 解析成
/// `{mode, allow, deny, allowsToolExecution}`（`allow` / `deny` 已排序，便于宿主比对）。
/// 无法解析（`from_map` 返 `None`）时返 `None`。
pub(crate) fn tool_exposure_json(raw: &str) -> Option<Value> {
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let policy = ToolExposurePolicy::from_map(&parsed)?;
    let mode = match policy.mode() {
        ToolExposureMode::None => "none",
        ToolExposureMode::All => "all",
        ToolExposureMode::AllowList => "allow_list",
        ToolExposureMode::DenyList => "deny_list",
    };
    let mut allow: Vec<&String> = policy.allow_list().iter().collect();
    allow.sort();
    let mut deny: Vec<&String> = policy.deny_list().iter().collect();
    deny.sort();
    Some(json!({
        "mode": mode,
        "allow": allow,
        "deny": deny,
        "allowsToolExecution": policy.allows_tool_execution(),
    }))
}

/// MCP 异步任务进度载荷 → `to_notify_map()` 的 JSON 对象（无存活上下文 → `null`）。
pub(crate) fn progress_payload_json(mcp_task_id: Option<&str>) -> Value {
    match resolve_progress_payload(mcp_task_id) {
        Some(p) => Value::Object(p.to_notify_map()),
        None => Value::Null,
    }
}

/// env 析构（spec §8）：卸载三个进程级 handler 槽 + 清空延迟结算的两张表。
/// 卸载 handler 会 drop 闭包——闭包**拥有**包裹 ArkTS 回调的 tsfn，释放即在此发生。
/// 返回卸载的 handler 槽数（幂等，重复调用返回同一个数）。**不可** `block_on`。
pub(crate) fn clear_duplex_agent_interaction_state() -> usize {
    set_remote_a2a_cancel_handler(None);
    set_reply_id_bind_handler(None);
    set_stream_task_bind_handler(None);
    deferred_a2a_handoff_settle::clear_all();
    3
}

// ============================================================
// NAPI 回调（ohos-gated — 引用 libace_napi.z.so 符号）
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_duplex_interaction_surface {
#![allow(dead_code)]

use super::*;
use crate::napi_helpers::{extract_string, napi_error_json, napi_ok_json};
use crate::napi_error_codes::{ERR_DUPLEX_HANDLER, ERR_DUPLEX_PAYLOAD};
use crate::{
    napi_callback_info, napi_env, napi_get_cb_info, napi_get_undefined, napi_status, napi_value,
    NapiThreadsafeFunction,
};
use std::os::raw::{c_char, c_void};
use std::sync::Arc;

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

/// Read an `i64` positional arg (missing / non-number → 0).
unsafe fn int64(env: napi_env, value: napi_value) -> i64 {
    if value.is_null() {
        return 0;
    }
    let mut out: i64 = 0;
    let _ = crate::napi_get_value_int64(env, value, &mut out);
    out
}

// ------------------------------------------------------------
// threadsafe-function plumbing (the B03 pattern, reused)
// ------------------------------------------------------------

/// A raw pointer moved across threads as an integer address.
#[derive(Copy, Clone)]
struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}

/// An owning handle around a long-lived tsfn; releases it on drop (spec §6.3).
/// Auto-Send/Sync via `NapiThreadsafeFunction`'s unsafe impls.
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
        // `NapiThreadsafeFunction` safety note in lib.rs).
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

/// A nonblocking fire-and-forget push onto `tsfn`: the heap box transfers only
/// on a successful call (the `call_js_cb` frees it); on a closed queue the sender
/// reclaims the box. Handlers here have **no return value** (unlike the live-push
/// sink), so a drop is not observable — the caller only checks the `bool` for a
/// debug log.
unsafe fn push_no_reply<T>(tsfn: crate::napi_threadsafe_function, boxed: T) -> bool {
    let send_raw = SendPtr(Box::into_raw(Box::new(boxed)) as *mut c_void);
    let st = crate::napi_call_threadsafe_function(
        tsfn,
        send_raw.0,
        crate::napi_threadsafe_function_call_mode::nonblocking,
    );
    if st == napi_status::ok {
        true
    } else {
        // Not consumed — take it back so it is not leaked.
        drop(Box::from_raw(send_raw.0 as *mut T));
        false
    }
}

/// Rebuild a JS string argument (helper for the three `call_js_cb`s below).
unsafe fn call_cb_with(env: napi_env, js_callback: napi_value, argv: &[napi_value]) {
    let mut global: napi_value = std::ptr::null_mut();
    let mut result: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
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
// the three process-level push handlers
// ------------------------------------------------------------

/// One remote-cancel call: `(remoteAgentId, a2aTaskId)`.
struct CancelPush {
    remote_agent_id: String,
    a2a_task_id: String,
}

/// `call_js_cb` for the remote-cancel tsfn: `cb(remoteAgentId, a2aTaskId)`.
unsafe extern "C" fn cancel_push_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let push = Box::from_raw(data as *mut CancelPush);
    let argv = [
        crate::napi_helpers::new_string(env, &push.remote_agent_id),
        crate::napi_helpers::new_string(env, &push.a2a_task_id),
    ];
    call_cb_with(env, js_callback, &argv);
}

/// One reply-id bind: `(replyId, reactTaskId?)`.
struct ReplyBindPush {
    reply_id: String,
    react_task_id: Option<String>,
}

/// `call_js_cb` for the reply-id bind tsfn: `cb(replyId, reactTaskId?)`. An
/// absent react task id is passed as `undefined` (spec §4: optional params `?`).
unsafe extern "C" fn reply_bind_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let push = Box::from_raw(data as *mut ReplyBindPush);
    let second = match &push.react_task_id {
        Some(s) => crate::napi_helpers::new_string(env, s),
        None => {
            let mut u: napi_value = std::ptr::null_mut();
            let _ = napi_get_undefined(env, &mut u);
            u
        }
    };
    let argv = [crate::napi_helpers::new_string(env, &push.reply_id), second];
    call_cb_with(env, js_callback, &argv);
}

/// One stream-task bind: `(streamTaskId)`.
struct StreamTaskPush {
    stream_task_id: String,
}

/// `call_js_cb` for the stream-task bind tsfn: `cb(streamTaskId)`.
unsafe extern "C" fn stream_task_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let push = Box::from_raw(data as *mut StreamTaskPush);
    let argv = [crate::napi_helpers::new_string(env, &push.stream_task_id)];
    call_cb_with(env, js_callback, &argv);
}

// ============================================================
// 门控工具登记表（15）— 纯 host→rust，无宿主回调
// ============================================================

/// `duplexAgentSetGatedReleaseTimeoutMs(ms) -> void`. Sets the gated-release
/// timeout override (`GatedToolCallKeys::set_release_timeout_override_ms`).
/// **One-shot** — core stores it in a `OnceLock`, so a second call is a no-op
/// (mirrors the jni/env-var semantics).
pub unsafe extern "C" fn gated_set_release_timeout_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "duplexAgentSetGatedReleaseTimeoutMs requires (ms)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let ms = int64(env, argv[0]).max(0) as u64;
    GatedToolCallKeys::set_release_timeout_override_ms(ms);
    undefined(env)
}

/// `duplexAgentParkGatedToolCall(sessionId, callJson) -> void`. Parks a gated
/// tool call (the host's `callJson` is the `GatedToolCall`, deserialized here).
pub unsafe extern "C" fn gated_park_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentParkGatedToolCall requires (sessionId, callJson)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let session_id = extract_string(env, argv[0]);
    let call_json = extract_string(env, argv[1]);
    let Some(gated) = gated_call_from_json(&call_json) else {
        return napi_error_json(env, "gated call JSON is invalid", ERR_DUPLEX_PAYLOAD);
    };
    default_registry().park(&session_id, gated);
    undefined(env)
}

/// `duplexAgentApproveGatedToolCall(sessionId, callId) -> void`.
pub unsafe extern "C" fn gated_approve_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentApproveGatedToolCall requires (sessionId, callId)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let session_id = extract_string(env, argv[0]);
    let call_id = extract_string(env, argv[1]);
    default_registry().approve(&session_id, &call_id);
    undefined(env)
}

/// `duplexAgentMarkGatedToolCallBackground(sessionId, callId) -> void`.
pub unsafe extern "C" fn gated_mark_background_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentMarkGatedToolCallBackground requires (sessionId, callId)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let session_id = extract_string(env, argv[0]);
    let call_id = extract_string(env, argv[1]);
    default_registry().mark_background(&session_id, &call_id);
    undefined(env)
}

/// `duplexAgentCompleteGatedToolCall(sessionId, callId) -> void`.
pub unsafe extern "C" fn gated_complete_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentCompleteGatedToolCall requires (sessionId, callId)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let session_id = extract_string(env, argv[0]);
    let call_id = extract_string(env, argv[1]);
    default_registry().complete(&session_id, &call_id);
    undefined(env)
}

/// `duplexAgentGetGatedToolCall(sessionId, callId) -> JSON | null`.
pub unsafe extern "C" fn gated_get_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentGetGatedToolCall requires (sessionId, callId)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let session_id = extract_string(env, argv[0]);
    let call_id = extract_string(env, argv[1]);
    napi_ok_json(env, &gated_call_json(default_registry().get(&session_id, &call_id)))
}

/// `duplexAgentListResumableGatedToolCalls(sessionId) -> JSON array`.
pub unsafe extern "C" fn gated_list_resumable_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "duplexAgentListResumableGatedToolCalls requires (sessionId)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let session_id = extract_string(env, argv[0]);
    napi_ok_json(env, &gated_calls_json(default_registry().list_resumable(&session_id)))
}

/// `duplexAgentIsGatedToolCall(sessionId, callId) -> number` (0/1).
pub unsafe extern "C" fn gated_is_gated_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return number(env, 0);
    }
    let session_id = extract_string(env, argv[0]);
    let call_id = extract_string(env, argv[1]);
    number(
        env,
        i64::from(default_registry().is_gated(&session_id, &call_id)),
    )
}

/// `duplexAgentIsGatedToolCallWaiting(sessionId, callId) -> number` (0/1).
pub unsafe extern "C" fn gated_is_waiting_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return number(env, 0);
    }
    let session_id = extract_string(env, argv[0]);
    let call_id = extract_string(env, argv[1]);
    number(
        env,
        i64::from(default_registry().is_waiting(&session_id, &call_id)),
    )
}

/// `duplexAgentIsGatedToolCallApproved(sessionId, callId) -> number` (0/1).
pub unsafe extern "C" fn gated_is_approved_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return number(env, 0);
    }
    let session_id = extract_string(env, argv[0]);
    let call_id = extract_string(env, argv[1]);
    number(
        env,
        i64::from(default_registry().is_approved(&session_id, &call_id)),
    )
}

/// `duplexAgentCanExecuteGatedToolCall(sessionId, callId) -> number` (0/1).
/// Core `may_execute` — default-allow (an un-parked call may execute).
pub unsafe extern "C" fn gated_can_execute_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return number(env, 0);
    }
    let session_id = extract_string(env, argv[0]);
    let call_id = extract_string(env, argv[1]);
    number(
        env,
        i64::from(default_registry().may_execute(&session_id, &call_id)),
    )
}

/// `duplexAgentHasGatedWaitingForHost(sessionId, hostTaskId) -> number` (0/1).
pub unsafe extern "C" fn gated_has_waiting_host_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return number(env, 0);
    }
    let session_id = extract_string(env, argv[0]);
    let host_task_id = extract_string(env, argv[1]);
    number(
        env,
        i64::from(default_registry().has_waiting_for_host(&session_id, &host_task_id)),
    )
}

/// `duplexAgentListGatedWaitingForHost(sessionId, hostTaskId) -> JSON array`.
pub unsafe extern "C" fn gated_list_waiting_host_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentListGatedWaitingForHost requires (sessionId, hostTaskId)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let session_id = extract_string(env, argv[0]);
    let host_task_id = extract_string(env, argv[1]);
    napi_ok_json(
        env,
        &gated_calls_json(default_registry().list_waiting_for_host(&session_id, &host_task_id)),
    )
}

/// `duplexAgentListGatedApprovedForHost(sessionId, hostTaskId) -> JSON array`.
pub unsafe extern "C" fn gated_list_approved_host_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentListGatedApprovedForHost requires (sessionId, hostTaskId)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let session_id = extract_string(env, argv[0]);
    let host_task_id = extract_string(env, argv[1]);
    napi_ok_json(
        env,
        &gated_calls_json(default_registry().list_approved_for_host(&session_id, &host_task_id)),
    )
}

/// `duplexAgentClearGatedSession(sessionId) -> void`.
pub unsafe extern "C" fn gated_clear_session_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "duplexAgentClearGatedSession requires (sessionId)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let session_id = extract_string(env, argv[0]);
    default_registry().clear_session(&session_id);
    undefined(env)
}

// ============================================================
// 延迟 a2a 结算（2）
// ============================================================

/// `duplexAgentSetDeferredHandoffTimeoutSeconds(seconds) -> void`. **One-shot** —
/// core keeps it in a `OnceLock`; the first call wins (mirrors the jni JVM
/// property bridge `-Dopenjiuwen.a2a.deferred-handoff-timeout-seconds`).
pub unsafe extern "C" fn deferred_set_timeout_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "duplexAgentSetDeferredHandoffTimeoutSeconds requires (seconds)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let seconds = int64(env, argv[0]).max(0) as u64;
    deferred_a2a_handoff_settle::set_deferred_handoff_timeout_override(seconds);
    undefined(env)
}

/// `duplexAgentGetDeferredHandoffTimeoutSeconds() -> number`. The resolved
/// timeout (override or core default).
pub unsafe extern "C" fn deferred_get_timeout_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 0] = [];
    let _ = read_args(env, info, &mut argv);
    number(
        env,
        deferred_a2a_handoff_settle::resolve_deferred_handoff_timeout_seconds() as i64,
    )
}

// ============================================================
// 远程取消（1）— Rust→host 只推不取
// ============================================================

/// `duplexAgentSetRemoteA2aCancelHandler(cb?) -> void`.
///
/// Installs the process-wide `RemoteA2aCancelHandler`: when core needs a remote
/// A2A task aborted it calls `cb(remoteAgentId, a2aTaskId)` (the handler returns
/// nothing — a push, so a tsfn is the right carrier). Passing no argument (or
/// `null`) **clears** the handler and releases the tsfn.
pub unsafe extern "C" fn remote_cancel_set_handler_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 || argv[0].is_null() {
        set_remote_a2a_cancel_handler(None);
        return undefined(env);
    }
    let Some(tsfn) = create_tsfn(
        env,
        argv[0],
        "openjiuwen_duplex_remote_cancel",
        cancel_push_call_js_cb,
    ) else {
        return napi_error_json(
            env,
            "failed to create the remote-cancel callback (threadsafe function)",
            ERR_DUPLEX_HANDLER,
        );
    };
    let guard = OwnedTsfn(tsfn);
    let handler: openjiuwen_core::duplexagent::delegation::RemoteA2aCancelHandler =
        Arc::new(move |remote_agent_id: &str, a2a_task_id: &str| {
            let push = CancelPush {
                remote_agent_id: remote_agent_id.to_string(),
                a2a_task_id: a2a_task_id.to_string(),
            };
            // Nonblocking: this runs wherever core cancels from. No return value
            // to honour, so a closed queue is only a debug-level drop.
            unsafe {
                let _ = push_no_reply(guard.raw(), push);
            }
        });
    set_remote_a2a_cancel_handler(Some(handler));
    undefined(env)
}

// ============================================================
// 写回槽（2）— Rust→host 只推不取
// ============================================================

/// `duplexAgentSetReplyIdBindHandler(cb?) -> void`.
///
/// Installs the process-wide `ReplyIdBindHandler`: core calls
/// `cb(replyId, reactTaskId?)` when a reply id is bound to a ReAct task. Passing
/// no argument (or `null`) clears it and releases the tsfn.
pub unsafe extern "C" fn reply_id_set_handler_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 || argv[0].is_null() {
        set_reply_id_bind_handler(None);
        return undefined(env);
    }
    let Some(tsfn) = create_tsfn(env, argv[0], "openjiuwen_duplex_reply_bind", reply_bind_call_js_cb)
    else {
        return napi_error_json(
            env,
            "failed to create the reply-id bind callback (threadsafe function)",
            ERR_DUPLEX_HANDLER,
        );
    };
    let guard = OwnedTsfn(tsfn);
    let handler: openjiuwen_core::duplexagent::stream::agent_stream_session_support::ReplyIdBindHandler =
        Arc::new(move |reply_id: &str, react_task_id: Option<&str>| {
            let push = ReplyBindPush {
                reply_id: reply_id.to_string(),
                react_task_id: react_task_id.map(str::to_string),
            };
            unsafe {
                let _ = push_no_reply(guard.raw(), push);
            }
        });
    set_reply_id_bind_handler(Some(handler));
    undefined(env)
}

/// `duplexAgentSetStreamTaskBindHandler(cb?) -> void`.
///
/// Installs the process-wide `StreamTaskBindHandler`: core calls
/// `cb(streamTaskId)` when a stream task is bound. Passing no argument (or
/// `null`) clears it and releases the tsfn.
pub unsafe extern "C" fn stream_task_set_handler_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 || argv[0].is_null() {
        set_stream_task_bind_handler(None);
        return undefined(env);
    }
    let Some(tsfn) = create_tsfn(env, argv[0], "openjiuwen_duplex_stream_task", stream_task_call_js_cb)
    else {
        return napi_error_json(
            env,
            "failed to create the stream-task bind callback (threadsafe function)",
            ERR_DUPLEX_HANDLER,
        );
    };
    let guard = OwnedTsfn(tsfn);
    let handler: openjiuwen_core::duplexagent::stream::agent_stream_session_support::StreamTaskBindHandler =
        Arc::new(move |stream_task_id: &str| {
            let push = StreamTaskPush {
                stream_task_id: stream_task_id.to_string(),
            };
            unsafe {
                let _ = push_no_reply(guard.raw(), push);
            }
        });
    set_stream_task_bind_handler(Some(handler));
    undefined(env)
}

// ============================================================
// 工具暴露策略（1）— 纯 JSON 进出
// ============================================================

/// `duplexAgentResolveToolExposurePolicy(policyJson) -> JSON`.
///
/// Parses the host's `{mode, tools?}` (or `{tool_exposure:{…}}`) via
/// `ToolExposurePolicy::from_map` and returns its normalized form
/// `{mode, allow, deny, allowsToolExecution}`. Invalid → a boundary error.
pub unsafe extern "C" fn tool_exposure_resolve_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "duplexAgentResolveToolExposurePolicy requires (policyJson)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let raw = extract_string(env, argv[0]);
    match tool_exposure_json(&raw) {
        Some(v) => napi_ok_json(env, &v),
        None => napi_error_json(env, "tool exposure policy JSON is invalid", ERR_DUPLEX_PAYLOAD),
    }
}

// ============================================================
// MCP 异步任务（4）
// ============================================================

/// `duplexAgentCancelAsyncTask(mcpTaskId) -> number` (0/1). Whether a live MCP
/// async-task context for that id was found and cancelled
/// (`McpAsyncTaskContext::cancel_by_task_id`, awaited on the runtime).
pub unsafe extern "C" fn async_task_cancel_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return number(env, 0);
    }
    let task_id = extract_string(env, argv[0]);
    let cancelled =
        crate::TOKIO_RUNTIME.block_on(async { McpAsyncTaskContext::cancel_by_task_id(Some(&task_id)).await });
    number(env, i64::from(cancelled))
}

/// `duplexAgentResolveAsyncTaskProgress(mcpTaskId) -> JSON | null`. The notify
/// map of the current progress payload for a live MCP async task (null when
/// none).
pub unsafe extern "C" fn async_task_resolve_progress_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let id = if argc >= 1 {
        extract_string(env, argv[0])
    } else {
        String::new()
    };
    let key = if id.is_empty() { None } else { Some(id.as_str()) };
    napi_ok_json(env, &progress_payload_json(key))
}

/// `duplexAgentEmitAsyncTaskProgressSettled(mcpTaskId, stage) -> void`.
/// Signals that a progress stage settled (`after_progress_settled`).
pub unsafe extern "C" fn async_task_progress_settled_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "duplexAgentEmitAsyncTaskProgressSettled requires (mcpTaskId, stage)",
            ERR_DUPLEX_PAYLOAD,
        );
    }
    let id = extract_string(env, argv[0]);
    let stage = extract_string(env, argv[1]);
    let key = if id.is_empty() { None } else { Some(id.as_str()) };
    after_progress_settled(key, &stage);
    undefined(env)
}

/// `duplexAgentSetAsyncTaskDelegationId(mcpTaskId, a2aTaskId) -> number` (0/1).
/// Re-binds the delegation A2A task id onto a **live** MCP async-task context
/// (0 when no such context is live). Awaited on the runtime.
pub unsafe extern "C" fn async_task_set_delegation_id_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return number(env, 0);
    }
    let mcp_task_id = extract_string(env, argv[0]);
    let a2a_task_id = extract_string(env, argv[1]);
    let found = crate::TOKIO_RUNTIME.block_on(async {
        match McpAsyncTaskContext::find_live_context(Some(&mcp_task_id)) {
            Some(ctx) => {
                ctx.refresh_delegation_a2a_task_id(Some(a2a_task_id.clone()))
                    .await;
                true
            }
            None => false,
        }
    });
    number(env, i64::from(found))
}
} // end mod napi_duplex_interaction_surface (ohos-gated)

/// The property descriptor table for the 25 B04 methods. Only meaningful under
/// OHOS (the callbacks reference NAPI symbols).
#[cfg(target_env = "ohos")]
pub fn duplex_agent_interaction_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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

    use napi_duplex_interaction_surface as s;

    vec![
        // 门控工具登记表（15）
        method!("duplexAgentSetGatedReleaseTimeoutMs", s::gated_set_release_timeout_cb),
        method!("duplexAgentParkGatedToolCall", s::gated_park_cb),
        method!("duplexAgentApproveGatedToolCall", s::gated_approve_cb),
        method!("duplexAgentMarkGatedToolCallBackground", s::gated_mark_background_cb),
        method!("duplexAgentCompleteGatedToolCall", s::gated_complete_cb),
        method!("duplexAgentGetGatedToolCall", s::gated_get_cb),
        method!("duplexAgentListResumableGatedToolCalls", s::gated_list_resumable_cb),
        method!("duplexAgentIsGatedToolCall", s::gated_is_gated_cb),
        method!("duplexAgentIsGatedToolCallWaiting", s::gated_is_waiting_cb),
        method!("duplexAgentIsGatedToolCallApproved", s::gated_is_approved_cb),
        method!("duplexAgentCanExecuteGatedToolCall", s::gated_can_execute_cb),
        method!("duplexAgentHasGatedWaitingForHost", s::gated_has_waiting_host_cb),
        method!("duplexAgentListGatedWaitingForHost", s::gated_list_waiting_host_cb),
        method!("duplexAgentListGatedApprovedForHost", s::gated_list_approved_host_cb),
        method!("duplexAgentClearGatedSession", s::gated_clear_session_cb),
        // 延迟 a2a 结算（2）
        method!("duplexAgentSetDeferredHandoffTimeoutSeconds", s::deferred_set_timeout_cb),
        method!("duplexAgentGetDeferredHandoffTimeoutSeconds", s::deferred_get_timeout_cb),
        // 远程取消（1）
        method!("duplexAgentSetRemoteA2aCancelHandler", s::remote_cancel_set_handler_cb),
        // 写回槽（2）
        method!("duplexAgentSetReplyIdBindHandler", s::reply_id_set_handler_cb),
        method!("duplexAgentSetStreamTaskBindHandler", s::stream_task_set_handler_cb),
        // 工具暴露策略（1）
        method!("duplexAgentResolveToolExposurePolicy", s::tool_exposure_resolve_cb),
        // MCP 异步任务（4）
        method!("duplexAgentCancelAsyncTask", s::async_task_cancel_cb),
        method!("duplexAgentResolveAsyncTaskProgress", s::async_task_resolve_progress_cb),
        method!("duplexAgentEmitAsyncTaskProgressSettled", s::async_task_progress_settled_cb),
        method!("duplexAgentSetAsyncTaskDelegationId", s::async_task_set_delegation_id_cb),
    ]
}

// ============================================================
// Host tests — pure logic only (no NAPI symbols).
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    // Raw literals below stay SINGLE-LINE: the naming gate's `#[cfg(test)]`
    // block-skipper tracks string state per line, so a multi-line raw string
    // would desync its brace accounting and leak these tests into the scanned
    // production surface (see `duplex_switch` B03 note).

    #[test]
    fn gated_call_json_round_trips_through_deserialize() {
        let raw = r#"{"call_id":"call-1","tool_name":"weather","status":"WAITING"}"#;
        let gated = gated_call_from_json(raw).expect("valid gated call");
        assert_eq!(gated.call_id, "call-1");
        assert_eq!(gated.tool_name.as_deref(), Some("weather"));
        let back = gated_call_json(Some(gated));
        assert_eq!(back["call_id"], "call-1");
        // `GatedToolCallStatus` serializes UPPERCASE (its serde rename).
        assert_eq!(back["status"], "WAITING");
    }

    #[test]
    fn gated_call_from_json_rejects_garbage_and_missing_id() {
        assert!(gated_call_from_json("not json").is_none());
        // `call_id` has no serde default → a JSON without it must not parse.
        assert!(gated_call_from_json(r#"{"tool_name":"x"}"#).is_none());
    }

    #[test]
    fn gated_calls_json_serializes_an_array() {
        let a = gated_call_from_json(r#"{"call_id":"a"}"#).unwrap();
        let b = gated_call_from_json(r#"{"call_id":"b","status":"APPROVED"}"#).unwrap();
        let v = gated_calls_json(vec![a, b]);
        let arr = v.as_array().expect("array");
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["call_id"], "a");
        assert_eq!(arr[1]["status"], "APPROVED");
        assert!(gated_call_json(None).is_null());
    }

    #[test]
    fn tool_exposure_normalizes_all_four_modes() {
        let none = tool_exposure_json(r#"{"mode":"none"}"#).expect("none");
        assert_eq!(none["mode"], "none");
        assert_eq!(none["allowsToolExecution"], false);

        let all = tool_exposure_json(r#"{"mode":"all"}"#).expect("all");
        assert_eq!(all["mode"], "all");
        assert_eq!(all["allowsToolExecution"], true);

        let allow =
            tool_exposure_json(r#"{"mode":"allow_list","tools":["b","a"]}"#).expect("allow");
        assert_eq!(allow["mode"], "allow_list");
        assert_eq!(allow["allow"], json!(["a", "b"])); // sorted
        let deny = tool_exposure_json(r#"{"mode":"deny_list","tools":["x"]}"#).expect("deny");
        assert_eq!(deny["mode"], "deny_list");
        assert_eq!(deny["deny"], json!(["x"]));

        assert!(tool_exposure_json("not json").is_none());
    }

    #[test]
    fn progress_payload_is_null_for_unknown_task() {
        // A made-up id has no live context → a null payload, not a panic.
        assert!(progress_payload_json(Some("no-such-task")).is_null());
        assert!(progress_payload_json(None).is_null());
    }

    #[test]
    fn interaction_clear_is_idempotent() {
        assert_eq!(clear_duplex_agent_interaction_state(), 3);
        assert_eq!(clear_duplex_agent_interaction_state(), 3);
    }
}
