//! Python 自定义模型客户端 → core `models-custom` SPI 桥。
//!
//! - core 的 `FunctionModelClientFactory` 只注册在 `provider_name = "Custom"` 下，
//!   并按 `client_config.client_id` 查 handler。这里维护一张**可重置的 FFI 路由表**
//!   （`provider 名 → Python 客户端`，带 primary 以便连别名一起注销）。
//! - handler **按 Model 的 `client_id` 瞬时注册**：`Model::new` 会同步创建
//!   `FunctionModelClient` 并直接持有 `Arc<dyn CustomModelHandler>`，之后不再查全局
//!   表，因此注册后立即用 RAII guard 注销——既实现 Model 级隔离（多实例互不覆盖、
//!   并发无竞态窗口），又不泄漏全局 `PyObject`。
//! - `CustomModelHandler::submit` 只受理请求：先把 caller loop 从 `task_local!`
//!   读出（`task_local!` **不跨 `spawn` / `spawn_blocking` 传播**），再 `tokio::spawn`
//!   驱动 Python 协程，最后**恰好发出一个**终态事件（`Completed` / `Failed`）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use serde_json::{json, Value};

use openjiuwen_core::common::exception::{BaseError, StatusCode};
use openjiuwen_core::models::{
    register_custom_model, unregister_custom_model, AssistantMessage, AssistantMessageChunk,
    CancelOutcome, CustomModelEvent, CustomModelEventSink, CustomModelHandler, CustomModelRequest,
    ToolCall,
};

use crate::bridge;
use crate::errors::{py_err_to_base_error, MODEL_EXCEPTIONS};
use crate::rail_bridge::{active_invoke_state, PyInvokeState};
use crate::util::{py_to_value, value_to_py};

/// JSON → core 消息结构（宏：`serde` 不是本 crate 的直接依赖，无法写泛型约束）。
macro_rules! from_wire {
    ($wire:expr, $ty:ty) => {
        serde_json::from_value::<$ty>($wire).map_err(|err| {
            openjiuwen_core::common::exception::build_error(
                StatusCode::ModelCallFailed,
                format!("model client result is not a valid core message: {err}"),
            )
        })
    };
}

/// core `models-custom` SPI 固定的 provider 名。
pub const CUSTOM_PROVIDER: &str = "Custom";

/// 一条路由：Python 客户端（类或实例）+ 注册时的主名（别名共享同一个 primary）。
struct RouteEntry {
    client: PyObject,
    primary: String,
}

fn routes() -> &'static Mutex<HashMap<String, RouteEntry>> {
    static ROUTES: OnceLock<Mutex<HashMap<String, RouteEntry>>> = OnceLock::new();
    ROUTES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 解析 provider 名 → (注册主名, Python 客户端)。
///
/// 依次尝试：精确名 → `llm_{provider}` → 以 `_{provider}` 结尾的注册名
/// （对齐 openjiuwen 的 registry fallback：`client_provider="mock"` 命中 `llm_mock`）。
pub fn resolve(provider: &str) -> Option<(String, PyObject)> {
    let map = routes()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let key = if map.contains_key(provider) {
        provider.to_string()
    } else {
        let prefixed = format!("llm_{provider}");
        if map.contains_key(&prefixed) {
            prefixed
        } else {
            // 后缀匹配可能命中多个注册名：排序后取字典序最小，避免随 HashMap
            // 迭代顺序漂移（同一份注册在不同进程里解析出不同 client）。
            let suffix = format!("_{provider}");
            let mut candidates: Vec<&String> =
                map.keys().filter(|key| key.ends_with(&suffix)).collect();
            candidates.sort();
            candidates.first().map(|key| (*key).clone())?
        }
    };
    let entry = map.get(&key)?;
    Some((
        entry.primary.clone(),
        Python::with_gil(|py| entry.client.clone_ref(py)),
    ))
}

