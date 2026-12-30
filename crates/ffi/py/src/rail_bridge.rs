//! Python `AgentRail` → core `AgentRail` 桥（core 驱动路径）。
//!
//! Python 侧（`openjiuwen_py.single_agent.callbacks`）是纯 Python 基类 +
//! 纯 Python `AgentCallbackManager`（Python 驱动路径，openjiuwen 语义：非
//! `AbortError` 吞掉、`AbortError` 中止并重抛 `cause`）。
//!
//! 本模块负责 core 驱动路径：把 Python rail 适配成 core `AgentRail`，在
//! `fire_mut` 里
//!
//! 1. 优先取 `AgentCallbackContext.invocation` 扩展槽里的**活的 Python ctx**
//!    （Python 驱动 `execute` 时放入，见 [`PY_CTX_KEY`]）；没有则按 core ctx
//!    构造一次性 Python 视图；
//! 2. 经 [`crate::bridge`] 调用 Python 钩子（协程在 caller loop 上等待）；
//! 3. 把 `extra`（合并）/ `inputs`（替换）/ `force_finish` / `retry` 同步回 core ctx；
//! 4. 错误语义对齐 openjiuwen：`AbortError` → 返回 `Err`（core 停链）并保留
//!    `cause`；其他异常 → 记录日志后继续。
//!
//! core 的 `AgentRail` 用 `#[async_trait]` 声明；本 crate 不引入 `async-trait`，
//! 按宏展开后的签名手写实现。

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use serde_json::{json, Value};

use openjiuwen_core::agents::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentRail, SHARED_MODEL_CONTEXT_KEY,
};
use openjiuwen_core::agents::{
    AgentCallbackManager, EXTRA_TOOL_DISPATCHED_KEY, EXTRA_TOOL_STAGE_KEY, RAIL_ERROR_KIND_ABORT,
    RAIL_ERROR_KIND_CANCELLED, RAIL_ERROR_KIND_KEY,
};
use openjiuwen_core::common::exception::{build_error_full, BaseError, StatusCode};
use openjiuwen_core::context::ModelContext;
use openjiuwen_core::tools::{Tool as CoreTool, ToolCard};

use crate::bridge;
use crate::errors::{is_python_cancelled, stash_exception};
use crate::util::{py_to_value, value_to_py};

/// `AgentCallbackContext.invocation` 扩展槽里存放活的 Python ctx 的键。
pub const PY_CTX_KEY: &str = "openjiuwen_py.ctx";
/// `AgentCallbackContext.invocation` 扩展槽里存放单次 invoke 活 Python 状态的键。
pub const PY_INVOKE_STATE_KEY: &str = "openjiuwen_py.invoke_state";

const PY_TOOL_STATE_KEY: &str = "openjiuwen_py.tool_state";

/// Python 回调上下文构造或同步失败，与业务主动拒绝区分。
const RAIL_ERROR_KIND_INFRA: &str = "infra";

/// 每个 BeforeToolCall 在自己的 InvocationContext 里安装一个新槽，
/// 即使工具重名、调用 ID 为空或重复也不会依赖调度完成顺序。
struct PyToolState {
    context: PyObject,
    callback: PyObject,
    result: Mutex<Option<PyObject>>,
    message: Mutex<Option<String>>,
    exception: Mutex<Option<PyObject>>,
}

tokio::task_local! {
    static ACTIVE_TOOL: Arc<PyToolState>;
    static ACTIVE_INVOCATION: Arc<PyInvokeState>;
}

/// 单轮模型请求的会话和回调异常都随调用隔离，同一客户端可并发服务不同的 Agent。
pub(crate) async fn with_invoke_state<T>(
    state: Arc<PyInvokeState>,
    work: impl Future<Output = T>,
) -> T {
    ACTIVE_INVOCATION.scope(state, work).await
}

pub(crate) fn active_invoke_state() -> Option<Arc<PyInvokeState>> {
    ACTIVE_INVOCATION.try_with(Arc::clone).ok()
}

pub(crate) async fn with_tool_state<T>(
    ctx: &AgentCallbackContext<'_>,
    work: impl Future<Output = T>,
) -> T {
    match ctx.invocation.get::<PyToolState>(PY_TOOL_STATE_KEY) {
        Some(state) => ACTIVE_TOOL.scope(state, work).await,
        None => work.await,
    }
}

pub(crate) fn active_tool_context() -> PyResult<PyObject> {
    Python::with_gil(|py| {
        ACTIVE_TOOL
            .try_with(|state| state.context.clone_ref(py))
            .map(Ok)
            .unwrap_or_else(|_| bridge::copy_caller_context(py))
    })
}

/// 每次派发复用本次工具的回调上下文，供 Python 读取 Session 并记录实际执行阶段。
pub(crate) fn active_tool_callback(py: Python<'_>) -> PyResult<Option<PyObject>> {
    ACTIVE_TOOL
        .try_with(|state| {
            state
                .callback
                .bind(py)
                .setattr("_tool_stage", "runner_started")?;
            Ok(state.callback.clone_ref(py))
        })
        .ok()
        .transpose()
}

/// Tokio 超时会丢弃执行 future，阶段标记仍由当前工具回调持有。
pub(crate) fn timed_out_tool_stage(ctx: &AgentCallbackContext<'_>) -> Option<String> {
    let state = ctx.invocation.get::<PyToolState>(PY_TOOL_STATE_KEY)?;
    Python::with_gil(|py| {
        state
            .callback
            .bind(py)
            .getattr("_tool_stage")
            .ok()?
            .extract()
            .ok()
    })
}

/// 仅覆盖 Python Agent 发给模型的文本，原始结果仍供回调及结构化流输出使用。
pub(crate) fn render_active_tool_message(py: Python<'_>, result: &PyObject) -> PyResult<()> {
    ACTIVE_TOOL
        .try_with(|state| {
            let content = py
                .import_bound("openjiuwen_py.single_agent.react_agent")?
                .call_method1(
                    "_format_tool_message_content",
                    (result.bind(py), state.callback.bind(py)),
                )?
                .extract::<String>()?;
            *state.message.lock().unwrap_or_else(|p| p.into_inner()) = Some(content);
            Ok(())
        })
        .unwrap_or(Ok(()))
}

