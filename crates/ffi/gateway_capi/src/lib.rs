//! gateway WeChat channel → C ABI（方案：gateway_capi.md §一~§十）。
//!
//! 入口只封微信 channel；cron / feishu / TaskService / `send` / `deliver` /
//! `send_one` / prompt 拼接 / store 快照一条都不封（§四红线）。
//!
//! 在原 16 个入口之上追加第 17 个 `openjiuwen_gateway_wechat_logout`：
//! 清除本地登录态与授权绑定，回到首次接入（扫码 + 配对）流程。
//!
//! 入口语义与坑（详见 capi_include/openjiuwen_gateway/gateway_wechat.h 注释）：
//! - 登录 / 配对 / 入站三者互斥（receive_guard）：Running 状态下 login_wait /
//!   pair_wait / logout 返回 STATUS_CONFLICT，必须 stop → 登录/登出 → start。
//! - start 最长阻塞 poll_timeout+10s，timeout_ms=0 为异步模式。
//! - fail_inbound 的 needs_review=true 会永久堵死该会话，微信场景恒传 0。
//!
//! 所有入口都在 `catch_unwind` 边界内执行，panic 归一为 STATUS_INTERNAL_ERROR。

mod abi;
mod handle;
mod policy;
mod wait;

use abi::*;
use handle::WechatInstance;
use openjiuwen_gateway::{
    channel::adapters::wechat::{WechatLoginQr, WechatPairing, WechatStatus},
    channel::{ChannelHandle, InboundWork},
    model::{Binding, Target},
    types::Cancellation,
};
use serde_json::json;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;
use wait::Slice;

/* ────────────────────────── 内部工具 ────────────────────────── */

/// gateway `Error` → C 错误码（§5.4）。
fn map_error(error: *mut OpenJiuwenError, code: i32, message: impl Into<String>) -> i32 {
    unsafe { set_error(error, code, message) };
    code
}

fn map_gateway_error(error: *mut OpenJiuwenError, e: openjiuwen_gateway::Error) -> i32 {
    let code = match &e {
        openjiuwen_gateway::Error::Invalid(_) => STATUS_INVALID_ARGUMENT,
        openjiuwen_gateway::Error::Json(_) => STATUS_INVALID_JSON,
        openjiuwen_gateway::Error::NotFound(_) => STATUS_NOT_FOUND,
        openjiuwen_gateway::Error::Conflict(_) => STATUS_CONFLICT,
        openjiuwen_gateway::Error::Denied(_) => STATUS_DENIED,
        openjiuwen_gateway::Error::Io(_) | openjiuwen_gateway::Error::Service(_) => {
            STATUS_INTERNAL_ERROR
        }
    };
    map_error(error, code, e.to_string())
}

/// catch_unwind 边界：panic 不跨 ABI。
fn guard<F: FnOnce() -> i32>(error: *mut OpenJiuwenError, f: F) -> i32 {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        map_error(error, STATUS_INTERNAL_ERROR, "panic inside gateway_capi")
    })
}

/* ────────────────── OHOS musl 缺失的 unwinder 钩子 ────────────────── */
//
// Rust 的 cdylib 会静态链入 libunwind，并生成 `.init_array` 构造器去调用
// `__register_frame_info` / `__deregister_frame_info` 注册 .eh_frame。
// OHOS 的 musl 不导出这两个符号（eglibc/glibc 才有），于是形成一个未定义引用：
//
//   relocating failed: symbol not found. dso=libopenjiuwen_gateway_capi.so
//   s=__register_frame_info
//   dlopen ... failed: Error relocating ...: __register_frame_info: symbol not found
//
// 后果是 SA 的 dlopen 直接失败，SA 起不来。
//
// 早先的 workaround 是链接期加 `-Wl,--undefined=__register_frame_info`，那是错的：
// 它只是把符号保住成「未定义」，运行时照样重定位失败（甚至更容易踩到跳零 GOT）。
//
// 正确做法是**由本库自己提供 no-op 定义**：符号变成已定义，重定位立即成功。
// 之所以可以安全地什么都不做，是因为构建时用 `panic=abort` —— 没有 unwind 需求，
// .eh_frame 只对回溯/异常有用，注册与否不影响运行。
#[no_mangle]
pub extern "C" fn __register_frame_info(_begin: *const u8, _ob: *mut u8) {}

