//! Python `Tool` / `LocalFunction` → core `Tool` 桥。
//!
//! Python 侧是纯 Python 基类（`openjiuwen_py.tool.Tool` /
//! `LocalFunction`），只有跨越 FFI 注册到 core（`ResourceMgr.add_tool`、能力管理器）
//! 时才构造本桥，避免 `#[pyclass(subclass)]` + Rust Bridge 持有 `PyObject` 造成的
//! 跨 `Arc` 引用环。
//!
//! core 的 `Tool` trait 用 `#[async_trait]` 声明；本 crate 不引入 `async-trait`
//! 依赖，直接按宏展开后的签名（返回 `Pin<Box<dyn Future + Send>>`）手写实现。

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::{json, Value};

use openjiuwen_core::agents::rail::AgentCallbackContext;
use openjiuwen_core::agents::{
    AbilityExecutionError, AbilityManager, BaseAbilityManager, ToolExecutionEntry,
    ToolExecutionOutcome, RAIL_ERROR_KIND_ABORT, RAIL_ERROR_KIND_CANCELLED, RAIL_ERROR_KIND_KEY,
    TOOL_DISPATCHED_KEY, TOOL_STAGE_CANCELLED, TOOL_STAGE_INPUT_CONVERSION, TOOL_STAGE_KEY,
    TOOL_STAGE_NOT_FOUND, TOOL_STAGE_RESULT_CONVERSION, TOOL_STAGE_VALIDATION,
};
use openjiuwen_core::common::exception::{build_error_full, BaseError, StatusCode};
use openjiuwen_core::models::{ToolCall, ToolMessage};
use openjiuwen_core::session::Session;
use openjiuwen_core::tools::ToolInfo;
use openjiuwen_core::tools::{with_tool_timeout, Tool as CoreTool, ToolCard, ToolSessionChannel};

use crate::bridge;
use crate::errors::{is_python_cancelled, py_err_to_base_error, stash_exception};
use crate::util::{py_to_value, value_to_py};

/// Python 工具已派发且异常未显式标注阶段时使用的默认值。
const TOOL_STAGE_EXECUTION: &str = "execution";

/// 把 Python 工具对象（`Tool` 子类 / `LocalFunction`）适配成 core `Tool`。
pub struct PyToolBridge {
    card: ToolCard,
    /// 绑定的 `invoke` 方法。
    invoke: PyObject,
    /// 仅当工具自定义了按输入计算预算的钩子时使用。
    timeout_resolver: Option<PyObject>,
    /// 绑定的 `stream` 方法（没有时退回单次 `invoke`）。
    stream: Option<PyObject>,
}

impl PyToolBridge {
    /// 读取 Python 对象的 `card` 属性与 `invoke` / `stream` 绑定方法。
    ///
    /// `card` 可以是 Python `ToolCard`（带 `to_wire`）、旧版 Rust `PyToolCard`
    /// （带 `to_dict`）或普通 dict / JSON 文本。
    pub fn new(py: Python<'_>, tool: &Bound<'_, PyAny>) -> PyResult<Self> {
        let card = read_card(py, tool)?;
        let invoke = tool
            .getattr("invoke")
            .map_err(|_| PyValueError::new_err("tool must expose an 'invoke' method"))?
            .unbind();
        let base = py.import_bound("openjiuwen_py.tool.base")?;
        let invoke = base.call_method1("_managed_invoke", (invoke,))?.unbind();
        let timeout_resolver = base.call_method1("_timeout_resolver", (tool,))?.extract()?;
        let stream = tool.getattr("stream").ok().map(|method| method.unbind());
        Ok(Self {
            card,
            invoke,
            timeout_resolver,
            stream,
        })
    }

    fn tool_error(err: &PyErr) -> BaseError {
        py_err_to_base_error(err, StatusCode::ToolExecutionError)
    }

