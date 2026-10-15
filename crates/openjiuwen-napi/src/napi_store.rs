//! B06 — `store` 面（openjiuwen-napi 接口规范 §3 / §4 / §7）。
//!
//! 对齐 `crates/openjiuwen-jni/src/jni_redis_store.rs`(11) /
//! `jni_inmemory_checkpointer.rs`(5) / `jni_checkpointer.rs`(1) 三个 store 类的
//! 17 个原生方法，共 **20** 个接口，落在**两个**域前缀上：`kv`(11) + `checkpoint`(9)。
//!
//! # 可达面（本批注定只做 `store` 的两个公开子面）
//!
//! `store.rs` 在 2026-10-11 的 C07 门面收窄里**只留两个子模块 `pub`**：
//! `store::kv` 与 `store::checkpoint`。其余五个存储面（`db` / `message` /
//! `vector` / `index` / `embedding` / `reranker`）连同 `testing` 全是 `pub(crate)`
//! ⇒ **外部 crate 连名字都命名不出来**（不能 `use`、不能构造、不能实现），故本批
//! 的边界是 **core 结构给的，不是本模块自行收窄的**。`store` 全域**无 feature
//! 门控**，一切无条件编译。
//!
//! 根层也无 `pub use` 再导出：`store::kv::*` / `store::checkpoint::*` 就是全部可达面。
//!
//! # 两个前缀（规范 §3）
//!
//! * `kv*` —— `store::kv` 面，**11** 个：句柄 2 + 单键读写 5 + 前缀扫描 2 + 批处理 2。
//! * `checkpoint*` —— `store::checkpoint` 面，**9** 个：句柄 2 + 建后端 1 +
//!   会话快照 5 + 进程默认检查点的装/取 2。
//!
//! # 同步 / 异步（**本批没有任何宿主回调，故无 B05 的死锁之虞**）
//!
//! * KV 面**全同步**（`BaseKVStore` 不是 `async_trait`）⇒ 直接调用，无 `block_on`。
//! * 检查点面的 `save` / `recover` / `clear` / `session_exists` / `release` 是
//!   `#[async_trait]` ⇒ `TOKIO_RUNTIME.block_on`。**这里 `block_on` 是安全的**：
//!   B05 的判据是「引擎 await 宿主回调」（主线程被占时 tsfn 的 `call_js_cb` 永
//!   不触发 ⇒ 死锁），而检查点后端是**纯存储**（内存 map / sqlite / in-process
//!   redis），**永不会回调宿主**；且 napi 侧**没有任何注入自定义 `Checkpointer`
//!   的通道**（core 的 `CheckpointerFactory::registry()` 是 `pub(crate)`，
//!   napi 命名不到，见下），故不存在「宿主自己写一个会回调 JS 的检查点」这条路。
//! * 建后端、建/销句柄、装默认检查点本身**同步**（构造器全是 `fn`）。
//!
//! # 后端怎么选（`kvConnect` / `checkpointCreate` 的 `configJson`）
//!
//! `CheckpointerFactory::create` 在本 crate **用不了**——它的 provider 注册表
//! （`CheckpointerFactory::registry()`）是 `pub(crate)`，且**启动时是空的**
//! （`store` 内无任何自动注册），经它调用必然报
//! 「No checkpointer provider registered for type」。故本模块**直接建实现**
//! （与 jni 的 `nativeCreate` 同口径——jni 也只建 `InProcessRedisClient`）：
//!
//! ```text
//! kvConnect(configJson) -> handle
//!   {"type":"in_process"}                     // InProcessRedisClient（jni `kvCreate` 即此）
//!   {"type":"in_memory"}                      // 同上（别名，免与检查点面同名踩坑）
//!   {"type":"sqlite","dbPath":"/data/kv.db"}  // SqliteKVStore（dbPath 可为 ":memory:"）
//!
//! checkpointCreate(configJson) -> handle
//!   {"type":"in_memory"}                          // InMemoryCheckpointer
//!   {"type":"persistence","kv":{<kv config>}}     // PersistenceCheckpointer over 一个 KV 后端
//!   {"type":"redis_checkpointer_cluster","kv":{…}} // 同上（core 给 persistence 的别名）
//!   // `kv` 缺省 = {"type":"in_process"}（进程内，进程退出即失，与 jni 一致）
//! ```
//!
//! 类型名常量取自 core（`TYPE_IN_MEMORY` / `TYPE_PERSISTENCE` /
//! `TYPE_REDIS_CLUSTER`），不另造字面量。**真 redis 不可达**——core 的
//! `kv::redis_client_factory::create_standalone_client` 是个返回 `Ok(())` 的空桩
//! （不建连接），故 `"redis"` 不是合法 kv 类型；`redis_checkpointer_cluster`
//! 走的是「persistence 换一个 KV 后端」，与 jni 的 `JniRedisStore` 同理。
//!
//! # JSON 边界协议（规范 §4）
//!
//! * 句柄用 `number`（进程内自增 u64，与 B02–B05 同口径）。
//! * `SessionSnapshot` / `WorkflowSnapshot` 有 serde 派生 ⇒ 直接 serde 往返；
//!   `RedisValue` **没有** serde 派生 ⇒ 本模块自带手写编解码（host 可测）。
//! * **`RedisValue` 的编解码与 jni 逐条对齐**（`jni_redis_store.rs:61-97`），
//!   保证两个 FFI 的**值形状**一致：
//!   - `Null` ↔ `null`；`Bool` ↔ `bool`；`Int`/`Long` ↔ `number`；
//!     `String` ↔ `string`；`List` ↔ `array`；`Map` ↔ `object`。
//!   - JSON `number` **解回 `Long`**（jni 同此；`Int` 只是 core 内部的窄臂）。
//!   - `Bytes` → **有损 UTF-8 字符串**（jni 同此——`String::from_utf8_lossy`）。
//!     core 自己的默认后端也保不住二进制（`SqliteKVStore` 把非字符串臂
//!     `format!("{other:?}")` 成文本），故这不是本层新引入的损失。
//! * **可选参数用真 `number`**（`expirySecs` / `batchSize`），不是 jni 的
//!   「JSON 字符串传 `"null"`」——napi 边界有真类型，`.d.ts` 里声明为 `?` 即可；
//!   缺省 / `0` / 负数一律读作「不设」。
//! * **严格 JSON**：`valueJson` / `keysJson` / `configJson` / `snapshotJson`
//!   解析失败一律报 `ERR_STORE_PAYLOAD`（错误消息里点明「纯字符串要带引号」）。
//!   **偏离 jni 的一处**：jni 的 `exclusiveSet` 在解析失败时**静默回退**成
//!   `RedisValue::String(原文)`，本模块**不静默**——与本 crate 其余面
//!   （`a2aCreate(cardJson)` 等）一致，宁可报错也不猜。这是**错误处理**的分歧，
//!   **值形状**仍与 jni 逐条一致（上一条）。
//!
//! # 错误码（规范 §7.3，段 `120900`–`120999`）
//!
//! | 号 | 常量 | 语义 |
//! |---|---|---|
//! | `120900` | `ERR_STORE_HANDLE` | 句柄无登记（两个面共用） |
//! | `120901` | `ERR_STORE_PAYLOAD` | 入参缺失，或其 JSON 解析不出 / 形状不对 |
//! | `120902` | `ERR_STORE_BACKEND` | 后端建不出来（类型不认识 / sqlite 打不开） |
//! | `120903` | `ERR_STORE_OPERATION` | 存储操作本身失败（`StoreError`：后端 IO / 不支持） |
//!
//! **为什么 `StoreError` 是 B 类**：`BaseKVStore` 的失败型是 `kv::StoreError`，
//! 它**不是** `BaseError`，因此**没有** core `to_code()` 号可透传。A 类号
//! 「FFI 不得重编」（§7.1 铁律），故按 B 类报，号段落在 store 段。
//!
//! **数字返回型没有错误信道**（M2 以来的既有口径，`a2aServerIsRunning` /
//! `workflowIsStreaming` 同此）：`kvExists` / `kvSetExclusive` / `checkpointExists`
//! 失败一律读到 `0`，`kvDeleteBatch`（计数）失败一律读到 `0`。
//! 换言之 **`0` 在这四个面上同时表示「否/零」与「出错」**——需要区分时先调
//! `kvExists` 之外的 JSON 面（如 `kvGet`，它有真错误信道）探路。
//!
//! # 锁序
//!
//! 两张登记表各一把 `std::sync::Mutex`，**临界区只做 get/insert/remove**
//! （store 句柄是 `Arc`，克隆即出锁），故**绝不在持锁时做存储 IO**，
//! 也就不会出现「持锁等 IO」的阻塞链。检查点的 `block_on` 一律在**已出锁**之后。