#[no_mangle]
pub extern "C" fn __deregister_frame_info(_begin: *const u8) -> *mut u8 {
    core::ptr::null_mut()
}

fn instance_or_err<'a>(
    handle: *mut OpenJiuwenWechat,
    error: *mut OpenJiuwenError,
) -> Option<&'a WechatInstance> {
    if handle.is_null() {
        map_error(error, STATUS_INVALID_ARGUMENT, "null wechat handle");
        return None;
    }
    // SAFETY: handle 由 create 以 Box::into_raw 产出，destroy 前 有效。
    Some(unsafe { &*(handle as *const WechatInstance) })
}

fn status_string(s: WechatStatus) -> &'static str {
    match s {
        WechatStatus::LoggedOut => "logged_out",
        WechatStatus::AwaitingAuthorization => "awaiting_authorization",
        WechatStatus::Connecting => "connecting",
        WechatStatus::Ready => "ready",
        WechatStatus::Reconnecting => "reconnecting",
        WechatStatus::LoginRequired => "login_required",
        WechatStatus::Stopped => "stopped",
    }
}

/// 合并 `subscribe_status` + `account_info` 的 status JSON（§5.3）。
fn status_json(instance: &WechatInstance) -> serde_json::Value {
    let state = status_string(instance.adapter.subscribe_status().borrow().clone());
    let account = instance.adapter.account_info().ok().flatten();
    let last_error = instance.last_error.lock().ok().and_then(|g| g.clone());
    json!({
        "status": state,
        "running": instance.running.lock().map(|g| g.is_some()).unwrap_or(false),
        "lastError": last_error,
        "account": account.map(|a| json!({
            "botId": a.bot_id,
            "needsLogin": a.needs_login,
        })),
    })
}

/// 错误消息里带 expired 的（二维码 / 配对码 300 s 有效期已过）。
fn is_expired(msg: &str) -> bool {
    msg.contains("expired")
}

/* ────────────────────────── 不透明句柄 ────────────────────────── */

/// 实例：adapter + store + service 槽位（= Box<WechatInstance>）。
pub struct OpenJiuwenWechat {
    _private: [u8; 0],
}
/// = Box<WechatLoginQr>；`code` 是 pub(crate)，只能经持有对象传给 login_wait。
pub struct OpenJiuwenWechatLogin {
    _private: [u8; 0],
}
/// = Box<WechatPairing>。
pub struct OpenJiuwenWechatPairing {
    _private: [u8; 0],
}

#[repr(C)]
pub struct OpenJiuwenWechatOptions {
    /// 必须 = sizeof(OpenJiuwenWechatOptions)
    pub struct_size: u32,
    /// 必填，绝对路径，设备私有目录
    pub state_dir: OpenJiuwenStringView,
    /// 可空 → "wechat"
    pub instance_id: OpenJiuwenStringView,
    /// 必填，gateway 状态 JSON 路径（带 .json.lock 独占）
    pub store_path: OpenJiuwenStringView,
    /// 可空 → https://ilinkai.weixin.qq.com
    pub api_base: OpenJiuwenStringView,
    /// 0 → 45；合法 1..=120
    pub poll_timeout_secs: u32,
    /// 0 → 86400；合法 1..=604800
    pub context_max_age_secs: u32,
    /// 0 → 86400；合法 1..=604800
    pub delivery_ttl_secs: u32,
    /// 0 → 10；合法 1..=10（gateway 硬校验上限，不可调大）
    pub messages_per_inbound: u32,
}

/* ────────────────────────── 内存释放出口 ────────────────────────── */

