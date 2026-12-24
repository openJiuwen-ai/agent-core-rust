//! Model helpers: provider normalization and settings JSON.

use std::fs;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures::Stream;
use pyo3::exceptions::{PyIOError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;

use openjiuwen_core::agents::ReActConfig;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::models::{
    AssistantMessageChunk, Model, ModelClientConfig, ModelRequestConfig, ModelTransportOptions,
    OpenAIModelClient,
};
use openjiuwen_core::tools::ToolInfo;

use crate::errors::{InvocationExceptions, MODEL_EXCEPTIONS};
use crate::util::{arg, block, err, to_py};

const OPENAI_ACCOUNT_PROVIDER: &str = "OpenAIAccount";
const PRECISE_HTTP_TIMEOUT: &str = "openjiuwen.http.preserve_timeout_fraction";
const OMIT_NULL_SAMPLING: &str = "openjiuwen.inference_affinity.omit_null_sampling";

fn normalize(provider: &str) -> String {
    let value = provider.trim();
    if value
        .to_lowercase()
        .replace(['-', '_'], "")
        .eq_ignore_ascii_case("openaiaccount")
    {
        OPENAI_ACCOUNT_PROVIDER.to_string()
    } else {
        value.to_string()
    }
}

#[pyfunction]
fn normalize_provider(provider: &str) -> String {
    normalize(provider)
}

#[pyfunction]
fn is_openai_account_provider(provider: &str) -> bool {
    normalize(provider) == OPENAI_ACCOUNT_PROVIDER
}

fn settings_path(path: Option<&str>) -> PathBuf {
    match path {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => {
            let home = std::env::var("USERPROFILE")
                .or_else(|_| std::env::var("HOME"))
                .unwrap_or_else(|_| ".".to_string());
            PathBuf::from(home)
                .join(".openjiuwen")
                .join("settings.json")
        }
    }
}

#[pyfunction]
#[pyo3(signature = (path=None, strict=false))]
fn load_settings_json(path: Option<&str>, strict: bool) -> PyResult<String> {
    let path = settings_path(path);
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(value) => Ok(value.to_string()),
            Err(e) if strict => Err(PyValueError::new_err(format!(
                "invalid settings JSON at {}: {e}",
                path.display()
            ))),
            Err(_) => Ok("{}".to_string()),
        },
        Err(e) if strict => Err(PyIOError::new_err(format!(
            "cannot read settings at {}: {e}",
            path.display()
        ))),
        Err(_) => Ok("{}".to_string()),
    }
}

#[pyfunction]
#[pyo3(signature = (settings_json, path=None))]
fn save_settings_json(settings_json: &str, path: Option<&str>) -> PyResult<()> {
    let value: serde_json::Value = serde_json::from_str(settings_json)
        .map_err(|e| PyValueError::new_err(format!("settings_json: {e}")))?;
    let path = settings_path(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| PyIOError::new_err(format!("create {}: {e}", parent.display())))?;
    }
    let text = serde_json::to_string_pretty(&value)
        .map_err(|e| PyValueError::new_err(format!("serialize settings: {e}")))?;
    fs::write(&path, text)
        .map_err(|e| PyIOError::new_err(format!("write {}: {e}", path.display())))?;
    Ok(())
}

// Python 的小数秒和可选采样参数独立于连接池及流式时限。内部标记只写入客户端配置，
// 不进入模型请求参数，向 Python 回读配置时移除。
fn adapt_client_config(mut config: ModelClientConfig) -> PyResult<ModelClientConfig> {
    let extra = config
        .extra_fields
        .get_or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| PyValueError::new_err("model_client_config extensions must be an object"))?;
    if config.timeout.fract() != 0.0 {
        extra.insert(PRECISE_HTTP_TIMEOUT.into(), true.into());
    }
    let provider = &config.client_provider;
    if provider.eq_ignore_ascii_case("InferenceAffinity")
        || provider.eq_ignore_ascii_case("inference_affinity")
    {
        extra.insert(OMIT_NULL_SAMPLING.into(), true.into());
    }
    let mut transport = serde_json::Map::new();
    for key in [
        "use_shared_llm_http_client",
        "stream_first_chunk_timeout",
        "stream_idle_timeout",
    ] {
        if let Some(value) = extra.remove(key) {
            transport.insert(key.into(), value);
        }
    }
    if transport.is_empty() {
        return Ok(config);
    }
    let options: ModelTransportOptions = serde_json::from_value(transport.into())
        .map_err(|e| PyValueError::new_err(format!("model_client_config: {e}")))?;
    Ok(config.with_transport_options(options))
}