#![cfg_attr(not(target_env = "ohos"), allow(dead_code, unused_imports))]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};

use openjiuwen_core::store::checkpoint::inmemory::InMemoryCheckpointer;
use openjiuwen_core::store::checkpoint::persistence::PersistenceCheckpointer;
use openjiuwen_core::store::checkpoint::{
    get_default_checkpointer, set_default_checkpointer, Checkpointer, SessionSnapshot,
    SharedCheckpointer, TYPE_IN_MEMORY, TYPE_PERSISTENCE, TYPE_REDIS_CLUSTER,
};
use openjiuwen_core::store::kv::{
    BaseKVStore, InProcessRedisClient, RedisValue, SqliteKVStore, StoreError,
};

// ============================================================
// 进程状态：两张句柄登记表（共用一个自增源）
// ============================================================

lazy_static::lazy_static! {
    /// handle → KV 后端。`Arc<dyn BaseKVStore>`（jni 的 `KV_REGISTRY` 同形，
    /// 只是那边句柄是字符串、这边是 u64）。
    static ref KV_REGISTRY: Mutex<std::collections::HashMap<u64, Arc<dyn BaseKVStore>>> =
        Mutex::new(std::collections::HashMap::new());
    /// handle → 检查点后端。
    static ref CHECKPOINT_REGISTRY: Mutex<std::collections::HashMap<u64, SharedCheckpointer>> =
        Mutex::new(std::collections::HashMap::new());
}

/// Monotonic handle source shared by both faces (one counter ⇒ one number space
/// ⇒ a handle can never name the wrong face by accident; starts at 1 because
/// `0` reads as "no handle" to a caller that forgot to check).
static NEXT_STORE_ID: AtomicU64 = AtomicU64::new(1);

fn next_handle() -> u64 {
    NEXT_STORE_ID.fetch_add(1, Ordering::SeqCst)
}

/// Register a KV backend, hand back its handle.
pub(crate) fn register_kv(store: Arc<dyn BaseKVStore>) -> u64 {
    let handle = next_handle();
    KV_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(handle, store);
    handle
}

/// Resolve a KV handle (an `Arc` clone — the lock is released before any IO).
pub(crate) fn get_kv(handle: u64) -> Option<Arc<dyn BaseKVStore>> {
    KV_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&handle)
        .cloned()
}

/// Drop a KV handle. `true` if it was present (idempotent, like the a2a / mcp /
/// workflow remove contracts).
pub(crate) fn remove_kv(handle: u64) -> bool {
    KV_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&handle)
        .is_some()
}

/// Register a checkpointer, hand back its handle.
pub(crate) fn register_checkpoint(cp: SharedCheckpointer) -> u64 {
    let handle = next_handle();
    CHECKPOINT_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(handle, cp);
    handle
}

