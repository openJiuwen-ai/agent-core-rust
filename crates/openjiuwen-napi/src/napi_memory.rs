//! B08 — `memory` 面（openjiuwen-napi 接口规范 §3 / §4 / §7）。
//!
//! # 可达面：`memory::external` 的**具体 provider**，共 **14** 个接口
//!
//! `memory.rs` 的门面（2026-10-11 的 C12 收窄）对外给的是**五个引擎级分组**
//! （`long_term` / `graph` / `lite` / `external` / `dreaming`）+ 三个根项
//! （`long_term_memory_contract` / `memory_events` / `errors`）。开批前按 B06/B07
//! 的定式 `grep '^pub use\|^pub mod'` 定边界，逐组验**「构造得出来吗」**，结论如下
//! ——**四个引擎组在 crate 外一律不可构造**，因构造参数是 `pub(crate)` 的注入面：
//!
//! | 组 | 不可构造的构造参数 | 实现在哪 |
//! |---|---|---|
//! | `long_term` | `Arc<dyn BaseMemoryIndex>` / `Arc<dyn BaseDbStore>` / `Arc<dyn Embedding>` | `store::index` / `store::db` / `store::embedding`（皆 `pub(crate)`） |
//! | `graph` | `Arc<dyn MemoryGraphStore>` | `memory/graph/`（`graph` 组自身，未转出实现） |
//! | `lite` | `Arc<dyn WorkspaceView>` | `memory/lite/workspace_view.rs`（注入面） |
//! | `dreaming` | `SweepFn` / `BusyChecker` 闭包 | 注入面 |
//!
//! **要害**：`LongTermMemory::set_config` **硬要求 `self.memory_index`**
//! （缺则报 `memory_index must be provided (via set_memory_index or register_store)`），
//! 而 `BaseMemoryIndex` 的全部实现（`store::index::simple::SimpleMemoryIndex`、
//! `store::testing::InMemoryMemoryIndex`）都在 `pub(crate)` 模块里 ⇒ **外部 crate
//! 连名字都命名不出**（不能 `use`、不能构造、不能实现）。`Embedding` / `BaseDbStore`
//! 同理。这不是本文自行收窄的边界，是 **core 结构给的**（同 B06 的结论）。
//!
//! 根项也不可用：`long_term_memory_contract` 是与 workflow 资源组件共用的**契约镜像**
//! + 注入 trait（实现即引擎，不可达）；`memory_events` 是**注入 sink**（引擎回调它，
//! 而引擎不可达）；`errors` 只造 `BaseError`（**故本批不需要任何 memory 专属 A 类号**）。
//!
//! ⇒ 真正**可达且可构造**的只有 [`memory::external`] 的两个具体 provider：
//! [`Mem0MemoryProvider`]（经 mem0 REST，**本批全部 14 面都在它上面**）与
//! `OpenJiuwenMemoryProvider`（`new` 要四个不可达句柄，`empty()` 造出来 `is_available`
//! 恒 `false`、`initialize` 直接放弃 ⇒ **不给宿主**）。接口 trait [`MemoryProvider`]
//! 与三个值类型（`ProviderCallContext` / `SystemPromptBlock`）随之一并可达。
//!
//! **本批只有 mem0 一个 provider** ⇒ 命名把这一点写进名词（`Mem0Provider`），
//! 不假装存在一个通用的 `memoryCreate`（那会承诺三个做不到的引擎）。
//!
//! # 语义未跨边界的项（写进规范 §11 C 类）
//!
//! * 三个引擎（`long_term` / `graph` / `lite`）+ `dreaming` —— 见上表。
//! * `OpenJiuwenMemoryProvider` —— 不可构造 / 造出来是空壳（见上）。
//! * `HttpMem0Client` + `Mem0Client` trait —— 是 provider 的**默认后端**与
//!   **测试替身缝**（`Mem0MemoryProvider::with_client`）。napi 侧**没有任何注入自定义
//!   `Mem0Client` 的通道**（那需要一个 Rust trait 实现，宿主写不了），单独暴露一个
//!   裸 client 也没有消费方 ⇒ 不跨边界。
//! * `memory_events` 的 `MemoryEventSink` —— 宿主实现不了（Rust trait），引擎也不可达。
//! * `long_term_memory_contract` 的 `LongTermMemory` trait —— 实现即引擎（不可达）。
//!
//! # 同步 / 异步（B05 的死锁判据：**本批没有任何宿主回调**）
//!
//! `Mem0MemoryProvider` 的全部方法要么是纯本地（`name` / `is_available` /
//! `is_initialized` / `get_tool_schemas` / `system_prompt_block`），要么只走
//! **mem0 REST**（`initialize` / `handle_tool_call` / `prefetch` / `sync_turn` /
//! `on_session_end` / `shutdown`）。**没有一条路径会回调宿主** ⇒ 异步面一律
//! `TOKIO_RUNTIME.block_on`，**不 spawn、不建 tsfn、不加 `…Async` 后缀**——与
//! `a2aSendMessage` / `mcpCallTool` / `sysOperationExecuteCmd` 同口径（三个都比
//! mem0 的一次 REST 调用更慢，也都是同步 `block_on`）。
//!
//! `queuePrefetch` 也是同步面：`Mem0MemoryProvider::queue_prefetch` 体里**一个
//! `.await` 都没有**（`tokio::spawn` 之后就返回），`block_on` 立即回。
//!
//! # 句柄（规范 §5.1）
//!
//! `Mem0MemoryProvider` 是**纯资源**（句柄即 u64 自增；`userId` / `agentId` 是配置
//! 不是身份，两个 provider 可以共享同一对 id）⇒ 走 u64 单调 handle，与 B02–B07 同口径。
//! 登记表是**一把 `std::sync::Mutex`**（provider 自身靠内部 `Mutex`/`Atomic*` 做可变性，
//! 不需要外层 `tokio::sync::Mutex`）⇒ 临界区只做 get/insert/remove，克隆 `Arc` 即出锁，
//! **绝不在持锁时做网络 IO**；`block_on` 一律在**已出锁**之后。
//!
//! # JSON 边界协议（规范 §4）
//!
//! * 位置入参；`contextJson` / `argsJson` / `messagesJson` 是 JSON 字符串，
//!   解析失败报 `ERR_MEMORY_PAYLOAD`。**可选参数**（`contextJson` / `topK`）
//!   缺省 / 空串 / `undefined` 一律读作「用 provider 现值」。
//! * 返回：建句柄 → `number`；`memoryDestroyMem0Provider` → `void`；
//!   `memoryIs*` → `number`（0/1，M2 口径：失败**也**读 `0`）。
//! * **`memoryHandleMem0ProviderToolCall` 多解一层**：core 的 `handle_tool_call`
//!   返回的 `String` **本身是一份 JSON 文档**（`{"result":…}` / `{"error":…}`），
//!   故边界上**解包一层**（解不出 JSON 时退回原串）——宿主 `JSON.parse` 一次即可。
//!   `memoryPrefetchMem0Provider` 返回的是**纯文本块**（`## Mem0 Memory\n- …`），
//!   按普通字符串走（`Value::String`），**不解包**。
//! * `system_prompt_block` 是 `SystemPromptBlock` 枚举：`Text(s)` → JSON 字符串，
//!   `Localized(map)` → JSON 对象（mem0 恒为 `Text`）。
//!
//! # 错误码（规范 §7.3，段 `120800`–`120899`）
//!
//! | 号 | 常量 | 语义 |
//! |---|---|---|
//! | `120800` | `ERR_MEMORY_HANDLE` | provider 句柄无登记 |
//! | `120801` | `ERR_MEMORY_PAYLOAD` | 入参缺失，或其 JSON 解析不出 / 形状不对 |
//!
//! **为什么只要两个号**：mem0 面的失败几乎全是 **A 类**——`initialize` 缺 API key
//! 报 `MemorySetConfigExecutionError`（158007），REST 失败由 provider **自己吞掉**
//! （`prefetch` / `sync_turn` 记 breaker 后返回 `Ok`，`handle_tool_call` 把错误编进
//! `{"error":…}` 文档），只有 `initialize` 会把 `Err(BaseError)` 透出来。A 类号
//! 「FFI 不得重编」（§7.1 铁律）⇒ 一律 `BaseError::to_dict()` 原样透传，B 类段只留
//! 上面两个本层自产的号。**建 provider 本身不会失败**（`Mem0MemoryProvider::new`
//! 是纯构造），故**没有** `CREATE` 号——这是与 B07 `ERR_MULTI_AGENT_CREATE` 的区别。