pub(crate) fn take_tool_message(ctx: &AgentCallbackContext<'_>) -> Option<String> {
    let state = ctx.invocation.get::<PyToolState>(PY_TOOL_STATE_KEY)?;
    let mut message = state.message.lock().unwrap_or_else(|p| p.into_inner());
    message.take()
}

pub(crate) fn stash_active_tool_result(result: &PyObject) {
    let _ = ACTIVE_TOOL.try_with(|state| {
        let obj = Python::with_gil(|py| result.clone_ref(py));
        *state.result.lock().unwrap_or_else(|p| p.into_inner()) = Some(obj);
    });
}

pub(crate) fn stash_active_tool_exception(err: &PyErr) {
    let _ = ACTIVE_TOOL.try_with(|state| {
        let obj = Python::with_gil(|py| err.value_bound(py).clone().unbind().into_any());
        *state.exception.lock().unwrap_or_else(|p| p.into_inner()) = Some(obj);
    });
}

/// 单次调用共享的 Python 状态。每个工具的活对象只由该工具的回调上下文持有。
pub struct PyInvokeState {
    pub(crate) exceptions: crate::errors::InvocationExceptions,
    extra: PyObject,
    pub(crate) py_agent: Option<PyObject>,
    pub(crate) py_session: Option<PyObject>,
    py_context: Mutex<Option<PyObject>>,
    invoke_cv_context: Mutex<Option<PyObject>>,
}

impl PyInvokeState {
    pub fn new(
        py: Python<'_>,
        py_agent: Option<PyObject>,
        py_session: Option<PyObject>,
        streaming: bool,
        inputs: Option<&Value>,
    ) -> PyResult<Self> {
        let extra = py
            .import_bound("openjiuwen_py.single_agent.callbacks")?
            .getattr("_InvocationExtras")?
            .call0()?
            .unbind();
        extra.bind(py).set_item("_streaming", streaming)?;
        for name in ["user_id", "run_kind", "run_context"] {
            if let Some(value) = inputs.and_then(|data| data.get(name)) {
                extra.bind(py).set_item(name, value_to_py(py, value)?)?;
            }
        }
        Ok(Self {
            exceptions: Default::default(),
            extra,
            py_agent,
            py_session,
            py_context: Mutex::new(None),
            invoke_cv_context: Mutex::new(None),
        })
    }

    fn get_or_init_invoke_cv_context(&self, py: Python<'_>) -> PyResult<PyObject> {
        let mut guard = self
            .invoke_cv_context
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.clone_ref(py));
        }
        let ctx = bridge::copy_caller_context(py)?;
        *guard = Some(ctx.clone_ref(py));
        Ok(ctx)
    }

    fn get_or_init_context(
        &self,
        py: Python<'_>,
        ctx: &AgentCallbackContext<'_>,
    ) -> PyResult<Option<PyObject>> {
        let mut guard = self.py_context.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(existing) = guard.as_ref() {
            return Ok(Some(existing.clone_ref(py)));
        }
        let Some(shared) = ctx
            .invocation
            .get::<tokio::sync::Mutex<ModelContext>>(SHARED_MODEL_CONTEXT_KEY)
        else {
            return Ok(None);
        };
        // 业务 conversation_id 仅供回调和提示词使用，上下文仍按实际会话键查找。
        let sid = match &self.py_session {
            Some(session) => session
                .bind(py)
                .call_method0("get_session_id")?
                .extract::<String>()?,
            None => ctx
                .invocation
                .conversation_id
                .clone()
                .unwrap_or_else(|| "default_session_id".to_string()),
        };
        let wrapped = crate::context::wrap_shared_model_context(
            py,
            shared,
            sid,
            "default_context_id".to_string(),
        )?;
        *guard = Some(wrapped.clone_ref(py));
        Ok(Some(wrapped))
    }
}

fn tagged_rail_error(err: &PyErr, kind: &str) -> BaseError {
    let id = stash_exception(err);
    let (ty, message, traceback) = Python::with_gil(|py| {
        let value = err.value_bound(py);
        let ty = value
            .get_type()
            .qualname()
            .map(|n| n.to_string())
            .unwrap_or_else(|_| "Exception".to_string());
        let message = value
            .str()
            .map(|t| t.to_string_lossy().into_owned())
            .unwrap_or_default();
        let traceback = err
            .traceback_bound(py)
            .and_then(|tb| tb.format().ok())
            .unwrap_or_default();
        (ty, message, traceback)
    });
    let details = json!({
        RAIL_ERROR_KIND_KEY: kind,
        "python_exception": {
            "id": id,
            "type": ty,
            "message": message,
            "traceback": traceback,
        }
    });
    build_error_full(
        StatusCode::AgentControllerRuntimeError,
        if kind == RAIL_ERROR_KIND_ABORT {
            format!("Ability execution error: {message}")
        } else {
            format!("{ty}: {message}")
        },
        HashMap::new(),
        Some(details),
    )
}

/// core 事件 → Python 钩子方法名。
fn hook_name(event: AgentCallbackEvent) -> &'static str {
    match event {
        AgentCallbackEvent::BeforeInvoke => "before_invoke",
        AgentCallbackEvent::AfterInvoke => "after_invoke",
        AgentCallbackEvent::BeforeModelCall => "before_model_call",
        AgentCallbackEvent::AfterModelCall => "after_model_call",
        AgentCallbackEvent::OnModelException => "on_model_exception",
        AgentCallbackEvent::BeforeToolCall => "before_tool_call",
        AgentCallbackEvent::AfterToolCall => "after_tool_call",
        AgentCallbackEvent::OnToolException => "on_tool_exception",
        AgentCallbackEvent::InvokeCompleted => "on_invoke_completed",
        AgentCallbackEvent::BeforeTaskIteration => "before_task_iteration",
        AgentCallbackEvent::AfterTaskIteration => "after_task_iteration",
    }
}

/// 事件载荷类型（按事件选择 Python 侧的 inputs 类）。
fn inputs_class_name(event: AgentCallbackEvent) -> &'static str {
    match event {
        AgentCallbackEvent::BeforeInvoke
        | AgentCallbackEvent::AfterInvoke
        | AgentCallbackEvent::InvokeCompleted => "InvokeInputs",
        AgentCallbackEvent::BeforeModelCall
        | AgentCallbackEvent::AfterModelCall
        | AgentCallbackEvent::OnModelException => "ModelCallInputs",
        _ => "ToolCallInputs",
    }
}