/// 为一个 Model 注册瞬时 handler，返回 `client_id` 键。
///
/// 键优先用该 Model 自己的 `client_id`（core 默认已生成唯一 uuid）；若为空则补一个，
/// 若已被占用（外部显式传了重复 id）则退到临时唯一槽位键，避免覆盖别人的 handler。
pub fn register_transient_handler(
    handler: Arc<PyCustomModelHandler>,
    preferred_key: &str,
) -> Result<String, BaseError> {
    let preferred = if preferred_key.trim().is_empty() {
        new_slot_key()
    } else {
        preferred_key.to_string()
    };
    if register_custom_model(&preferred, handler.clone()).is_ok() {
        return Ok(preferred);
    }
    let fallback = new_slot_key();
    register_custom_model(&fallback, handler)?;
    Ok(fallback)
}

/// 生成唯一槽位键（uuid4 无横线）。
pub fn new_slot_key() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// handler 注册守卫：`Model::new` 返回后立即从 core 全局表注销。
///
/// `FunctionModelClient` 构造完成后直接持有 `Arc<dyn CustomModelHandler>`，注销全局
/// 表项不影响已创建的 client。
pub struct TransientHandlerGuard {
    key: String,
}

impl TransientHandlerGuard {
    pub fn new(key: String) -> Self {
        Self { key }
    }
}

impl Drop for TransientHandlerGuard {
    fn drop(&mut self) {
        unregister_custom_model(&self.key);
    }
}

/// 注册一个 Python 模型客户端（可带 provider 别名）。
///
/// 只写路由表；core handler 在构造 `Model` 时按 `client_id` 瞬时注册。
#[pyfunction]
#[pyo3(signature = (name, client, aliases=None))]
fn register_model_client(
    name: &str,
    client: &Bound<'_, PyAny>,
    aliases: Option<Vec<String>>,
) -> PyResult<String> {
    let key = name.trim();
    if key.is_empty() {
        return Err(PyValueError::new_err("model client name must not be blank"));
    }
    let client = client.clone().unbind();
    // Python 的 __del__ 允许回查注册表。被替换的实例必须在释放路由锁后析构。
    let mut retired = Vec::new();
    {
        let mut map = routes()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let aliases = aliases.unwrap_or_default();
        for alias in &aliases {
            let alias = alias.trim();
            if alias != key && map.get(alias).is_some_and(|entry| entry.primary == alias) {
                return Err(PyValueError::new_err(format!(
                    "model alias {alias:?} conflicts with a registered primary name"
                )));
            }
        }
        // 覆盖注册：先清掉同 primary 的旧别名，避免旧别名残留指向旧客户端。
        remove_routes(&mut map, key, &mut retired);
        let mut insert = |alias: &str| {
            if let Some(old) = map.insert(
                alias.to_string(),
                RouteEntry {
                    client: Python::with_gil(|py| client.clone_ref(py)),
                    primary: key.to_string(),
                },
            ) {
                retired.push(old);
            }
        };
        insert(key);
        for alias in aliases {
            let alias = alias.trim();
            if !alias.is_empty() && alias != key {
                insert(alias);
            }
        }
    }
    Ok(key.to_string())
}

fn remove_routes(
    map: &mut HashMap<String, RouteEntry>,
    primary: &str,
    retired: &mut Vec<RouteEntry>,
) {
    let keys: Vec<_> = map
        .iter()
        .filter(|(_, entry)| entry.primary == primary)
        .map(|(name, _)| name.clone())
        .collect();
    retired.extend(keys.into_iter().filter_map(|key| map.remove(&key)));
}

/// 注销一个 Python 模型客户端：连同它注册的所有别名一起移除。
#[pyfunction]
fn unregister_model_client(name: &str) -> bool {
    let mut map = routes()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(primary) = map.get(name.trim()).map(|entry| entry.primary.clone()) else {
        return false;
    };
    let mut retired = Vec::new();
    remove_routes(&mut map, &primary, &mut retired);
    drop(map);
    true
}