#![cfg_attr(not(target_env = "ohos"), allow(dead_code, unused_imports))]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};

use openjiuwen_core::memory::external::{
    Mem0MemoryProvider, MemoryProvider, ProviderCallContext, SystemPromptBlock,
};

// ============================================================
// 进程状态：一张句柄登记表
// ============================================================

lazy_static::lazy_static! {
    /// handle → mem0 provider。
    ///
    /// 存 `Arc<Mem0MemoryProvider>`（不是 `dyn MemoryProvider`）：`queue_prefetch`
    /// 的接收者是 `self: &Arc<Self>`，只有具体类型才调得动；且本批**只有这一个
    /// provider**，没有多态调用的需要。
    static ref MEMORY_PROVIDER_REGISTRY: Mutex<HashMap<u64, Arc<Mem0MemoryProvider>>> =
        Mutex::new(HashMap::new());
}

/// 单调句柄源（从 1 起——`0` 在调用方眼里读作「没句柄」）。
static NEXT_MEMORY_PROVIDER_ID: AtomicU64 = AtomicU64::new(1);

fn next_handle() -> u64 {
    NEXT_MEMORY_PROVIDER_ID.fetch_add(1, Ordering::SeqCst)
}

/// 登记一个 provider，回句柄。构造不会失败，故本函数是**全函数**。
pub(crate) fn register_mem0_provider(provider: Arc<Mem0MemoryProvider>) -> u64 {
    let handle = next_handle();
    MEMORY_PROVIDER_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(handle, provider);
    handle
}