fn event_wire_name(event: AgentCallbackEvent) -> String {
    serde_json::to_value(event)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

// 只转换模型回调的消息边界，不能把用户在工具参数或正文里放的同名字段当成桥接数据。
fn map_model_messages(inputs: &mut Value, convert: fn(&mut Value)) {
    if let Some(messages) = inputs.get_mut("messages").and_then(Value::as_array_mut) {
        for message in messages {
            convert(message);
        }
    }
    if let Some(response) = inputs.get_mut("response") {
        convert(response);
    }
}

fn is_model_event(event: AgentCallbackEvent) -> bool {
    matches!(
        event,
        AgentCallbackEvent::BeforeModelCall
            | AgentCallbackEvent::AfterModelCall
            | AgentCallbackEvent::OnModelException
    )
}

/// 把 Python rail 实例适配成 core `AgentRail`。
pub struct PyRailBridge {
    rail: PyObject,
    priority: i32,
    tools: Vec<ToolCard>,
    /// `rail.tools` 里带 `invoke` 的对象对应的可执行工具实例（core
    /// `AgentRail::tool_instances`，`ReactAgent` 注册 rail 时同时消费它）。
    tool_instances: Vec<Arc<dyn CoreTool>>,
    /// 子类实际覆写的钩子名（来自 `rail.get_callbacks()`）；`None` 表示鸭子类型
    /// rail 没有该方法、覆写情况未知（此时全部钩子都尝试派发）。
    hooks: Option<HashSet<String>>,
}

impl PyRailBridge {
    /// 读取 `priority` / `tools` / `get_callbacks()`。
    pub fn new(py: Python<'_>, rail: &Bound<'_, PyAny>) -> PyResult<Self> {
        let priority = rail
            .getattr("priority")
            .and_then(|value| value.extract::<i32>())
            .unwrap_or(50);
        let mut tools = Vec::new();
        let mut tool_instances: Vec<Arc<dyn CoreTool>> = Vec::new();
        if let Ok(value) = rail.getattr("tools") {
            if !value.is_none() {
                // 逐项按 `item.card` 解析：`to_wire()` 出来的形状是
                // `{"_card": ...}`，直接喂给 `Vec<ToolCard>` 会被 serde 静默忽略。
                let items = value
                    .iter()
                    .map_err(|_| PyValueError::new_err("rail.tools must be a sequence of tools"))?;
                for item in items {
                    let item = item?;
                    tools.push(crate::tool_bridge::read_card(py, &item)?);
                    if item.hasattr("invoke")? {
                        tool_instances
                            .push(Arc::new(crate::tool_bridge::PyToolBridge::new(py, &item)?));
                    }
                }
            }
        }
        let hooks = match rail.call_method0("get_callbacks") {
            Ok(callbacks) => {
                let mut names = HashSet::new();
                for event in callbacks.iter()? {
                    let event = event?;
                    // 本 crate 的枚举用 `hook_name`，openjiuwen 原生枚举的成员值就是
                    // 钩子名、没有该属性——两种都要认，否则会把"有钩子"误判成空集。
                    let hook = event
                        .getattr("hook_name")
                        .or_else(|_| event.getattr("value"))
                        .and_then(|hook| hook.extract::<String>());
                    if let Ok(hook) = hook {
                        names.insert(hook);
                    }
                }
                // 空集是权威结论（rail 没有覆写任何钩子），不能当"未知"。
                Some(names)
            }
            // 没有 `get_callbacks()` 的鸭子类型 rail：覆写情况未知，全部尝试派发。
            Err(_) => None,
        };
        Ok(Self {
            rail: rail.clone().unbind(),
            priority,
            tools,
            tool_instances,
            hooks,
        })
    }

    fn overridden(&self, hook: &str) -> bool {
        match &self.hooks {
            Some(hooks) => hooks.contains(hook),
            None => true,
        }
    }

    /// 取活的 Python ctx；优先复用 `PyInvokeState`（按事件精准刷新 inputs/exception/context 并共享活 extra）。
    fn python_ctx(
        &self,
        py: Python<'_>,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> PyResult<PyObject> {
        let types = py.import_bound("openjiuwen_py.single_agent.types")?;
        let py_event = types
            .getattr("AgentCallbackEvent")?
            .call_method1("from_core_name", (event_wire_name(event),))?;

        if let Some(state) = ctx.invocation.get::<PyInvokeState>(PY_INVOKE_STATE_KEY) {
            let callbacks = py.import_bound("openjiuwen_py.single_agent.callbacks")?;
            let inputs_class = types.getattr(inputs_class_name(event))?;
            let inputs_wire = if is_model_event(event) {
                let mut inputs = ctx.inputs.clone();
                map_model_messages(&mut inputs, crate::model_bridge::restore_tool_ids);
                value_to_py(py, &inputs)?
            } else {
                value_to_py(py, &ctx.inputs)?
            };
            let inputs = inputs_class.call_method1("from_wire", (inputs_wire,))?;

            let py_context = state.get_or_init_context(py, ctx)?;
            let is_before = event == AgentCallbackEvent::BeforeToolCall;
            if (is_before && ctx.retry_attempt > 0)
                || matches!(
                    event,
                    AgentCallbackEvent::AfterToolCall | AgentCallbackEvent::OnToolException
                )
            {
                if let Some(tool) = ctx.invocation.get::<PyToolState>(PY_TOOL_STATE_KEY) {
                    let bound = tool.callback.bind(py);
                    if is_before {
                        // 重试沿用该调用的 extra 和 contextvars，只清空上次尝试的瞬态结果。
                        let previous = tool
                            .exception
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .take();
                        let result = tool.result.lock().unwrap_or_else(|p| p.into_inner()).take();
                        drop((previous, result));
                        bound.call_method0("consume_retry_request")?;
                        bound.setattr("retry_attempt", ctx.retry_attempt)?;
                    }
                    let extra = bound.getattr("extra")?;
                    for key in [EXTRA_TOOL_DISPATCHED_KEY, EXTRA_TOOL_STAGE_KEY] {
                        if let Some(val) = ctx.extra.get(key) {
                            extra.set_item(key, value_to_py(py, val)?)?;
                        } else {
                            extra.call_method1("pop", (key, py.None()))?;
                        }
                    }
                    if let Some(result) = tool
                        .result
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                    {
                        inputs.setattr("tool_result", result.bind(py))?;
                    }
                    let exception = tool.exception.lock().unwrap_or_else(|p| p.into_inner());
                    bound.setattr("event", py_event)?;
                    bound.setattr("inputs", inputs)?;
                    bound.setattr(
                        "exception",
                        exception
                            .as_ref()
                            .map(|obj| obj.clone_ref(py))
                            .unwrap_or_else(|| ctx.exception.clone().into_py(py)),
                    )?;
                    return Ok(tool.callback.clone_ref(py));
                }
            }

            let kwargs = PyDict::new_bound(py);
            if let Some(agent) = state.py_agent.as_ref() {
                kwargs.set_item("agent", agent.bind(py))?;
            }
            if let Some(session) = state.py_session.as_ref() {
                kwargs.set_item("session", session.bind(py))?;
            }
            if let Some(context) = py_context.as_ref() {
                kwargs.set_item("context", context.bind(py))?;
            }
            kwargs.set_item("event", py_event)?;
            kwargs.set_item("inputs", inputs)?;
            kwargs.set_item("exception", ctx.exception.clone())?;
            if is_model_event(event) {
                kwargs.set_item("retry_attempt", ctx.retry_attempt)?;
            }
            let context_class = callbacks.getattr("AgentCallbackContext")?;
            let py_ctx = context_class.call((), Some(&kwargs))?;
            let py_ctx_obj = py_ctx.unbind();
            if is_before {
                let extra = state.extra.bind(py).call_method0("begin_tool")?;
                py_ctx_obj.bind(py).setattr("extra", extra)?;
                let context = state
                    .get_or_init_invoke_cv_context(py)?
                    .bind(py)
                    .call_method0("copy")?
                    .unbind();
                ctx.invocation.insert(
                    PY_TOOL_STATE_KEY,
                    Arc::new(PyToolState {
                        context,
                        callback: py_ctx_obj.clone_ref(py),
                        result: Mutex::new(None),
                        message: Mutex::new(None),
                        exception: Mutex::new(None),
                    }),
                );
            } else {
                py_ctx_obj.bind(py).setattr("extra", state.extra.bind(py))?;
            }
            return Ok(py_ctx_obj);
        }

        if let Some(live) = ctx.invocation.get::<PyObject>(PY_CTX_KEY) {
            let obj = live.clone_ref(py);
            obj.bind(py).setattr("event", py_event)?;
            if !ctx.inputs.is_null() {
                if let Ok(inputs_class) = types.getattr(inputs_class_name(event)) {
                    if let Ok(inputs_wire) = value_to_py(py, &ctx.inputs) {
                        if let Ok(inputs) = inputs_class.call_method1("from_wire", (inputs_wire,)) {
                            let _ = obj.bind(py).setattr("inputs", inputs);
                        }
                    }
                }
            }
            if let Some(exc) = ctx.exception.as_ref() {
                let current_exc = obj.bind(py).getattr("exception").ok();
                if current_exc.map(|v| v.is_none()).unwrap_or(true) {
                    let _ = obj.bind(py).setattr("exception", exc);
                }
            }
            return Ok(obj);
        }

        let callbacks = py.import_bound("openjiuwen_py.single_agent.callbacks")?;
        let inputs_class = types.getattr(inputs_class_name(event))?;
        let inputs_wire = value_to_py(py, &ctx.inputs)?;
        let inputs = inputs_class.call_method1("from_wire", (inputs_wire,))?;

        let extra = PyDict::new_bound(py);
        for (key, value) in &ctx.extra {
            extra.set_item(key, value_to_py(py, value)?)?;
        }

        let kwargs = PyDict::new_bound(py);
        kwargs.set_item("event", py_event)?;
        kwargs.set_item("inputs", inputs)?;
        kwargs.set_item("extra", extra)?;
        kwargs.set_item("exception", ctx.exception.clone())?;
        let context_class = callbacks.getattr("AgentCallbackContext")?;
        Ok(context_class.call((), Some(&kwargs))?.unbind())
    }

    /// 把 Python ctx 的变更同步回 core ctx。
    fn sync_back(
        &self,
        py: Python<'_>,
        py_ctx: &Bound<'_, PyAny>,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> PyResult<()> {
        // extra：合并（不删除 rust-owned 键，与 core `apply_pending_extra` 一致）。
        // 按键容错：rail 常在 extra 里放运行期对象（asyncio.Lock / 回调 / 句柄），
        // 非 JSON 值记录日志后跳过，不能因此中断 rail 链（只有 AbortError 能停链）。
        if let Ok(extra) = py_ctx.getattr("extra") {
            if let Ok(dict) = extra.downcast::<PyDict>() {
                for (key, value) in dict.iter() {
                    if let Some((key, value)) = json_entry(&key, &value, "ctx.extra") {
                        ctx.extra.insert(key, value);
                    }
                }
            }
        }
        // 派发前控制字段写回失败必须中止，不能沿用未经回调确认的旧参数。
        let managed = ctx
            .invocation
            .get::<PyInvokeState>(PY_INVOKE_STATE_KEY)
            .is_some();
        let model_event = managed && ctx.event.is_some_and(is_model_event);
        if managed
            && matches!(
                ctx.event,
                Some(AgentCallbackEvent::BeforeToolCall | AgentCallbackEvent::BeforeModelCall)
            )
        {
            let inputs = py_ctx.getattr("inputs")?;
            let mut value = py_to_value(py, &inputs)?;
            if !value.is_object() {
                return Err(PyValueError::new_err("callback inputs must be an object"));
            }
            if model_event {
                map_model_messages(&mut value, crate::model_bridge::pack_tool_ids);
            }
            ctx.inputs = value;
        } else if managed
            && matches!(
                ctx.event,
                Some(AgentCallbackEvent::OnToolException | AgentCallbackEvent::AfterToolCall)
            )
        {
            sync_tool_outcome(py, &py_ctx.getattr("inputs")?, ctx)?;
        } else if let Ok(inputs) = py_ctx.getattr("inputs") {
            if !inputs.is_none() {
                match py_to_value(py, &inputs) {
                    Ok(mut value) => {
                        if model_event {
                            map_model_messages(&mut value, crate::model_bridge::pack_tool_ids);
                        }
                        ctx.inputs = value;
                    }
                    Err(err) => log_sync_skip(py, "ctx.inputs", &err),
                }
            }
        }
        // force_finish / retry：同一个请求对象只应用一次；若后续 rail 消费掉该请求，同步清除 core 侧状态。
        if let Ok(request) = py_ctx.getattr("_force_finish_request") {
            if request.is_none() {
                if py_ctx
                    .getattr("_ffi_force_finish_applied")
                    .map(|v| !v.is_none())
                    .unwrap_or(false)
                {
                    let _ = ctx.consume_force_finish();
                    let _ = py_ctx.setattr("_ffi_force_finish_applied", py.None());
                }
            } else if !is_applied(py_ctx, &request, "_ffi_force_finish_applied") {
                let result = request_field(&request, "result").unwrap_or_else(|| request.clone());
                // 旧独立回调接口保留宽松行为，Agent 上的结束请求必须可靠传给 Core。
                match py_to_value(py, &result) {
                    Ok(value) => {
                        ctx.request_force_finish(value);
                        py_ctx.setattr("_ffi_force_finish_applied", &request)?;
                    }
                    Err(err) if managed => return Err(err),
                    Err(err) => log_sync_skip(py, "ctx.force_finish.result", &err),
                }
            }
        }
        if let Ok(request) = py_ctx.getattr("_retry_request") {
            if request.is_none() {
                if py_ctx
                    .getattr("_ffi_retry_applied")
                    .map(|v| !v.is_none())
                    .unwrap_or(false)
                {
                    let _ = ctx.consume_retry_request();
                    let _ = py_ctx.setattr("_ffi_retry_applied", py.None());
                }
            } else if !is_applied(py_ctx, &request, "_ffi_retry_applied") {
                let delay = request_field(&request, "delay_seconds")
                    .and_then(|value| value.extract::<f64>().ok())
                    .unwrap_or(0.0);
                ctx.request_retry(delay);
                py_ctx.setattr("_ffi_retry_applied", &request)?;
            }
        }
        // exception：core 只存字符串。
        if ctx.exception.is_none() {
            if let Ok(exception) = py_ctx.getattr("exception") {
                if !exception.is_none() {
                    ctx.exception = Some(format!(
                        "{}: {}",
                        exception.get_type().qualname()?,
                        exception.str()?.to_str()?
                    ));
                }
            }
        }
        Ok(())
    }
}

// 扩展字段按键同步，单个 Python 运行期对象不能阻止其他字段写回。
fn json_entry(
    key: &Bound<'_, PyAny>,
    value: &Bound<'_, PyAny>,
    field: &str,
) -> Option<(String, Value)> {
    let py = key.py();
    let key = key.str().and_then(|text| text.to_str().map(str::to_owned));
    match key.and_then(|key| py_to_value(py, value).map(|value| (key, value))) {
        Ok(entry) => Some(entry),
        Err(err) => {
            log_sync_skip(py, field, &err);
            None
        }
    }
}

// 工具已执行。结果可能是仅 Python 可用的句柄，不能让它或某个元数据项阻止脱敏消息写回。
fn sync_tool_outcome(
    py: Python<'_>,
    inputs: &Bound<'_, PyAny>,
    ctx: &mut AgentCallbackContext<'_>,
) -> PyResult<()> {
    let message = request_field(inputs, "tool_msg").filter(|msg| !msg.is_none());
    if let Some(msg) = message {
        let content = request_field(&msg, "content")
            .and_then(|value| py_to_value(py, &value).ok())
            .ok_or_else(|| PyValueError::new_err("tool_msg.content must be JSON serializable"))?;
        let mut metadata = serde_json::Map::new();
        if let Some(fields) =
            request_field(&msg, "metadata").and_then(|fields| fields.downcast_into::<PyDict>().ok())
        {
            metadata.extend(
                fields
                    .iter()
                    .filter_map(|(key, value)| json_entry(&key, &value, "tool_msg.metadata")),
            );
        }
        ctx.inputs["tool_msg"] = json!({
            "content": content,
            "name": request_field(&msg, "name").and_then(|name| name.extract::<String>().ok()),
            "metadata": (!metadata.is_empty()).then_some(metadata),
            "tool_call_id": ctx.inputs["tool_call"]["id"],
        });
    } else if !ctx.inputs["tool_msg"].is_null() {
        return Err(PyValueError::new_err("tool_msg.content is required"));
    }

    if let Some(result) = request_field(inputs, "tool_result") {
        // AfterToolCall 继续接收异常回调选定的原对象，重试会清空本次状态。
        if ctx.event == Some(AgentCallbackEvent::OnToolException) {
            if let Some(tool) = ctx.invocation.get::<PyToolState>(PY_TOOL_STATE_KEY) {
                let old = tool
                    .result
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .replace(result.clone().unbind());
                drop(old);
            }
        }
        ctx.inputs["tool_result"] = py_to_value(py, &result).unwrap_or_else(|err| {
            log_sync_skip(py, "tool_result", &err);
            Value::Null
        });
    }
    for key in ["tool_call", "tool_name", "tool_args"] {
        let Some(field) = request_field(inputs, key) else {
            continue;
        };
        match py_to_value(py, &field) {
            Ok(value) => ctx.inputs[key] = value,
            Err(err) => log_sync_skip(py, key, &err),
        }
    }
    Ok(())
}

/// 读取请求对象的字段：Python 侧是 dict（`{"result": ...}` / `{"delay_seconds": ...}`），
/// 也兼容带属性的对象。
fn request_field<'py>(request: &Bound<'py, PyAny>, name: &str) -> Option<Bound<'py, PyAny>> {
    if let Ok(dict) = request.downcast::<PyDict>() {
        return dict.get_item(name).ok().flatten();
    }
    request.getattr(name).ok()
}