/// 释放 status / login_wait / poll_inbound 等返回的 OwnedJson。
/// C 侧不得用 free() 直接释放（分配器是 Rust 的 Vec）。
/// # Safety
/// `json` 必须来自本库的 out 参数，且不得重复释放（释放后置零，空指针安全）。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_free_json(json: *mut OpenJiuwenOwnedJson) {
    if let Some(json) = json.as_mut() {
        free_owned_json(json);
    }
}

/// 释放 OpenJiuwenError.message。整包 `OJ_GW_Error` 用完后调用。
/// # Safety
/// 同上；释放后置零，空指针安全。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_free_string(
    string: *mut OpenJiuwenOwnedString,
) {
    if let Some(string) = string.as_mut() {
        free_owned_string(string);
    }
}

/* ────────────────────────── 装配 / 销毁 ────────────────────────── */

/// # Safety
/// `options` 必须指向合法的 `OpenJiuwenWechatOptions`（struct_size 校验）；
/// `out`/`error` 可为空指针则不写出。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_create(
    options: *const OpenJiuwenWechatOptions,
    out: *mut *mut OpenJiuwenWechat,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(options) = options.as_ref() else {
            return map_error(error, STATUS_INVALID_ARGUMENT, "options pointer is null");
        };
        if let Err(e) = validate_struct_size(
            options.struct_size,
            std::mem::size_of::<OpenJiuwenWechatOptions>(),
            "OpenJiuwenWechatOptions",
        ) {
            return map_error(error, STATUS_INVALID_ARGUMENT, e);
        }
        let state_dir = match unsafe { string_from_view(options.state_dir) } {
            Ok(s) => s,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let store_path = match unsafe { string_from_view(options.store_path) } {
            Ok(s) if !s.is_empty() => s,
            Ok(_) => {
                return map_error(error, STATUS_INVALID_ARGUMENT, "store_path is required")
            }
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let instance_id = match unsafe { optional_string_from_view(options.instance_id) } {
            Ok(Some(s)) if !s.trim().is_empty() => s,
            Ok(_) => "wechat".to_string(),
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let api_base = match unsafe { optional_string_from_view(options.api_base) } {
            Ok(v) => v,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let instance = match WechatInstance::new(
            state_dir,
            instance_id,
            store_path,
            api_base,
            nonzero_or(options.poll_timeout_secs, 45) as u64,
            nonzero_or(options.context_max_age_secs, 86400) as u64,
            nonzero_or(options.delivery_ttl_secs, 86400) as u64,
            nonzero_or(options.messages_per_inbound, 10),
        ) {
            Ok(i) => i,
            Err(e) => return map_gateway_error(error, e),
        };
        if let Some(out) = out.as_mut() {
            *out = Box::into_raw(Box::new(instance)) as *mut OpenJiuwenWechat;
        }
        STATUS_OK
    })
}

fn nonzero_or(value: u32, default: u32) -> u32 {
    if value == 0 {
        default
    } else {
        value
    }
}

/// # Safety
/// `handle` 必须来自 `create`，且之后不得再使用（重复 destroy 空指针安全）。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_destroy(handle: *mut OpenJiuwenWechat) {
    if handle.is_null() {
        return;
    }
    // 先尽力停掉后台投递 / 长轮询（短宽限），再释放。
    let instance = handle as *mut WechatInstance;
    unsafe {
        if let Ok(mut slot) = (*instance).running.lock() {
            if let Some(mut channel) = slot.take() {
                let runtime = &(*instance).runtime;
                let _ = runtime.block_on(channel.shutdown(Duration::from_secs(1)));
            }
        }
        drop(Box::from_raw(instance));
    }
}

/* ────────────────────────── 生命周期 ────────────────────────── */

fn do_start(instance: &WechatInstance) -> openjiuwen_gateway::Result<ChannelHandle> {
    let service = instance.rebuild_service()?;
    instance.runtime.block_on(service.start())
}