/// 解句柄（克隆 `Arc` 出锁——网络 IO 绝不在持锁时做）。
pub(crate) fn get_mem0_provider(handle: u64) -> Option<Arc<Mem0MemoryProvider>> {
    MEMORY_PROVIDER_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&handle)
        .cloned()
}

/// 销句柄。`true` = 原本在册（幂等，与 a2a / mcp / workflow / store / team 的销号契约同形）。
pub(crate) fn remove_mem0_provider(handle: u64) -> bool {
    MEMORY_PROVIDER_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&handle)
        .is_some()
}

/// env 析构（规范 §8）：清空登记表。
///
/// drop 一个 `Mem0MemoryProvider` 会连带 drop 它的 `prefetch_task`（`JoinHandle`）
/// 与内部 `Mutex<Option<Arc<dyn Mem0Client>>>`——都是**同步** drop，**不可 `block_on`**
/// （同 `napi_cleanup` 的安全注记）。被 abort 的 warm-up 任务由 tokio 运行时回收。
pub(crate) fn clear_memory_registry() -> usize {
    let mut table = MEMORY_PROVIDER_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let n = table.len();
    table.clear();
    n
}

// ============================================================
// 纯逻辑助手（host 可测；不引用任何 NAPI 符号）
// ============================================================

/// `contextJson` → `ProviderCallContext`。
///
/// 缺省 / 空串 → 空 context（三个 id 都「保持 provider 现值」，即上游
/// `kwargs.get(key, self._<key>)` 的缺省分支）。不认识字段**忽略**；
/// 形状不是对象即报错。
pub(crate) fn parse_call_context(raw: Option<&str>) -> Result<ProviderCallContext, String> {
    let mut ctx = ProviderCallContext::new();
    let Some(raw) = raw else { return Ok(ctx) };
    if raw.trim().is_empty() {
        return Ok(ctx);
    }
    let parsed: Value = serde_json::from_str(raw)
        .map_err(|e| format!("contextJson is not valid JSON: {e}"))?;
    let map = parsed
        .as_object()
        .ok_or_else(|| "contextJson must be a JSON object".to_string())?;
    if let Some(v) = map.get("userId").and_then(Value::as_str) {
        ctx.user_id = Some(v.to_string());
    }
    if let Some(v) = map.get("scopeId").and_then(Value::as_str) {
        ctx.scope_id = Some(v.to_string());
    }
    if let Some(v) = map.get("sessionId").and_then(Value::as_str) {
        ctx.session_id = Some(v.to_string());
    }
    Ok(ctx)
}

/// `argsJson` → `handle_tool_call` 的 args map。
///
/// 缺省 / 空串 → 空 map（合法入参：core 按缺字段报 `{"error":"Missing required
/// parameter: …"}` 文档，不 panic）。非对象即报错。
pub(crate) fn parse_tool_args(raw: Option<&str>) -> Result<Map<String, Value>, String> {
    let Some(raw) = raw else { return Ok(Map::new()) };
    if raw.trim().is_empty() {
        return Ok(Map::new());
    }
    let parsed: Value = serde_json::from_str(raw)
        .map_err(|e| format!("argsJson is not valid JSON: {e}"))?;
    parsed
        .as_object()
        .cloned()
        .ok_or_else(|| "argsJson must be a JSON object".to_string())
}

/// `messagesJson` → `on_session_end` 的消息数组。必须是 JSON **数组**。
pub(crate) fn parse_messages(raw: &str) -> Result<Vec<Value>, String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|e| format!("messagesJson is not valid JSON: {e}"))?;
    parsed
        .as_array()
        .cloned()
        .ok_or_else(|| "messagesJson must be a JSON array".to_string())
}

/// `SystemPromptBlock` → JSON：`Text` 出字符串、`Localized` 出对象。
pub(crate) fn system_prompt_block_to_json(block: &SystemPromptBlock) -> Value {
    match block {
        SystemPromptBlock::Text(text) => Value::String(text.clone()),
        SystemPromptBlock::Localized(map) => {
            let mut obj = Map::new();
            for (code, text) in map {
                obj.insert(code.clone(), Value::String(text.clone()));
            }
            Value::Object(obj)
        }
    }
}