/// 记录被跳过的非 JSON 值（不中断 rail 链；活对象由共享 `state.extra` 保真，降级为 debug）。
fn log_sync_skip(py: Python<'_>, what: &str, err: &PyErr) {
    if let Ok(logging) = py.import_bound("logging") {
        if let Ok(logger) = logging.call_method1("getLogger", ("openjiuwen_py.rail",)) {
            let _ = logger.call_method1(
                "debug",
                (format!("skip non-JSON {what} during rail sync-back: {err}"),),
            );
        }
    }
}

fn is_applied(py_ctx: &Bound<'_, PyAny>, request: &Bound<'_, PyAny>, marker: &str) -> bool {
    py_ctx
        .getattr(marker)
        .map(|applied| applied.is(request))
        .unwrap_or(false)
}

/// 钩子错误 → core 语义：`CancelledError` 传播取消、`AbortError` 停链并保留 `cause`，其他异常记录后继续。
fn handle_hook_error(err: &PyErr, tool: Option<&Arc<PyToolState>>) -> Option<BaseError> {
    Python::with_gil(|py| {
        let value = err.value_bound(py);
        if is_python_cancelled(py, err) {
            return Some(tagged_rail_error(err, RAIL_ERROR_KIND_CANCELLED));
        }

        let is_abort = py
            .import_bound("openjiuwen_py.single_agent.callbacks")
            .and_then(|module| module.call_method1("_is_abort", (value,)))
            .and_then(|result| result.is_truthy())
            .unwrap_or(false);
        if is_abort {
            let cause = value.getattr("cause").ok().filter(|cause| !cause.is_none());
            let target = cause.unwrap_or_else(|| value.clone().into_any());
            let error = tagged_rail_error(
                &PyErr::from_value_bound(target.clone()),
                RAIL_ERROR_KIND_ABORT,
            );
            if let Some(tool) = tool {
                *tool.exception.lock().unwrap_or_else(|p| p.into_inner()) = Some(target.unbind());
            }
            return Some(error);
        }
        // 非 AbortError：记录后吞掉（openjiuwen 语义）。
        if let Ok(logging) = py.import_bound("logging") {
            if let Ok(logger) = logging.call_method1("getLogger", ("openjiuwen_py.rail",)) {
                let kwargs = PyDict::new_bound(py);
                let _ = kwargs.set_item("exc_info", value);
                let _ = logger.call_method(
                    "error",
                    ("rail hook failed (swallowed, chain continues)",),
                    Some(&kwargs),
                );
            }
        }
        None
    })
}