// Core 旧字段为 f64，不能直接接收 null。沿用 provider 已有的 extra_fields
// 覆盖机制表达“省略此采样参数”，既保留数值 0，也不改变原生 Rust 默认值。
fn request_config_from_wire(mut wire: serde_json::Value) -> PyResult<ModelRequestConfig> {
    let fields = wire
        .as_object_mut()
        .ok_or_else(|| PyValueError::new_err("model_config must be an object"))?;
    let mut omitted = Vec::new();
    for key in ["temperature", "top_p"] {
        if fields.get(key).is_none_or(serde_json::Value::is_null) {
            fields.remove(key);
            omitted.push(key);
        }
    }
    let mut request: ModelRequestConfig = serde_json::from_value(wire)
        .map_err(|e| PyValueError::new_err(format!("model_config: {e}")))?;
    if !omitted.is_empty() {
        let extra = request
            .extra_fields
            .get_or_insert_with(|| serde_json::json!({}));
        for key in omitted {
            extra[key] = serde_json::Value::Null;
        }
    }
    Ok(request)
}

pub(crate) fn agent_config_from_wire(mut wire: serde_json::Value) -> PyResult<ReActConfig> {
    let request = wire
        .as_object_mut()
        .and_then(|fields| fields.remove("model_config_obj"))
        .filter(|value| !value.is_null())
        .map(request_config_from_wire)
        .transpose()?;
    let mut config: ReActConfig =
        serde_json::from_value(wire).map_err(|e| PyValueError::new_err(format!("config: {e}")))?;
    config.model_client_config = config
        .model_client_config
        .map(adapt_client_config)
        .transpose()?;
    config.model_config_obj = request;
    Ok(config)
}

fn client_config_wire(config: &ModelClientConfig) -> PyResult<serde_json::Value> {
    let mut config = config.clone();
    let options = config.take_transport_options();
    let mut wire = serde_json::to_value(config)
        .map_err(|e| PyValueError::new_err(format!("model_client_config: {e}")))?;
    if let Some(fields) = wire.as_object_mut() {
        fields.remove(PRECISE_HTTP_TIMEOUT);
        fields.remove(OMIT_NULL_SAMPLING);
    }
    if let Some(options) = options {
        // 显式返回 null，否则 Python 会把关闭的超时还原成默认值。
        wire["stream_first_chunk_timeout"] = serde_json::json!(options.stream_first_chunk_timeout);
        wire["stream_idle_timeout"] = serde_json::json!(options.stream_idle_timeout);
        wire["use_shared_llm_http_client"] = serde_json::json!(options.use_shared_llm_http_client);
    }
    Ok(wire)
}

pub(crate) fn agent_config_wire(config: &ReActConfig) -> PyResult<serde_json::Value> {
    let mut wire =
        serde_json::to_value(config).map_err(|e| PyValueError::new_err(format!("config: {e}")))?;
    if let Some(client) = &config.model_client_config {
        wire["model_client_config"] = client_config_wire(client)?;
    }
    Ok(wire)
}