    fn staged_tool_error(
        err: &PyErr,
        stage: &str,
        dispatched: bool,
        raw_result: Option<Value>,
    ) -> BaseError {
        let id = stash_exception(err);
        let (kind, message, traceback, cancelled, aborted) = Python::with_gil(|py| {
            let value = err.value_bound(py);
            let kind = value
                .get_type()
                .qualname()
                .map(|name| name.to_string())
                .unwrap_or_else(|_| "Exception".to_string());
            let message = value
                .str()
                .map(|text| text.to_string_lossy().into_owned())
                .unwrap_or_default();
            let traceback = err
                .traceback_bound(py)
                .and_then(|tb| tb.format().ok())
                .unwrap_or_default();
            let cancelled = is_python_cancelled(py, err);
            let aborted = py
                .import_bound("openjiuwen_py.single_agent.callbacks")
                .and_then(|module| module.call_method1("_aborted", (value,)))
                .and_then(|answer| answer.is_truthy())
                .unwrap_or(false);
            (kind, message, traceback, cancelled, aborted)
        });
        if !cancelled && stage != TOOL_STAGE_RESULT_CONVERSION {
            crate::rail_bridge::stash_active_tool_exception(err);
        }
        let effective_stage = if cancelled {
            TOOL_STAGE_CANCELLED
        } else {
            stage
        };
        let mut details = json!({
            TOOL_STAGE_KEY: effective_stage,
            TOOL_DISPATCHED_KEY: dispatched,
            "python_exception": {
                "id": id,
                "type": kind,
                "message": message,
                "traceback": traceback,
            }
        });
        if cancelled {
            details[RAIL_ERROR_KIND_KEY] = json!(RAIL_ERROR_KIND_CANCELLED);
        } else if aborted {
            details[RAIL_ERROR_KIND_KEY] = json!(RAIL_ERROR_KIND_ABORT);
        }
        if let Some(raw) = raw_result {
            details["raw_result"] = raw;
        }
        build_error_full(
            StatusCode::ToolExecutionError,
            format!("{kind}: {message}"),
            HashMap::new(),
            Some(details),
        )
    }

    async fn call_invoke(&self, inputs: Value) -> Result<Value, BaseError> {
        let tool_cv_ctx = crate::rail_bridge::active_tool_context().map_err(|err| {
            Self::staged_tool_error(&err, TOOL_STAGE_INPUT_CONVERSION, false, None)
        })?;
        let invoke = Python::with_gil(|py| self.invoke.clone_ref(py));
        let arguments = Python::with_gil(|py| -> PyResult<_> {
            let mut args = vec![value_to_py(py, &inputs)?];
            if let Some(callback) = crate::rail_bridge::active_tool_callback(py)? {
                args.push(callback);
            }
            Ok(args)
        })
        .map_err(|e| Self::staged_tool_error(&e, TOOL_STAGE_INPUT_CONVERSION, false, None))?;
        let result = bridge::call_python_in_context(invoke, arguments, None, Some(tool_cv_ctx))
            .await
            .map_err(|e| {
                // 检查 Python 侧（如 LocalFunction 签名绑定/Schema 校验）是否显式标记了未派发阶段。
                let (stage, dispatched) = Python::with_gil(|py| {
                    let val = e.value_bound(py);
                    let dispatched = val
                        .getattr("_ojw_dispatched")
                        .ok()
                        .and_then(|v| v.extract::<bool>().ok())
                        .unwrap_or(true);
                    let stage = val
                        .getattr("_ojw_tool_stage")
                        .ok()
                        .and_then(|v| v.extract::<String>().ok())
                        .unwrap_or_else(|| {
                            if dispatched {
                                TOOL_STAGE_EXECUTION.to_string()
                            } else {
                                TOOL_STAGE_VALIDATION.to_string()
                            }
                        });
                    (stage, dispatched)
                });
                Self::staged_tool_error(&e, &stage, dispatched, None)
            })?;
        // 无论结果 JSON 转换是否成功，先将活 Python 结果（保真 ToolOutput）写入侧信道。
        crate::rail_bridge::stash_active_tool_result(&result);
        let value = Python::with_gil(|py| -> PyResult<_> {
            let value = py_to_value(py, result.bind(py))?;
            crate::rail_bridge::render_active_tool_message(py, &result)?;
            Ok(value)
        })
        .map_err(|e| {
            let raw_summary = Python::with_gil(|py| {
                let repr = result
                    .bind(py)
                    .repr()
                    .map(|r| r.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| "<unserializable>".to_string());
                json!({"_unserializable_repr": repr})
            });
            Self::staged_tool_error(&e, TOOL_STAGE_RESULT_CONVERSION, true, Some(raw_summary))
        })?;
        // 模型正文已单独保存。原始 JSON 供业务结果帧和工具调用方读取。
        Ok(value)
    }