/// core 的 `handle_tool_call` 回的是**一份 JSON 文档**（`{"result":…}` /
/// `{"error":…}`）⇒ 边界上解包一层；解不出 JSON 时退回原串（防御性，core 现状
/// 恒为可解析文档）。
pub(crate) fn json_document_or_text(raw: String) -> Value {
    serde_json::from_str::<Value>(&raw).unwrap_or(Value::String(raw))
}

// ============================================================
// OHOS-gated FFI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_memory_surface {
#![allow(dead_code)]

use super::*;

use crate::napi_helpers::{extract_string, napi_error_json, napi_ok_json, napi_result_or_error};
use crate::napi_error_codes::{ERR_MEMORY_HANDLE, ERR_MEMORY_PAYLOAD};
use crate::{napi_env, napi_status, napi_value};

// ------------------------------------------------------------
// 参数 / 返回值小工具（与 B02–B07 同形）
// ------------------------------------------------------------

unsafe fn read_args(
    env: napi_env,
    info: crate::napi_callback_info,
    argv: &mut [napi_value],
) -> usize {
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

unsafe fn undefined(env: napi_env) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut out);
    out
}

/// Return an `i64` as an ArkTS `number`.
unsafe fn int64_value(env: napi_env, n: i64) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_int64(env, n, &mut out);
    out
}

/// Return a boolean as an ArkTS `number` (0/1) — the M2 boolean convention.
unsafe fn boolean_value(env: napi_env, b: bool) -> napi_value {
    int64_value(env, i64::from(b))
}

/// Read a `number` handle arg.
unsafe fn handle_arg(env: napi_env, value: napi_value) -> u64 {
    if value.is_null() {
        return 0;
    }
    let mut out: i64 = 0;
    let _ = crate::napi_get_value_int64(env, value, &mut out);
    out.max(0) as u64
}

/// Read a `boolean` positional arg (absent / non-boolean → `false`).
unsafe fn boolean_arg(env: napi_env, value: napi_value) -> bool {
    if value.is_null() {
        return false;
    }
    let mut b: bool = false;
    crate::napi_get_value_bool(env, value, &mut b) == napi_status::ok && b
}

/// An optional string positional arg (absent → `None`; an explicit `undefined`
/// reads as the empty string, which the parsers treat as "not set").
unsafe fn opt_arg_string(env: napi_env, argv: &[napi_value], idx: usize) -> Option<String> {
    let value = *argv.get(idx)?;
    if value.is_null() {
        return None;
    }
    Some(extract_string(env, value))
}

/// An optional positive-integer positional arg (absent / non-number / `<= 0` →
/// `None`). Used for `topK`.
unsafe fn opt_u64(env: napi_env, argv: &[napi_value], idx: usize) -> Option<u64> {
    let value = *argv.get(idx)?;
    if value.is_null() {
        return None;
    }
    let mut out: i64 = 0;
    if crate::napi_get_value_int64(env, value, &mut out) != napi_status::ok {
        return None;
    }
    if out <= 0 {
        None
    } else {
        Some(out as u64)
    }
}

/// A builder call's success payload (same shape as B05–B07).
fn ok_payload() -> Value {
    json!({"result_type": "ok"})
}

unsafe fn ok_ack(env: napi_env) -> napi_value {
    napi_ok_json(env, &ok_payload())
}

/// Standard "handle not registered" error.
unsafe fn not_found(env: napi_env, handle: u64) -> napi_value {
    napi_error_json(
        env,
        &format!("memory provider handle {handle} not found"),
        ERR_MEMORY_HANDLE,
    )
}

/// Standard payload error.
unsafe fn payload_error(env: napi_env, message: &str) -> napi_value {
    napi_error_json(env, message, ERR_MEMORY_PAYLOAD)
}

// ============================================================
// 句柄生命周期（2）
// ============================================================

/// `memoryCreateMem0Provider(apiKey, userId?, agentId?, rerank?) -> number`.
///
/// core `Mem0MemoryProvider::new(api_key, user_id, agent_id, rerank)`。构造**不会
/// 失败**；`apiKey` 为空**也不拦**（`is_available` 会读 `0`，`initialize` 会报 A 类
/// `MemorySetConfigExecutionError`——让宿主自己看得见，而不是在边界上猜）。
pub unsafe extern "C" fn memory_create_mem0_provider_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(
            env,
            "memoryCreateMem0Provider requires (apiKey, userId?, agentId?, rerank?)",
        );
    }
    let api_key = extract_string(env, argv[0]);
    let user_id = if argc > 1 {
        extract_string(env, argv[1])
    } else {
        String::new()
    };
    let agent_id = if argc > 2 {
        extract_string(env, argv[2])
    } else {
        String::new()
    };
    let rerank = argc > 3 && boolean_arg(env, argv[3]);
    let provider = Arc::new(Mem0MemoryProvider::new(
        api_key, user_id, agent_id, rerank,
    ));
    int64_value(env, register_mem0_provider(provider) as i64)
}