/// Resolve a checkpoint handle.
pub(crate) fn get_checkpoint(handle: u64) -> Option<SharedCheckpointer> {
    CHECKPOINT_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&handle)
        .cloned()
}

/// Drop a checkpoint handle. `true` if it was present.
pub(crate) fn remove_checkpoint(handle: u64) -> bool {
    CHECKPOINT_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&handle)
        .is_some()
}

/// env 析构（规范 §8）：清空两张登记表。drop 一个 `PersistenceCheckpointer`
/// 会连带 drop 它的 `Arc<dyn BaseKVStore>`（sqlite 连接在此刻关闭），
/// 都是**同步** drop —— **不可 `block_on`**（同 `napi_cleanup` 的安全注记）。
pub(crate) fn clear_store_registries() -> usize {
    let n = KV_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .len()
        + CHECKPOINT_REGISTRY
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .len();
    KV_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    CHECKPOINT_REGISTRY
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    n
}

// ============================================================
// 纯逻辑助手（host 可测；不引用任何 NAPI 符号）
// ============================================================

/// 入参失败的两类 —— 决定该报哪个 B 类号。
#[derive(Debug, PartialEq)]
pub(crate) enum StoreArgError {
    /// 入参缺失 / JSON 解析不出 / 形状不对 ⇒ `ERR_STORE_PAYLOAD`（120901）。
    Payload(String),
    /// 后端类型不认识、或后端构造失败（sqlite 打不开）⇒ `ERR_STORE_BACKEND`（120902）。
    Backend(String),
}

/// `RedisValue` → JSON。与 jni `redis_value_to_json`（`jni_redis_store.rs:61-77`）
/// **逐条对齐**：`Int`/`Long` 同归 `number`，`Bytes` 走有损 UTF-8。
pub(crate) fn redis_value_to_json(v: &RedisValue) -> Value {
    match v {
        RedisValue::String(s) => Value::String(s.clone()),
        RedisValue::Bytes(b) => Value::String(String::from_utf8_lossy(b).into_owned()),
        RedisValue::Int(i) | RedisValue::Long(i) => Value::Number((*i).into()),
        RedisValue::Bool(b) => Value::Bool(*b),
        RedisValue::Null => Value::Null,
        RedisValue::List(items) => Value::Array(items.iter().map(redis_value_to_json).collect()),
        RedisValue::Map(map) => {
            let mut obj = Map::new();
            for (k, val) in map {
                obj.insert(k.clone(), redis_value_to_json(val));
            }
            Value::Object(obj)
        }
    }
}

/// JSON → `RedisValue`。与 jni `json_to_redis_value`（`jni_redis_store.rs:79-97`）
/// **逐条对齐**：`number` 解回 `Long`；`object` 解回 `Map`（`Bytes` 无 JSON 来源，
/// 与 jni 一致——二进制只在后端内部出现，出去时按上面那条走有损 UTF-8）。
pub(crate) fn json_to_redis_value(v: &Value) -> RedisValue {
    match v {
        Value::Null => RedisValue::Null,
        Value::Bool(b) => RedisValue::Bool(*b),
        Value::Number(n) => n
            .as_i64()
            .map(RedisValue::Long)
            .unwrap_or_else(|| RedisValue::String(n.to_string())),
        Value::String(s) => RedisValue::String(s.clone()),
        Value::Array(arr) => RedisValue::List(arr.iter().map(json_to_redis_value).collect()),
        Value::Object(obj) => {
            let mut map = BTreeMap::new();
            for (k, val) in obj {
                map.insert(k.clone(), json_to_redis_value(val));
            }
            RedisValue::Map(map)
        }
    }
}

/// 从 `keysJson`（JSON 字符串数组）解析批量键。形状不对即报 `Payload`。
pub(crate) fn parse_keys(raw: &str) -> Result<Vec<String>, StoreArgError> {
    let parsed: Value = serde_json::from_str(raw).map_err(|e| {
        StoreArgError::Payload(format!("keysJson is not valid JSON: {e}"))
    })?;
    let arr = parsed.as_array().ok_or_else(|| {
        StoreArgError::Payload("keysJson must be a JSON array of strings".to_string())
    })?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item.as_str().ok_or_else(|| {
            StoreArgError::Payload("keysJson must be a JSON array of strings".to_string())
        })?;
        out.push(s.to_string());
    }
    Ok(out)
}

/// 搭一个 kv 后端。`configJson` 的形状见模块头。
pub(crate) fn parse_kv_backend(raw: &str) -> Result<Arc<dyn BaseKVStore>, StoreArgError> {
    let conf: Value = serde_json::from_str(raw)
        .map_err(|e| StoreArgError::Payload(format!("configJson is not valid JSON: {e}")))?;
    let type_ = conf
        .get("type")
        .and_then(|t| t.as_str())
        .ok_or_else(|| StoreArgError::Payload("configJson requires a string `type`".to_string()))?;
    match type_ {
        // 进程内后端（jni `kvCreate` 就是这一个）。
        "in_process" | TYPE_IN_MEMORY => {
            let kv: Arc<dyn BaseKVStore> = Arc::new(InProcessRedisClient::new());
            Ok(kv)
        }
        "sqlite" => {
            let path = conf.get("dbPath").and_then(|p| p.as_str()).ok_or_else(|| {
                StoreArgError::Payload("sqlite backend requires a string `dbPath`".to_string())
            })?;
            let store = SqliteKVStore::new(path).map_err(|e| {
                StoreArgError::Backend(format!("sqlite backend could not be opened: {e}"))
            })?;
            let kv: Arc<dyn BaseKVStore> = Arc::new(store);
            Ok(kv)
        }
        other => Err(StoreArgError::Backend(format!(
            "unknown kv backend type `{other}` (expected \"in_process\" or \"sqlite\")"
        ))),
    }
}