/// 生命周期入口。`timeout_ms == 0` → 异步（立即返回，SA 轮询 status；失败原因
/// 进 status.lastError）；`> 0` → 阻塞等待至多 timeout_ms 毫秒。
/// 注意：start 会阻塞到「首次长轮询成功」才 ready，上限 poll_timeout+10 s。
/// # Safety
/// `handle` 必须来自 `create` 且未被 destroy。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_start(
    handle: *mut OpenJiuwenWechat,
    timeout_ms: u32,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        {
            let running = instance.running.lock().expect("running lock");
            if running.is_some() {
                return map_error(error, STATUS_CONFLICT, "wechat channel already started");
            }
        }
        instance.set_last_error(None);
        if timeout_ms == 0 {
            // 异步模式：独立线程 block_on，失败原因写 last_error 槽（§六-7）。
            // SAFETY: instance 存活到 destroy；destroy 前调用方必须保证该线程
            // 已退出（SA 单线程状态机串行化，方案 §11）。
            let ptr = handle as usize;
            std::thread::spawn(move || {
                // SAFETY: 同上，由调用方串行化保证。
                let instance = unsafe { &*(ptr as *const WechatInstance) };
                match do_start(instance) {
                    Ok(channel) => {
                        if let Ok(mut slot) = instance.running.lock() {
                            *slot = Some(channel);
                        }
                    }
                    Err(e) => instance.set_last_error(Some(e.to_string())),
                }
            });
            STATUS_OK
        } else {
            let dur = Duration::from_millis(timeout_ms.max(1) as u64);
            let service = match instance.rebuild_service() {
                Ok(s) => s,
                Err(e) => return map_gateway_error(error, e),
            };
            match instance
                .runtime
                .block_on(async { tokio::time::timeout(dur, service.start()).await })
            {
                Ok(Ok(mut channel)) => {
                    if let Ok(mut slot) = instance.running.lock() {
                        *slot = Some(channel);
                    }
                    STATUS_OK
                }
                Ok(Err(e)) => map_gateway_error(error, e),
                Err(_elapsed) => map_error(
                    error,
                    STATUS_TIMEOUT,
                    "start not ready within timeout_ms; poll status",
                ),
            }
        }
    })
}

/// `grace_ms` 为出站队列 drain 宽限。
/// # Safety
/// `handle` 必须来自 `create` 且未被 destroy。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_stop(
    handle: *mut OpenJiuwenWechat,
    grace_ms: u32,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(_) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        // SAFETY: 以下 &mut 借用唯一（stop 与 start/destroy 由调用方串行化）。
        let instance = unsafe { &mut *(handle as *mut WechatInstance) };
        let channel = instance.running.lock().expect("running lock").take();
        let Some(mut channel) = channel else {
            return map_error(error, STATUS_CONFLICT, "wechat channel not started");
        };
        let grace = Duration::from_millis(grace_ms as u64);
        match instance.runtime.block_on(channel.shutdown(grace)) {
            Ok(()) => STATUS_OK,
            Err(e) => map_gateway_error(error, e),
        }
    })
}

/// 合并 `subscribe_status` + `account_info`：`{status, running, lastError, account}`。
/// # Safety
/// `out` 可为空指针则不写出。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_status(
    handle: *mut OpenJiuwenWechat,
    out: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        let value = status_json(instance);
        match unsafe { write_json(out, &value) } {
            Ok(()) => STATUS_OK,
            Err(e) => map_error(error, STATUS_INTERNAL_ERROR, e),
        }
    })
}

/* ────────────────────────── 扫码登录 ────────────────────────── */

/// # Safety
/// `info` / `error` 可为空指针则不写出。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_login_begin(
    handle: *mut OpenJiuwenWechat,
    out: *mut *mut OpenJiuwenWechatLogin,
    info: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        let cancel = Cancellation::default();
        match instance.runtime.block_on(instance.adapter.request_login(&cancel)) {
            Ok(qr) => {
                let value = json!({"display": qr.display, "expiresInSecs": 300});
                if let Some(out) = out.as_mut() {
                    *out = Box::into_raw(Box::new(qr)) as *mut OpenJiuwenWechatLogin;
                }
                match unsafe { write_json(info, &value) } {
                    Ok(()) => STATUS_OK,
                    Err(e) => map_error(error, STATUS_INTERNAL_ERROR, e),
                }
            }
            Err(e) => map_gateway_error(error, e),
        }
    })
}