/// `memoryDestroyMem0Provider(handle) -> void`. 幂等。
///
/// 只销句柄登记（drop `Arc`）。**不等价于 `memoryShutdownMem0Provider`**——后者是
/// core 的 `shutdown()`（取消 warm-up、丢客户端、复位 `is_initialized`），宿主若要
/// 优雅收尾应先 shutdown 再 destroy。
pub unsafe extern "C" fn memory_destroy_mem0_provider_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        remove_mem0_provider(handle_arg(env, argv[0]));
    }
    undefined(env)
}

// ============================================================
// provider 面（12）
// ============================================================

/// `memoryInitializeMem0Provider(handle, contextJson?) -> {"result_type":"ok"}`.
///
/// core `MemoryProvider::initialize(&ProviderCallContext)`。`contextJson` 的
/// `userId` 会覆盖 provider 记住的 userId；缺 API key 时报 A 类错误（透传）。
pub unsafe extern "C" fn memory_initialize_mem0_provider_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(
            env,
            "memoryInitializeMem0Provider requires (handle, contextJson?)",
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    let ctx = match parse_call_context(opt_arg_string(env, &argv, 1).as_deref()) {
        Ok(ctx) => ctx,
        Err(e) => return payload_error(env, &format!("memoryInitializeMem0Provider: {e}")),
    };
    let outcome = crate::TOKIO_RUNTIME.block_on(async { provider.initialize(&ctx).await });
    napi_result_or_error(env, outcome.map(|_| ok_payload()))
}

/// `memoryGetMem0ProviderName(handle) -> string` (core `name`) — 恒 `"mem0"`。
/// 走 JSON 编码（同 `workflowDraw`：返回的是 JSON 字符串 `"mem0"`）。
pub unsafe extern "C" fn memory_get_mem0_provider_name_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "memoryGetMem0ProviderName requires (handle)");
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    napi_result_or_error(env, Ok(Value::String(provider.name().to_string())))
}

/// `memoryIsMem0ProviderAvailable(handle) -> number (0/1)` (core `is_available`) —
/// 「配了 API key」。**失败（含句柄无登记）也读 `0`**（M2 口径）。
pub unsafe extern "C" fn memory_is_mem0_provider_available_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return boolean_value(env, false);
    }
    match get_mem0_provider(handle_arg(env, argv[0])) {
        Some(provider) => boolean_value(env, provider.is_available()),
        None => boolean_value(env, false),
    }
}

/// `memoryIsMem0ProviderInitialized(handle) -> number (0/1)` (core
/// `is_initialized`). 失败也读 `0`。
pub unsafe extern "C" fn memory_is_mem0_provider_initialized_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return boolean_value(env, false);
    }
    match get_mem0_provider(handle_arg(env, argv[0])) {
        Some(provider) => boolean_value(env, provider.is_initialized()),
        None => boolean_value(env, false),
    }
}

/// `memoryGetMem0ProviderToolSchemas(handle) -> string` (core `get_tool_schemas`) —
/// OpenAI 风格工具描述的 JSON 数组（mem0 恒为 profile / search / conclude 三条）。
pub unsafe extern "C" fn memory_get_mem0_provider_tool_schemas_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "memoryGetMem0ProviderToolSchemas requires (handle)");
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    napi_result_or_error(env, Ok(Value::Array(provider.get_tool_schemas())))
}

/// `memoryGetMem0ProviderSystemPromptBlock(handle) -> string` (core
/// `system_prompt_block`) — mem0 恒为 `Text`（出 JSON 字符串）；`Localized`
/// 变体会出 JSON 对象。
pub unsafe extern "C" fn memory_get_mem0_provider_system_prompt_block_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(
            env,
            "memoryGetMem0ProviderSystemPromptBlock requires (handle)",
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    napi_result_or_error(
        env,
        Ok(system_prompt_block_to_json(&provider.system_prompt_block())),
    )
}

/// `memoryHandleMem0ProviderToolCall(handle, toolName, argsJson?) -> string`
/// (core `handle_tool_call`)。
///
/// 工具名：`mem0_profile` / `mem0_search` / `mem0_conclude`（见
/// `memoryGetMem0ProviderToolSchemas`）。**core 恒返回 `Ok`**——breaker 打开时回
/// 一句 `{"error":…}`，未知工具回 `{"error":"Unknown tool: …"}`，REST 失败也编进
/// `{"error":…}` 文档。边界上**解包一层**再交给宿主。
pub unsafe extern "C" fn memory_handle_mem0_provider_tool_call_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(
            env,
            "memoryHandleMem0ProviderToolCall requires (handle, toolName, argsJson?)",
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    let tool_name = extract_string(env, argv[1]);
    let args = match parse_tool_args(opt_arg_string(env, &argv, 2).as_deref()) {
        Ok(args) => args,
        Err(e) => return payload_error(env, &format!("memoryHandleMem0ProviderToolCall: {e}")),
    };
    let outcome =
        crate::TOKIO_RUNTIME.block_on(async { provider.handle_tool_call(&tool_name, &args).await });
    napi_result_or_error(env, outcome.map(json_document_or_text))
}