    /// 收集 Python `stream()` 异步生成器的全部分片。
    async fn collect_stream(&self, inputs: Value) -> Vec<Result<Value, BaseError>> {
        let Some(stream) = self.stream.as_ref() else {
            return vec![self.call_invoke(inputs).await];
        };
        let stream = Python::with_gil(|py| stream.clone_ref(py));
        let mut chunks = Vec::new();
        let argument = match Python::with_gil(|py| value_to_py(py, &inputs)) {
            Ok(argument) => argument,
            Err(err) => return vec![Err(Self::tool_error(&err))],
        };
        // `stream(inputs)` 返回 async generator（本身不是 awaitable）。
        let generator = match bridge::call_python_nowait(stream, vec![argument], None) {
            Ok(generator) => generator,
            Err(err) => return vec![Err(Self::tool_error(&err))],
        };
        let result =
            bridge::consume_generator(generator, StatusCode::ToolExecutionError, |value| {
                let chunk = Python::with_gil(|py| py_to_value(py, value.bind(py)))
                    .map_err(|err| Self::tool_error(&err))?;
                chunks.push(Ok(chunk));
                Ok(())
            })
            .await;
        if let Err(err) = result {
            chunks.push(Err(err));
        }
        chunks
    }
}

/// 解析工具对象的卡片。
///
/// 优先读 `obj.card`（`Tool` / `LocalFunction` 子类），没有该属性时把 `obj`
/// 本身当作卡片（`ToolCard`、legacy `PyToolCard`、dict 或 JSON 文本）。
///
/// rail 的 `tools` 列表里两种形态都会出现，必须共用这一个解析入口——否则
/// `to_wire()` 出来的 `{"_card": ...}` 会被 `Vec<ToolCard>` 反序列化默默丢掉。
pub fn read_card(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<ToolCard> {
    let card_obj = obj.getattr("card").unwrap_or_else(|_| obj.clone());
    let wire = crate::util::arg_value(py, "card", &card_obj)?;
    let parallel = wire
        .get("parallel_safe")
        .filter(|value| !value.is_null())
        .map(|value| {
            value
                .as_bool()
                .ok_or_else(|| PyValueError::new_err("parallel_safe must be a boolean"))
        })
        .transpose()?;
    let mut card: ToolCard =
        serde_json::from_value(wire).map_err(|e| PyValueError::new_err(format!("card: {e}")))?;
    // Python 顶层的显式设置优先，未指定时沿用卡片已有的调度属性。
    if let Some(flag) = parallel {
        if !card.properties.is_object() {
            card.properties = json!({});
        }
        card.properties["parallel_safe"] = flag.into();
    }
    Ok(card)
}

impl openjiuwen_core::tools::Tool for PyToolBridge {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    fn invoke_timeout(&self) -> Option<std::time::Duration> {
        // 默认 300s，显式关闭（0）仍保 3600s 硬上限。
        const DEFAULT_MS: u64 = 300_000;
        const HARD_CAP_MS: u64 = 3_600_000;
        let ms = match self.card.timeout_ms {
            Some(0) => HARD_CAP_MS,
            Some(v) => v,
            None => DEFAULT_MS,
        };
        Some(std::time::Duration::from_millis(ms))
    }

    fn invoke_inner<'life0, 'async_trait>(
        &'life0 self,
        inputs: Value,
    ) -> Pin<Box<dyn Future<Output = Result<Value, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(self.call_invoke(inputs))
    }

    fn invoke_with_channel<'life0, 'life1, 'async_trait>(
        &'life0 self,
        _channel: &'life1 dyn ToolSessionChannel,
        inputs: Value,
    ) -> Pin<Box<dyn Future<Output = Result<Value, BaseError>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait,
    {
        let Some(resolver) = self.timeout_resolver.as_ref() else {
            return self.invoke(inputs);
        };
        Box::pin(async move {
            // 使用前置回调改写后的实参，在调用方事件循环解析一次预算。沿用 Core
            // 的超时和取消机制，避免注册时的固定预算截断允许延长的调用。
            let invalid =
                |err: PyErr| Self::staged_tool_error(&err, TOOL_STAGE_VALIDATION, false, None);
            let context = crate::rail_bridge::active_tool_context().map_err(invalid)?;
            let (resolve, payload) = Python::with_gil(|py| -> PyResult<_> {
                Ok((resolver.clone_ref(py), value_to_py(py, &inputs)?))
            })
            .map_err(invalid)?;
            let budget =
                bridge::call_python_in_context(resolve, vec![payload], None, Some(context))
                    .await
                    .map_err(invalid)?;
            let seconds = Python::with_gil(|py| budget.extract::<f64>(py)).map_err(invalid)?;
            let limit = std::time::Duration::try_from_secs_f64(seconds)
                .map_err(|_| invalid(PyValueError::new_err("invalid tool call timeout")))?;
            with_tool_timeout(Some(limit), self.card.name(), self.call_invoke(inputs)).await
        })
    }

    fn invoke_as_stream_inner<'life0, 'async_trait>(
        &'life0 self,
        inputs: Value,
    ) -> Pin<Box<dyn Future<Output = Vec<Result<Value, BaseError>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(self.collect_stream(inputs))
    }
}