/// 把 Python 注册的 provider 映射到 core `models-custom` 的 `("Custom", client_id)`。
///
/// core 的 `FunctionModelClientFactory` 只注册在 `provider_name = "Custom"` 下，并按
/// `client_config.client_id` 查 handler；`client_provider="mock"` 这类自定义 provider
/// 必须在这里显式映射，否则 core 报 `ModelProviderInvalid`。
///
/// handler **按该 Model 自己的 `client_id` 瞬时注册**（每个 Model 独立、互不覆盖、
/// 无「先注销再注册」的竞态窗口）；守卫必须存活到 `Model::new` 返回之后——
/// `FunctionModelClient` 构造完成后直接持有 `Arc<dyn CustomModelHandler>`，届时守卫
/// 析构即从 core 全局表注销，不泄漏 `PyObject`。
fn registered_model(
    py: Python<'_>,
    config: &ModelClientConfig,
    request: Option<&ModelRequestConfig>,
) -> PyResult<Option<(Model, Arc<crate::model_bridge::PyCustomModelHandler>)>> {
    let Some((_primary, client)) = crate::model_bridge::resolve(&config.client_provider) else {
        return Ok(None);
    };

    // 传给 Python 客户端构造函数的配置用**改写前**的原始值。
    let client_wire = client_config_wire(config)?;
    let client_config_py = config_to_py(py, "ModelClientConfig", &client_wire)?;
    let request_py = match request {
        Some(request) => {
            let wire = serde_json::to_value(request)
                .map_err(|e| PyValueError::new_err(format!("model_config: {e}")))?;
            Some(config_to_py(py, "ModelRequestConfig", &wire)?)
        }
        None => None,
    };

    let handler = Arc::new(crate::model_bridge::PyCustomModelHandler::with_configs(
        py,
        client,
        request_py,
        Some(client_config_py),
    )?);
    let key =
        crate::model_bridge::register_transient_handler(Arc::clone(&handler), &config.client_id)
            .map_err(err)?;
    let _guard = crate::model_bridge::TransientHandlerGuard::new(key.clone());
    let mut routed = config.clone();
    routed.client_provider = crate::model_bridge::CUSTOM_PROVIDER.to_string();
    routed.client_id = key;
    let model = ArcModelForwardClient::python_model(routed, request.cloned())?;
    Ok(Some((model, handler)))
}

/// 仅适配已注册的 Python 客户端。其余 provider 仍由 Core 在首次调用时构造。
pub(crate) fn registered_agent_model(
    py: Python<'_>,
    config: &ReActConfig,
) -> PyResult<Option<Model>> {
    let Some(client) = &config.model_client_config else {
        return Ok(None);
    };
    Ok(registered_model(py, client, config.model_config_obj.as_ref())?.map(|(model, _)| model))
}

/// core 配置 wire → Python 配置对象（`openjiuwen_py.model.types` 的 `from_wire`）。
fn config_to_py(py: Python<'_>, class_name: &str, wire: &serde_json::Value) -> PyResult<PyObject> {
    let wire_py = crate::util::value_to_py(py, wire)?;
    let types = py.import_bound("openjiuwen_py.model.types")?;
    Ok(types
        .getattr(class_name)?
        .call_method1("from_wire", (wire_py,))?
        .unbind())
}