/// `memoryPrefetchMem0Provider(handle, query, contextJson?) -> string` (core
/// `prefetch`) — 一段**纯文本**预热块（`## Mem0 Memory\n- …`），任何未命中 /
/// 失败都回空串（不报错）。
pub unsafe extern "C" fn memory_prefetch_mem0_provider_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(
            env,
            "memoryPrefetchMem0Provider requires (handle, query, contextJson?)",
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    let query = extract_string(env, argv[1]);
    let ctx = match parse_call_context(opt_arg_string(env, &argv, 2).as_deref()) {
        Ok(ctx) => ctx,
        Err(e) => return payload_error(env, &format!("memoryPrefetchMem0Provider: {e}")),
    };
    let outcome = crate::TOKIO_RUNTIME.block_on(async { provider.prefetch(&query, &ctx).await });
    napi_result_or_error(env, outcome.map(Value::String))
}

/// `memorySyncMem0ProviderTurn(handle, userMessage, assistantMessage, contextJson?)
/// -> {"result_type":"ok"}` (core `sync_turn`) — 把一轮 user/assistant 对写回 mem0。
/// 失败被 core 吞掉（记 breaker），故基本恒 `ok`。
pub unsafe extern "C" fn memory_sync_mem0_provider_turn_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return payload_error(
            env,
            "memorySyncMem0ProviderTurn requires (handle, userMessage, assistantMessage, contextJson?)",
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    let user_msg = extract_string(env, argv[1]);
    let assistant_msg = extract_string(env, argv[2]);
    let ctx = match parse_call_context(opt_arg_string(env, &argv, 3).as_deref()) {
        Ok(ctx) => ctx,
        Err(e) => return payload_error(env, &format!("memorySyncMem0ProviderTurn: {e}")),
    };
    let outcome = crate::TOKIO_RUNTIME
        .block_on(async { provider.sync_turn(&user_msg, &assistant_msg, &ctx).await });
    napi_result_or_error(env, outcome.map(|_| ok_payload()))
}

/// `memoryNotifyMem0ProviderSessionEnd(handle, messagesJson) ->
/// {"result_type":"ok"}` (core `on_session_end`) — 会话收尾通知，`messagesJson`
/// 是消息数组（形状同 core `BaseMessage` 的 JSON）。
pub unsafe extern "C" fn memory_notify_mem0_provider_session_end_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(
            env,
            "memoryNotifyMem0ProviderSessionEnd requires (handle, messagesJson)",
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    let messages = match parse_messages(&extract_string(env, argv[1])) {
        Ok(messages) => messages,
        Err(e) => return payload_error(env, &format!("memoryNotifyMem0ProviderSessionEnd: {e}")),
    };
    let outcome = crate::TOKIO_RUNTIME.block_on(async { provider.on_session_end(&messages).await });
    napi_result_or_error(env, outcome.map(|_| ok_payload()))
}

/// `memoryShutdownMem0Provider(handle) -> {"result_type":"ok"}` (core `shutdown`) —
/// 取消 warm-up 任务、丢弃客户端、复位 `is_initialized`。**不销句柄**
/// （销句柄是 `memoryDestroyMem0Provider`），关停后仍可再次 `initialize`。
pub unsafe extern "C" fn memory_shutdown_mem0_provider_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "memoryShutdownMem0Provider requires (handle)");
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    let outcome = crate::TOKIO_RUNTIME.block_on(async { provider.shutdown().await });
    napi_result_or_error(env, outcome.map(|_| ok_payload()))
}

/// `memoryQueueMem0ProviderPrefetch(handle, query, topK?) ->
/// {"result_type":"ok"}` (core `Mem0MemoryProvider::queue_prefetch`) — **火忘**
/// 预热：后台搜一次填缓存，不回结果。空 query 或 breaker 打开时 core 直接返回。
pub unsafe extern "C" fn memory_queue_mem0_provider_prefetch_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(
            env,
            "memoryQueueMem0ProviderPrefetch requires (handle, query, topK?)",
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(provider) = get_mem0_provider(handle) else {
        return not_found(env, handle);
    };
    let query = extract_string(env, argv[1]);
    let top_k = opt_u64(env, &argv, 2).map(|n| n as usize);
    // `queue_prefetch` 体里没有 `.await`（spawn 后即返回）⇒ 这个 block_on 立即回。
    let _ = crate::TOKIO_RUNTIME.block_on(async { provider.queue_prefetch(&query, top_k).await });
    ok_ack(env)
}
} // end mod napi_memory_surface (ohos-gated)

