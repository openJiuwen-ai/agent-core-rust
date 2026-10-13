//! B05 — `workflow` 面（openjiuwen-napi 接口规范 §3 / §4 / §6 / §7）。
//!
//! 对齐 `crates/openjiuwen-jni/src/jni_workflow.rs` 的 11 个原生方法 + `draw` 的三态
//! 入参，共 **14** 个接口：句柄生命周期 + 构图（含宿主 node body / 条件路由）+ 渲染 +
//! 异步执行。
//!
//! # 可达面（本模块只认 `workflow` 根门面的平铺导出）
//!
//! `workflow/mod.rs` 的六个子模块**全是 `pub(crate)`**，外部 crate 只能命名它
//! `pub use` 到根的那批名字。故本模块只用：
//! `workflow::{Workflow, WorkflowCard, WorkflowOutput, CallbackComponent,
//! WorkflowNodeBody, AddWorkflowCompArgs, ExpandSubgraph}`、
//! `graph::{EdgeSource, Router, Selector, ComponentAbility}`、
//! `session::{create_workflow_session, OutputSchema, StreamMode}`。
//!
//! 深路径（`workflow::engine::…` / `::components::…` / `::visualization::…`）**一律不可达**
//! ——`Workflow::draw` 收的 `ExpandSubgraph` 也只能从根取。
//!
//! # ⚠ 执行形态：B05 只暴露**异步**形态（本批最要紧的一条）
//!
//! `napi_controller_agent.rs` 的模块注记已经把这条约束写死：控制器/agent 的同步 `invoke`
//! 在主线程 `block_on`，**此时主线程被占，tsfn 的 `call_js_cb` 永远不会触发**
//! ⇒ 任何「引擎 await 宿主回调」的流程在同步 `invoke` 下**必然死锁**。
//!
//! jni 不受此限——它能从任意 worker 线程 `AttachCurrentThread` 直接回调 Java；napi 没有
//! 等价物（唯一的 Rust→宿主方向是 tsfn push，其 `call_js_cb` 只在 ArkTS 主线程空闲时跑）。
//! 而 workflow 的**每个节点体都是宿主回调**（`CallbackComponent`），所以：
//!
//! * **`workflowInvokeAsync` / `workflowStream` 都是「spawn 上 runtime 后立即返回」**
//!   （form A，规范 §6.2）——调用返回时主线程即空出来，节点体的 tsfn 往返才有人接。
//! * **不提供同步 `workflowInvoke`**：本 API 建出的 workflow 全是宿主节点，
//!   同步版**必定死锁**；与其暴露一个必然踩雷的名字，不如只给异步形态。
//!   这是对计划 §3.4 ④ `workflowRun` 一名的**有意改写**（→ `workflowStream` +
//!   `workflowInvokeAsync`），理由同 `controller_agent` 的 DEFERRED 判例。
//! * **注册类**（`SetStartComp` / `AddComponent` / `SetEndComp` / `AddConditionalConnection`）
//!   是**同步**的：注册只存回调、**不调用**它，故无死锁之虞。
//!
//! # 帧协议（规范 §6.3）
//!
//! * `workflowStream(…, onChunk)`：每个 chunk 一帧 `onChunk(type, payloadJson)`
//!   （`type` = `OutputSchema.type_`，`payload` 是其 `payload` 的 JSON），收尾帧
//!   `onChunk("stream_end", "{}")`；引擎报错时先补一帧
//!   `onChunk("stream_error", <错误字典>)`（帧协议没有别的错误信道）。
//! * `workflowInvokeAsync(…, onDone)`：跑完一帧 `onDone(outputJson)`——成功是
//!   `WorkflowOutput`（含 `state`），失败是 A 类错误字典（含 `result_type:"error"`）。
//! * 两者**立即返回** `{"result_type":"started"}`（与 B03 `duplexAgentStream` 同形）。
//! * **无 poll**（规范 §6.2：poll 语义只留给 `a2aSendStreaming*`）。
//!
//! # 宿主回调约定（与 B02 / B03 一致）
//!
//! 回调是**同步返回字符串**的（`napi_call_function` 取返回值，不做 Promise 解包）——
//! 与 `a2aServerRegisterHandler` 的 `invokeFn: (…) => string` 同一条口径。
//!
//! * node body：`(inputsJson: string) => string`，返回该节点的 JSON 输出。
//! * 条件路由：`(sourceOutputJson: string) => string`，返回目标 id / JSON 数组 / `""`
//!   （`""` 或 `"null"` = 无分支命中；规范化同 jni `parse_router_selection`）。
//!
//! # JSON 边界协议（规范 §4）
//!
//! `AddWorkflowCompArgs` / `ExpandSubgraph` / `EdgeSource` 三个 core 型**没有 serde 派生**，
//! 故本模块自带**手写解析**（host 可测，见下）；其余一律 serde 往返。
//! 句柄用 `number`（进程内自增 u64，与 B02 a2a server 同口径）。
//!
//! # 锁序（无阻塞、无泄漏）
//!
//! 登记表条目 `WorkflowEntry` 持 `tokio::sync::Mutex<Workflow>`（`Send` 守卫，执行路径
//! 需跨 `await` 持锁）。**同步**构图/自省回调一律 `try_lock`：正在跑时返回
//! `ERR_WORKFLOW_HANDLER`（120702）而**不是**排队——绝不 `block_on`，故不会制造
//! 「主线程等锁、锁在等主线程回调」的自锁。锁守卫只在 `with_entry` / `register_node`
//! 的栈帧内存在，`Arc` 不 `leak`。

#![cfg_attr(not(target_env = "ohos"), allow(dead_code, unused_imports))]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::graph::{ComponentAbility, EdgeSource, Selector};
use openjiuwen_core::session::{create_workflow_session, OutputSchema, StreamMode};
use openjiuwen_core::workflow::{
    AddWorkflowCompArgs, CallbackComponent, ExpandSubgraph, Workflow, WorkflowCard, WorkflowOutput,
    WorkflowNodeBody,
};

use crate::napi_error_codes::{ERR_WORKFLOW_HANDLER, ERR_WORKFLOW_NOT_FOUND, ERR_WORKFLOW_PAYLOAD};

// ============================================================
// 进程状态：句柄登记表 + 共享节点输出表
// ============================================================

/// Per-workflow node-output cell: written by each node body, read by the
/// conditional routers that need their *source* node's output. Mirrors the jni
/// crate's `NodeOutputs` (`jni_workflow.rs:143`) — the same divergence-3 device.
/// A process-side (not core-side) cell, because core offers no such registry.
#[derive(Clone, Default)]
pub(crate) struct NodeOutputs(Arc<Mutex<HashMap<String, Value>>>);