/// `tools` 参数：Python 工具 / 卡片 / dict → `Vec<ToolInfo>`。
///
/// 转换后先把 `input_params` 归一成 `parameters`（两个 wire 的字段名不同，见
/// [`crate::util::normalize_tool_info`]）。
fn tool_infos_arg(
    py: Python<'_>,
    obj: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<Vec<ToolInfo>>> {
    let Some(obj) = obj.filter(|obj| !obj.is_none()) else {
        return Ok(None);
    };
    let mut value = crate::util::arg_value(py, "tools", obj)?;
    crate::util::normalize_tool_info(&mut value);
    serde_json::from_value(value)
        .map(Some)
        .map_err(|e| PyValueError::new_err(format!("tools: {e}")))
}

fn client_config_of(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<ModelClientConfig> {
    let config: ModelClientConfig = arg!(py, "model_client_config", obj)?;
    adapt_client_config(config)
}

fn request_config_of(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<ModelRequestConfig> {
    request_config_from_wire(crate::util::arg_value(py, "model_config", obj)?)
}

/// Python-facing model handle (wraps `openjiuwen_core::models::Model`).
#[pyclass(name = "Model")]
pub struct PyModel {
    pub(crate) inner: Arc<Model>,
    client_config: Option<ModelClientConfig>,
    custom_handler: Option<Arc<crate::model_bridge::PyCustomModelHandler>>,
}

/// 轻量转发适配器：让 `ReActAgent::set_llm` 可直接复用已有 `Arc<Model>` 而无需重新建连接池。
struct ArcModelForwardClient {
    inner: Arc<Model>,
    unpack_python_response: bool,
}

// Python 允许省略请求配置。此时仍须省略可选采样值，客户端构造参数保持 None。
fn build_model(client: ModelClientConfig, request: Option<ModelRequestConfig>) -> PyResult<Model> {
    let request = match request {
        Some(request) => request,
        None => request_config_from_wire(serde_json::json!({}))?,
    };
    Model::new(client, Some(request)).map_err(err)
}

impl ArcModelForwardClient {
    // 未在 Agent 上指定模型时沿用被注入的 Model 自身的请求配置。
    fn model_name<'a>(&'a self, requested: &'a str) -> &'a str {
        if requested.is_empty() {
            &self.inner.request_config().model_name
        } else {
            requested
        }
    }

    fn into_model(self, config: ModelClientConfig) -> Model {
        let request = self.inner.request_config().clone();
        Model::with_client(Box::new(self), config, Some(request))
    }

    fn python_model(
        client: ModelClientConfig,
        request: Option<ModelRequestConfig>,
    ) -> PyResult<Model> {
        let inner = Arc::new(build_model(client.clone(), request)?);
        Ok(Self {
            inner,
            unpack_python_response: true,
        }
        .into_model(client))
    }
}

impl std::fmt::Debug for ArcModelForwardClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArcModelForwardClient").finish()
    }
}

impl openjiuwen_core::models::BaseModelClient for ArcModelForwardClient {
    fn invoke<'life0, 'life1, 'life2, 'life3, 'async_trait>(
        &'life0 self,
        model: &'life1 str,
        messages: &'life2 [openjiuwen_core::models::BaseMessage],
        tools: Option<&'life3 [ToolInfo]>,
    ) -> Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<openjiuwen_core::models::AssistantMessage, BaseError>,
                > + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        Self: 'async_trait,
    {
        self.invoke_with_config(model, messages, tools, None)
    }

    fn invoke_with_config<'life0, 'life1, 'life2, 'life3, 'life4, 'async_trait>(
        &'life0 self,
        model: &'life1 str,
        messages: &'life2 [openjiuwen_core::models::BaseMessage],
        tools: Option<&'life3 [ToolInfo]>,
        override_config: Option<&'life4 ModelRequestConfig>,
    ) -> Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<openjiuwen_core::models::AssistantMessage, BaseError>,
                > + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        'life4: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            let mut message = self
                .inner
                .invoke_with_config(self.model_name(model), messages, tools, override_config)
                .await?;
            if self.unpack_python_response {
                crate::model_bridge::restore_terminal_message(&mut message);
            }
            Ok(message)
        })
    }

    fn stream(
        &self,
        model: &str,
        messages: &[openjiuwen_core::models::BaseMessage],
        tools: Option<&[ToolInfo]>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        self.inner.stream(self.model_name(model), messages, tools)
    }

    fn stream_with_config(
        &self,
        model: &str,
        messages: &[openjiuwen_core::models::BaseMessage],
        tools: Option<&[ToolInfo]>,
        override_config: Option<&ModelRequestConfig>,
    ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
        self.inner
            .stream_with_config(self.model_name(model), messages, tools, override_config)
    }
}

/// 从 Python `Model`（或其 monkeypatch / 鸭子类型对象）提取 core `Model`。
pub(crate) fn core_model_from_py(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Model> {
    if let Ok(model) = obj.extract::<PyRef<'_, PyModel>>() {
        return Ok(model.forward());
    }
    // 仅解包原生门面。子类、代理和实例覆盖都必须经过其实际的 Python 方法。
    let facade = py
        .import_bound("openjiuwen_py.model.base")?
        .getattr("Model")?;
    if obj.get_type().is(&facade) {
        let attrs = obj.getattr("__dict__")?;
        let attrs = attrs.downcast::<pyo3::types::PyDict>()?;
        if !attrs.contains("invoke")? && !attrs.contains("stream")? {
            if let Ok(model) = obj.getattr("_inner")?.extract::<PyRef<'_, PyModel>>() {
                return Ok(model.forward());
            }
        }
    }

    // 鸭子类型或实例覆写模型：经 CustomModelHandler 直接桥接到该 Python 对象。
    let client_cfg_opt = obj
        .getattr("model_client_config")
        .ok()
        .filter(|v| !v.is_none())
        .and_then(|v| client_config_of(py, &v).ok());
    let req_cfg_opt = obj
        .getattr("model_config")
        .ok()
        .filter(|v| !v.is_none())
        .and_then(|v| request_config_of(py, &v).ok());
    let mut client = client_cfg_opt
        .unwrap_or_else(|| ModelClientConfig::new("Custom", "py-adapter", "http://localhost"));
    let handler = Arc::new(crate::model_bridge::PyCustomModelHandler::with_configs(
        py,
        obj.clone().unbind(),
        obj.getattr("model_config")
            .ok()
            .filter(|v| !v.is_none())
            .map(|v| v.unbind()),
        obj.getattr("model_client_config")
            .ok()
            .filter(|v| !v.is_none())
            .map(|v| v.unbind()),
    )?);
    let key =
        crate::model_bridge::register_transient_handler(handler, &client.client_id).map_err(err)?;
    let _guard = crate::model_bridge::TransientHandlerGuard::new(key.clone());
    client.client_provider = crate::model_bridge::CUSTOM_PROVIDER.to_string();
    client.client_id = key;
    ArcModelForwardClient::python_model(client, req_cfg_opt)
}