/// The property descriptor table for the 14 B08 methods.
#[cfg(target_env = "ohos")]
pub fn memory_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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

    use napi_memory_surface as s;

    vec![
        // 句柄生命周期（2）
        method!("memoryCreateMem0Provider", s::memory_create_mem0_provider_cb),
        method!(
            "memoryDestroyMem0Provider",
            s::memory_destroy_mem0_provider_cb
        ),
        // provider 面（12）—— memory::external::Mem0MemoryProvider
        method!(
            "memoryInitializeMem0Provider",
            s::memory_initialize_mem0_provider_cb
        ),
        method!(
            "memoryGetMem0ProviderName",
            s::memory_get_mem0_provider_name_cb
        ),
        method!(
            "memoryIsMem0ProviderAvailable",
            s::memory_is_mem0_provider_available_cb
        ),
        method!(
            "memoryIsMem0ProviderInitialized",
            s::memory_is_mem0_provider_initialized_cb
        ),
        method!(
            "memoryGetMem0ProviderToolSchemas",
            s::memory_get_mem0_provider_tool_schemas_cb
        ),
        method!(
            "memoryGetMem0ProviderSystemPromptBlock",
            s::memory_get_mem0_provider_system_prompt_block_cb
        ),
        method!(
            "memoryHandleMem0ProviderToolCall",
            s::memory_handle_mem0_provider_tool_call_cb
        ),
        method!(
            "memoryPrefetchMem0Provider",
            s::memory_prefetch_mem0_provider_cb
        ),
        method!(
            "memorySyncMem0ProviderTurn",
            s::memory_sync_mem0_provider_turn_cb
        ),
        method!(
            "memoryNotifyMem0ProviderSessionEnd",
            s::memory_notify_mem0_provider_session_end_cb
        ),
        method!(
            "memoryShutdownMem0Provider",
            s::memory_shutdown_mem0_provider_cb
        ),
        method!(
            "memoryQueueMem0ProviderPrefetch",
            s::memory_queue_mem0_provider_prefetch_cb
        ),
    ]
}