/// 内部测试入口：在绑定 caller loop 的作用域内经 core `Tool::invoke` 执行工具。
///
/// 必须在非事件循环线程上调用（Python 包装层用 `asyncio.to_thread`）。
#[pyfunction]
#[pyo3(signature = (tool, inputs, loop_obj))]
fn _bridge_invoke_tool(
    py: Python<'_>,
    tool: &Bound<'_, PyAny>,
    inputs: &Bound<'_, PyAny>,
    loop_obj: PyObject,
) -> PyResult<PyObject> {
    let bridge = PyToolBridge::new(py, tool)?;
    let inputs = crate::util::arg_value(py, "inputs", inputs)?;
    let output = crate::util::block(
        py,
        bridge::with_caller_loop(Some(loop_obj), async move {
            CoreTool::invoke(&bridge, inputs).await
        }),
    )
    .map_err(crate::util::err)?;
    crate::util::value_to_py(py, &output)
}

/// 内部测试入口：经 core `Tool::invoke_as_stream` 收集 Python `stream()` 分片。
#[pyfunction]
#[pyo3(signature = (tool, inputs, loop_obj))]
fn _bridge_stream_tool(
    py: Python<'_>,
    tool: &Bound<'_, PyAny>,
    inputs: &Bound<'_, PyAny>,
    loop_obj: PyObject,
) -> PyResult<PyObject> {
    let bridge = PyToolBridge::new(py, tool)?;
    let inputs = crate::util::arg_value(py, "inputs", inputs)?;
    let chunks = crate::util::block(
        py,
        bridge::with_caller_loop(Some(loop_obj), async move {
            CoreTool::invoke_as_stream(&bridge, inputs).await
        }),
    );
    let mut items = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        match chunk {
            Ok(value) => items.push(crate::util::value_to_py(py, &value)?),
            Err(error) => return Err(crate::util::err(error)),
        }
    }
    Ok(pyo3::types::PyList::new_bound(py, items)
        .into_any()
        .unbind())
}