impl AgentRail for PyRailBridge {
    fn priority(&self) -> i32 {
        self.priority
    }

    fn tools(&self) -> Vec<ToolCard> {
        self.tools.clone()
    }

    fn tool_instances(&self) -> Vec<Arc<dyn CoreTool>> {
        self.tool_instances.clone()
    }

    fn fire_mut<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        event: AgentCallbackEvent,
        ctx: &'life1 mut AgentCallbackContext<'life2>,
    ) -> Pin<Box<dyn Future<Output = Result<(), BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait,
    {
        let hook = hook_name(event);
        if !self.overridden(hook) {
            return Box::pin(async { Ok(()) });
        }
        let rail = Python::with_gil(|py| self.rail.clone_ref(py));
        Box::pin(async move {
            let invoke_state = ctx.invocation.get::<PyInvokeState>(PY_INVOKE_STATE_KEY);
            // 已结束的组可能包含被取消或未派发的调用。合并其已写入的 extra，
            // 无需补发 AfterToolCall，且仅监听 InvokeCompleted 时也应看到合并结果。
            if event == AgentCallbackEvent::AfterInvoke {
                if let Some(state) = &invoke_state {
                    Python::with_gil(|py| {
                        state
                            .extra
                            .bind(py)
                            .call_method0("finish_group")
                            .map(|_| ())
                    })
                    .map_err(|e| tagged_rail_error(&e, RAIL_ERROR_KIND_INFRA))?;
                }
            }
            // 转发器没有监听者时避免来回转换输入，工具事件仍需建立和回收逐调用状态。
            if !matches!(
                event,
                AgentCallbackEvent::BeforeToolCall
                    | AgentCallbackEvent::AfterToolCall
                    | AgentCallbackEvent::OnToolException
            ) {
                if let Some(agent) = invoke_state.as_ref().and_then(|s| s.py_agent.as_ref()) {
                    let interested = Python::with_gil(|py| {
                        agent
                            .bind(py)
                            .getattr("agent_callback_manager")?
                            .call_method1("has_hooks", (hook,))?
                            .is_truthy()
                    })
                    .map_err(|e| tagged_rail_error(&e, RAIL_ERROR_KIND_INFRA))?;
                    if !interested {
                        return Ok(());
                    }
                }
            }
            let py_ctx = Python::with_gil(|py| self.python_ctx(py, event, ctx))
                .map_err(|err| tagged_rail_error(&err, RAIL_ERROR_KIND_INFRA))?;
            let is_tool = matches!(
                event,
                AgentCallbackEvent::BeforeToolCall
                    | AgentCallbackEvent::AfterToolCall
                    | AgentCallbackEvent::OnToolException
            );
            let tool = if is_tool {
                ctx.invocation.get::<PyToolState>(PY_TOOL_STATE_KEY)
            } else {
                None
            };
            let py_cv_ctx = Python::with_gil(|py| match &tool {
                Some(tool) => Ok(Some(tool.context.clone_ref(py))),
                None => invoke_state
                    .as_ref()
                    .map(|state| state.get_or_init_invoke_cv_context(py))
                    .transpose(),
            })
            .map_err(|err| tagged_rail_error(&err, RAIL_ERROR_KIND_INFRA))?;
            // 鸭子类型 rail 可能没有实现该事件：属性缺失 / 不可调用时跳过，
            // 不能因此让 core 停链（只有 AbortError / 取消 / 基础设施错能停链）。
            let hook_callable = Python::with_gil(|py| -> PyResult<Option<PyObject>> {
                match rail.bind(py).getattr(hook) {
                    Ok(attr) if attr.is_callable() => Ok(Some(attr.unbind())),
                    Ok(_) => Ok(None),
                    Err(err) if err.is_instance_of::<pyo3::exceptions::PyAttributeError>(py) => {
                        Ok(None)
                    }
                    Err(err) => Err(err),
                }
            })
            .map_err(|err| tagged_rail_error(&err, RAIL_ERROR_KIND_INFRA))?;
            let Some(hook_callable) = hook_callable else {
                return Ok(());
            };

            let py_ctx_arg = Python::with_gil(|py| py_ctx.clone_ref(py));
            let result =
                bridge::call_python_in_context(hook_callable, vec![py_ctx_arg], None, py_cv_ctx)
                    .await;
            // 无论成败都要把 Python ctx 的变更同步回 core ctx。
            let sync = Python::with_gil(|py| {
                self.sync_back(py, py_ctx.bind(py), ctx)?;
                if let Some(state) = invoke_state.as_ref() {
                    if event == AgentCallbackEvent::AfterToolCall
                        || (event == AgentCallbackEvent::BeforeToolCall
                            && ctx.has_force_finish_request()
                            && result.is_ok())
                    {
                        state.extra.bind(py).call_method0("finish_tool")?;
                        ctx.invocation.insert(PY_TOOL_STATE_KEY, Arc::new(()));
                    }
                }
                Ok(())
            });
            // 钩子错误优先：AbortError / 取消必须能停链并保留 cause，不能被 sync 错误覆盖。
            if let Err(err) = result {
                let rejected = tool
                    .as_ref()
                    .filter(|_| event == AgentCallbackEvent::BeforeToolCall);
                return match handle_hook_error(&err, rejected) {
                    Some(error) => Err(error),
                    None => sync.map_err(|err| tagged_rail_error(&err, RAIL_ERROR_KIND_INFRA)),
                };
            }
            match sync {
                Ok(()) => Ok(()),
                Err(err) => Err(tagged_rail_error(&err, RAIL_ERROR_KIND_INFRA)),
            }
        })
    }
}