/// 搭一个检查点后端。`configJson` 的形状见模块头。
///
/// 注意**不**经 `CheckpointerFactory::create` —— 它的 provider 注册表是
/// `pub(crate)` 且启动为空（见模块头），问它必然失败。
pub(crate) fn parse_checkpointer(raw: &str) -> Result<SharedCheckpointer, StoreArgError> {
    let conf: Value = serde_json::from_str(raw)
        .map_err(|e| StoreArgError::Payload(format!("configJson is not valid JSON: {e}")))?;
    let type_ = conf
        .get("type")
        .and_then(|t| t.as_str())
        .ok_or_else(|| StoreArgError::Payload("configJson requires a string `type`".to_string()))?;
    match type_ {
        TYPE_IN_MEMORY => {
            let cp: SharedCheckpointer = Arc::new(InMemoryCheckpointer::new());
            Ok(cp)
        }
        TYPE_PERSISTENCE | TYPE_REDIS_CLUSTER => {
            let kv = match conf.get("kv") {
                // 缺省＝进程内 KV（与 jni 的内存检查点同寿命语义）。
                None | Some(Value::Null) => parse_kv_backend("{\"type\":\"in_process\"}")?,
                Some(Value::String(s)) => parse_kv_backend(s)?,
                Some(other) => parse_kv_backend(&other.to_string())?,
            };
            let cp: SharedCheckpointer = Arc::new(PersistenceCheckpointer::new(kv));
            Ok(cp)
        }
        other => Err(StoreArgError::Backend(format!(
            "unknown checkpointer type `{other}` (expected \"{TYPE_IN_MEMORY}\", \
             \"{TYPE_PERSISTENCE}\" or \"{TYPE_REDIS_CLUSTER}\")"
        ))),
    }
}

/// `StoreError` → 边界错误号（**B 类**：它没有 core `to_code()` 号，见模块头）。
pub(crate) const fn store_error_code(_e: &StoreError) -> i32 {
    crate::napi_error_codes::ERR_STORE_OPERATION
}

// ============================================================
// OHOS-gated surface（全部 20 个回调）
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_store_surface {
#![allow(dead_code)]

use super::*;

use crate::napi_helpers::{extract_string, napi_error_json, napi_ok_json, napi_result_or_error};
use crate::napi_error_codes::{ERR_STORE_BACKEND, ERR_STORE_HANDLE, ERR_STORE_PAYLOAD};
use crate::{napi_env, napi_status, napi_value};

// ------------------------------------------------------------
// 参数 / 返回值小工具（与 B02–B05 同形）
// ------------------------------------------------------------

unsafe fn read_args(env: napi_env, info: crate::napi_callback_info, argv: &mut [napi_value]) -> usize {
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

/// An optional positive-integer positional arg (absent / non-number / `<= 0` →
/// `None`, i.e. "not set"). Used for `expirySecs` / `batchSize`.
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

/// A builder call's success payload (same shape as B05).
fn ok_payload() -> Value {
    json!({"result_type": "ok"})
}

unsafe fn ok_ack(env: napi_env) -> napi_value {
    napi_ok_json(env, &ok_payload())
}

/// Standard "handle not registered" error.
unsafe fn not_found(env: napi_env, face: &str, handle: u64) -> napi_value {
    napi_error_json(
        env,
        &format!("{face} handle {handle} not found"),
        ERR_STORE_HANDLE,
    )
}

/// Map an argument-parse failure to its B-class code.
unsafe fn arg_error(env: napi_env, op: &str, e: StoreArgError) -> napi_value {
    let (code, msg) = match e {
        StoreArgError::Payload(m) => (ERR_STORE_PAYLOAD, m),
        StoreArgError::Backend(m) => (ERR_STORE_BACKEND, m),
    };
    napi_error_json(env, &format!("{op}: {msg}"), code)
}

/// Map a `Result<Value, StoreError>` to its ArkTS shape (success = the JSON,
/// failure = the B-class operation error dict).
unsafe fn kv_json_op(env: napi_env, r: Result<Value, StoreError>) -> napi_value {
    match r {
        Ok(v) => napi_ok_json(env, &v),
        Err(e) => napi_error_json(env, &e.to_string(), store_error_code(&e)),
    }
}

/// Parse a `valueJson` argument. **Strict** (see the module note on the one
/// divergence from jni): a malformed value is an error, never a silent fallback
/// to `RedisValue::String`.
unsafe fn value_arg(env: napi_env, op: &str, raw: &str) -> Result<RedisValue, napi_value> {
    match serde_json::from_str::<Value>(raw) {
        Ok(v) => Ok(json_to_redis_value(&v)),
        Err(e) => Err(napi_error_json(
            env,
            &format!(
                "{op}: valueJson is not valid JSON: {e} (a plain string must be quoted, e.g. \"hello\")"
            ),
            ERR_STORE_PAYLOAD,
        )),
    }
}

// ============================================================
// KV 面（11）
// ============================================================

/// `kvConnect(configJson) -> number` — build a KV backend and hand back its
/// handle. `configJson` = `{"type":"in_process"}` or
/// `{"type":"sqlite","dbPath":"…"}` (see the module header).
pub unsafe extern "C" fn kv_connect_cb(env: napi_env, info: crate::napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(env, "kvConnect requires (configJson)", ERR_STORE_PAYLOAD);
    }
    let raw = extract_string(env, argv[0]);
    match parse_kv_backend(&raw) {
        Ok(store) => int64_value(env, register_kv(store) as i64),
        Err(e) => arg_error(env, "kvConnect", e),
    }
}

/// `kvDispose(handle) -> void`. Idempotent.
pub unsafe extern "C" fn kv_dispose_cb(env: napi_env, info: crate::napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        remove_kv(handle_arg(env, argv[0]));
    }
    undefined(env)
}