#[pymethods]
impl PyModel {
    /// `Model(model_client_config, model_config=None)` — 接受配置对象 / dict / JSON 文本。
    #[new]
    #[pyo3(signature = (model_client_config=None, model_config=None))]
    fn new(
        py: Python<'_>,
        model_client_config: Option<&Bound<'_, PyAny>>,
        model_config: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let client = match model_client_config {
            Some(obj) if !obj.is_none() => client_config_of(py, obj)?,
            _ => return Err(PyValueError::new_err("model_client_config is required")),
        };
        let request = match model_config {
            Some(obj) if !obj.is_none() => Some(request_config_of(py, obj)?),
            _ => None,
        };
        Self::build(py, client, request)
    }

    /// 命中自定义注册客户端时惰性解析并返回绑定的 Python 客户端实例（与 core 派发共享同一对象）；内置 Rust provider 返回 `None`。
    #[getter]
    fn client(&self, _py: Python<'_>) -> PyResult<Option<PyObject>> {
        match self.custom_handler.as_ref() {
            Some(handler) => Ok(Some(handler.instance()?)),
            None => Ok(None),
        }
    }

    #[staticmethod]
    #[pyo3(signature = (client_config_json, model_config_json=None))]
    fn from_config(
        py: Python<'_>,
        client_config_json: &str,
        model_config_json: Option<&str>,
    ) -> PyResult<Self> {
        let client_config: ModelClientConfig = serde_json::from_str(client_config_json)
            .map_err(|e| PyValueError::new_err(format!("client_config_json: {e}")))?;
        let model_config: Option<ModelRequestConfig> = match model_config_json {
            Some(text) if !text.trim().is_empty() => Some(request_config_from_wire(
                serde_json::from_str(text)
                    .map_err(|e| PyValueError::new_err(format!("model_config_json: {e}")))?,
            )?),
            _ => None,
        };
        Self::build(py, adapt_client_config(client_config)?, model_config)
    }

    /// `model.invoke(model_name, messages_json) -> assistant_message_json`（旧同步入口）。
    #[pyo3(signature = (model, messages_json))]
    fn invoke(&self, py: Python<'_>, model: &str, messages_json: &str) -> PyResult<String> {
        let messages = crate::context::messages_arg(
            py,
            "messages_json",
            &pyo3::types::PyString::new_bound(py, messages_json),
        )?;
        let inner = self.inner.clone();
        let message = block(
            py,
            MODEL_EXCEPTIONS.scope(Default::default(), async move {
                inner.invoke(model, &messages, None).await.map_err(err)
            }),
        )?;
        let mut wire = serde_json::to_value(message)
            .map_err(|e| PyValueError::new_err(format!("serialize message: {e}")))?;
        crate::model_bridge::restore_tool_ids(&mut wire);
        Ok(wire.to_string())
    }

    /// 按 openjiuwen `Model.invoke` 语义调用：messages / tools 为对象或 dict，
    /// `overrides` 只包含调用方**显式传入**的字段，`timeout` 为秒。
    ///
    /// 同步调用须在非事件循环线程上执行。异步门面通过 as_async 取得可取消的协程。
    #[pyo3(signature = (model, messages, tools=None, overrides=None, timeout=None, caller_loop=None, *, as_async=false))]
    fn invoke_messages(
        &self,
        py: Python<'_>,
        model: &str,
        messages: &Bound<'_, PyAny>,
        tools: Option<&Bound<'_, PyAny>>,
        overrides: Option<&Bound<'_, PyAny>>,
        timeout: Option<f64>,
        caller_loop: Option<PyObject>,
        as_async: bool,
    ) -> PyResult<PyObject> {
        let messages = crate::context::messages_arg(py, "messages", messages)?;
        let tools: Option<Vec<ToolInfo>> = tool_infos_arg(py, tools)?;
        let override_config = self.override_config(py, overrides)?;
        let inner = self.inner.clone();
        let model_name = model.to_string();
        let future = MODEL_EXCEPTIONS.scope(Default::default(), async move {
            let call = inner.invoke_with_config(
                &model_name,
                &messages,
                tools.as_deref(),
                override_config.as_ref(),
            );
            let message = match timeout {
                Some(seconds) => {
                    let duration = Duration::try_from_secs_f64(seconds.max(0.0))
                        .map_err(|_| PyValueError::new_err("invalid timeout"))?;
                    match tokio::time::timeout(duration, call).await {
                        Ok(result) => result,
                        Err(_) => Err(build_error(
                            StatusCode::ModelCallFailed,
                            format!("model invoke timed out after {seconds}s"),
                        )),
                    }
                }
                None => call.await,
            }
            .map_err(err)?;
            Python::with_gil(|py| {
                crate::model_bridge::message_to_py(py, serde_json::to_value(message))
            })
        });
        if as_async {
            return crate::bridge::into_coroutine(py, future);
        }
        block(py, crate::bridge::with_caller_loop(caller_loop, future))
    }