// ---------------------------------------------------------------- core manager 包装

/// core `AgentCallbackManager` 的 Python 句柄（core 驱动路径 / 混合派发）。
#[pyclass(name = "CoreCallbackManager")]
pub struct PyCoreCallbackManager {
    /// `execute` / `has_hooks` 只需要 `&self` → 读锁可安全重入（钩子内再调
    /// `has_hooks` / `execute` 不会死锁）；变更类操作（注册 / 注销 / 清空）用
    /// `try_write()`，派发进行中直接返回明确错误而不是排队死锁。
    inner: Arc<tokio::sync::RwLock<AgentCallbackManager>>,
}

#[pymethods]
impl PyCoreCallbackManager {
    #[new]
    #[pyo3(signature = (agent_id))]
    fn new(agent_id: &str) -> Self {
        Self {
            inner: Arc::new(tokio::sync::RwLock::new(AgentCallbackManager::new(
                agent_id,
            ))),
        }
    }

    /// 注册一个 Python rail，返回可用于 `unregister_rail` 的指针 key。
    ///
    /// 走 core 的 `register_rail`（`&mut self` 存储）而不是 `register_rail_shared`：
    /// core 的 `has_hooks` 只统计 `self.rails`，shared inbox 里的 rail 不计入。
    fn register_rail(&self, py: Python<'_>, rail: &Bound<'_, PyAny>) -> PyResult<usize> {
        let rail = PyRailBridge::new(py, rail)?;
        let inner = self.inner.clone();
        crate::util::block(py, async move {
            let mut manager = inner.try_write().map_err(|_| {
                PyRuntimeError::new_err("cannot register a rail while a dispatch is in flight")
            })?;
            let rail_ref: &dyn AgentRail = manager.register_rail(Box::new(rail));
            Ok(rail_ref as *const dyn AgentRail as *const () as usize)
        })
    }