/// 切片等待扫码结果（每次至多 timeout_ms 毫秒）。
/// 返回 `STATUS_TIMEOUT` 且 out=`{"state":"pending"}` 表示本轮结束、可重入；
/// `{"state":"expired"}` + `STATUS_LOGIN_REQUIRED` 表示二维码过期，需重新 begin。
/// # Safety
/// `qr` 必须来自 `login_begin` 且未 free。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_login_wait(
    handle: *mut OpenJiuwenWechat,
    qr: *const OpenJiuwenWechatLogin,
    timeout_ms: u32,
    out: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        if qr.is_null() {
            return map_error(error, STATUS_INVALID_ARGUMENT, "null login handle");
        }
        // SAFETY: qr 来自 login_begin，调用方保证 login_free 之前有效。
        let login: &WechatLoginQr = unsafe { &*(qr as *const WechatLoginQr) };
        let cancel = Cancellation::default();
        let fut = instance.adapter.finish_login(login, &cancel);
        match wait::slice(&instance.runtime, timeout_ms, &cancel, fut) {
            Slice::Pending => {
                let value = json!({"state": "pending"});
                let _ = unsafe { write_json(out, &value) };
                STATUS_TIMEOUT
            }
            Slice::Done(Ok(account)) => {
                let value = json!({"state": "confirmed", "botId": account.bot_id});
                match unsafe { write_json(out, &value) } {
                    Ok(()) => STATUS_OK,
                    Err(e) => map_error(error, STATUS_INTERNAL_ERROR, e),
                }
            }
            Slice::Done(Err(e)) => {
                let msg = e.to_string();
                if is_expired(&msg) {
                    let value = json!({"state": "expired"});
                    let _ = unsafe { write_json(out, &value) };
                    map_error(error, STATUS_LOGIN_REQUIRED, msg)
                } else {
                    map_gateway_error(error, e)
                }
            }
        }
    })
}

/// 空指针安全，可重复调用。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_login_free(qr: *mut OpenJiuwenWechatLogin) {
    if !qr.is_null() {
        drop(Box::from_raw(qr as *mut WechatLoginQr));
    }
}

/* ────────────────────────── 私聊授权 ────────────────────────── */

/// 配对码 300 s 有效；配对与登录 / 入站互斥，只能在未 start 状态下进行。
/// # Safety
/// `info` / `error` 可为空指针则不写出。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_pair_begin(
    handle: *mut OpenJiuwenWechat,
    owner: OpenJiuwenStringView,
    out: *mut *mut OpenJiuwenWechatPairing,
    info: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        // 仅校验句柄有效性；配对码生成不依赖实例。
        let Some(_) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        let owner = match unsafe { string_from_view(owner) } {
            Ok(s) => s,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        match WechatPairing::new(owner) {
            Ok(pairing) => {
                let value = json!({"code": pairing.code(), "expiresInSecs": 300});
                if let Some(out) = out.as_mut() {
                    *out = Box::into_raw(Box::new(pairing)) as *mut OpenJiuwenWechatPairing;
                }
                match unsafe { write_json(info, &value) } {
                    Ok(()) => STATUS_OK,
                    Err(e) => map_error(error, STATUS_INTERNAL_ERROR, e),
                }
            }
            Err(e) => map_gateway_error(error, e),
        }
    })
}