/// 只清理该绑定持有的路由。瞬时 handler 由 TransientHandlerGuard 独立管理。
#[pyfunction]
fn clear_model_clients() -> usize {
    let mut map = routes()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let count = map
        .iter()
        .filter(|(key, entry)| **key == entry.primary)
        .count();
    let _retired = std::mem::take(&mut *map);
    drop(map);
    count
}

/// 公共注册表从同一张路由表读取主名和别名，避免两套所有权记录失配。
#[pyfunction]
fn _model_client_routes(py: Python<'_>) -> HashMap<String, PyObject> {
    routes()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .map(|(name, entry)| (name.clone(), entry.client.clone_ref(py)))
        .collect()
}

/// 当前注册的模型客户端主名（排序，不含别名）。
#[pyfunction]
fn list_model_clients() -> Vec<String> {
    let mut names: Vec<String> = routes()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .values()
        .map(|entry| entry.primary.clone())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// provider 名 → handler key（`None` 表示走 core 内置 provider）。
#[pyfunction]
fn resolve_model_client(provider: &str) -> Option<String> {
    resolve(provider).map(|(key, _)| key)
}

// ---------------------------------------------------------------- handler

/// 把 Python 客户端（类或实例）适配成 core `CustomModelHandler`。
pub struct PyCustomModelHandler {
    instance_factory: PyObject,
    /// 在途 `call_id` → 后台任务 abort handle（`cancel` 用）。
    in_flight: Arc<Mutex<HashMap<String, tokio::task::AbortHandle>>>,
}

/// 在途任务登记守卫：任务结束（正常完成 / 被 abort）时移除登记，避免泄漏。
struct InFlightGuard {
    map: Arc<Mutex<HashMap<String, tokio::task::AbortHandle>>>,
    call_id: String,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = self.map.lock() {
            map.remove(&self.call_id);
        }
    }
}