/// `kvPut(handle, key, valueJson) -> {"result_type":"ok"}` (core `set`).
pub unsafe extern "C" fn kv_put_cb(env: napi_env, info: crate::napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(env, "kvPut requires (handle, key, valueJson)", ERR_STORE_PAYLOAD);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(store) = get_kv(handle) else {
        return not_found(env, "kv", handle);
    };
    let key = extract_string(env, argv[1]);
    let value = match value_arg(env, "kvPut", &extract_string(env, argv[2])) {
        Ok(v) => v,
        Err(err_value) => return err_value,
    };
    kv_json_op(env, store.set(&key, &value).map(|_| ok_payload()))
}

/// `kvGet(handle, key) -> valueJson` (core `get`). A missing key reads as `null`
/// — that is core's contract, and it is why `kvExists` exists separately.
pub unsafe extern "C" fn kv_get_cb(env: napi_env, info: crate::napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "kvGet requires (handle, key)", ERR_STORE_PAYLOAD);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(store) = get_kv(handle) else {
        return not_found(env, "kv", handle);
    };
    let key = extract_string(env, argv[1]);
    kv_json_op(env, store.get(&key).map(|v| redis_value_to_json(&v)))
}

/// `kvExists(handle, key) -> number (0/1)` (core `is_exists`). A missing handle
/// or a backend failure also reads as `0` — see the module note on
/// number-returning faces (no error channel).
pub unsafe extern "C" fn kv_exists_cb(env: napi_env, info: crate::napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return boolean_value(env, false);
    }
    let handle = handle_arg(env, argv[0]);
    let key = extract_string(env, argv[1]);
    match get_kv(handle) {
        Some(store) => boolean_value(env, store.is_exists(&key).unwrap_or(false)),
        None => boolean_value(env, false),
    }
}

/// `kvDelete(handle, key) -> {"result_type":"ok"}` (core `delete`).
pub unsafe extern "C" fn kv_delete_cb(env: napi_env, info: crate::napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "kvDelete requires (handle, key)", ERR_STORE_PAYLOAD);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(store) = get_kv(handle) else {
        return not_found(env, "kv", handle);
    };
    let key = extract_string(env, argv[1]);
    kv_json_op(env, store.delete(&key).map(|_| ok_payload()))
}

/// `kvSetExclusive(handle, key, valueJson, expirySecs?) -> number (0/1)`.
/// `true` = the key was absent and is now set (core `exclusive_set`).
pub unsafe extern "C" fn kv_set_exclusive_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 4] = [std::ptr::null_mut(); 4];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return boolean_value(env, false);
    }
    let handle = handle_arg(env, argv[0]);
    let key = extract_string(env, argv[1]);
    let value = match serde_json::from_str::<Value>(&extract_string(env, argv[2])) {
        Ok(v) => json_to_redis_value(&v),
        Err(_) => return boolean_value(env, false),
    };
    let expiry = opt_u64(env, &argv, 3);
    match get_kv(handle) {
        Some(store) => boolean_value(env, store.exclusive_set(&key, &value, expiry).unwrap_or(false)),
        None => boolean_value(env, false),
    }
}

/// `kvGetByPrefix(handle, prefix) -> objectJson` (core `get_by_prefix`). The
/// object is key→value, each value encoded by the `RedisValue` rules above.
pub unsafe extern "C" fn kv_get_by_prefix_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "kvGetByPrefix requires (handle, prefix)", ERR_STORE_PAYLOAD);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(store) = get_kv(handle) else {
        return not_found(env, "kv", handle);
    };
    let prefix = extract_string(env, argv[1]);
    kv_json_op(
        env,
        store.get_by_prefix(&prefix).map(|m| {
            let mut obj = Map::new();
            for (k, v) in m {
                obj.insert(k, redis_value_to_json(&v));
            }
            Value::Object(obj)
        }),
    )
}

/// `kvDeleteByPrefix(handle, prefix, batchSize?) -> {"result_type":"ok"}`
/// (core `delete_by_prefix`).
pub unsafe extern "C" fn kv_delete_by_prefix_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "kvDeleteByPrefix requires (handle, prefix, batchSize?)",
            ERR_STORE_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(store) = get_kv(handle) else {
        return not_found(env, "kv", handle);
    };
    let prefix = extract_string(env, argv[1]);
    let batch = opt_u64(env, &argv, 2).map(|n| n as u32);
    kv_json_op(
        env,
        store.delete_by_prefix(&prefix, batch).map(|_| ok_payload()),
    )
}

/// `kvGetBatch(handle, keysJson) -> arrayJson` (core `mget`). Values come back in
/// the requested order; a missing key reads as `null` in its slot.
pub unsafe extern "C" fn kv_get_batch_cb(env: napi_env, info: crate::napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "kvGetBatch requires (handle, keysJson)", ERR_STORE_PAYLOAD);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(store) = get_kv(handle) else {
        return not_found(env, "kv", handle);
    };
    let keys = match parse_keys(&extract_string(env, argv[1])) {
        Ok(k) => k,
        Err(e) => return arg_error(env, "kvGetBatch", e),
    };
    let refs: Vec<&str> = keys.iter().map(|s| s.as_str()).collect();
    kv_json_op(
        env,
        store.mget(&refs).map(|vs| {
            Value::Array(vs.iter().map(redis_value_to_json).collect())
        }),
    )
}

/// `kvDeleteBatch(handle, keysJson, batchSize?) -> number` (core `batch_delete`;
/// the value is the count removed). Errors read as `0` (number-returning face).
pub unsafe extern "C" fn kv_delete_batch_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return int64_value(env, 0);
    }
    let handle = handle_arg(env, argv[0]);
    let keys = match parse_keys(&extract_string(env, argv[1])) {
        Ok(k) => k,
        Err(_) => return int64_value(env, 0),
    };
    let batch = opt_u64(env, &argv, 2).map(|n| n as u32);
    let refs: Vec<&str> = keys.iter().map(|s| s.as_str()).collect();
    match get_kv(handle) {
        Some(store) => int64_value(env, i64::from(store.batch_delete(&refs, batch).unwrap_or(0))),
        None => int64_value(env, 0),
    }
}