    /// 创建流式句柄。实际请求在首次拉取时启动。
    #[pyo3(signature = (model, messages, tools=None, overrides=None, caller_loop=None))]
    fn stream_messages(
        &self,
        py: Python<'_>,
        model: &str,
        messages: &Bound<'_, PyAny>,
        tools: Option<&Bound<'_, PyAny>>,
        overrides: Option<&Bound<'_, PyAny>>,
        caller_loop: Option<PyObject>,
    ) -> PyResult<PyModelStream> {
        let messages = crate::context::messages_arg(py, "messages", messages)?;
        let tools: Option<Vec<ToolInfo>> = tool_infos_arg(py, tools)?;
        let override_config = self.override_config(py, overrides)?;
        let stream = self.inner.stream_with_config(
            model,
            &messages,
            tools.as_deref(),
            override_config.as_ref(),
        );
        Ok(PyModelStream {
            inner: Arc::new(tokio::sync::Mutex::new(Some(ModelStreamSource {
                stream,
                exceptions: Default::default(),
            }))),
            closed: Arc::new(AtomicBool::new(false)),
            cancel: Arc::new(tokio::sync::Notify::new()),
            caller_loop,
        })
    }

    /// build-time 请求配置（诊断 / 测试用）。
    fn request_config(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, self.inner.request_config())
    }
}

impl PyModel {
    fn build(
        py: Python<'_>,
        client: ModelClientConfig,
        request: Option<ModelRequestConfig>,
    ) -> PyResult<Self> {
        let (model, custom_handler) = match registered_model(py, &client, request.as_ref())? {
            Some((model, handler)) => (model, Some(handler)),
            None => (build_model(client.clone(), request)?, None),
        };
        Ok(Self {
            inner: Arc::new(model),
            client_config: Some(client),
            custom_handler,
        })
    }

    fn forward(&self) -> Model {
        let config = self
            .client_config
            .clone()
            .unwrap_or_else(|| ModelClientConfig::new("OpenAI", "forwarded", "http://localhost"));
        ArcModelForwardClient {
            inner: Arc::clone(&self.inner),
            unpack_python_response: false,
        }
        .into_model(config)
    }