impl NodeOutputs {
    pub(crate) fn record(&self, comp_id: &str, value: Value) {
        // Poison-free: a panic while holding the lock must not wedge the
        // workflow (take the inner map back).
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(comp_id.to_string(), value);
    }

    pub(crate) fn get(&self, comp_id: &str) -> Option<Value> {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(comp_id)
            .cloned()
    }

    pub(crate) fn clear(&self) {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clear();
    }
}

/// One registered workflow: the builder + the output cell its node bodies and
/// routers share. The lock is `tokio`'s (not `std`'s) because the **execution**
/// paths hold it across `await` inside a spawned task, which requires a `Send`
/// guard.
pub(crate) struct WorkflowEntry {
    pub(crate) workflow: tokio::sync::Mutex<Workflow>,
    pub(crate) outputs: NodeOutputs,
}

impl WorkflowEntry {
    pub(crate) fn new(card: WorkflowCard) -> Self {
        Self {
            workflow: tokio::sync::Mutex::new(Workflow::new(card)),
            outputs: NodeOutputs::default(),
        }
    }
}

lazy_static::lazy_static! {
    /// handle → workflow. A process-global table (mirrors the jni crate's
    /// `WORKFLOW_REGISTRY`; workflow has no core-side registry to delegate to,
    /// unlike duplex agents).
    static ref WORKFLOW_REGISTRY: Mutex<HashMap<u64, Arc<WorkflowEntry>>> =
        Mutex::new(HashMap::new());
}

/// Monotonic handle source. Starts at 1 (`0` reads as "no handle" to a caller
/// that forgot to check).
static NEXT_WORKFLOW_ID: AtomicU64 = AtomicU64::new(1);

/// Register a workflow and hand back its handle.
pub(crate) fn register_workflow(card: WorkflowCard) -> u64 {
    let handle = NEXT_WORKFLOW_ID.fetch_add(1, Ordering::SeqCst);
    WORKFLOW_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(handle, Arc::new(WorkflowEntry::new(card)));
    handle
}

/// Resolve a handle, or `None` if it was never registered / already destroyed.
pub(crate) fn get_workflow_entry(handle: u64) -> Option<Arc<WorkflowEntry>> {
    WORKFLOW_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&handle)
        .cloned()
}

/// Drop a handle's entry. `true` if it was present (idempotent, like the a2a /
/// mcp remove contracts).
pub(crate) fn remove_workflow(handle: u64) -> bool {
    WORKFLOW_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&handle)
        .is_some()
}

/// env 析构（规范 §8）：清空登记表。drop 每个 `WorkflowEntry` 即 drop 其
/// `CallbackComponent` 里的 `Arc<dyn WorkflowNodeBody>` 与路由 `Arc<dyn Selector>`
/// ——**宿主回调的 tsfn 就在那一刻释放**（闭包自持守卫）。不可 `block_on`。
pub(crate) fn clear_workflow_registry() -> usize {
    let mut guard = WORKFLOW_REGISTRY.lock().unwrap_or_else(|p| p.into_inner());
    let n = guard.len();
    guard.clear();
    n
}

// ============================================================
// 纯逻辑助手（host 可测；不引用 NAPI 符号）
// ============================================================

/// `EdgeSource` has no serde derive: a JSON **string** is `Single`, a JSON
/// **array of strings** is `Many` (the two shapes core's own call sites build).
/// Anything else is rejected.
pub(crate) fn parse_edge_source(raw: &str) -> Option<EdgeSource> {
    let v: Value = serde_json::from_str(raw).ok()?;
    match v {
        Value::String(s) => Some(EdgeSource::Single(s)),
        Value::Array(items) => {
            let mut ids = Vec::with_capacity(items.len());
            for item in items {
                ids.push(item.as_str()?.to_string());
            }
            Some(EdgeSource::Many(ids))
        }
        _ => None,
    }
}

/// `ExpandSubgraph` has no serde derive. Accepts the three shapes the core
/// visualizer understands: a bool → `Bool`, a number → `Level`, and an
/// absent / `null` / unparsable input → the default (`Bool(false)`).
pub(crate) fn parse_expand_subgraph(raw: &str) -> ExpandSubgraph {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return ExpandSubgraph::default();
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(Value::Bool(b)) => ExpandSubgraph::Bool(b),
        Ok(Value::Number(n)) => match n.as_i64() {
            Some(level) => ExpandSubgraph::Level(level),
            None => ExpandSubgraph::default(),
        },
        _ => ExpandSubgraph::default(),
    }
}

/// `StreamMode` accepts the lowercase wire names core's own accessor returns
/// (`StreamMode::mode()` → `"output"` / `"trace"` / `"custom"`). A missing /
/// empty / unparsable list is `None` (= core default: everything).
pub(crate) fn parse_stream_modes(raw: &str) -> Option<Vec<StreamMode>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return None;
    }
    let parsed: Value = serde_json::from_str(trimmed).ok()?;
    let items = parsed.as_array()?;
    let mut modes = Vec::with_capacity(items.len());
    for item in items {
        let name = item.as_str()?;
        modes.push(match name.to_ascii_lowercase().as_str() {
            "output" => StreamMode::Output,
            "trace" => StreamMode::Trace,
            "custom" => StreamMode::Custom,
            _ => return None,
        });
    }
    Some(modes)
}

/// `ComponentAbility` has `Serialize` but **no `Deserialize`** — map the
/// lowercase wire names back by hand (core renames to lowercase on the way out).
fn parse_component_ability(name: &str) -> Option<ComponentAbility> {
    match name.to_ascii_lowercase().as_str() {
        "invoke" => Some(ComponentAbility::Invoke),
        "stream" => Some(ComponentAbility::Stream),
        "collect" => Some(ComponentAbility::Collect),
        "transform" => Some(ComponentAbility::Transform),
        _ => None,
    }
}