/// 切片等待用户在微信私聊发送配对码。`STATUS_TIMEOUT`+pending 可重入。
/// # Safety
/// `pairing` 必须来自 `pair_begin` 且未 free。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_pair_wait(
    handle: *mut OpenJiuwenWechat,
    pairing: *const OpenJiuwenWechatPairing,
    timeout_ms: u32,
    out: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        if pairing.is_null() {
            return map_error(error, STATUS_INVALID_ARGUMENT, "null pairing handle");
        }
        // SAFETY: pairing 来自 pair_begin，调用方保证 pair_free 之前有效。
        let pairing: &WechatPairing = unsafe { &*(pairing as *const WechatPairing) };
        let cancel = Cancellation::default();
        let fut = instance.adapter.pair(pairing, cancel.clone());
        match wait::slice(&instance.runtime, timeout_ms, &cancel, fut) {
            Slice::Pending => {
                let value = json!({"state": "pending"});
                let _ = unsafe { write_json(out, &value) };
                STATUS_TIMEOUT
            }
            Slice::Done(Ok(())) => {
                let bindings = instance.adapter.bindings().unwrap_or_default();
                let value = json!({"state": "paired", "bindings": bindings});
                match unsafe { write_json(out, &value) } {
                    Ok(()) => STATUS_OK,
                    Err(e) => map_error(error, STATUS_INTERNAL_ERROR, e),
                }
            }
            Slice::Done(Err(e)) => {
                let msg = e.to_string();
                if is_expired(&msg) {
                    let value = json!({"state": "expired"});
                    let _ = unsafe { write_json(out, &value) };
                    map_error(error, STATUS_LOGIN_REQUIRED, msg)
                } else {
                    map_gateway_error(error, e)
                }
            }
        }
    })
}

/// 空指针安全，可重复调用。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_pair_free(
    pairing: *mut OpenJiuwenWechatPairing,
) {
    if !pairing.is_null() {
        drop(Box::from_raw(pairing as *mut WechatPairing));
    }
}

/* ────────────────────────── 已授权用户 ────────────────────────── */

/// 返回 `{wxid: owner, ...}`。
/// # Safety
/// `out` 可为空指针则不写出。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_bindings(
    handle: *mut OpenJiuwenWechat,
    out: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        match instance.adapter.bindings() {
            Ok(bindings) => match unsafe { write_json(out, &serde_json::json!(bindings)) } {
                Ok(()) => STATUS_OK,
                Err(e) => map_error(error, STATUS_INTERNAL_ERROR, e),
            },
            Err(e) => map_gateway_error(error, e),
        }
    })
}

/* ────────────────────────── 登出 / 解除授权 ────────────────────────── */

/// 清除本地登录态与全部授权绑定，回到首次接入（扫码 + 配对）流程。
///
/// 语义：
/// - 只改本地 `session.json`：不通知微信服务端，旧 bot token 留在服务端自然过期。
/// - 与登录 / 配对 / 入站三者互斥（gateway 内部 `receive_guard`），因此调用前
///   必须先 `stop`；Running 状态下返回 `STATUS_CONFLICT(-7)`。
/// - 同时清掉游标 / context 凭据 / 去重历史 / 投递进度，避免新账号继承旧账号的
///   偏移量与配额。
/// - 成功后 `status` 变为 `logged_out`，`bindings` 为空。
///
/// # Safety
/// `handle` 必须来自 `create` 且未被 destroy。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_logout(
    handle: *mut OpenJiuwenWechat,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        match instance.adapter.logout() {
            Ok(()) => STATUS_OK,
            Err(e) => map_gateway_error(error, e),
        }
    })
}

/* ────────────────────────── 入站工作 ────────────────────────── */

fn inbound_work_json(work: &InboundWork) -> serde_json::Value {
    json!({
        "workId": work.work_id,
        "conversationId": work.conversation_id,
        "owner": work.owner,
        "prompt": work.prompt,
        "createdAt": work.created_at,
    })
}

/// 取出至多 `limit` 条入站工作（置 Running，天然防重复领取）。
/// 注意：poll 不启动也能调（返回 []）；判「是否运行」只看 status.running。
/// # Safety
/// `out` 可为空指针则不写出。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_poll_inbound(
    handle: *mut OpenJiuwenWechat,
    limit: u32,
    out: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        let service = match instance.rebuild_service() {
            Ok(s) => s,
            Err(e) => return map_gateway_error(error, e),
        };
        match service.poll_inbound(&instance.instance_id, limit as usize) {
            Ok(works) => {
                let value = serde_json::Value::Array(works.iter().map(inbound_work_json).collect());
                match unsafe { write_json(out, &value) } {
                    Ok(()) => STATUS_OK,
                    Err(e) => map_error(error, STATUS_INTERNAL_ERROR, e),
                }
            }
            Err(e) => map_gateway_error(error, e),
        }
    })
}