    /// 构造 per-call override 配置。
    ///
    /// core `merge_request_config` 会**无条件**采用 override 的 `temperature` /
    /// `top_p`，因此必须从 build-time 配置克隆出发，只覆写显式传入的字段。
    fn override_config(
        &self,
        py: Python<'_>,
        overrides: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Option<ModelRequestConfig>> {
        let Some(obj) = overrides.filter(|obj| !obj.is_none()) else {
            return Ok(None);
        };
        let explicit = crate::util::arg_value(py, "overrides", obj)?;
        let Some(explicit_map) = explicit.as_object() else {
            return Err(PyValueError::new_err("overrides must be an object"));
        };
        if explicit_map.is_empty() {
            return Ok(None);
        }
        let mut document = serde_json::to_value(self.inner.request_config())
            .map_err(|e| PyValueError::new_err(format!("request_config: {e}")))?;
        let target = document
            .as_object_mut()
            .ok_or_else(|| PyValueError::new_err("request_config is not an object"))?;
        for (key, value) in explicit_map {
            target.insert(key.clone(), value.clone());
        }
        request_config_from_wire(document).map(Some)
    }
}

// 生产任务可能先于下一次拉取失败。异常必须和流一起保留到消费或关闭。
struct ModelStreamSource {
    stream: Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>,
    exceptions: Arc<InvocationExceptions>,
}

impl ModelStreamSource {
    async fn next(&mut self) -> Option<PyResult<AssistantMessageChunk>> {
        MODEL_EXCEPTIONS
            .scope(Arc::clone(&self.exceptions), async {
                futures::StreamExt::next(&mut self.stream)
                    .await
                    .map(|item| item.map_err(err))
            })
            .await
    }
}

/// core `Model::stream_with_config` 的拉取式句柄。
#[pyclass(name = "ModelStream")]
pub struct PyModelStream {
    /// `None` 表示已 `close()`：内部流被取出并丢弃，触发 core `CallGuard::drop`
    /// → `CustomModelHandler::cancel(call_id)` → 后台任务 abort。
    inner: Arc<tokio::sync::Mutex<Option<ModelStreamSource>>>,
    /// `close()` 置位：已关闭时 `next_chunk` 不再拉流。
    closed: Arc<AtomicBool>,
    /// `close()` 的唤醒信号（`notify_one` 会保留一个 permit，不会丢失唤醒）。
    cancel: Arc<tokio::sync::Notify>,
    /// 拉取分片时绑定的 caller loop（自定义客户端协程要在调用方 loop 上跑）。
    caller_loop: Option<PyObject>,
}

#[pymethods]
impl PyModelStream {
    /// 取下一个分片；流结束返回 `None`。
    ///
    /// 同步调用须在非事件循环线程上执行。异步门面直接在 Tokio 上拉取。
    #[pyo3(signature = (*, as_async=false))]
    fn next_chunk(&self, py: Python<'_>, as_async: bool) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let closed = self.closed.clone();
        let cancel = self.cancel.clone();
        let pull = async move {
            let mut guard = inner.lock().await;
            // 先注册等待再判 `closed`，避免丢失 `close()` 的唤醒。
            let notified = cancel.notified();
            tokio::pin!(notified);
            if closed.load(Ordering::Acquire) {
                // 在工作线程内丢弃流 → core `CallGuard::drop` → `handler.cancel`。
                drop(guard.take());
                return None;
            }
            // 把流从 `Option` 里取出（`select!` 分支里还要 `guard.take()` / `drop`，
            // 与 `as_mut()` 的借用冲突）；**锁仍持有到本次 `next_chunk` 返回**，
            // 因此并发 `close()` 的 `try_lock()` 必然失败，只能走唤醒路径。
            let Some(mut stream) = guard.take() else {
                return None;
            };
            let outcome = tokio::select! {
                _ = &mut notified => None,
                item = stream.next() => item,
            };
            match outcome {
                Some(item) => {
                    if closed.load(Ordering::Acquire) {
                        // `close()` 可能恰好在本轮拉取期间发生、且错过了 `try_lock`：
                        // 此时不能把流放回 `inner`（否则要等 Python GC 才 drop，
                        // `CallGuard::drop` → `cancel` 也会被延后）。
                        drop(stream);
                        None
                    } else {
                        *guard = Some(stream);
                        Some(item)
                    }
                }
                None => {
                    // 被 `close()` 取消或流自然结束：都在工作线程内丢弃流，
                    // 绝不在 caller event loop 线程上做同步 drop。
                    drop(stream);
                    None
                }
            }
        };
        let future = async move {
            match pull.await {
                Some(Ok(chunk)) => Python::with_gil(|py| {
                    crate::model_bridge::message_to_py(py, serde_json::to_value(chunk))
                }),
                Some(Err(error)) => Err(error),
                None => Ok(Python::with_gil(|py| py.None())),
            }
        };
        if as_async {
            return crate::bridge::into_coroutine(py, future);
        }
        let caller_loop = self
            .caller_loop
            .as_ref()
            .map(|loop_obj| loop_obj.clone_ref(py));
        block(py, crate::bridge::with_caller_loop(caller_loop, future))
    }