// ============================================================
// checkpoint 面（9）
// ============================================================

/// `checkpointCreate(configJson) -> number` — build a checkpointer and hand back
/// its handle. `configJson` shapes are in the module header.
pub unsafe extern "C" fn checkpoint_create_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(env, "checkpointCreate requires (configJson)", ERR_STORE_PAYLOAD);
    }
    let raw = extract_string(env, argv[0]);
    match parse_checkpointer(&raw) {
        Ok(cp) => int64_value(env, register_checkpoint(cp) as i64),
        Err(e) => arg_error(env, "checkpointCreate", e),
    }
}

/// `checkpointDispose(handle) -> void`. Idempotent.
pub unsafe extern "C" fn checkpoint_dispose_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        remove_checkpoint(handle_arg(env, argv[0]));
    }
    undefined(env)
}

/// `checkpointSave(handle, sessionId, snapshotJson) -> {"result_type":"ok"}`
/// (core `Checkpointer::save`). `snapshotJson` is a `SessionSnapshot`
/// (`{"version":1,"messages":[…]}`); a core failure is passed through as its
/// A-class error dict.
pub unsafe extern "C" fn checkpoint_save_cb(env: napi_env, info: crate::napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "checkpointSave requires (handle, sessionId, snapshotJson)",
            ERR_STORE_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(cp) = get_checkpoint(handle) else {
        return not_found(env, "checkpoint", handle);
    };
    let session_id = extract_string(env, argv[1]);
    let snapshot: SessionSnapshot = match serde_json::from_str(&extract_string(env, argv[2])) {
        Ok(s) => s,
        Err(e) => {
            return napi_error_json(
                env,
                &format!("checkpointSave: snapshotJson is invalid: {e}"),
                ERR_STORE_PAYLOAD,
            )
        }
    };
    let outcome = crate::TOKIO_RUNTIME.block_on(async { cp.save(&session_id, &snapshot).await });
    napi_result_or_error(env, outcome.map(|_| ok_payload()))
}

/// `checkpointLoad(handle, sessionId) -> snapshotJson | null` (core `recover`).
/// `null` means "no prior snapshot" (a fresh session), not an error.
pub unsafe extern "C" fn checkpoint_load_cb(env: napi_env, info: crate::napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "checkpointLoad requires (handle, sessionId)", ERR_STORE_PAYLOAD);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(cp) = get_checkpoint(handle) else {
        return not_found(env, "checkpoint", handle);
    };
    let session_id = extract_string(env, argv[1]);
    let outcome = crate::TOKIO_RUNTIME.block_on(async { cp.recover(&session_id).await });
    napi_result_or_error(
        env,
        outcome.map(|opt| match opt {
            Some(s) => serde_json::to_value(&s).unwrap_or(Value::Null),
            None => Value::Null,
        }),
    )
}

/// `checkpointExists(handle, sessionId) -> number (0/1)` (core `session_exists`).
/// Errors read as `0` (number-returning face).
pub unsafe extern "C" fn checkpoint_exists_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return boolean_value(env, false);
    }
    let handle = handle_arg(env, argv[0]);
    let session_id = extract_string(env, argv[1]);
    match get_checkpoint(handle) {
        Some(cp) => {
            let exists = crate::TOKIO_RUNTIME
                .block_on(async { cp.session_exists(&session_id).await })
                .unwrap_or(false);
            boolean_value(env, exists)
        }
        None => boolean_value(env, false),
    }
}

/// `checkpointDelete(handle, sessionId) -> {"result_type":"ok"}` (core `clear`) —
/// drops the session's agent snapshot (workflow channels live in `release`).
pub unsafe extern "C" fn checkpoint_delete_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "checkpointDelete requires (handle, sessionId)",
            ERR_STORE_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(cp) = get_checkpoint(handle) else {
        return not_found(env, "checkpoint", handle);
    };
    let session_id = extract_string(env, argv[1]);
    let outcome = crate::TOKIO_RUNTIME.block_on(async { cp.clear(&session_id).await });
    napi_result_or_error(env, outcome.map(|_| ok_payload()))
}

/// `checkpointRelease(handle, sessionId) -> {"result_type":"ok"}` (core
/// `release`) — clears the agent snapshot **and** every workflow channel of the
/// session. This is the session-teardown call; `checkpointDelete` is the narrow
/// one.
pub unsafe extern "C" fn checkpoint_release_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(
            env,
            "checkpointRelease requires (handle, sessionId)",
            ERR_STORE_PAYLOAD,
        );
    }
    let handle = handle_arg(env, argv[0]);
    let Some(cp) = get_checkpoint(handle) else {
        return not_found(env, "checkpoint", handle);
    };
    let session_id = extract_string(env, argv[1]);
    let outcome = crate::TOKIO_RUNTIME.block_on(async { cp.release(&session_id).await });
    napi_result_or_error(env, outcome.map(|_| ok_payload()))
}

/// `checkpointSetDefault(handle) -> {"result_type":"ok"}` (core
/// `set_default_checkpointer`) — install the handle's checkpointer as the
/// process-wide default that `Session::new` picks up.
///
/// **Core makes this idempotent**: the first install wins and later calls are
/// logged and ignored (replacing it mid-flight would break sessions already
/// holding the prior `Arc`). This face reports `ok` either way — it cannot tell
/// installed from ignored without racing the core `OnceLock`, and a second call
/// silently keeping the first checkpointer is core's documented contract.
pub unsafe extern "C" fn checkpoint_set_default_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(env, "checkpointSetDefault requires (handle)", ERR_STORE_PAYLOAD);
    }
    let handle = handle_arg(env, argv[0]);
    let Some(cp) = get_checkpoint(handle) else {
        return not_found(env, "checkpoint", handle);
    };
    set_default_checkpointer(cp);
    ok_ack(env)
}