/// 内部测试入口：**不绑定 caller loop** 地跑 core `Tool::invoke_as_stream`。
///
/// 用于覆盖 core 内部 `tokio::spawn` 丢掉 `task_local!` 时的降级路径：同一个
/// async generator 的所有 `__anext__` 必须落在同一个专用 loop 上，提前中断也要
/// 确定性跑完 `aclose()`。返回 `{"chunks": [...], "errors": [repr, ...]}`。
#[pyfunction]
#[pyo3(signature = (tool, inputs))]
fn _bridge_stream_tool_without_loop(
    py: Python<'_>,
    tool: &Bound<'_, PyAny>,
    inputs: &Bound<'_, PyAny>,
) -> PyResult<PyObject> {
    let bridge = PyToolBridge::new(py, tool)?;
    let inputs = crate::util::arg_value(py, "inputs", inputs)?;
    let outputs = crate::util::block(py, CoreTool::invoke_as_stream(&bridge, inputs));
    let mut chunks = Vec::new();
    let mut errors = Vec::new();
    for output in outputs {
        match output {
            Ok(value) => chunks.push(crate::util::value_to_py(py, &value)?),
            Err(error) => errors.push(error.to_string()),
        }
    }
    let document = pyo3::types::PyDict::new_bound(py);
    document.set_item("chunks", pyo3::types::PyList::new_bound(py, chunks))?;
    document.set_item("errors", pyo3::types::PyList::new_bound(py, errors))?;
    Ok(document.into_any().unbind())
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(_bridge_invoke_tool, m)?)?;
    m.add_function(wrap_pyfunction!(_bridge_stream_tool, m)?)?;
    m.add_function(wrap_pyfunction!(_bridge_stream_tool_without_loop, m)?)?;
    Ok(())
}

/// ReAct 在每次派发时提供独立的回调上下文。将它绑定到单次执行的 future，
/// 参数解析、超时、错误分级仍由 BaseAbilityManager 统一处理。
pub(crate) struct PythonDispatch(pub BaseAbilityManager);

// Python 工具调用要求 JSON 对象。空字符串不能走 Core 的兼容分支并触发无参工具。
fn empty_arguments_error(call: &ToolCall) -> ToolExecutionOutcome {
    let text = format!(
        "Invalid tool arguments JSON: empty input. Raw arguments: {:?}",
        call.arguments
    );
    let error = build_error_full(
        StatusCode::AgentToolExecutionError,
        text.clone(),
        HashMap::new(),
        Some(json!({TOOL_STAGE_KEY: TOOL_STAGE_VALIDATION, TOOL_DISPATCHED_KEY: false})),
    );
    ToolExecutionOutcome {
        result: json!({"error": text}),
        tool_message: Some(ToolMessage::new(
            call.id.as_deref().unwrap_or_default(),
            &text,
        )),
        execution_error: Some(std::sync::Arc::new(error)),
        dispatched: false,
    }
}

fn tool_error_stage(error: &BaseError) -> Option<&str> {
    error.details()?.get(TOOL_STAGE_KEY)?.as_str()
}

// Core 的超时发生在 Python 协程之外。根据该次调用的进度恢复派发状态，
// 尤其不能把等待完成通知的超时当作可重试的业务失败。
fn restore_timeout_stage(ctx: &AgentCallbackContext<'_>, entry: &mut ToolExecutionOutcome) {
    let Some(error) = entry.execution_error.as_deref() else {
        return;
    };
    if error.status() != StatusCode::ToolExecutionTimeout || tool_error_stage(error).is_some() {
        return;
    }
    let Some(stage) = crate::rail_bridge::timed_out_tool_stage(ctx) else {
        return;
    };
    entry.dispatched = stage != "runner_started";
    let mut details = error.details().cloned().unwrap_or_else(|| json!({}));
    details[TOOL_STAGE_KEY] = json!(stage);
    details[TOOL_DISPATCHED_KEY] = json!(entry.dispatched);
    entry.execution_error = Some(std::sync::Arc::new(build_error_full(
        error.status(),
        error.message(),
        error.params().clone(),
        Some(details),
    )));
}

fn tool_error_message(call: &ToolCall, error: &BaseError) -> Option<String> {
    let stage = tool_error_stage(error);
    if stage == Some(TOOL_STAGE_NOT_FOUND) {
        return Some(format!("Ability not found in resource_mgr: {}", call.name));
    }
    let python_message = error
        .details()
        .and_then(|d| d["python_exception"]["message"].as_str());
    if error.status() == StatusCode::ToolExecutionTimeout || python_message.is_some() {
        let label = match stage {
            Some("runner_started") => "Runner started event failed before tool dispatch",
            Some("runner_finished") => "Runner finished event failed after tool completion",
            _ => "Tool execution error",
        };
        let message = python_message.unwrap_or_else(|| error.message());
        return Some(format!("{label}: {message}"));
    }
    if stage == Some(TOOL_STAGE_VALIDATION) && !call.arguments.trim().is_empty() {
        let reason = serde_json::from_str::<Value>(&call.arguments)
            .err()
            .map(|err| err.to_string())
            .unwrap_or_else(|| error.message().to_string());
        return Some(format!(
            "Invalid tool arguments JSON: {reason}. Raw arguments: {:?}",
            call.arguments
        ));
    }
    None
}