impl PyCustomModelHandler {
    /// 构造惰性工厂，客户端类首次使用时在 Python 侧按签名实例化。
    pub fn with_configs(
        py: Python<'_>,
        client: PyObject,
        model_config: Option<PyObject>,
        model_client_config: Option<PyObject>,
    ) -> PyResult<Self> {
        let factory = py
            .import_bound("openjiuwen_py.model.base")?
            .getattr("_ClientFactory")?
            .call1((client, model_config, model_client_config))?;
        Ok(Self {
            instance_factory: factory.unbind(),
            in_flight: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// 取得派发与 Python `_client` 属性共用的模型实例。
    pub fn instance(&self) -> PyResult<PyObject> {
        Python::with_gil(|py| self.instance_factory.call0(py))
    }
}

impl CustomModelHandler for PyCustomModelHandler {
    fn submit(
        &self,
        request: CustomModelRequest,
        sink: CustomModelEventSink,
    ) -> Result<(), BaseError> {
        let state = active_invoke_state();
        let model_errors = MODEL_EXCEPTIONS.try_with(Arc::clone).ok();
        let client = self
            .instance()
            .map_err(|err| py_err_to_base_error(&err, StatusCode::ModelCallFailed))?;
        // Tokio 不会自动把任务局部变量带入子任务。为每次模型请求隔离上下文。
        let caller_loop = bridge::current_caller_loop();
        let context = Python::with_gil(bridge::copy_caller_context)
            .map_err(|err| py_err_to_base_error(&err, StatusCode::ModelCallFailed))?;
        let handle = match tokio::runtime::Handle::try_current() {
            Ok(handle) => handle,
            Err(_) => crate::runtime::runtime().handle().clone(),
        };
        let call_id = request.call_id.clone();
        let in_flight = Arc::clone(&self.in_flight);
        let sink_for_task = Arc::clone(&sink);
        let task_call_id = call_id.clone();
        // 先拿锁再 spawn：保证任务内的 `InFlightGuard::drop` 一定排在 `insert` 之后。
        // 否则极快结束的任务（同步抛错 / mock 立即返回）会先 `remove`（空操作），
        // 随后主线程才 `insert`，导致该 call_id 永久滞留在表里无法回收。
        // `handle.spawn` 不拿这把锁，任务只会短暂阻塞到本函数释放锁，不会死锁。
        let mut in_flight_map = self
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let join = handle.spawn(bridge::with_caller_loop_and_context(
            caller_loop,
            Some(context),
            async move {
                let _guard = InFlightGuard {
                    map: Arc::clone(&in_flight),
                    call_id: task_call_id,
                };
                let work = drive_client(client, request, &sink_for_task, state.as_deref());
                let result = match (&state, model_errors) {
                    (Some(state), _) => {
                        crate::rail_bridge::with_invoke_state(Arc::clone(state), work).await
                    }
                    (None, Some(errors)) => MODEL_EXCEPTIONS.scope(errors, work).await,
                    (None, None) => work.await,
                };
                if let Err(error) = result {
                    sink_for_task(CustomModelEvent::Failed(error));
                }
            },
        ));
        // 登记在途任务：调用方提前中断流（`break` / `cancel`）时可以 abort，
        // 联动 `CancelOnDrop` 取消在途 Python future，避免后台任务继续拉流。
        in_flight_map.insert(call_id, join.abort_handle());
        drop(in_flight_map);
        Ok(())
    }

    fn cancel(&self, call_id: &str) -> Result<CancelOutcome, BaseError> {
        let handle = self
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(call_id);
        match handle {
            Some(handle) => {
                handle.abort();
                Ok(CancelOutcome::Accepted)
            }
            None => Ok(CancelOutcome::NotFound),
        }
    }
}

/// 驱动 Python 客户端并把结果翻译成 core 事件。
async fn drive_client(
    client: PyObject,
    request: CustomModelRequest,
    sink: &CustomModelEventSink,
    state: Option<&PyInvokeState>,
) -> Result<(), BaseError> {
    let stream_mode = request.stream;
    let (method, messages, kwargs) =
        Python::with_gil(|py| -> PyResult<(PyObject, PyObject, PyObject)> {
            let instance = client.bind(py);
            let method = instance.getattr(if stream_mode { "stream" } else { "invoke" })?;
            let messages = messages_to_py(py, &request)?;
            let kwargs = request_kwargs(py, &request, instance, state)?;
            Ok((method.unbind(), messages, kwargs))
        })
        .map_err(|err| py_err_to_base_error(&err, StatusCode::ModelCallFailed))?;

    if !stream_mode {
        let result = bridge::call_python_in_context(
            method,
            vec![messages],
            Some(kwargs),
            bridge::current_caller_context(),
        )
        .await
        .map_err(|err| py_err_to_base_error(&err, StatusCode::ModelCallFailed))?;
        let mut message: AssistantMessage = from_wire!(to_wire(&result)?, AssistantMessage)?;
        normalize_indices(&mut message.tool_calls, &mut message.metadata);
        sink(CustomModelEvent::Chunk(terminal_chunk(message)));
        // `None` 避免 core 再追加一个空终态分片（与 JNI 桥一致）。
        sink(CustomModelEvent::Completed {
            finish_reason: None,
        });
        return Ok(());
    }

    let context = bridge::current_caller_context();
    let generator = bridge::call_python_nowait_in_context(
        method,
        vec![messages],
        Some(kwargs),
        context.as_ref(),
    )
    .map_err(|err| py_err_to_base_error(&err, StatusCode::ModelCallFailed))?;
    let mut metadata = AgentStreamMetadata::default();
    bridge::consume_generator_in_context(
        generator,
        StatusCode::ModelCallFailed,
        context,
        |value| {
            let mut chunk: AssistantMessageChunk =
                from_wire!(to_wire(&value)?, AssistantMessageChunk)?;
            // 同一分片内未标序号的多次调用按列表顺序聚合，显式 index 的增量保持原样。
            if chunk.tool_calls.as_ref().is_some_and(|calls| {
                calls.len() > 1 && calls.iter().all(|call| call.index.is_none())
            }) {
                normalize_indices(&mut chunk.tool_calls, &mut chunk.metadata);
            }
            if state.is_some() {
                metadata.update(&mut chunk);
            }
            sink(CustomModelEvent::Chunk(chunk));
            Ok(())
        },
    )
    .await?;
    sink(CustomModelEvent::Completed {
        finish_reason: None,
    });
    Ok(())
}

/// core `BaseMessage` 列表 → Python 消息对象（按 role 分派到 `openjiuwen_py.model.types`）。
fn messages_to_py(py: Python<'_>, request: &CustomModelRequest) -> PyResult<PyObject> {
    let types = py.import_bound("openjiuwen_py.model.types")?;
    let mut items = Vec::with_capacity(request.messages.len());
    for message in &request.messages {
        let wire_py = message_to_py(py, serde_json::to_value(message))?;
        let class_name = match message.role.as_str() {
            "user" => "UserMessage",
            "assistant" => "AssistantMessage",
            "tool" => "ToolMessage",
            "system" => "SystemMessage",
            _ => "",
        };
        if class_name.is_empty() {
            items.push(wire_py);
            continue;
        }
        let class = types.getattr(class_name)?;
        items.push(class.call_method1("from_wire", (wire_py,))?.unbind());
    }
    Ok(pyo3::types::PyList::new_bound(py, items)
        .into_any()
        .unbind())
}

/// 按 openjiuwen `BaseModelClient.invoke` 签名构造 kwargs。
fn request_kwargs(
    py: Python<'_>,
    request: &CustomModelRequest,
    client: &Bound<'_, PyAny>,
    state: Option<&PyInvokeState>,
) -> PyResult<PyObject> {
    let kwargs = PyDict::new_bound(py);
    if let Some(Value::Object(fields)) = &request.config.extra_fields {
        for (key, value) in fields {
            // 位置参数和桥接层专用参数不能被 provider 扩展字段覆盖。
            if !matches!(
                key.as_str(),
                "messages" | "tools" | "model" | "timeout" | "output_parser"
            ) {
                kwargs.set_item(key, value_to_py(py, value)?)?;
            }
        }
    }
    if let Some((agent, session)) =
        state.and_then(|s| s.py_agent.as_ref().zip(s.py_session.as_ref()))
    {
        // 显式注入的模型保留自己的构造配置，每轮仍须继承 Agent 请求的令牌信息。
        let agent = agent.bind(py);
        if agent.hasattr("config")? {
            let config = agent.getattr("config")?;
            if config.hasattr("_model_kwargs")? {
                kwargs.call_method1("update", (config.call_method0("_model_kwargs")?,))?;
            }
        }
        let extra = py
            .import_bound("openjiuwen_py.model.kv_cache")?
            .getattr("_affinity_kwargs")?
            .call1((client, agent, session.bind(py)))?;
        kwargs.call_method1("update", (extra,))?;
    }
    if let Some(seed) = request.config.seed {
        kwargs.set_item("seed", seed)?;
    }
    if let Some(user) = &request.config.user {
        kwargs.set_item("user", user)?;
    }
    if let Some(tools) = request.tools.as_ref() {
        let wire = serde_json::to_value(tools)
            .map_err(|err| PyValueError::new_err(format!("tools: {err}")))?;
        kwargs.set_item("tools", value_to_py(py, &wire)?)?;
    }
    kwargs.set_item("model", request.model.as_str())?;
    // 省略的 Python 采样值已作为 None 写入，避免被 Rust 默认值覆盖。
    if !kwargs.contains("temperature")? {
        kwargs.set_item("temperature", request.config.temperature)?;
    }
    if !kwargs.contains("top_p")? {
        kwargs.set_item("top_p", request.config.top_p)?;
    }
    if let Some(max_tokens) = request.config.max_tokens {
        kwargs.set_item("max_tokens", max_tokens)?;
    }
    if let Some(stop) = request.config.stop.as_ref() {
        kwargs.set_item("stop", stop.as_str())?;
    }
    if let Some(timeout_ms) = request.timeout_ms {
        kwargs.set_item("timeout", timeout_ms as f64 / 1000.0)?;
    }
    Ok(kwargs.into_any().unbind())
}

// Core ToolCall 不含 response_item_id。让扩展字段随消息走，避免按调用 id
// 建立全局表，也不会在两个会话复用同名工具调用时串值。
const RESPONSE_IDS: &str = "__openjiuwen_py_response_item_ids_v1";

// Core 按 index 合并工具增量，但只保留最后一个带 metadata 的分片。
// 仅 Agent 聚合路径需要跨片关联 ID。桥接字段不能覆盖前一片的用户 metadata。
#[derive(Default)]
struct AgentStreamMetadata {
    ids: HashMap<u32, String>,
    indices: Option<Value>,
    user: serde_json::Map<String, Value>,
}

impl AgentStreamMetadata {
    fn update(&mut self, chunk: &mut AssistantMessageChunk) {
        let Some(metadata) = chunk.metadata.as_mut().and_then(Value::as_object_mut) else {
            return;
        };
        // 有工具列表的分片已由 pack_tool_ids 保护同名用户字段。
        if let Some(calls) = &chunk.tool_calls {
            self.collect_ids(metadata, calls);
        }
        if !metadata.is_empty() {
            self.user = metadata.clone();
        }
        if self.ids.is_empty() && self.indices.is_none() {
            return;
        }
        let mut envelope = json!({"by_index": self.ids, "indices": self.indices});
        *metadata = self.user.clone();
        if let Some(previous) = metadata.remove(RESPONSE_IDS) {
            envelope["previous"] = previous;
        }
        metadata.insert(RESPONSE_IDS.into(), envelope);
    }

    fn collect_ids(&mut self, metadata: &mut serde_json::Map<String, Value>, calls: &[ToolCall]) {
        let Some(Value::Object(mut envelope)) = metadata.remove(RESPONSE_IDS) else {
            return;
        };
        if let Some(previous) = envelope.remove("previous") {
            metadata.insert(RESPONSE_IDS.into(), previous);
        }
        if let Some(indices) = envelope.remove("indices") {
            self.indices = Some(indices);
        }
        if let Some(Value::Array(ids)) = envelope.remove("ids") {
            for (call, id) in calls.iter().zip(ids) {
                if let Value::String(id) = id {
                    self.ids.insert(call.index.unwrap_or(0), id);
                }
            }
        }
    }
}

pub(crate) fn pack_tool_ids(message: &mut Value) {
    let Some(calls) = message.get("tool_calls").and_then(Value::as_array) else {
        return;
    };
    let ids: Vec<_> = calls
        .iter()
        .map(|call| call["response_item_id"].as_str())
        .collect();
    // 用户已有同名 metadata 时也套一层，避免把用户的 ids 当成桥接字段。
    if ids.iter().all(Option::is_none) && message["metadata"].get(RESPONSE_IDS).is_none() {
        return;
    }
    let mut envelope = json!({"ids": ids});
    let metadata = &mut message["metadata"];
    if metadata.is_null() {
        *metadata = json!({});
    }
    if let Some(map) = metadata.as_object_mut() {
        if let Some(previous) = map.remove(RESPONSE_IDS) {
            envelope["previous"] = previous;
        }
        map.insert(RESPONSE_IDS.into(), envelope);
    }
}

/// 仅在消息边界恢复扩展字段，不遍历或改写用户的 content / 工具参数。
pub(crate) fn restore_tool_ids(message: &mut Value) {
    let fields = &message["metadata"][RESPONSE_IDS];
    if !message["tool_calls"].is_array()
        || !(fields["ids"].is_array()
            || fields["indices"].is_array()
            || fields["by_index"].is_object())
    {
        return;
    }
    let Some(metadata) = message["metadata"].as_object_mut() else {
        return;
    };
    let Some(mut envelope) = metadata.remove(RESPONSE_IDS) else {
        return;
    };
    if envelope.get("previous").is_some() {
        metadata.insert(RESPONSE_IDS.into(), envelope["previous"].take());
    }
    if let Some(calls) = message["tool_calls"].as_array_mut() {
        for (i, call) in calls.iter_mut().enumerate() {
            let id = envelope["ids"][i].as_str().or_else(|| {
                let index = call["index"].as_u64().unwrap_or(i as u64);
                envelope["by_index"][index.to_string()].as_str()
            });
            if let Some(id) = id {
                call["response_item_id"] = json!(id);
            }
            if let Some(index) = envelope["indices"].get(i) {
                call["index"] = index.clone();
            }
        }
    }
}

pub(crate) fn message_to_py(py: Python<'_>, wire: serde_json::Result<Value>) -> PyResult<PyObject> {
    let mut wire = wire.map_err(|e| PyValueError::new_err(format!("serialize message: {e}")))?;
    restore_tool_ids(&mut wire);
    value_to_py(py, &wire)
}

/// Python 返回值 → JSON（优先 `to_wire()`）。
fn to_wire(value: &PyObject) -> Result<Value, BaseError> {
    let mut wire = Python::with_gil(|py| py_to_value(py, value.bind(py)))
        .map_err(|err| py_err_to_base_error(&err, StatusCode::ModelCallFailed))?;
    pack_tool_ids(&mut wire);
    Ok(wire)
}

/// 完整响应按列表顺序交给 Core 聚合，避免缺省 index 的多次调用合并到第 0 项。
/// 仅在需要转换时携带原始 index，Python 读取时连同 response_item_id 一起还原。
fn normalize_indices(calls: &mut Option<Vec<ToolCall>>, metadata: &mut Option<Value>) {
    let Some(calls) = calls else {
        return;
    };
    if calls
        .iter()
        .enumerate()
        .all(|(i, call)| call.index.unwrap_or(0) as usize == i)
    {
        return;
    }
    let metadata = metadata.get_or_insert_with(|| json!({}));
    if !metadata.is_object() {
        return;
    }
    let indices: Vec<_> = calls.iter().map(|call| call.index).collect();
    metadata[RESPONSE_IDS]["indices"] = json!(indices);
    for (i, call) in calls.iter_mut().enumerate() {
        call.index = Some(i as u32);
    }
}

// CustomModelEvent 只接受文本分片。非流式请求在私有适配器内封装结构化内容和
// 用户 metadata，交付给 Agent 前立即还原，避免用户同名字段被误读或覆盖。
fn terminal_chunk(message: AssistantMessage) -> AssistantMessageChunk {
    let (content, metadata) = match message.content {
        Value::String(text) => (
            Some(text),
            message
                .metadata
                .map(|metadata| json!({"metadata": metadata})),
        ),
        content => (
            None,
            Some(json!({"content": content, "metadata": message.metadata})),
        ),
    };
    AssistantMessageChunk {
        content,
        metadata,
        reasoning_content: message.reasoning_content,
        tool_calls: message.tool_calls,
        usage_metadata: message.usage_metadata,
        finish_reason: message
            .finish_reason
            .filter(|reason| !reason.is_empty() && reason != "null"),
        prompt_token_ids: message.prompt_token_ids,
        completion_token_ids: message.completion_token_ids,
        logprobs: message.logprobs,
        role: Some(message.role),
        name: message.name,
        parser_content: message.parser_content,
    }
}

/// 仅供本模块创建的 Python 客户端在非流式调用返回时还原消息。
pub(crate) fn restore_terminal_message(message: &mut AssistantMessage) {
    if let Some(Value::Object(mut envelope)) = message.metadata.take() {
        if let Some(content) = envelope.remove("content") {
            message.content = content;
        }
        message.metadata = envelope.remove("metadata").filter(|value| !value.is_null());
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_model_client_routes, m)?)?;
    m.add_function(wrap_pyfunction!(register_model_client, m)?)?;
    m.add_function(wrap_pyfunction!(unregister_model_client, m)?)?;
    m.add_function(wrap_pyfunction!(clear_model_clients, m)?)?;
    m.add_function(wrap_pyfunction!(list_model_clients, m)?)?;
    m.add_function(wrap_pyfunction!(resolve_model_client, m)?)?;
    Ok(())
}