/// Parse a component `argsJson` into [`AddWorkflowCompArgs`] — the type has
/// **no serde derive** (`engine.rs:951` derives only `Clone, Debug`), so this is
/// hand-written. Every field is optional; unknown keys are ignored. The three
/// builder faces share this one parser and pick what they need (jni does the
/// same with a single `args_json` per call).
///
/// Returns `Err(msg)` on a *present but malformed* field (never on absence) so a
/// typo is reported rather than silently defaulted.
pub(crate) fn parse_component_args(raw: &str) -> Result<AddWorkflowCompArgs, String> {
    let trimmed = raw.trim();
    let v: Value = if trimmed.is_empty() || trimmed == "null" {
        Value::Object(serde_json::Map::new())
    } else {
        serde_json::from_str(trimmed).map_err(|e| format!("argsJson is not valid JSON: {e}"))?
    };
    let obj = v
        .as_object()
        .ok_or_else(|| "argsJson must be a JSON object".to_string())?;

    let mut args = AddWorkflowCompArgs {
        wait_for_all: None,
        inputs_schema: None,
        outputs_schema: None,
        stream_inputs_schema: None,
        stream_outputs_schema: None,
        comp_ability: None,
        max_retries: 0,
        timeout: -1.0,
        exception_config: None,
        name: None,
    };

    if let Some(x) = obj.get("waitForAll") {
        if !x.is_null() {
            args.wait_for_all = Some(
                x.as_bool()
                    .ok_or_else(|| "waitForAll must be a boolean".to_string())?,
            );
        }
    }
    for (key, slot) in [
        ("inputsSchema", 0usize),
        ("outputsSchema", 1),
        ("streamInputsSchema", 2),
        ("streamOutputsSchema", 3),
    ] {
        if let Some(x) = obj.get(key) {
            if !x.is_null() {
                let value = x.clone();
                match slot {
                    0 => args.inputs_schema = Some(value),
                    1 => args.outputs_schema = Some(value),
                    2 => args.stream_inputs_schema = Some(value),
                    _ => args.stream_outputs_schema = Some(value),
                }
            }
        }
    }
    if let Some(x) = obj.get("compAbility") {
        if !x.is_null() {
            let items = x
                .as_array()
                .ok_or_else(|| "compAbility must be an array of strings".to_string())?;
            let mut abilities = Vec::with_capacity(items.len());
            for item in items {
                let name = item
                    .as_str()
                    .ok_or_else(|| "compAbility entries must be strings".to_string())?;
                abilities.push(
                    parse_component_ability(name)
                        .ok_or_else(|| format!("unknown component ability `{name}`"))?,
                );
            }
            args.comp_ability = Some(abilities);
        }
    }
    if let Some(x) = obj.get("maxRetries") {
        if !x.is_null() {
            args.max_retries = x
                .as_i64()
                .ok_or_else(|| "maxRetries must be an integer".to_string())?
                as i32;
        }
    }
    if let Some(x) = obj.get("timeout") {
        if !x.is_null() {
            args.timeout = x
                .as_f64()
                .ok_or_else(|| "timeout must be a number".to_string())?;
        }
    }
    if let Some(x) = obj.get("exceptionConfig") {
        if !x.is_null() {
            // `ExceptionConfig` *is* serde-derived, so reuse it.
            args.exception_config = Some(
                serde_json::from_value(x.clone())
                    .map_err(|e| format!("exceptionConfig is invalid: {e}"))?,
            );
        }
    }
    if let Some(x) = obj.get("name") {
        if !x.is_null() {
            args.name = Some(
                x.as_str()
                    .ok_or_else(|| "name must be a string".to_string())?
                    .to_string(),
            );
        }
    }
    Ok(args)
}

/// `set_end_comp` takes a `response_mode` that has no `AddWorkflowCompArgs`
/// home — read it straight off the same argsJson (jni parity).
pub(crate) fn parse_response_mode(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return None;
    }
    let v: Value = serde_json::from_str(trimmed).ok()?;
    v.get("responseMode")
        .and_then(|x| x.as_str())
        .map(str::to_string)
}

/// Normalise a router callback's reply into the selector's target list. Mirrors
/// the jni crate's `parse_router_selection` (`jni_workflow.rs:384`) exactly:
/// `""` / `"null"` → no edge fires; `"a"` → one target; `["a","b"]` → two.
pub(crate) fn parse_router_selection(selection: &str) -> Result<Vec<String>, String> {
    let trimmed = selection.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(Vec::new());
    }
    if !trimmed.starts_with('[') {
        return Ok(vec![trimmed.to_string()]);
    }
    let parsed: Value = serde_json::from_str(trimmed)
        .map_err(|e| format!("router returned invalid JSON array `{trimmed}`: {e}"))?;
    let items = parsed
        .as_array()
        .ok_or_else(|| format!("router must return an array: `{trimmed}`"))?;
    let mut selected = Vec::with_capacity(items.len());
    for item in items {
        match item.as_str() {
            Some(id) if !id.is_empty() => selected.push(id.to_string()),
            _ => {
                return Err(format!(
                    "router array entries must be non-empty strings: `{trimmed}`"
                ))
            }
        }
    }
    Ok(selected)
}

// ============================================================
// NAPI 回调（ohos-gated — 引用 libace_napi.z.so 符号）
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_workflow_surface {
#![allow(dead_code)]

use super::*;
use crate::napi_helpers::{
    extract_optional_string, extract_string, napi_error_json, napi_ok_json, napi_result_or_error,
    new_string,
};
use crate::{
    napi_callback_info, napi_env, napi_status, napi_value, NapiThreadsafeFunction,
    NAPI_AUTO_LENGTH,
};
use async_trait::async_trait;
use std::os::raw::{c_char, c_void};

/// `napi_status::queue_full` (25) — retried rather than treated as fatal.
const NAPI_STATUS_QUEUE_FULL: i32 = 25;

// ------------------------------------------------------------
// 参数/返回值小工具（与 B02/B03 同形）
// ------------------------------------------------------------

unsafe fn read_args(env: napi_env, info: napi_callback_info, argv: &mut [napi_value]) -> usize {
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

/// An optional string positional arg.
unsafe fn opt_string(env: napi_env, argv: &[napi_value], idx: usize) -> Option<String> {
    argv.get(idx).and_then(|v| extract_optional_string(env, *v))
}

/// The standard "started" ack (B03 `duplexAgentStream` uses the same shape).
unsafe fn started_ack(env: napi_env) -> napi_value {
    napi_ok_json(env, &json!({"result_type": "started"}))
}

/// A builder call's success payload.
fn ok_payload() -> Value {
    json!({"result_type": "ok"})
}

/// Standard "handle not registered" error.
unsafe fn not_found(env: napi_env, handle: u64) -> napi_value {
    napi_error_json(
        env,
        &format!("workflow {handle} not found"),
        ERR_WORKFLOW_NOT_FOUND,
    )
}

/// Unwrap a `with_entry` outcome into an ArkTS value (the two arms are already
/// ArkTS values).
fn finish(outcome: Result<napi_value, napi_value>) -> napi_value {
    match outcome {
        Ok(v) => v,
        Err(e) => e,
    }
}

// ------------------------------------------------------------
// threadsafe-function plumbing (the B02/B03 pattern, reused)
// ------------------------------------------------------------

/// A raw pointer moved across threads as an integer address (the `SendPtr`
/// pattern from `napi_callback_tool` / B03).
#[derive(Copy, Clone)]
struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}
// `Sync` too: the stream closure captures it and the engine holds a `&mut` to
// that closure across an `await` (so `&SendPtr` must be `Send`). The pointer is
// an opaque token for a thread-safe NAPI call — sharing it is sound.
unsafe impl Sync for SendPtr {}

/// An owning handle around a long-lived tsfn; releases it on drop (spec §6.3:
/// the producer releases once it has no more calls to make). Auto-Send/Sync via
/// `NapiThreadsafeFunction`'s unsafe impls.
struct OwnedTsfn(NapiThreadsafeFunction);

impl OwnedTsfn {
    fn raw(&self) -> SendPtr {
        SendPtr((self.0).0 as *mut c_void)
    }
}

impl Drop for OwnedTsfn {
    fn drop(&mut self) {
        // SAFETY: releasing a tsfn from any thread is legal. `release` mode
        // says "no further calls from this thread" and drains queued calls.
        unsafe {
            let _ = crate::napi_release_threadsafe_function(
                (self.0).0,
                crate::napi_threadsafe_function_release_mode::release,
            );
        }
    }
}

/// Create a long-lived tsfn wrapping an ArkTS callback
/// (`initial_thread_count = 1`, released by the owning [`OwnedTsfn`]'s `Drop`).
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
        NAPI_AUTO_LENGTH,
        &mut async_resource_name,
    );
    let mut tsfn: crate::napi_threadsafe_function = std::ptr::null_mut();
    let st = crate::napi_create_threadsafe_function(
        env,
        callback,
        std::ptr::null_mut(),
        async_resource_name,
        0, // max_queue_size (unlimited)
        1, // initial_thread_count (this registration's lifetime)
        std::ptr::null_mut(),
        None, // thread_finalize_cb
        std::ptr::null_mut(),
        call_js,
        &mut tsfn,
    );
    (st == napi_status::ok).then_some(NapiThreadsafeFunction(tsfn))
}