    /// 按 `register_rail` 返回的 key 注销 rail。
    fn unregister_rail(&self, py: Python<'_>, key: usize) -> PyResult<bool> {
        let inner = self.inner.clone();
        crate::util::block(py, async move {
            let mut manager = inner.try_write().map_err(|_| {
                PyRuntimeError::new_err("cannot unregister a rail while a dispatch is in flight")
            })?;
            Ok(manager.unregister_rail_by_key(key).is_some())
        })
    }

    /// 派发事件，返回同步后的 ctx 状态（同步入口）。
    ///
    /// `py_ctx` 非空时放进 `AgentCallbackContext.invocation` 扩展槽，桥接层会把
    /// **同一个活对象**交给 Python 钩子。异步调用方应改用
    /// [`Self::execute_async`]，否则钩子会落在临时事件循环上。
    #[pyo3(signature = (event, inputs=None, extra=None, exception=None, py_ctx=None, caller_loop=None))]
    fn execute(
        &self,
        py: Python<'_>,
        event: &Bound<'_, PyAny>,
        inputs: Option<&Bound<'_, PyAny>>,
        extra: Option<&Bound<'_, PyAny>>,
        exception: Option<&str>,
        py_ctx: Option<PyObject>,
        caller_loop: Option<PyObject>,
    ) -> PyResult<PyObject> {
        let event = parse_event(py, event)?;
        let ctx = context_from_parts(
            event,
            value_arg(py, "inputs", inputs)?,
            value_arg(py, "extra", extra)?,
            exception.map(str::to_owned),
            py_ctx,
        );
        let inner = self.inner.clone();
        let document = crate::util::block(
            py,
            bridge::with_caller_loop(caller_loop, dispatch(inner, event, ctx)),
        );
        value_to_py(py, &document)
    }

    /// 异步派发入口：`await execute_async(event, ...)`。
    ///
    /// 在 Tokio 中派发，Python 钩子在调用方 loop 上运行。
    #[pyo3(signature = (event, inputs=None, extra=None, exception=None, py_ctx=None))]
    fn execute_async(
        &self,
        py: Python<'_>,
        event: &Bound<'_, PyAny>,
        inputs: Option<&Bound<'_, PyAny>>,
        extra: Option<&Bound<'_, PyAny>>,
        exception: Option<&str>,
        py_ctx: Option<PyObject>,
    ) -> PyResult<PyObject> {
        let event = parse_event(py, event)?;
        let ctx = context_from_parts(
            event,
            value_arg(py, "inputs", inputs)?,
            value_arg(py, "extra", extra)?,
            exception.map(str::to_owned),
            py_ctx,
        );
        let inner = self.inner.clone();
        bridge::into_coroutine(py, async move {
            let document = dispatch(inner, event, ctx).await;
            Python::with_gil(|py| value_to_py(py, &document))
        })
    }

    /// `clear(None)` 清空全部；`clear(event)` 只清独立 callback（core 语义）。
    #[pyo3(signature = (event=None))]
    fn clear(&self, py: Python<'_>, event: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let event = match event.filter(|obj| !obj.is_none()) {
            Some(name) => Some(parse_event(py, name)?),
            None => None,
        };
        let inner = self.inner.clone();
        crate::util::block(py, async move {
            let mut manager = inner.try_write().map_err(|_| {
                PyRuntimeError::new_err("cannot clear hooks while a dispatch is in flight")
            })?;
            manager.clear(event);
            Ok(())
        })
    }

    fn has_hooks(&self, py: Python<'_>, event: &Bound<'_, PyAny>) -> PyResult<bool> {
        let event = parse_event(py, event)?;
        let inner = self.inner.clone();
        Ok(crate::util::block(py, async move {
            let manager = inner.read().await;
            manager.has_hooks(event)
        }))
    }
}