/// `checkpointGetDefault() -> number` (core `get_default_checkpointer`) — hand
/// back a handle for the process default, registering it if it was not yet in
/// the table (so the host can drive it with the same five session faces).
///
/// If `checkpointSetDefault` was never called, core returns a cached in-memory
/// singleton; this face registers that singleton, so two calls hand out two
/// handles over one checkpointer (harmless — the handle is just an address).
pub unsafe extern "C" fn checkpoint_get_default_cb(
    env: napi_env,
    _info: crate::napi_callback_info,
) -> napi_value {
    int64_value(env, register_checkpoint(get_default_checkpointer()) as i64)
}
} // end mod napi_store_surface (ohos-gated)

/// The property descriptor table for the 20 B06 methods.
#[cfg(target_env = "ohos")]
pub fn store_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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

    use napi_store_surface as s;

    vec![
        // KV 面（11）—— store::kv
        method!("kvConnect", s::kv_connect_cb),
        method!("kvDispose", s::kv_dispose_cb),
        method!("kvPut", s::kv_put_cb),
        method!("kvGet", s::kv_get_cb),
        method!("kvExists", s::kv_exists_cb),
        method!("kvDelete", s::kv_delete_cb),
        method!("kvSetExclusive", s::kv_set_exclusive_cb),
        method!("kvGetByPrefix", s::kv_get_by_prefix_cb),
        method!("kvDeleteByPrefix", s::kv_delete_by_prefix_cb),
        method!("kvGetBatch", s::kv_get_batch_cb),
        method!("kvDeleteBatch", s::kv_delete_batch_cb),
        // checkpoint 面（9）—— store::checkpoint
        method!("checkpointCreate", s::checkpoint_create_cb),
        method!("checkpointDispose", s::checkpoint_dispose_cb),
        method!("checkpointSave", s::checkpoint_save_cb),
        method!("checkpointLoad", s::checkpoint_load_cb),
        method!("checkpointExists", s::checkpoint_exists_cb),
        method!("checkpointDelete", s::checkpoint_delete_cb),
        method!("checkpointRelease", s::checkpoint_release_cb),
        method!("checkpointSetDefault", s::checkpoint_set_default_cb),
        method!("checkpointGetDefault", s::checkpoint_get_default_cb),
    ]
}