/// Enqueue a heap payload; returns the raw status. Ownership transfers only on
/// `ok` (the `call_js_cb` frees it).
unsafe fn enqueue(tsfn: SendPtr, data: *mut c_void) -> napi_status {
    crate::napi_call_threadsafe_function(
        tsfn.0 as crate::napi_threadsafe_function,
        data,
        crate::napi_threadsafe_function_call_mode::nonblocking,
    )
}

// ------------------------------------------------------------
// 宿主回环：Rust → ArkTS(t) → Rust(t)
// ------------------------------------------------------------

/// One request/response payload: the args to hand the host fn plus the channel
/// its reply comes back on.
struct RoundTrip {
    argv: Vec<String>,
    tx: tokio::sync::oneshot::Sender<Result<String, String>>,
}

/// Invoke an ArkTS fn with string args from the ArkTS main thread, returning
/// its (synchronous) reply. The host callbacks are declared to return `string`,
/// matching `a2aServerRegisterHandler`'s `invokeFn` contract.
unsafe fn call_and_read_string(
    env: napi_env,
    func: napi_value,
    args: &[String],
) -> Result<String, String> {
    let mut argv: Vec<napi_value> = args.iter().map(|s| new_string(env, s)).collect();
    let mut result: napi_value = std::ptr::null_mut();
    let mut global: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_global(env, &mut global);
    let st = crate::napi_call_function(env, global, func, argv.len(), argv.as_mut_ptr(), &mut result);
    if st != napi_status::ok {
        return Err("host callback threw / could not be called".to_string());
    }
    Ok(extract_string(env, result))
}

/// `call_js_cb` for a host-callback tsfn: rebuild the request, call the host fn,
/// ship the reply back down the oneshot.
unsafe extern "C" fn round_trip_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let payload = Box::from_raw(data as *mut RoundTrip);
    let outcome = call_and_read_string(env, js_callback, &payload.argv);
    let _ = payload.tx.send(outcome);
}

/// Enqueue a round-trip request without blocking the worker thread: a
/// nonblocking call, retrying on a full queue after yielding. Ownership of the
/// heap box transfers only on a successful call (the `call_js_cb` frees it); on
/// a closed queue we free it ourselves (which drops the `tx`, so the awaiting
/// `rx` wakes with `Err` and the caller reports "no reply").
async fn enqueue_round_trip(tsfn: SendPtr, boxed: SendPtr) {
    loop {
        let st = unsafe { enqueue(tsfn, boxed.0) };
        match st {
            napi_status::ok => return,
            _ if st as i32 == NAPI_STATUS_QUEUE_FULL => tokio::task::yield_now().await,
            _ => {
                unsafe {
                    drop(Box::from_raw(boxed.0 as *mut RoundTrip));
                }
                return;
            }
        }
    }
}

/// Ask the host to compute a node body's output and await its reply.
async fn host_node_body(tsfn: SendPtr, node_id: &str, inputs: Value) -> Result<Value, BaseError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let payload = Box::new(RoundTrip {
        argv: vec![inputs.to_string()],
        tx,
    });
    enqueue_round_trip(tsfn, SendPtr(Box::into_raw(payload) as *mut c_void)).await;
    match rx.await {
        Ok(Ok(raw)) => serde_json::from_str::<Value>(&raw).map_err(|e| {
            build_error(
                StatusCode::WorkflowExecutionError,
                format!("workflow node `{node_id}` returned invalid JSON: {e}"),
            )
        }),
        Ok(Err(msg)) => Err(build_error(
            StatusCode::WorkflowExecutionError,
            format!("workflow node `{node_id}` body: {msg}"),
        )),
        Err(_) => Err(build_error(
            StatusCode::WorkflowExecutionError,
            format!("workflow node `{node_id}` body: no reply (callback dropped)"),
        )),
    }
}

/// Ask the host's router which targets fire, given its source node's output.
async fn host_router_select(
    tsfn: SendPtr,
    source: &str,
    source_output: Value,
) -> Result<Vec<String>, BaseError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let payload = Box::new(RoundTrip {
        argv: vec![source_output.to_string()],
        tx,
    });
    enqueue_round_trip(tsfn, SendPtr(Box::into_raw(payload) as *mut c_void)).await;
    let raw = match rx.await {
        Ok(Ok(raw)) => raw,
        Ok(Err(msg)) => {
            return Err(build_error(
                StatusCode::WorkflowExecutionError,
                format!("workflow router for `{source}`: {msg}"),
            ))
        }
        Err(_) => {
            return Err(build_error(
                StatusCode::WorkflowExecutionError,
                format!("workflow router for `{source}`: no reply (callback dropped)"),
            ))
        }
    };
    parse_router_selection(&raw).map_err(|e| build_error(StatusCode::WorkflowExecutionError, e))
}