/// 事件名 → core 事件。
///
/// 接受三种写法（都是公开 API 会传给 `CoreCallbackManager` 的形态）：
///
/// 1. core 变体名（`"BeforeToolCall"`，serde wire 名）；
/// 2. Python 钩子名（`"before_tool_call"`，`AgentCallbackEvent` 的成员值）；
/// 3. `openjiuwen_py.single_agent.AgentCallbackEvent` 枚举实例（先取 `core_name`，
///    没有则回退成员值）。
///
/// Python 独有事件（`on_user_message` / `before_steering_drain` /
/// `after_react_iteration`）core 没有对应变体，报明确的 `ValueError`。
fn parse_event(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<AgentCallbackEvent> {
    let name = if let Ok(text) = obj.extract::<String>() {
        text
    } else {
        let core_name = obj.getattr("core_name").ok();
        match core_name {
            Some(core_name) if !core_name.is_none() => core_name.extract::<String>()?,
            _ => obj
                .getattr("value")
                .and_then(|value| value.extract::<String>())
                .map_err(|_| PyValueError::new_err("event must be a name or AgentCallbackEvent"))?,
        }
    };
    if let Ok(event) = serde_json::from_value::<AgentCallbackEvent>(Value::String(name.clone())) {
        return Ok(event);
    }
    if let Some(event) = core_event_of_hook(&name) {
        return Ok(event);
    }
    if let Some(event) = python_only_event(&name) {
        return Err(PyValueError::new_err(format!(
            "{name:?} is a Python-only event ({}) and has no core counterpart",
            event
        )));
    }
    let _ = py;
    Err(PyValueError::new_err(format!(
        "unknown AgentCallbackEvent: {name:?}"
    )))
}

/// Python 钩子名 → core 事件（与 [`hook_name`] 互逆）。
fn core_event_of_hook(name: &str) -> Option<AgentCallbackEvent> {
    const EVENTS: [AgentCallbackEvent; 11] = [
        AgentCallbackEvent::BeforeInvoke,
        AgentCallbackEvent::AfterInvoke,
        AgentCallbackEvent::BeforeModelCall,
        AgentCallbackEvent::AfterModelCall,
        AgentCallbackEvent::OnModelException,
        AgentCallbackEvent::BeforeToolCall,
        AgentCallbackEvent::AfterToolCall,
        AgentCallbackEvent::OnToolException,
        AgentCallbackEvent::InvokeCompleted,
        AgentCallbackEvent::BeforeTaskIteration,
        AgentCallbackEvent::AfterTaskIteration,
    ];
    EVENTS.into_iter().find(|event| hook_name(*event) == name)
}

/// 只在 Python 侧存在的事件名（core 无变体，报错时给出可读提示）。
fn python_only_event(name: &str) -> Option<&'static str> {
    const NAMES: [&str; 3] = [
        "on_user_message",
        "before_steering_drain",
        "after_react_iteration",
    ];
    NAMES.into_iter().find(|candidate| *candidate == name)
}

/// 参数解包：`None` / Python `None` → `None`，其余按 JSON 转换。
fn value_arg(
    py: Python<'_>,
    what: &str,
    obj: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<Value>> {
    match obj.filter(|obj| !obj.is_none()) {
        Some(obj) => Ok(Some(crate::util::arg_value(py, what, obj)?)),
        None => Ok(None),
    }
}

/// 按参数组装一次性的 core ctx（`py_ctx` 进 `invocation` 扩展槽）。
fn context_from_parts(
    event: AgentCallbackEvent,
    inputs: Option<Value>,
    extra: Option<Value>,
    exception: Option<String>,
    py_ctx: Option<PyObject>,
) -> AgentCallbackContext<'static> {
    let mut ctx = AgentCallbackContext::new();
    ctx.event = Some(event);
    if let Some(inputs) = inputs {
        ctx.inputs = inputs;
    }
    if let Some(Value::Object(map)) = extra {
        for (key, value) in map {
            ctx.extra.insert(key, value);
        }
    }
    ctx.exception = exception;
    if let Some(py_ctx) = py_ctx {
        ctx.invocation.insert(PY_CTX_KEY, Arc::new(py_ctx));
    }
    ctx
}

/// `execute` / `execute_async` 共用的派发主体：跑完 rail 链并把 ctx 变更汇总成文档。
async fn dispatch(
    inner: Arc<tokio::sync::RwLock<AgentCallbackManager>>,
    event: AgentCallbackEvent,
    mut ctx: AgentCallbackContext<'_>,
) -> Value {
    let manager = inner.read().await;
    manager.execute(event, &mut ctx).await;
    let callback_error = ctx.callback_error.take().map(|error| error.to_map());
    serde_json::json!({
        "inputs": ctx.inputs,
        "extra": ctx.extra,
        "force_finish": ctx
            .force_finish_request
            .as_ref()
            .map(|request| request.result.clone()),
        "retry": ctx
            .retry_request
            .as_ref()
            .map(|request| request.delay_seconds),
        "exception": ctx.exception,
        "callback_error": callback_error,
    })
}

/// 内部测试入口：读取 rail 的 `tools` 卡片与可执行实例数量。
///
/// 用于验证 `AgentRail::tools()` / `tool_instances()` 的解析（不需要真实 agent）。
#[pyfunction]
fn _bridge_rail_tools(py: Python<'_>, rail: &Bound<'_, PyAny>) -> PyResult<(PyObject, usize)> {
    let bridge = PyRailBridge::new(py, rail)?;
    let mut cards = Vec::with_capacity(bridge.tools.len());
    for card in &bridge.tools {
        let wire = serde_json::to_value(card)
            .map_err(|err| PyValueError::new_err(format!("card: {err}")))?;
        cards.push(value_to_py(py, &wire)?);
    }
    Ok((
        PyList::new_bound(py, cards).into_any().unbind(),
        bridge.tool_instances.len(),
    ))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyCoreCallbackManager>()?;
    m.add_function(wrap_pyfunction!(_bridge_rail_tools, m)?)?;
    Ok(())
}