impl AbilityManager for PythonDispatch {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn list_tool_info(&self) -> Vec<ToolInfo> {
        self.0.list_tool_info()
    }

    fn tool_policy(&self, call: &ToolCall) -> Result<(bool, Option<String>), BaseError> {
        let (parallel, key) = self.0.tool_policy(call)?;
        if !parallel
            || key.is_some()
            || !matches!(call.name.as_str(), "read_file" | "write_file" | "edit_file")
        {
            return Ok((parallel, key));
        }
        let resource = Python::with_gil(|py| {
            py.import_bound("openjiuwen_py.single_agent.react_agent")?
                .call_method1("_file_resource_key", (&call.name, &call.arguments))?
                .extract()
        })
        .map_err(|err| py_err_to_base_error(&err, StatusCode::ToolExecutionError))?;
        Ok((parallel, resource))
    }

    fn execute<'a, 'b, 'c, 'd, 'e, 'f, 'task>(
        &'a self,
        ctx: &'b AgentCallbackContext<'c>,
        calls: &'d [ToolCall],
        session: Option<&'e Session>,
        tag: Option<&'f str>,
    ) -> Pin<Box<dyn Future<Output = Vec<ToolExecutionEntry>> + Send + 'task>>
    where
        'a: 'task,
        'b: 'task,
        'c: 'task,
        'd: 'task,
        'e: 'task,
        'f: 'task,
        Self: 'task,
    {
        Box::pin(async move {
            self.execute_detailed(ctx, calls, session, tag)
                .await
                .into_iter()
                .map(Into::into)
                .collect()
        })
    }

    fn execute_detailed<'a, 'b, 'c, 'd, 'e, 'f, 'task>(
        &'a self,
        ctx: &'b AgentCallbackContext<'c>,
        calls: &'d [ToolCall],
        session: Option<&'e Session>,
        tag: Option<&'f str>,
    ) -> Pin<Box<dyn Future<Output = Vec<ToolExecutionOutcome>> + Send + 'task>>
    where
        'a: 'task,
        'b: 'task,
        'c: 'task,
        'd: 'task,
        'e: 'task,
        'f: 'task,
        Self: 'task,
    {
        Box::pin(async move {
            let mut entries = Vec::with_capacity(calls.len());
            for call in calls {
                if call.arguments.trim().is_empty() {
                    entries.push(empty_arguments_error(call));
                    continue;
                }
                let work = self
                    .0
                    .execute_detailed(ctx, std::slice::from_ref(call), session, tag);
                entries.extend(crate::rail_bridge::with_tool_state(ctx, work).await);
            }
            // ReAct 为每个工具单独派发。替换模型消息时保留执行阶段、原始异常和结果。
            for (entry, call) in entries.iter_mut().zip(calls) {
                restore_timeout_stage(ctx, entry);
                let content = match entry.execution_error.as_deref() {
                    Some(err) => tool_error_message(call, err),
                    None => crate::rail_bridge::take_tool_message(ctx),
                };
                if let (Some(message), Some(text)) = (&mut entry.tool_message, content) {
                    message.content = Value::String(text);
                }
            }
            entries
        })
    }

    fn execute_single_tool_call<'a, 'b, 'c, 'd, 'task>(
        &'a self,
        call: &'b ToolCall,
        session: Option<&'c Session>,
        tag: Option<&'d str>,
    ) -> Pin<
        Box<dyn Future<Output = Result<ToolExecutionEntry, AbilityExecutionError>> + Send + 'task>,
    >
    where
        'a: 'task,
        'b: 'task,
        'c: 'task,
        'd: 'task,
        Self: 'task,
    {
        self.0.execute_single_tool_call(call, session, tag)
    }
}