/// A node body backed by an ArkTS `(inputsJson) => string` callback.
struct NapiNodeBody {
    comp_id: String,
    tsfn: OwnedTsfn,
    outputs: NodeOutputs,
}

#[async_trait]
impl WorkflowNodeBody for NapiNodeBody {
    async fn run(&self, inputs: Value) -> Result<Value, BaseError> {
        let output = host_node_body(self.tsfn.raw(), &self.comp_id, inputs).await?;
        // Record for any conditional router whose source is this node
        // (divergence-3 device, same as jni's `JniComponentBody`).
        self.outputs.record(&self.comp_id, output.clone());
        Ok(output)
    }
}

/// A conditional-edge selector backed by an ArkTS `(sourceOutputJson) => string`
/// callback.
struct NapiRouter {
    source: String,
    tsfn: OwnedTsfn,
    outputs: NodeOutputs,
}

#[async_trait]
impl Selector for NapiRouter {
    async fn select(&self) -> Result<Vec<String>, BaseError> {
        let source_output = self.outputs.get(&self.source).unwrap_or(Value::Null);
        host_router_select(self.tsfn.raw(), &self.source, source_output).await
    }
}

/// Push one `(type, payloadJson)` frame (nonblocking). A closed queue frees the
/// box here so it cannot leak — the run is already over from the host's view.
unsafe fn push_frame(tsfn: SendPtr, type_: &str, payload: &str) {
    let boxed: Box<[String; 2]> = Box::new([type_.to_string(), payload.to_string()]);
    let ptr = Box::into_raw(boxed);
    if enqueue(tsfn, ptr as *mut c_void) != napi_status::ok {
        drop(Box::from_raw(ptr));
    }
}

/// The stream tsfn `call_js_cb`: rebuilds `(type, payloadJson)` and calls ArkTS
/// `onChunk(type, payloadJson)` on the main thread.
unsafe extern "C" fn stream_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let frame = Box::from_raw(data as *mut [String; 2]);
    let argv = [new_string(env, &frame[0]), new_string(env, &frame[1])];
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

/// Push a single owned string as one arg (the completion frame).
unsafe fn push_string(tsfn: SendPtr, payload: String) {
    let boxed = Box::new(payload);
    let ptr = Box::into_raw(boxed);
    if enqueue(tsfn, ptr as *mut c_void) != napi_status::ok {
        drop(Box::from_raw(ptr));
    }
}

/// The completion tsfn `call_js_cb`: `onDone(outputJson)`.
unsafe extern "C" fn done_call_js_cb(
    env: napi_env,
    js_callback: napi_value,
    _context: *mut c_void,
    data: *mut c_void,
) {
    if data.is_null() {
        return;
    }
    let payload = Box::from_raw(data as *mut String);
    let argv = [new_string(env, &payload)];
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
// 无阻塞取锁
// ------------------------------------------------------------

/// Run `f` against the handle's workflow **without blocking the caller**:
/// `try_lock`, apply, unwrap. A running workflow yields `ERR_WORKFLOW_HANDLER`
/// rather than queueing the call (never `block_on` — see the module's lock
/// discipline note). The guard lives only inside this frame; no `Arc::leak`.
unsafe fn with_entry<R>(
    env: napi_env,
    op: &str,
    handle: u64,
    f: impl FnOnce(&mut Workflow) -> R,
) -> Result<R, napi_value> {
    let Some(entry) = get_workflow_entry(handle) else {
        return Err(not_found(env, handle));
    };
    let mut guard = match entry.workflow.try_lock() {
        Ok(g) => g,
        Err(_) => {
            return Err(napi_error_json(
                env,
                &format!("{op}: the workflow is running; the call is rejected until it settles"),
                ERR_WORKFLOW_HANDLER,
            ))
        }
    };
    Ok(f(&mut guard))
}

// ============================================================
// 句柄生命周期（5）
// ============================================================

/// `workflowCreate(cardJson) -> number`. The card is `WorkflowCard`
/// (serde-derived), so the host sends it as JSON.
pub unsafe extern "C" fn workflow_create_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(env, "workflowCreate requires (cardJson)", ERR_WORKFLOW_PAYLOAD);
    }
    let raw = extract_string(env, argv[0]);
    let card: WorkflowCard = match serde_json::from_str(&raw) {
        Ok(c) => c,
        Err(e) => {
            return napi_error_json(
                env,
                &format!("workflowCreate: cardJson is invalid: {e}"),
                ERR_WORKFLOW_PAYLOAD,
            )
        }
    };
    int64_value(env, register_workflow(card) as i64)
}

/// `workflowDestroy(handle) -> void`. Idempotent.
pub unsafe extern "C" fn workflow_destroy_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        remove_workflow(handle_arg(env, argv[0]));
    }
    undefined(env)
}

/// `workflowGetCard(handle) -> string`. The card JSON.
pub unsafe extern "C" fn workflow_get_card_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(env, "workflowGetCard requires (handle)", ERR_WORKFLOW_PAYLOAD);
    }
    let handle = handle_arg(env, argv[0]);
    // `card()` takes `&self`; a `try_lock` keeps us off the busy run path
    // without a nested `block_on`.
    match with_entry(env, "workflowGetCard", handle, |wf| {
        serde_json::to_string(wf.card()).unwrap_or_else(|_| "{}".to_string())
    }) {
        Ok(s) => new_string(env, &s),
        Err(err_value) => err_value,
    }
}

/// `workflowIsStreaming(handle) -> number` (0/1).
pub unsafe extern "C" fn workflow_is_streaming_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return boolean_value(env, false);
    }
    let handle = handle_arg(env, argv[0]);
    match with_entry(env, "workflowIsStreaming", handle, |wf| wf.is_streaming()) {
        Ok(b) => boolean_value(env, b),
        // A missing handle / busy lock both read as "not streaming" — the
        // number-returning shape has no error channel.
        Err(_) => boolean_value(env, false),
    }
}

/// `workflowGetEndCompId(handle) -> string`.
pub unsafe extern "C" fn workflow_get_end_comp_id_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "workflowGetEndCompId requires (handle)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    match with_entry(env, "workflowGetEndCompId", handle, |wf| {
        wf.end_comp_id().to_string()
    }) {
        Ok(s) => new_string(env, &s),
        Err(err_value) => err_value,
    }
}

// ============================================================
// 构图（7）
// ============================================================