    /// 关闭流（调用方提前中断 / 被取消时调用）。
    ///
    /// **绝不阻塞调用线程**：调用方通常就是 caller event loop 线程，而此时工作线程
    /// 可能正持锁等待下一个分片（自定义客户端协程还要靠这个 loop 推进），
    /// 同步等锁会与 `next_chunk` 形成 AB-BA 死锁。
    /// 这里只置标志 + `notify_one`；无在途 `next_chunk` 时用 `try_lock` 立即丢弃流，
    /// 有在途 `next_chunk` 时由其 `select!` 分支在工作线程内丢弃流。
    /// 丢弃流会触发 core `CallGuard::drop` → `CustomModelHandler::cancel(call_id)`，
    /// 绑定层据此 abort 后台 `drive_client` 任务并取消在途 Python future。
    fn close(&self, _py: Python<'_>) {
        self.closed.store(true, Ordering::Release);
        self.cancel.notify_one();
        if let Ok(mut guard) = self.inner.try_lock() {
            drop(guard.take());
        }
    }
}

impl PyModel {
    /// Wrap an already-built core model (used by the resource registry).
    pub(crate) fn from_arc(inner: Arc<Model>) -> Self {
        Self {
            inner,
            client_config: None,
            custom_handler: None,
        }
    }

    pub(crate) fn inner_arc(&self) -> Arc<Model> {
        self.inner.clone()
    }
}

/// Build a core model from a config document:
/// `{"client_config": {...}, "model_config": {...}}` (both optional shapes
/// accepted, `model_config` may be omitted).
pub(crate) fn model_from_value(py: Python<'_>, value: &serde_json::Value) -> PyResult<Arc<Model>> {
    let client = value
        .get("client_config")
        .or_else(|| value.get("clientConfig"))
        .ok_or_else(|| PyValueError::new_err("model: missing 'client_config'"))?;
    let client_config: ModelClientConfig = serde_json::from_value(client.clone())
        .map_err(|e| PyValueError::new_err(format!("client_config: {e}")))?;
    let model_config: Option<ModelRequestConfig> = value
        .get("model_config")
        .or_else(|| value.get("modelConfig"))
        .filter(|v| !v.is_null())
        .cloned()
        .map(request_config_from_wire)
        .transpose()?;
    Ok(PyModel::build(py, adapt_client_config(client_config)?, model_config)?.inner)
}

/// `OpenAIModelClient` — the OpenAI-compatible model client
/// (`openjiuwen_core::models::OpenAIModelClient`), built from the request
/// config and the client config exactly as the Python class is.
#[pyclass(name = "OpenAIModelClient")]
pub struct PyOpenAIModelClient {
    inner: Arc<OpenAIModelClient>,
}

#[pymethods]
impl PyOpenAIModelClient {
    #[new]
    fn new(
        py: Python<'_>,
        model_config: &Bound<'_, PyAny>,
        model_client_config: &Bound<'_, PyAny>,
    ) -> PyResult<Self> {
        let model_config = request_config_of(py, model_config)?;
        let client_config = client_config_of(py, model_client_config)?;
        let client = OpenAIModelClient::new(model_config, client_config)
            .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
        Ok(Self {
            inner: Arc::new(client),
        })
    }

    /// `BaseModelClient.get_client_name()`.
    #[getter]
    fn client_name(&self) -> &'static str {
        self.inner.get_client_name()
    }

    fn __repr__(&self) -> String {
        format!("OpenAIModelClient({:?})", self.inner.get_client_name())
    }
}

#[pyfunction]
#[pyo3(signature = (client_config_json, model_config_json=None))]
fn init_model(
    py: Python<'_>,
    client_config_json: &str,
    model_config_json: Option<&str>,
) -> PyResult<PyModel> {
    PyModel::from_config(py, client_config_json, model_config_json)
}

#[pyfunction]
#[pyo3(signature = (client_config_json, model_config_json=None))]
fn create_model_client(
    py: Python<'_>,
    client_config_json: &str,
    model_config_json: Option<&str>,
) -> PyResult<PyModel> {
    PyModel::from_config(py, client_config_json, model_config_json)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyModel>()?;
    m.add_class::<PyModelStream>()?;
    m.add_class::<PyOpenAIModelClient>()?;
    m.add_function(wrap_pyfunction!(init_model, m)?)?;
    m.add_function(wrap_pyfunction!(create_model_client, m)?)?;
    m.add_function(wrap_pyfunction!(normalize_provider, m)?)?;
    m.add_function(wrap_pyfunction!(is_openai_account_provider, m)?)?;
    m.add_function(wrap_pyfunction!(load_settings_json, m)?)?;
    m.add_function(wrap_pyfunction!(save_settings_json, m)?)?;
    Ok(())
}