// ============================================================
// Host tests — pure logic only (no NAPI symbols).
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    // Raw literals below stay SINGLE-LINE on purpose: the naming gate's
    // `#[cfg(test)]` block-skipper tracks string state per line, so a multi-line
    // raw string would desync its brace accounting.

    #[test]
    fn redis_value_json_round_trip_scalars() {
        for v in [
            RedisValue::Null,
            RedisValue::Bool(true),
            RedisValue::Bool(false),
            RedisValue::Long(42),
            RedisValue::Int(-7),
            RedisValue::String("hello".to_string()),
        ] {
            let json = redis_value_to_json(&v);
            let back = json_to_redis_value(&json);
            // Int/Long 在 JSON 里同归 number, 解回来都是 Long —— 值等价,
            // 臂名归一 (与 jni 逐条一致, 见模块头).
            match (&v, &back) {
                (RedisValue::Int(a), RedisValue::Long(b)) => assert_eq!(a, b),
                _ => assert_eq!(v, back),
            }
        }
    }

    #[test]
    fn redis_value_json_round_trip_nested() {
        let mut m = BTreeMap::new();
        m.insert("a".to_string(), RedisValue::Long(1));
        m.insert(
            "b".to_string(),
            RedisValue::List(vec![RedisValue::String("x".to_string()), RedisValue::Null]),
        );
        let v = RedisValue::Map(m);
        let back = json_to_redis_value(&redis_value_to_json(&v));
        assert_eq!(v, back);
    }

    #[test]
    fn bytes_encode_as_lossy_utf8_like_jni() {
        // jni 同此: `String::from_utf8_lossy`. 值形状两个 FFI 必须一致.
        let v = RedisValue::Bytes(b"abc".to_vec());
        assert_eq!(redis_value_to_json(&v), Value::String("abc".to_string()));
    }

    #[test]
    fn parse_keys_accepts_a_string_array_only() {
        assert_eq!(
            parse_keys("[\"a\",\"b\"]").unwrap(),
            vec!["a".to_string(), "b".to_string()]
        );
        assert_eq!(parse_keys("[]").unwrap(), Vec::<String>::new());
        assert!(matches!(
            parse_keys("{not json"),
            Err(StoreArgError::Payload(_))
        ));
        assert!(matches!(
            parse_keys("{\"a\":1}"),
            Err(StoreArgError::Payload(_))
        ));
        assert!(matches!(parse_keys("[1,2]"), Err(StoreArgError::Payload(_))));
    }

    #[test]
    fn kv_backend_config_shapes() {
        assert!(parse_kv_backend("{\"type\":\"in_process\"}").is_ok());
        // "in_memory" 是别名 (免与检查点面的同名类型混淆).
        assert!(parse_kv_backend("{\"type\":\"in_memory\"}").is_ok());
        // sqlite 用 :memory: 也能开 (只是进程内).
        assert!(parse_kv_backend("{\"type\":\"sqlite\",\"dbPath\":\":memory:\"}").is_ok());
        // 缺 dbPath 是 payload 问题.
        assert!(matches!(
            parse_kv_backend("{\"type\":\"sqlite\"}"),
            Err(StoreArgError::Payload(_))
        ));
        // 不认识的类型是后端问题.
        assert!(matches!(
            parse_kv_backend("{\"type\":\"redis\"}"),
            Err(StoreArgError::Backend(_))
        ));
        // 非 JSON / 缺 type 都是 payload 问题.
        assert!(matches!(
            parse_kv_backend("nope"),
            Err(StoreArgError::Payload(_))
        ));
        assert!(matches!(
            parse_kv_backend("{}"),
            Err(StoreArgError::Payload(_))
        ));
    }

    #[test]
    fn checkpointer_config_shapes() {
        assert!(parse_checkpointer("{\"type\":\"in_memory\"}").is_ok());
        // kv 缺省 = 进程内.
        assert!(parse_checkpointer("{\"type\":\"persistence\"}").is_ok());
        assert!(parse_checkpointer(
            "{\"type\":\"persistence\",\"kv\":{\"type\":\"in_process\"}}"
        )
        .is_ok());
        // core 的 redis 别名与 persistence 同路.
        assert!(parse_checkpointer("{\"type\":\"redis_checkpointer_cluster\"}").is_ok());
        assert!(parse_checkpointer(
            "{\"type\":\"persistence\",\"kv\":{\"type\":\"sqlite\",\"dbPath\":\":memory:\"}}"
        )
        .is_ok());
        assert!(matches!(
            parse_checkpointer("{\"type\":\"nope\"}"),
            Err(StoreArgError::Backend(_))
        ));
        assert!(matches!(
            parse_checkpointer("{}"),
            Err(StoreArgError::Payload(_))
        ));
    }

    #[test]
    fn kv_registry_round_trips_through_a_real_backend() {
        // 走真后端 (InProcessRedisClient), 覆盖登记表 + 全部九个读写路径的语义.
        let store = parse_kv_backend("{\"type\":\"in_process\"}").unwrap();
        let handle = register_kv(store);
        let s = get_kv(handle).unwrap();

        s.set("k1", &RedisValue::String("v1".into())).unwrap();
        s.set("k2", &RedisValue::Long(2)).unwrap();
        assert_eq!(
            redis_value_to_json(&s.get("k1").unwrap()),
            Value::String("v1".into())
        );
        assert!(s.is_exists("k2").unwrap());
        assert_eq!(s.get_by_prefix("k").unwrap().len(), 2);
        // 不存在的键 -> Null (不是错误).
        assert_eq!(s.get("nope").unwrap(), RedisValue::Null);

        let mget = s.mget(&["k1", "nope"]).unwrap();
        assert_eq!(mget.len(), 2);
        assert_eq!(mget[1], RedisValue::Null);

        // exclusive_set: 第一次成功, 第二次 (键已在) 失败.
        assert!(s
            .exclusive_set("k3", &RedisValue::Bool(true), None)
            .unwrap());
        assert!(!s
            .exclusive_set("k3", &RedisValue::Bool(false), None)
            .unwrap());

        assert_eq!(s.batch_delete(&["k1", "k2"], None).unwrap(), 2);
        s.delete_by_prefix("k", None).unwrap();
        assert_eq!(s.get_by_prefix("").unwrap().len(), 0);

        assert!(remove_kv(handle));
        assert!(!remove_kv(handle), "remove is idempotent");
        assert!(get_kv(handle).is_none());
    }

    #[test]
    fn checkpoint_registry_round_trips_through_a_real_backend() {
        // 走真后端 (InMemoryCheckpointer) + 真 block_on, 覆盖 create/save/load/
        // exists/delete/release 的文件路径 (异步面用 crate 的全局 runtime).
        let cp = parse_checkpointer("{\"type\":\"in_memory\"}").unwrap();
        let handle = register_checkpoint(cp);
        let cp = get_checkpoint(handle).unwrap();
        let sid = "s1";

        assert!(!crate::TOKIO_RUNTIME
            .block_on(async { cp.session_exists(sid).await })
            .unwrap());
        assert!(crate::TOKIO_RUNTIME
            .block_on(async { cp.recover(sid).await })
            .unwrap()
            .is_none());

        let snap = SessionSnapshot {
            version: SessionSnapshot::VERSION,
            messages: Vec::new(),
        };
        crate::TOKIO_RUNTIME
            .block_on(async { cp.save(sid, &snap).await })
            .unwrap();
        assert!(crate::TOKIO_RUNTIME
            .block_on(async { cp.session_exists(sid).await })
            .unwrap());
        let recovered = crate::TOKIO_RUNTIME
            .block_on(async { cp.recover(sid).await })
            .unwrap()
            .unwrap();
        assert_eq!(recovered.version, SessionSnapshot::VERSION);

        // 序列化往返 (边界上传的正是这个 JSON).
        let json = serde_json::to_value(&recovered).unwrap();
        let back: SessionSnapshot = serde_json::from_value(json).unwrap();
        assert_eq!(back.version, recovered.version);

        crate::TOKIO_RUNTIME
            .block_on(async { cp.clear(sid).await })
            .unwrap();
        assert!(!crate::TOKIO_RUNTIME
            .block_on(async { cp.session_exists(sid).await })
            .unwrap());

        crate::TOKIO_RUNTIME
            .block_on(async { cp.save(sid, &snap).await })
            .unwrap();
        crate::TOKIO_RUNTIME
            .block_on(async { cp.release(sid).await })
            .unwrap();
        assert!(!crate::TOKIO_RUNTIME
            .block_on(async { cp.session_exists(sid).await })
            .unwrap());

        assert!(remove_checkpoint(handle));
        assert!(get_checkpoint(handle).is_none());
    }

    // NOTE: `clear_store_registries` is deliberately NOT unit-tested here. It
    // clears the process-global tables, and `cargo test` runs tests in parallel
    // threads — a drain test would race the two round-trip tests above and pull
    // the handles out from under them. Its wiring into the env-teardown hook is
    // covered by the naming gate's assertion 7 (`clear_*` must be called from
    // `napi_cleanup.rs`).
}