/// Build the standard "busy" error (a builder call arriving while a run holds
/// the lock).
unsafe fn busy(env: napi_env, op: &str) -> napi_value {
    napi_error_json(
        env,
        &format!("{op}: the workflow is running; the call is rejected until it settles"),
        ERR_WORKFLOW_HANDLER,
    )
}

/// Shared tail for the three node-registering builders: create the node-body
/// tsfn, hand core a `CallbackComponent`, take the lock and apply.
unsafe fn register_node(
    env: napi_env,
    handle: u64,
    comp_id: &str,
    callback: napi_value,
    apply: impl FnOnce(&mut Workflow, &CallbackComponent) -> Result<(), BaseError>,
) -> napi_value {
    let Some(entry) = get_workflow_entry(handle) else {
        return not_found(env, handle);
    };
    let Some(tsfn) = create_tsfn(
        env,
        callback,
        "openjiuwen_workflow_node_body",
        round_trip_call_js_cb,
    ) else {
        return napi_error_json(
            env,
            "failed to create the node-body callback (threadsafe function)",
            ERR_WORKFLOW_HANDLER,
        );
    };
    let body = Arc::new(NapiNodeBody {
        comp_id: comp_id.to_string(),
        tsfn: OwnedTsfn(tsfn),
        outputs: entry.outputs.clone(),
    });
    let component = CallbackComponent::new(body);
    let mut guard = match entry.workflow.try_lock() {
        Ok(g) => g,
        Err(_) => return busy(env, "workflow component registration"),
    };
    napi_result_or_error(env, apply(&mut guard, &component).map(|_| ok_payload()))
}

/// `workflowSetStartComp(handle, compId, nodeBody, argsJson?) -> string`.
/// `argsJson`: `{inputsSchema?, outputsSchema?, name?}`.
pub unsafe extern "C" fn workflow_set_start_comp_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "workflowSetStartComp requires (handle, compId, nodeBody, argsJson?)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let comp_id = extract_string(env, argv[1]);
    let raw = opt_string(env, &argv, 3).unwrap_or_default();
    let args = match parse_component_args(&raw) {
        Ok(a) => a,
        Err(e) => return napi_error_json(env, &e, ERR_WORKFLOW_PAYLOAD),
    };
    register_node(env, handle, &comp_id, argv[2], |wf, c| {
        wf.set_start_comp(
            &comp_id,
            c,
            args.inputs_schema,
            args.outputs_schema,
            args.name.as_deref(),
        )
        .map(|_| ())
    })
}

/// `workflowAddComponent(handle, compId, nodeBody, argsJson?) -> string`.
/// `argsJson` carries the full `AddWorkflowCompArgs` field set.
pub unsafe extern "C" fn workflow_add_component_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "workflowAddComponent requires (handle, compId, nodeBody, argsJson?)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let comp_id = extract_string(env, argv[1]);
    let raw = opt_string(env, &argv, 3).unwrap_or_default();
    let args = match parse_component_args(&raw) {
        Ok(a) => a,
        Err(e) => return napi_error_json(env, &e, ERR_WORKFLOW_PAYLOAD),
    };
    register_node(env, handle, &comp_id, argv[2], |wf, c| {
        wf.add_workflow_comp(&comp_id, c, args).map(|_| ())
    })
}

/// `workflowSetEndComp(handle, compId, nodeBody, argsJson?) -> string`.
/// `argsJson`: `{inputsSchema?, outputsSchema?, streamInputsSchema?,
/// streamOutputsSchema?, responseMode?, name?}`.
pub unsafe extern "C" fn workflow_set_end_comp_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "workflowSetEndComp requires (handle, compId, nodeBody, argsJson?)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let comp_id = extract_string(env, argv[1]);
    let raw = opt_string(env, &argv, 3).unwrap_or_default();
    let args = match parse_component_args(&raw) {
        Ok(a) => a,
        Err(e) => return napi_error_json(env, &e, ERR_WORKFLOW_PAYLOAD),
    };
    let response_mode = parse_response_mode(&raw);
    register_node(env, handle, &comp_id, argv[2], |wf, c| {
        wf.set_end_comp(
            &comp_id,
            c,
            args.inputs_schema,
            args.outputs_schema,
            args.stream_inputs_schema,
            args.stream_outputs_schema,
            response_mode.as_deref(),
            args.name.as_deref(),
        )
        .map(|_| ())
    })
}

/// `workflowAddConnection(handle, sourceJson, targetCompId) -> string`.
/// `sourceJson` is a JSON string (`Single`) or a JSON array of strings (`Many`).
pub unsafe extern "C" fn workflow_add_connection_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "workflowAddConnection requires (handle, sourceJson, targetCompId)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let source_raw = extract_string(env, argv[1]);
    let target = extract_string(env, argv[2]);
    let Some(source) = parse_edge_source(&source_raw) else {
        return napi_error_json(
            env,
            "workflowAddConnection: sourceJson must be a string or a string array",
            ERR_WORKFLOW_PAYLOAD,
        );
    };
    let outcome = with_entry(env, "workflowAddConnection", handle, |wf| {
        wf.add_connection(source, &target).map(|_| ok_payload())
    });
    finish(outcome.map(|r| napi_result_or_error(env, r)))
}

/// `workflowAddStreamConnection(handle, sourceCompId, targetCompId) -> string`.
pub unsafe extern "C" fn workflow_add_stream_connection_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "workflowAddStreamConnection requires (handle, sourceCompId, targetCompId)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let source = extract_string(env, argv[1]);
    let target = extract_string(env, argv[2]);
    let outcome = with_entry(env, "workflowAddStreamConnection", handle, |wf| {
        wf.add_stream_connection(&source, &target)
            .map(|_| ok_payload())
    });
    finish(outcome.map(|r| napi_result_or_error(env, r)))
}

/// `workflowAddConditionalConnection(handle, sourceCompId, router) -> string`.
/// The router is an ArkTS `(sourceOutputJson) => string` callback; its reply is
/// normalised by [`parse_router_selection`].
pub unsafe extern "C" fn workflow_add_conditional_connection_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "workflowAddConditionalConnection requires (handle, sourceCompId, router)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let source = extract_string(env, argv[1]);
    let Some(entry) = get_workflow_entry(handle) else {
        return not_found(env, handle);
    };
    let Some(tsfn) = create_tsfn(env, argv[2], "openjiuwen_workflow_router", round_trip_call_js_cb)
    else {
        return napi_error_json(
            env,
            "failed to create the router callback (threadsafe function)",
            ERR_WORKFLOW_HANDLER,
        );
    };
    let router: openjiuwen_core::graph::Router = Arc::new(NapiRouter {
        source: source.clone(),
        tsfn: OwnedTsfn(tsfn),
        outputs: entry.outputs.clone(),
    });
    let mut guard = match entry.workflow.try_lock() {
        Ok(g) => g,
        Err(_) => return busy(env, "workflowAddConditionalConnection"),
    };
    napi_result_or_error(
        env,
        guard
            .add_conditional_connection(&source, router)
            .map(|_| ok_payload()),
    )
}