// ============================================================
// Host tests — pure logic + network-free provider paths only.
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    // Raw literals below stay SINGLE-LINE on purpose: the naming gate's
    // `#[cfg(test)]` block-skipper tracks string state per line, so a multi-line
    // raw string would desync its brace accounting.

    #[test]
    fn call_context_reads_the_three_ids_and_defaults_to_empty() {
        let ctx = parse_call_context(None).unwrap();
        assert_eq!(ctx, ProviderCallContext::new());
        assert_eq!(parse_call_context(Some("")).unwrap(), ctx);
        assert_eq!(parse_call_context(Some("   ")).unwrap(), ctx);

        let ctx = parse_call_context(Some("{\"userId\":\"u1\",\"sessionId\":\"s1\"}")).unwrap();
        assert_eq!(ctx.user_id.as_deref(), Some("u1"));
        assert_eq!(ctx.session_id.as_deref(), Some("s1"));
        assert!(ctx.scope_id.is_none());

        // 不认识的字段忽略；非对象 / 非 JSON 报错。
        assert!(parse_call_context(Some("{\"other\":1}")).unwrap().user_id.is_none());
        assert!(parse_call_context(Some("[1]")).is_err());
        assert!(parse_call_context(Some("{not json")).is_err());
    }

    #[test]
    fn tool_args_accepts_an_object_only() {
        assert!(parse_tool_args(None).unwrap().is_empty());
        assert!(parse_tool_args(Some("")).unwrap().is_empty());
        let args = parse_tool_args(Some("{\"query\":\"q\",\"top_k\":3}")).unwrap();
        assert_eq!(args.get("query").and_then(Value::as_str), Some("q"));
        assert!(parse_tool_args(Some("[1,2]")).is_err());
        assert!(parse_tool_args(Some("nope")).is_err());
    }

    #[test]
    fn messages_must_be_an_array() {
        assert!(parse_messages("[]").unwrap().is_empty());
        assert_eq!(parse_messages("[{\"role\":\"user\"}]").unwrap().len(), 1);
        assert!(parse_messages("{}").is_err());
        assert!(parse_messages("{not json").is_err());
    }

    #[test]
    fn system_prompt_block_json_shapes() {
        assert_eq!(
            system_prompt_block_to_json(&SystemPromptBlock::Text("hi".to_string())),
            Value::String("hi".to_string())
        );
        let localized = SystemPromptBlock::localized([("cn", "你好"), ("en", "hi")]);
        let json = system_prompt_block_to_json(&localized);
        assert_eq!(json.get("cn").and_then(Value::as_str), Some("你好"));
        assert_eq!(json.as_object().unwrap().len(), 2);
    }

    #[test]
    fn json_document_or_text_unwraps_one_level() {
        assert_eq!(
            json_document_or_text("{\"result\":\"Fact stored.\"}".to_string()),
            json!({"result": "Fact stored."})
        );
        // 纯文本（prefetch 块那类）不是 JSON -> 原样成字符串。
        assert_eq!(
            json_document_or_text("## Mem0 Memory\n- a".to_string()),
            Value::String("## Mem0 Memory\n- a".to_string())
        );
    }

    #[test]
    fn registry_round_trips_and_remove_is_idempotent() {
        let provider = Arc::new(Mem0MemoryProvider::new("key", "u1", "a1", false));
        let handle = register_mem0_provider(Arc::clone(&provider));
        let got = get_mem0_provider(handle).unwrap();
        assert_eq!(got.name(), "mem0");
        assert!(got.is_available(), "a non-empty api key reads as available");
        assert!(!got.is_initialized());
        assert!(remove_mem0_provider(handle));
        assert!(!remove_mem0_provider(handle), "remove is idempotent");
        assert!(get_mem0_provider(handle).is_none());
    }

    #[test]
    fn provider_local_surface_needs_no_network() {
        // 全部纯本地面：name / is_available / is_initialized / tool schemas /
        // system prompt block —— 一条网络调用都没有。
        let provider = Mem0MemoryProvider::new("", "", "", false);
        assert_eq!(provider.name(), "mem0");
        assert!(!provider.is_available(), "an empty api key is not available");
        let schemas = provider.get_tool_schemas();
        assert_eq!(schemas.len(), 3, "profile / search / conclude");
        let names: Vec<&str> = schemas
            .iter()
            .filter_map(|s| s.get("name").and_then(Value::as_str))
            .collect();
        assert!(names.contains(&"mem0_profile"));
        assert!(names.contains(&"mem0_search"));
        assert!(names.contains(&"mem0_conclude"));
        assert!(provider
            .system_prompt_block()
            .as_text()
            .unwrap()
            .contains("Mem0 Memory"));
    }

    #[test]
    fn initialize_without_an_api_key_is_an_a_class_error() {
        // core 的 `initialize` 缺 API key 时回 `Err(MemorySetConfigExecutionError)`
        // —— A 类，边界上原样透传（本批唯一的 A 类路径，零网络）。
        let provider = Mem0MemoryProvider::new("", "", "", false);
        let err = crate::TOKIO_RUNTIME
            .block_on(async { provider.initialize(&ProviderCallContext::new()).await })
            .expect_err("an empty api key must fail initialize");
        let dict = err.to_dict();
        assert!(
            dict.get("status").is_some() && dict.get("result_type").is_none(),
            "A 类形状：有 status 无 result_type（规范 §4.3）"
        );

        // 有 key 则成功，并置 is_initialized；userId 从 ctx 覆盖。
        let provider = Mem0MemoryProvider::new("key", "old", "a1", false);
        crate::TOKIO_RUNTIME
            .block_on(async {
                provider
                    .initialize(&ProviderCallContext::new().with_user_id("new"))
                    .await
            })
            .unwrap();
        assert!(provider.is_initialized());
        assert!(provider.system_prompt_block().as_text().unwrap().contains("new"));
    }

    #[test]
    fn empty_query_prefetch_and_unknown_tool_are_network_free() {
        let provider = Arc::new(Mem0MemoryProvider::new("key", "u1", "a1", false));
        // 空 query：core 短路返回 Ok("")，不碰网络。
        let text = crate::TOKIO_RUNTIME
            .block_on(async { provider.prefetch("", &ProviderCallContext::new()).await })
            .unwrap();
        assert_eq!(text, "");
        // 未知工具：core 回一个 {"error":...} 文档，不碰网络。
        let answer = crate::TOKIO_RUNTIME
            .block_on(async { provider.handle_tool_call("nope", &Map::new()).await })
            .unwrap();
        assert!(answer.contains("Unknown tool"));
        assert!(json_document_or_text(answer).get("error").is_some());
        // 空 query 的 queue_prefetch 同样短路（spawn 都不起）。
        crate::TOKIO_RUNTIME
            .block_on(async { provider.queue_prefetch("", None).await });
    }

    // NOTE: `clear_memory_registry` is deliberately NOT unit-tested here — it
    // clears the process-global table and `cargo test` runs tests in parallel
    // threads, so a drain test would race the round-trip test above. Its wiring
    // into the env-teardown hook is covered by the naming gate's assertion 7
    // (`clear_*` must be called from `napi_cleanup.rs`).
}