/// 唯一的回复落点：WorkItem → Completed → outbox 入队 → 后台循环回发微信。
/// `reply` 必须是 HAP 清洗后的人话。
/// # Safety
/// `work_id` / `reply` 必须是合法 UTF-8 视图。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_complete_inbound(
    handle: *mut OpenJiuwenWechat,
    work_id: OpenJiuwenStringView,
    reply: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        let work_id = match unsafe { string_from_view(work_id) } {
            Ok(s) => s,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let reply = match unsafe { string_from_view(reply) } {
            Ok(s) => s,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let service = match instance.rebuild_service() {
            Ok(s) => s,
            Err(e) => return map_gateway_error(error, e),
        };
        match service.complete_inbound(&work_id, &reply) {
            Ok(()) => STATUS_OK,
            Err(e) => map_gateway_error(error, e),
        }
    })
}

/// 回写失败。`needs_review` 恒传 0：传非 0 会让该会话再也取不到新消息。
/// # Safety
/// `work_id` / `error` 必须是合法 UTF-8 视图。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_fail_inbound(
    handle: *mut OpenJiuwenWechat,
    work_id: OpenJiuwenStringView,
    err_view: OpenJiuwenStringView,
    needs_review: i32,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        let work_id = match unsafe { string_from_view(work_id) } {
            Ok(s) => s,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let message = match unsafe { string_from_view(err_view) } {
            Ok(s) => s,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let service = match instance.rebuild_service() {
            Ok(s) => s,
            Err(e) => return map_gateway_error(error, e),
        };
        match service.fail_inbound(&work_id, &message, needs_review != 0) {
            Ok(()) => STATUS_OK,
            Err(e) => map_gateway_error(error, e),
        }
    })
}

/* ────────────────────────── 主动排队文本 ────────────────────────── */

/// 排队一条主动文本（入队即返回；真正发送在后台 outbox 循环，可能因
/// context_token 约束被 Deferred 挂起重试）。`key` 是调用方生成的幂等键，
/// 同 key 不同内容会 Conflict。本期微信链路无调用点（§3.8）。
/// # Safety
/// 三个视图必须是合法 UTF-8。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_gateway_wechat_send_text(
    handle: *mut OpenJiuwenWechat,
    conversation_id: OpenJiuwenStringView,
    key: OpenJiuwenStringView,
    text: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    guard(error, || {
        unsafe { clear_error(error) };
        let Some(instance) = instance_or_err(handle, error) else {
            return STATUS_INVALID_ARGUMENT;
        };
        let conversation_id = match unsafe { string_from_view(conversation_id) } {
            Ok(s) => s,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let key = match unsafe { string_from_view(key) } {
            Ok(s) => s,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let text = match unsafe { string_from_view(text) } {
            Ok(s) => s,
            Err(e) => return map_error(error, STATUS_INVALID_ARGUMENT, e),
        };
        let owner = match instance.adapter.bindings().and_then(|b| {
            b.get(&conversation_id)
                .cloned()
                .ok_or_else(|| openjiuwen_gateway::Error::NotFound(conversation_id.clone()))
        }) {
            Ok(o) => o,
            Err(e) => return map_gateway_error(error, e),
        };
        let bot_id = instance
            .adapter
            .account_info()
            .ok()
            .flatten()
            .map(|a| a.bot_id)
            .unwrap_or_default();
        let binding = Binding {
            owner,
            target: Target {
                instance_id: instance.instance_id.clone(),
                tenant_id: bot_id,
                conversation_id,
                thread_id: None,
            },
        };
        let now = instance.clock.now();
        let service = match instance.rebuild_service() {
            Ok(s) => s,
            Err(e) => return map_gateway_error(error, e),
        };
        match service.outbox().enqueue(key, binding, text, now) {
            Ok(_) => STATUS_OK,
            Err(e) => map_gateway_error(error, e),
        }
    })
}