/// `workflowDraw(handle, title, expandSubgraphJson?) -> string`. Mermaid text.
/// `expandSubgraphJson` is `true` / `false` / a level number (or absent).
pub unsafe extern "C" fn workflow_draw_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "workflowDraw requires (handle, title, expandSubgraphJson?)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let title = extract_string(env, argv[1]);
    let expand_raw = opt_string(env, &argv, 2).unwrap_or_default();
    let expand = parse_expand_subgraph(&expand_raw);
    let outcome = with_entry(env, "workflowDraw", handle, |wf| {
        wf.draw(&title, expand, false).map(Value::String)
    });
    finish(outcome.map(|r| napi_result_or_error(env, r)))
}

// ============================================================
// 异步执行（2）——form A：spawn 后立即返回
// ============================================================

/// `workflowInvokeAsync(handle, inputsJson, sessionId?, onDone) -> string`.
///
/// Spawns `Workflow::invoke` on `TOKIO_RUNTIME` and returns `{"result_type":
/// "started"}` at once — **the main thread must be free when the node bodies
/// fire** (see the module note on the deadlock constraint). `onDone(outputJson)`
/// receives the `WorkflowOutput` (or the core error dict) exactly once.
pub unsafe extern "C" fn workflow_invoke_async_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 4 {
        return napi_error_json(
            env,
            "workflowInvokeAsync requires (handle, inputsJson, sessionId?, onDone)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let inputs_raw = extract_string(env, argv[1]);
    let session_id = opt_string(env, &argv, 2);
    let inputs: Value = match serde_json::from_str(&inputs_raw) {
        Ok(v) => v,
        Err(e) => {
            return napi_error_json(
                env,
                &format!("workflowInvokeAsync: inputsJson is invalid: {e}"),
                ERR_WORKFLOW_PAYLOAD,
            )
        }
    };
    let Some(entry) = get_workflow_entry(handle) else {
        return not_found(env, handle);
    };
    let Some(tsfn) = create_tsfn(env, argv[3], "openjiuwen_workflow_invoke_done", done_call_js_cb)
    else {
        return napi_error_json(
            env,
            "failed to create the completion callback (threadsafe function)",
            ERR_WORKFLOW_HANDLER,
        );
    };
    let guard = OwnedTsfn(tsfn);
    let tsfn = guard.raw();
    crate::TOKIO_RUNTIME.spawn(async move {
        let result: Result<WorkflowOutput, BaseError> = {
            let mut wf = entry.workflow.lock().await;
            let session = create_workflow_session(session_id.as_deref());
            wf.invoke(inputs, session, None).await
        };
        let payload = match result {
            Ok(out) => serde_json::to_string(&out).unwrap_or_else(|_| "{}".to_string()),
            Err(e) => serde_json::to_string(&e.to_dict()).unwrap_or_else(|_| "{}".to_string()),
        };
        unsafe {
            push_string(tsfn, payload);
        }
        // `guard` drops here — releases the tsfn after the completion call.
    });
    started_ack(env)
}

/// `workflowStream(handle, inputsJson, sessionId?, streamModesJson?, onChunk)
/// -> string`.
///
/// Spawns `Workflow::stream` and returns `{"result_type":"started"}` at once;
/// each chunk arrives as `onChunk(type, payloadJson)`, then the terminal
/// `onChunk("stream_end", "{}")`. `streamModesJson` is `["output","trace",
/// "custom"]`-style (absent = core default).
pub unsafe extern "C" fn workflow_stream_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 5] = [std::ptr::null_mut(); 5];
    let argc = read_args(env, info, &mut argv);
    if argc < 5 {
        return napi_error_json(
            env,
            "workflowStream requires (handle, inputsJson, sessionId?, streamModesJson?, onChunk)",
            ERR_WORKFLOW_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let inputs_raw = extract_string(env, argv[1]);
    let session_id = opt_string(env, &argv, 2);
    let modes_raw = opt_string(env, &argv, 3).unwrap_or_default();
    let inputs: Value = match serde_json::from_str(&inputs_raw) {
        Ok(v) => v,
        Err(e) => {
            return napi_error_json(
                env,
                &format!("workflowStream: inputsJson is invalid: {e}"),
                ERR_WORKFLOW_PAYLOAD,
            )
        }
    };
    let modes = parse_stream_modes(&modes_raw);
    let Some(entry) = get_workflow_entry(handle) else {
        return not_found(env, handle);
    };
    let Some(tsfn) = create_tsfn(env, argv[4], "openjiuwen_workflow_stream", stream_call_js_cb)
    else {
        return napi_error_json(
            env,
            "failed to create the stream callback (threadsafe function)",
            ERR_WORKFLOW_HANDLER,
        );
    };
    let guard = OwnedTsfn(tsfn);
    let tsfn = guard.raw();
    crate::TOKIO_RUNTIME.spawn(async move {
        let result = {
            let mut wf = entry.workflow.lock().await;
            let session = create_workflow_session(session_id.as_deref());
            wf.stream(inputs, session, None, modes, |chunk: OutputSchema| {
                // The engine's own `FnMut` sink: a nonblocking push, never a
                // blocking one.
                unsafe {
                    push_frame(tsfn, &chunk.type_, &chunk.payload.to_string());
                }
            })
            .await
        };
        if let Err(e) = result {
            // Surface the failure as a terminal frame before closing the stream
            // (the frame protocol has no other error channel).
            let payload = serde_json::to_string(&e.to_dict()).unwrap_or_else(|_| "{}".to_string());
            unsafe {
                push_frame(tsfn, "stream_error", &payload);
            }
        }
        unsafe {
            push_frame(tsfn, "stream_end", "{}");
        }
        // `guard` drops here — releases the tsfn after the terminal frame.
    });
    started_ack(env)
}
} // end mod napi_workflow_surface (ohos-gated)

/// The property descriptor table for the 14 B05 methods.
#[cfg(target_env = "ohos")]
pub fn workflow_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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

    use napi_workflow_surface as s;

    vec![
        // 句柄生命周期（5）
        method!("workflowCreate", s::workflow_create_cb),
        method!("workflowDestroy", s::workflow_destroy_cb),
        method!("workflowGetCard", s::workflow_get_card_cb),
        method!("workflowIsStreaming", s::workflow_is_streaming_cb),
        method!("workflowGetEndCompId", s::workflow_get_end_comp_id_cb),
        // 构图（7）
        method!("workflowSetStartComp", s::workflow_set_start_comp_cb),
        method!("workflowAddComponent", s::workflow_add_component_cb),
        method!("workflowSetEndComp", s::workflow_set_end_comp_cb),
        method!("workflowAddConnection", s::workflow_add_connection_cb),
        method!(
            "workflowAddStreamConnection",
            s::workflow_add_stream_connection_cb
        ),
        method!(
            "workflowAddConditionalConnection",
            s::workflow_add_conditional_connection_cb
        ),
        method!("workflowDraw", s::workflow_draw_cb),
        // 异步执行（2）
        method!("workflowInvokeAsync", s::workflow_invoke_async_cb),
        method!("workflowStream", s::workflow_stream_cb),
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
    // production surface.

    #[test]
    fn edge_source_takes_a_string_or_a_string_array() {
        assert_eq!(
            parse_edge_source(r#""a""#),
            Some(EdgeSource::Single("a".into()))
        );
        assert_eq!(
            parse_edge_source(r#"["a","b"]"#),
            Some(EdgeSource::Many(vec!["a".into(), "b".into()]))
        );
        assert_eq!(parse_edge_source(r#"123"#), None);
        assert_eq!(parse_edge_source(r#"[1]"#), None);
        assert_eq!(parse_edge_source("not json"), None);
    }

    #[test]
    fn expand_subgraph_accepts_bool_number_or_absent() {
        assert_eq!(parse_expand_subgraph("true"), ExpandSubgraph::Bool(true));
        assert_eq!(parse_expand_subgraph("false"), ExpandSubgraph::Bool(false));
        assert_eq!(parse_expand_subgraph("2"), ExpandSubgraph::Level(2));
        // Absent / null / unparsable all fall back to the core default.
        assert_eq!(parse_expand_subgraph(""), ExpandSubgraph::default());
        assert_eq!(parse_expand_subgraph("null"), ExpandSubgraph::default());
        assert_eq!(parse_expand_subgraph("oops"), ExpandSubgraph::default());
    }

    #[test]
    fn stream_modes_use_the_lowercase_wire_names() {
        assert_eq!(parse_stream_modes(""), None);
        assert_eq!(parse_stream_modes("null"), None);
        assert_eq!(
            parse_stream_modes(r#"["output","trace","custom"]"#),
            Some(vec![StreamMode::Output, StreamMode::Trace, StreamMode::Custom])
        );
        assert_eq!(
            parse_stream_modes(r#"["TRACE"]"#),
            Some(vec![StreamMode::Trace])
        );
        assert_eq!(parse_stream_modes(r#"["nope"]"#), None);
    }

    #[test]
    fn component_args_default_to_cores_own_defaults() {
        let args = parse_component_args("").expect("empty is all-default");
        assert_eq!(args.wait_for_all, None);
        assert_eq!(args.max_retries, 0);
        assert_eq!(args.timeout, -1.0);
        assert!(args.inputs_schema.is_none());
        assert!(args.comp_ability.is_none());
    }

    #[test]
    fn component_args_read_every_field() {
        let raw = r#"{"waitForAll":true,"inputsSchema":{"a":1},"outputsSchema":{"b":2},"streamOutputsSchema":{"c":3},"compAbility":["invoke","stream"],"maxRetries":3,"timeout":7.5,"name":"n","exceptionConfig":null}"#;
        let args = parse_component_args(raw).expect("valid args");
        assert_eq!(args.wait_for_all, Some(true));
        assert_eq!(args.max_retries, 3);
        assert_eq!(args.timeout, 7.5);
        assert_eq!(args.name.as_deref(), Some("n"));
        assert_eq!(args.inputs_schema, Some(json!({"a": 1})));
        assert_eq!(args.stream_outputs_schema, Some(json!({"c": 3})));
        assert_eq!(
            args.comp_ability,
            Some(vec![ComponentAbility::Invoke, ComponentAbility::Stream])
        );
    }

    #[test]
    fn component_args_reject_a_present_but_malformed_field() {
        assert!(parse_component_args(r#"{"waitForAll":"yes"}"#).is_err());
        assert!(parse_component_args(r#"{"compAbility":["bogus"]}"#).is_err());
        assert!(parse_component_args(r#"{"maxRetries":"three"}"#).is_err());
        assert!(parse_component_args("[1,2]").is_err());
        assert!(parse_component_args("nonsense").is_err());
        // Absent fields are fine; `null` counts as absent.
        assert!(parse_component_args(r#"{"waitForAll":null}"#).is_ok());
    }

    #[test]
    fn response_mode_is_read_off_the_same_args_object() {
        assert_eq!(parse_response_mode(""), None);
        assert_eq!(parse_response_mode(r#"{"inputsSchema":{}}"#), None);
        assert_eq!(
            parse_response_mode(r#"{"responseMode":"streaming"}"#),
            Some("streaming".to_string())
        );
    }

    #[test]
    fn router_selection_matches_the_jni_normalisation() {
        assert_eq!(parse_router_selection(""), Ok(vec![]));
        assert_eq!(parse_router_selection("  null "), Ok(vec![]));
        assert_eq!(parse_router_selection("b"), Ok(vec!["b".to_string()]));
        assert_eq!(
            parse_router_selection(r#"["a","b"]"#),
            Ok(vec!["a".to_string(), "b".to_string()])
        );
        assert!(parse_router_selection(r#"[""]"#).is_err());
        assert!(parse_router_selection("[bad").is_err());
    }

    #[test]
    fn registry_round_trips_and_clear_is_idempotent() {
        let card = WorkflowCard {
            id: "wf-1".to_string(),
            name: "n".to_string(),
            description: String::new(),
            version: "0.1".to_string(),
            input_params: None,
        };
        let handle = register_workflow(card);
        assert!(get_workflow_entry(handle).is_some());
        assert!(remove_workflow(handle));
        assert!(get_workflow_entry(handle).is_none());
        assert!(!remove_workflow(handle));
        let _ = clear_workflow_registry();
        assert!(get_workflow_entry(u64::MAX).is_none());
    }

    #[test]
    fn node_outputs_record_read_and_clear() {
        let cell = NodeOutputs::default();
        assert!(cell.get("a").is_none());
        cell.record("a", json!({"v": 1}));
        assert_eq!(cell.get("a"), Some(json!({"v": 1})));
        cell.clear();
        assert!(cell.get("a").is_none());
    }
}
