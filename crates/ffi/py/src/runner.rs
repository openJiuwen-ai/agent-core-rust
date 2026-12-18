//! Runner bindings: remote-client helpers, `Runner`, `ResourceMgr`, and the
//! tool / agent / prompt handles those registries take.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use serde_json::{json, Value};

use openjiuwen_core::agents::{AgentCard, BaseAgent, ReActAgent, ReActConfig};
use openjiuwen_core::common::exception::{build_error, StatusCode};
use openjiuwen_core::common::result::Result as RResult;
use openjiuwen_core::common::runner_config::RunnerConfig;
use openjiuwen_core::common::TagMatchStrategy;
use openjiuwen_core::models::{
    BaseMessage, MessagesPromptTemplate, Model, PromptTemplate as SimplePromptTemplate,
};
use openjiuwen_core::remote_agent_access::remoteclient::{
    ProtocolEnum, RemoteClient, RemoteClientConfig, RemoteClientFactory,
};
use openjiuwen_core::runner::{AgentRef, CallbackFramework, ResourceMgr, Runner};
use openjiuwen_core::session::create_agent_session;
use openjiuwen_core::sys_operation::SysOperationCard;
use openjiuwen_core::tools::{LocalFunction, Tool, ToolCard, ToolInfo};

use crate::model::PyModel;
use crate::util::{arg, arg_value, block, err, tag_strategy, to_py, value_to_py};

// ---------------------------------------------------------------- remote client
fn clients() -> &'static Mutex<HashMap<String, Arc<dyn RemoteClient>>> {
    static CLIENTS: OnceLock<Mutex<HashMap<String, Arc<dyn RemoteClient>>>> = OnceLock::new();
    CLIENTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn registered_configs() -> &'static Mutex<HashMap<String, Value>> {
    static CONFIGS: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    CONFIGS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn protocol_of(protocol: &str) -> PyResult<ProtocolEnum> {
    ProtocolEnum::from_str(protocol)
        .ok_or_else(|| PyValueError::new_err(format!("unknown protocol: {protocol}")))
}

fn build_config(protocol: &str, config_json: &str) -> PyResult<RemoteClientConfig> {
    let mut value: Value = if config_json.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(config_json)
            .map_err(|e| PyValueError::new_err(format!("config_json: {e}")))?
    };
    // The protocol is set explicitly from the Python argument; drop the field
    // so a `"a2a"`/`"A2A"` spelling cannot fail serde decoding.
    if let Some(object) = value.as_object_mut() {
        object.remove("protocol");
    }
    let mut config: RemoteClientConfig = serde_json::from_value(value)
        .map_err(|e| PyValueError::new_err(format!("config_json: {e}")))?;
    config.protocol = protocol_of(protocol)?;
    Ok(config)
}

/// `register_remote_client(protocol, config_json)` — record a protocol config.
///
/// The Rust factory registers provider *types*; the Python-facing helper
/// registers the config used by `create_remote_client` when the caller does not
/// pass one explicitly.
#[pyfunction]
#[pyo3(signature = (protocol, config_json = ""))]
fn register_remote_client(protocol: &str, config_json: &str) -> PyResult<()> {
    protocol_of(protocol)?;
    let value: Value = if config_json.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(config_json)
            .map_err(|e| PyValueError::new_err(format!("config_json: {e}")))?
    };
    registered_configs()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .insert(protocol.to_lowercase(), value);
    Ok(())
}

/// `create_remote_client(protocol, config_json) -> handle`.
#[pyfunction]
#[pyo3(signature = (protocol, config_json = ""))]
fn create_remote_client(protocol: &str, config_json: &str) -> PyResult<String> {
    let stored = registered_configs()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .get(&protocol.to_lowercase())
        .cloned();
    let text = if !config_json.trim().is_empty() {
        config_json.to_string()
    } else {
        stored.map(|value| value.to_string()).unwrap_or_default()
    };
    let config = build_config(protocol, &text)?;
    let client = RemoteClientFactory::create(config)
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
    let handle = format!("rc_{}", uuid::Uuid::new_v4());
    clients()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .insert(handle.clone(), client);
    Ok(handle)
}

/// `remote_client_invoke(handle, inputs_json, timeout=60.0)`.
#[pyfunction]
#[pyo3(signature = (handle, inputs_json, timeout = 60.0))]
fn remote_client_invoke(
    py: Python<'_>,
    handle: &str,
    inputs_json: &str,
    timeout: f64,
) -> PyResult<String> {
    let client = clients()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .get(handle)
        .cloned()
        .ok_or_else(|| PyValueError::new_err(format!("unknown remote client handle: {handle}")))?;
    let inputs: HashMap<String, Value> = serde_json::from_str(inputs_json)
        .map_err(|e| PyValueError::new_err(format!("inputs_json: {e}")))?;
    let result = block(py, client.invoke(inputs, timeout))
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))?;
    serde_json::to_string(&result)
        .map_err(|e| PyValueError::new_err(format!("serialize result: {e}")))
}

/// `remote_client_start(handle)`.
#[pyfunction]
fn remote_client_start(py: Python<'_>, handle: &str) -> PyResult<()> {
    let client = clients()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .get(handle)
        .cloned()
        .ok_or_else(|| PyValueError::new_err(format!("unknown remote client handle: {handle}")))?;
    block(py, client.start())
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))
}

/// `remote_client_stop(handle)`.
#[pyfunction]
fn remote_client_stop(py: Python<'_>, handle: &str) -> PyResult<()> {
    let client = clients()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("registry lock: {e}")))?
        .remove(handle)
        .ok_or_else(|| PyValueError::new_err(format!("unknown remote client handle: {handle}")))?;
    block(py, client.stop())
        .map_err(|e| PyRuntimeError::new_err(format!("{e}")))
}

// ---------------------------------------------------------------- tool card

/// `ToolCard` metadata (`id`, `name`, `description`, input params, timeout).
#[pyclass(name = "ToolCard")]
#[derive(Clone)]
pub struct PyToolCard {
    pub(crate) inner: ToolCard,
}

#[pymethods]
impl PyToolCard {
    #[new]
    #[pyo3(signature = (id, name=None, description=None, input_params=None, properties=None, timeout_ms=None))]
    fn new(
        py: Python<'_>,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
        input_params: Option<&Bound<'_, PyAny>>,
        properties: Option<&Bound<'_, PyAny>>,
        timeout_ms: Option<u64>,
    ) -> PyResult<Self> {
        let mut card = ToolCard::new(id, name.unwrap_or(id), description.unwrap_or_default());
        if let Some(params) = input_params.filter(|obj| !obj.is_none()) {
            card.input_params = arg_value(py, "input_params", params)?;
        }
        if let Some(props) = properties.filter(|obj| !obj.is_none()) {
            card.properties = arg_value(py, "properties", props)?;
        }
        card.timeout_ms = timeout_ms;
        Ok(Self { inner: card })
    }

    /// Build from a dict / JSON document.
    #[staticmethod]
    fn from_dict(py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            inner: arg!(py, "tool_card", value)?,
        })
    }

    fn to_dict(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner)
    }

    #[getter]
    fn id(&self) -> String {
        self.inner.id().to_string()
    }

    #[getter]
    fn name(&self) -> String {
        self.inner.name().to_string()
    }

    #[getter]
    fn description(&self) -> String {
        self.inner.description().to_string()
    }

    #[getter]
    fn input_params(&self, py: Python<'_>) -> PyResult<PyObject> {
        value_to_py(py, &self.inner.input_params)
    }

    #[getter]
    fn timeout_ms(&self) -> Option<u64> {
        self.inner.timeout_ms
    }

    fn tool_info(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner.tool_info())
    }

    fn __repr__(&self) -> String {
        format!("ToolCard(id={:?}, name={:?})", self.inner.id(), self.inner.name())
    }
}

fn tool_card_of(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<ToolCard> {
    match obj.extract::<PyRef<PyToolCard>>() {
        Ok(card) => Ok(card.inner.clone()),
        Err(_) => arg!(py, "card", obj),
    }
}

/// Wrap a Python callable as a `LocalFunction` handler.
fn callable_handler(func: PyObject) -> impl Fn(Value) -> Result<Value, openjiuwen_core::common::exception::BaseError>
       + Send
       + Sync
       + 'static {
    move |inputs: Value| {
        Python::with_gil(|py| {
            let argument = value_to_py(py, &inputs)?;
            let result = func.bind(py).call1((argument,))?;
            if result.hasattr("__await__")? {
                return Err(PyValueError::new_err(
                    "async callables are not supported as tool handlers; wrap a sync function",
                ));
            }
            crate::util::py_to_value(py, &result)
        })
        .map_err(|e| build_error(StatusCode::ToolExecutionError, e.to_string()))
    }
}

// ---------------------------------------------------------------- tool

/// `Tool` - either a core tool (`LocalFunction`, MCP tool) or a Python
/// callable wrapped with a [`PyToolCard`].
#[pyclass(name = "Tool")]
pub struct PyTool {
    pub(crate) inner: Arc<dyn Tool>,
}

#[pymethods]
impl PyTool {
    /// `Tool(card, func)` - wrap a Python callable; `card` is a `ToolCard` or
    /// a dict with `id` / `name` / `description`.
    #[new]
    fn new(py: Python<'_>, card: &Bound<'_, PyAny>, func: &Bound<'_, PyAny>) -> PyResult<Self> {
        let card = tool_card_of(py, card)?;
        let handler = func.clone().unbind();
        Ok(Self {
            inner: Arc::new(LocalFunction::new(card, callable_handler(handler))),
        })
    }

    fn tool_info(&self, py: Python<'_>) -> PyResult<PyObject> {
        let info: ToolInfo = self.inner.card().tool_info();
        to_py!(py, &info)
    }

    fn get_card(&self) -> PyToolCard {
        PyToolCard {
            inner: self.inner.card().clone(),
        }
    }

    /// `Tool.card` — upstream declares it a property; like
    /// [`PyLocalFunction::card`] the FFI keeps it a callable (`get_card` is the
    /// older spelling and stays as an alias).
    fn card(&self) -> PyToolCard {
        PyToolCard {
            inner: self.inner.card().clone(),
        }
    }

    #[getter]
    fn name(&self) -> String {
        self.inner.card().name().to_string()
    }

    #[getter]
    fn id(&self) -> String {
        self.inner.card().id().to_string()
    }

    /// Run the tool on `inputs` (dict or JSON). Returns the handler output.
    fn invoke(&self, py: Python<'_>, inputs: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        let value = arg_value(py, "inputs", inputs)?;
        let tool = self.inner.clone();
        let output = block(py, async move { tool.invoke(value).await }).map_err(err)?;
        value_to_py(py, &output)
    }

    fn __repr__(&self) -> String {
        format!("Tool(name={:?})", self.inner.card().name())
    }
}

/// 把 Python 侧工具对象适配成 core `Tool`。
///
/// 支持三类对象：
/// - 旧版 Rust `Tool` / `LocalFunction`（`Tool(card, func)` 单参 handler 语义）；
/// - 纯 Python `Tool` 子类与 `LocalFunction`（`openjiuwen_py.tool`），注册时才构造
///   [`crate::tool_bridge::PyToolBridge`]。
fn tool_of(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Arc<dyn Tool>> {
    if let Ok(tool) = obj.extract::<PyRef<PyTool>>() {
        return Ok(tool.inner.clone());
    }
    if let Ok(local) = obj.extract::<PyRef<PyLocalFunction>>() {
        return Ok(local.inner.clone());
    }
    if obj.hasattr("card")? && obj.hasattr("invoke")? {
        return Ok(Arc::new(crate::tool_bridge::PyToolBridge::new(py, obj)?));
    }
    Err(PyValueError::new_err(
        "tool must be a Tool / LocalFunction (wrap plain callables with LocalFunction(card, func))",
    ))
}

// ---------------------------------------------------------------- local function

/// `LocalFunction` - the core function tool (JSON in / JSON out).
#[pyclass(name = "LocalFunction")]
pub struct PyLocalFunction {
    pub(crate) inner: Arc<LocalFunction>,
}

#[pymethods]
impl PyLocalFunction {
    #[new]
    fn new(py: Python<'_>, card: &Bound<'_, PyAny>, func: &Bound<'_, PyAny>) -> PyResult<Self> {
        let card = tool_card_of(py, card)?;
        let handler = func.clone().unbind();
        Ok(Self {
            inner: Arc::new(LocalFunction::new(card, callable_handler(handler))),
        })
    }

    fn card(&self) -> PyToolCard {
        PyToolCard {
            inner: self.inner.card().clone(),
        }
    }

    fn invoke(&self, py: Python<'_>, inputs: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        let value = arg_value(py, "inputs", inputs)?;
        let tool: Arc<dyn Tool> = self.inner.clone();
        let output = block(py, async move { tool.invoke(value).await }).map_err(err)?;
        value_to_py(py, &output)
    }

    /// Hand this function to `ResourceMgr.add_tool` / `Runner`.
    fn as_tool(&self) -> PyTool {
        PyTool {
            inner: self.inner.clone(),
        }
    }
}

// ---------------------------------------------------------------- prompt

/// `PromptTemplate` - the message-based template (`{{placeholder}}` rendering,
/// `to_messages` / `from_messages`).
#[pyclass(name = "PromptTemplate")]
pub struct PyPromptTemplate {
    pub(crate) inner: Arc<MessagesPromptTemplate>,
}

#[pymethods]
impl PyPromptTemplate {
    #[new]
    #[pyo3(signature = (content=None, *, name=None, messages=None))]
    fn new(
        content: Option<&str>,
        name: Option<&str>,
        messages: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let mut template = match messages {
            Some(obj) if !obj.is_none() => {
                let messages: Vec<BaseMessage> = crate::util::arg_value(
                    obj.py(),
                    "messages",
                    obj,
                )
                .and_then(|value| {
                    serde_json::from_value(value)
                        .map_err(|e| PyValueError::new_err(format!("messages: {e}")))
                })?;
                MessagesPromptTemplate::from_messages(messages)
            }
            _ => MessagesPromptTemplate::new(content.unwrap_or_default()),
        };
        if let Some(name) = name {
            template = template.with_name(name);
        }
        Ok(Self {
            inner: Arc::new(template),
        })
    }

    #[staticmethod]
    fn from_messages(py: Python<'_>, messages: &Bound<'_, PyAny>) -> PyResult<Self> {
        let messages: Vec<BaseMessage> = match messages.extract::<String>() {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| PyValueError::new_err(format!("messages: {e}")))?,
            Err(_) => arg!(py, "messages", messages)?,
        };
        Ok(Self {
            inner: Arc::new(MessagesPromptTemplate::from_messages(messages)),
        })
    }

    #[getter]
    fn name(&self) -> String {
        self.inner.name.clone()
    }

    /// The template text (`None` for message-based templates without text).
    #[getter]
    fn content(&self) -> Option<String> {
        self.inner.text().map(str::to_string)
    }

    fn text(&self) -> Option<String> {
        self.inner.text().map(str::to_string)
    }

    fn to_messages(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner.to_messages())
    }

    /// `{{placeholder}}` interpolation; unknown keys are left untouched.
    fn format(&self, py: Python<'_>, values: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let values = match values {
            Some(obj) if !obj.is_none() => Some(arg_value(py, "values", obj)?),
            _ => None,
        };
        let template = self.inner.format(values.as_ref()).map_err(err)?;
        Ok(Self {
            inner: Arc::new(template),
        })
    }

    fn __str__(&self) -> String {
        self.inner.text().unwrap_or_default().to_string()
    }

    fn __repr__(&self) -> String {
        format!("PromptTemplate(name={:?})", self.inner.name)
    }
}

/// Convert a prompt argument into the content-only template the resource
/// registry stores.
fn prompt_of(obj: &Bound<'_, PyAny>) -> PyResult<Arc<SimplePromptTemplate>> {
    let text = if let Ok(template) = obj.extract::<PyRef<PyPromptTemplate>>() {
        template.inner.text().map(str::to_string)
    } else {
        obj.extract::<String>().ok()
    };
    match text {
        Some(text) => Ok(Arc::new(SimplePromptTemplate::new(&text))),
        None => Err(PyValueError::new_err(
            "prompt must be text or a PromptTemplate with text content",
        )),
    }
}

// ---------------------------------------------------------------- agent

/// `ReActAgent` handle (card + optional `ReActConfig`).
#[pyclass(name = "ReActAgent")]
#[derive(Clone)]
pub struct PyReActAgent {
    pub(crate) card: AgentCard,
    pub(crate) config: Option<ReActConfig>,
}

#[pymethods]
impl PyReActAgent {
    /// `ReActAgent(card, config=None)`; `card` is an `AgentCard` dict / JSON
    /// and `config` a `ReActConfig` dict / JSON.
    #[new]
    #[pyo3(signature = (card, config=None))]
    fn new(py: Python<'_>, card: &Bound<'_, PyAny>, config: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let card: AgentCard = arg!(py, "card", card)?;
        let config = match config {
            Some(obj) if !obj.is_none() => Some(arg!(py, "config", obj)?),
            _ => None,
        };
        Ok(Self { card, config })
    }

    #[getter]
    fn card(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.card)
    }

    #[getter]
    fn agent_id(&self) -> String {
        self.card.id().to_string()
    }

    /// Build the core agent and run one turn.
    fn invoke(&self, py: Python<'_>, inputs: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        let value = arg_value(py, "inputs", inputs)?;
        let mut agent = build_agent(self.card.clone(), self.config.clone());
        let session = create_agent_session(None, Some(self.card.id()));
        let output = block(py, async move { agent.invoke(value, Some(session)).await }).map_err(err)?;
        value_to_py(py, &output)
    }
}

fn build_agent(card: AgentCard, config: Option<ReActConfig>) -> Box<dyn BaseAgent> {
    match config {
        Some(config) => Box::new(ReActAgent::with_config(card, config)),
        None => Box::new(ReActAgent::new(card)),
    }
}

// ---------------------------------------------------------------- resource manager

fn tag_list(py: Python<'_>, obj: Option<&Bound<'_, PyAny>>) -> PyResult<Vec<String>> {
    match obj {
        None => Ok(Vec::new()),
        Some(obj) if obj.is_none() => Ok(Vec::new()),
        Some(obj) => match obj.extract::<String>() {
            Ok(tag) => Ok(vec![tag]),
            Err(_) => {
                let _ = py;
                obj.extract()
            }
        },
    }
}

/// Card document with the mode spelled the Python way (`"local"` / `"sandbox"`).
fn sysop_card_doc(py: Python<'_>, card: &SysOperationCard) -> PyResult<PyObject> {
    let mut value = serde_json::to_value(card)
        .map_err(|e| PyValueError::new_err(format!("serialize card: {e}")))?;
    if let Some(Value::String(mode)) = value.get_mut("mode") {
        *mode = mode.to_lowercase();
    }
    value_to_py(py, &value)
}

fn sys_operation_card(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<SysOperationCard> {
    let mut value = arg_value(py, "card", obj)?;
    // Python spells the mode `"local"` / `"sandbox"`; the core enum is
    // `Local` / `Sandbox`.
    if let Some(map) = value.as_object_mut() {
        if let Some(Value::String(mode)) = map.get("mode") {
            let mut chars = mode.chars();
            if let Some(first) = chars.next() {
                let normalized = first.to_ascii_uppercase().to_string() + chars.as_str();
                map.insert("mode".into(), Value::String(normalized));
            }
        }
    }
    serde_json::from_value(value).map_err(|e| PyValueError::new_err(format!("card: {e}")))
}

/// `ResourceMgr` over the process-global `Runner` registry.
#[pyclass(name = "ResourceMgr")]
pub struct PyResourceMgr;

#[pymethods]
impl PyResourceMgr {
    /// 兼容旧版 Runner 以方法访问全局句柄的写法。
    fn __call__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    #[new]
    fn new() -> Self {
        Self
    }

    // ---- tools ---------------------------------------------------------
    #[pyo3(signature = (tool, tag=None, refresh=false))]
    fn add_tool(&self, py: Python<'_>, tool: &Bound<'_, PyAny>, tag: Option<&str>, refresh: bool) -> PyResult<()> {
        let tool = tool_of(py, tool)?;
        let tag = tag.map(str::to_string);
        let mgr = Runner::resource_mgr();
        block(py, async move {
            let mut mgr = mgr.write().await;
            match tag {
                Some(tag) => mgr.add_tool_with_tag(tool, &tag),
                None => mgr.add_tool(tool, refresh),
            }
        });
        Ok(())
    }

    #[pyo3(signature = (name, tag=None, strategy="all"))]
    fn get_tool(&self, py: Python<'_>, name: &str, tag: Option<&Bound<'_, PyAny>>, strategy: &str) -> PyResult<Option<PyTool>> {
        let tags = tag_list(py, tag)?;
        let strategy = tag_strategy(strategy)?;
        let name = name.to_string();
        let mgr = Runner::resource_mgr();
        let found = block(py, async move {
            let mgr = mgr.read().await;
            if tags.is_empty() {
                mgr.get_tool(&name)
            } else {
                mgr.get_tool_with_tag(&name, &tags, strategy)
            }
        });
        Ok(found.map(|tool| PyTool { inner: tool }))
    }

    #[pyo3(signature = (name, tag=None, strategy="all", skip_missing=false))]
    fn remove_tool(&self, py: Python<'_>, name: &str, tag: Option<&Bound<'_, PyAny>>, strategy: &str, skip_missing: bool) -> PyResult<bool> {
        let tags = tag_list(py, tag)?;
        let strategy = tag_strategy(strategy)?;
        let name = name.to_string();
        let mgr = Runner::resource_mgr();
        let removed = block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.remove_tool(&name, &tags, strategy, skip_missing)
        })
        .map_err(err)?;
        Ok(removed.is_some())
    }

    fn list_tools(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        let mgr = Runner::resource_mgr();
        Ok(block(py, async move {
            let mgr = mgr.read().await;
            mgr.list_tools().into_iter().map(str::to_string).collect()
        }))
    }

    #[pyo3(signature = (names=None))]
    fn get_tool_infos(&self, py: Python<'_>, names: Option<&Bound<'_, PyAny>>) -> PyResult<PyObject> {
        let names: Vec<String> = match names {
            Some(obj) if !obj.is_none() => match obj.extract::<String>() {
                Ok(name) => vec![name],
                Err(_) => obj.extract()?,
            },
            _ => Vec::new(),
        };
        let mgr = Runner::resource_mgr();
        let infos: Vec<ToolInfo> = block(py, async move {
            let mgr = mgr.read().await;
            let ids: Vec<String> = if names.is_empty() {
                mgr.list_tools().into_iter().map(str::to_string).collect()
            } else {
                names
            };
            ids.iter()
                .filter_map(|id| mgr.get_tool(id))
                .map(|tool| tool.card().tool_info())
                .collect()
        });
        to_py!(py, &infos)
    }

    // ---- models --------------------------------------------------------
    #[pyo3(signature = (id, model, tag=None))]
    fn add_model(&self, py: Python<'_>, id: &str, model: &Bound<'_, PyAny>, tag: Option<&str>) -> PyResult<()> {
        let model = model_of(py, model)?;
        let id = id.to_string();
        let tag = tag.unwrap_or("").to_string();
        let mgr = Runner::resource_mgr();
        block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.add_model(&id, model, &tag);
        });
        Ok(())
    }

    fn get_model(&self, py: Python<'_>, id: &str) -> PyResult<Option<PyModel>> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        let found = block(py, async move {
            let mgr = mgr.read().await;
            mgr.get_model(&id)
        });
        Ok(found.map(PyModel::from_arc))
    }

    #[pyo3(signature = (id, skip_missing=false))]
    fn remove_model(&self, py: Python<'_>, id: &str, skip_missing: bool) -> PyResult<bool> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        let removed = block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.remove_model(&id, &[], TagMatchStrategy::All, skip_missing)
        })
        .map_err(err)?;
        Ok(removed.is_some())
    }

    fn list_models(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        let mgr = Runner::resource_mgr();
        Ok(block(py, async move {
            let mgr = mgr.read().await;
            mgr.list_models().into_iter().map(str::to_string).collect()
        }))
    }

    // ---- prompts -------------------------------------------------------
    #[pyo3(signature = (id, prompt, tag=None))]
    fn add_prompt(&self, py: Python<'_>, id: &str, prompt: &Bound<'_, PyAny>, tag: Option<&str>) -> PyResult<()> {
        let template = prompt_of(prompt)?;
        let id = id.to_string();
        let tag = tag.unwrap_or("").to_string();
        let mgr = Runner::resource_mgr();
        block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.add_prompt(&id, template, &tag);
        });
        Ok(())
    }

    fn get_prompt(&self, py: Python<'_>, id: &str) -> PyResult<Option<PyPromptTemplate>> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        let found = block(py, async move {
            let mgr = mgr.read().await;
            mgr.get_prompt(&id)
        });
        Ok(found.map(|inner| PyPromptTemplate {
            inner: Arc::new(MessagesPromptTemplate::new(inner.content())),
        }))
    }

    #[pyo3(signature = (id, skip_missing=false))]
    fn remove_prompt(&self, py: Python<'_>, id: &str, skip_missing: bool) -> PyResult<bool> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        let removed = block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.remove_prompt(&id, &[], TagMatchStrategy::All, skip_missing)
        })
        .map_err(err)?;
        Ok(removed.is_some())
    }

    fn list_prompts(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        let mgr = Runner::resource_mgr();
        Ok(block(py, async move {
            let mgr = mgr.read().await;
            mgr.list_prompts().into_iter().map(str::to_string).collect()
        }))
    }

    // ---- agents --------------------------------------------------------
    #[pyo3(signature = (agent, tag=None))]
    fn add_agent(&self, py: Python<'_>, agent: &Bound<'_, PyAny>, tag: Option<&str>) -> PyResult<String> {
        let agent = agent_of(py, agent)?;
        let tag = tag.unwrap_or("").to_string();
        let card = agent.card.clone();
        let id = card.id().to_string();
        let factory = {
            let card = agent.card.clone();
            let config = agent.config.clone();
            Arc::new(move || build_agent(card.clone(), config.clone()))
        };
        let mgr = Runner::resource_mgr();
        block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.add_agent(card, factory, &tag);
        });
        Ok(id)
    }

    fn get_agent(&self, py: Python<'_>, id: &str) -> PyResult<Option<PyObject>> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        let found = block(py, async move {
            let mgr = mgr.read().await;
            mgr.get_agent_by_id(&id)
        });
        match found {
            Some(entry) => to_py!(py, &entry.card).map(Some),
            None => Ok(None),
        }
    }

    #[pyo3(signature = (id, skip_missing=false))]
    fn remove_agent(&self, py: Python<'_>, id: &str, skip_missing: bool) -> PyResult<bool> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        let removed = block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.remove_agent(&id, &[], TagMatchStrategy::All, skip_missing)
        })
        .map_err(err)?;
        Ok(removed.is_some())
    }

    fn list_agents(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        let mgr = Runner::resource_mgr();
        Ok(block(py, async move {
            let mgr = mgr.read().await;
            mgr.list_agents().into_iter().map(str::to_string).collect()
        }))
    }

    // ---- sys operations -------------------------------------------------
    #[pyo3(signature = (card, tag=None))]
    fn add_sys_operation(&self, py: Python<'_>, card: &Bound<'_, PyAny>, tag: Option<&str>) -> PyResult<String> {
        let card = sys_operation_card(py, card)?;
        let id = card.id.clone();
        let tag = tag.map(str::to_string);
        let mgr = Runner::resource_mgr();
        block(py, async move {
            let mut mgr = mgr.write().await;
            match tag {
                Some(tag) => mgr.add_sys_operation_with_tag(card, &tag),
                None => mgr.add_sys_operation(card),
            }
        });
        Ok(id)
    }

    fn get_sys_operation(&self, py: Python<'_>, id: &str) -> PyResult<Option<PyObject>> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        let found = block(py, async move {
            let mgr = mgr.read().await;
            mgr.get_sys_operation(&id)
        });
        match found {
            Some(runtime) => sysop_card_doc(py, &runtime.card).map(Some),
            None => Ok(None),
        }
    }

    #[pyo3(signature = (id, skip_missing=false))]
    fn remove_sys_operation(&self, py: Python<'_>, id: &str, skip_missing: bool) -> PyResult<bool> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        let removed = block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.remove_sys_operation(&id, &[], TagMatchStrategy::All, skip_missing)
        })
        .map_err(err)?;
        Ok(removed.is_some())
    }

    // ---- workflows (core registry is a stub: R-2/R-3) --------------------
    #[pyo3(signature = (workflow, tag=None))]
    fn add_workflow(&self, py: Python<'_>, workflow: &Bound<'_, PyAny>, tag: Option<&str>) -> PyResult<()> {
        let value: Value = arg_value(py, "workflow", workflow)?;
        let tag = tag.unwrap_or("").to_string();
        let mgr = Runner::resource_mgr();
        block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.add_workflow(&value, &tag)
        })
        .map_err(err)
    }

    fn get_workflow(&self, py: Python<'_>, id: &str) -> PyResult<()> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        block(py, async move {
            let mgr = mgr.read().await;
            mgr.get_workflow(&id, &[], TagMatchStrategy::All)
        })
        .map_err(err)
    }

    #[pyo3(signature = (id, skip_missing=false))]
    fn remove_workflow(&self, py: Python<'_>, id: &str, skip_missing: bool) -> PyResult<()> {
        let id = id.to_string();
        let mgr = Runner::resource_mgr();
        block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.remove_workflow(&id, &[], TagMatchStrategy::All, skip_missing)
        })
        .map_err(err)
    }

    // ---- MCP -----------------------------------------------------------
    /// Add MCP server(s): one `{"ok": bool, "value"|"error"}` doc per server.
    #[pyo3(signature = (config, tag="", expiry_time=None))]
    fn add_mcp_server(
        &self,
        py: Python<'_>,
        config: &Bound<'_, PyAny>,
        tag: &str,
        expiry_time: Option<f64>,
    ) -> PyResult<PyObject> {
        let config: openjiuwen_core::tools::McpServerConfig = arg!(py, "config", config)?;
        let tag = tag.to_string();
        let mgr = Runner::resource_mgr();
        let results = block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.add_mcp_server(config, &tag, expiry_time).await
        });
        let docs: Vec<Value> = results.iter().map(|r| string_result_doc(r)).collect();
        value_to_py(py, &Value::Array(docs))
    }

    /// Remove MCP server(s) by id / name.
    #[pyo3(signature = (server_id=None, server_name=None, tag=None, strategy="all", skip_missing=false))]
    fn remove_mcp_server(
        &self,
        py: Python<'_>,
        server_id: Option<&str>,
        server_name: Option<&str>,
        tag: Option<&Bound<'_, PyAny>>,
        strategy: &str,
        skip_missing: bool,
    ) -> PyResult<PyObject> {
        let tags = tag_list(py, tag)?;
        let strategy = tag_strategy(strategy)?;
        let server_id = server_id.map(str::to_string);
        let server_name = server_name.map(str::to_string);
        let mgr = Runner::resource_mgr();
        let results = block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.remove_mcp_server(
                server_id.as_deref(),
                server_name.as_deref(),
                &tags,
                strategy,
                skip_missing,
            )
            .await
        });
        let docs: Vec<Value> = results.iter().map(|r| string_result_doc(r)).collect();
        value_to_py(py, &Value::Array(docs))
    }

    /// Refresh MCP server tool lists (core stub returns an empty list,
    /// mirroring Java `ResourceMgr.refreshMcpServer`).
    #[pyo3(signature = (server_id=None, server_name=None, tag=None, strategy="all", ignore_exception=false, skip_missing=false))]
    fn refresh_mcp_server(
        &self,
        py: Python<'_>,
        server_id: Option<&str>,
        server_name: Option<&str>,
        tag: Option<&Bound<'_, PyAny>>,
        strategy: &str,
        ignore_exception: bool,
        skip_missing: bool,
    ) -> PyResult<PyObject> {
        let tags = tag_list(py, tag)?;
        let strategy = tag_strategy(strategy)?;
        let server_id = server_id.map(str::to_string);
        let server_name = server_name.map(str::to_string);
        let mgr = Runner::resource_mgr();
        let results = block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.refresh_mcp_server(
                server_id.as_deref(),
                server_name.as_deref(),
                &tags,
                strategy,
                ignore_exception,
                skip_missing,
            )
            .await
        });
        let docs: Vec<Value> = results.iter().map(|r| string_result_doc(r)).collect();
        value_to_py(py, &Value::Array(docs))
    }

    #[staticmethod]
    fn generate_mcp_tool_id(server_id: &str, server_name: &str, tool_name: &str) -> String {
        ResourceMgr::generate_mcp_tool_id(server_id, server_name, tool_name)
    }

    fn get_mcp_tool(&self, py: Python<'_>, tool_name: &str, server_id: &str) -> PyResult<Option<PyTool>> {
        let tool_name = tool_name.to_string();
        let server_id = server_id.to_string();
        let mgr = Runner::resource_mgr();
        let found = block(py, async move {
            let mgr = mgr.read().await;
            mgr.get_mcp_tool(&tool_name, &server_id)
        });
        Ok(found.map(|tool| PyTool { inner: tool }))
    }

    fn get_mcp_tool_infos(&self, py: Python<'_>, tool_names: &Bound<'_, PyAny>, server_id: &str) -> PyResult<PyObject> {
        let names: Vec<String> = match tool_names.extract::<String>() {
            Ok(name) => vec![name],
            Err(_) => tool_names.extract()?,
        };
        let server_id = server_id.to_string();
        let mgr = Runner::resource_mgr();
        let infos = block(py, async move {
            let mgr = mgr.read().await;
            mgr.get_mcp_tool_infos(&names, &server_id)
        });
        to_py!(py, &infos)
    }

    fn list_mcp_resources(&self, py: Python<'_>, server_id: &str) -> PyResult<PyObject> {
        let server_id = server_id.to_string();
        let mgr = Runner::resource_mgr();
        let resources = block(py, async move {
            let mgr = mgr.read().await;
            mgr.list_mcp_resources(&server_id).await
        })
        .map_err(err)?;
        to_py!(py, &resources)
    }

    fn read_mcp_resource(&self, py: Python<'_>, server_id: &str, uri: &str) -> PyResult<PyObject> {
        let server_id = server_id.to_string();
        let uri = uri.to_string();
        let mgr = Runner::resource_mgr();
        let resources = block(py, async move {
            let mgr = mgr.read().await;
            mgr.read_mcp_resource(&server_id, &uri).await
        })
        .map_err(err)?;
        to_py!(py, &resources)
    }

    fn list_mcp_servers(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        let mgr = Runner::resource_mgr();
        Ok(block(py, async move {
            let mgr = mgr.read().await;
            mgr.list_mcp_servers().into_iter().map(str::to_string).collect()
        }))
    }

    fn release(&self, py: Python<'_>) {
        let mgr = Runner::resource_mgr();
        block(py, async move {
            let mut mgr = mgr.write().await;
            mgr.release();
        });
    }
}

fn model_of(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Arc<Model>> {
    if let Ok(model) = obj.extract::<PyRef<PyModel>>() {
        return Ok(model.inner_arc());
    }
    // Python 包装层（`openjiuwen_py.model.Model`）通过 `_inner` 暴露底层对象，
    // 与 `context_handle_arg` 的解包方式保持一致。
    if let Ok(inner) = obj.getattr("_inner") {
        if let Ok(model) = inner.extract::<PyRef<PyModel>>() {
            return Ok(model.inner_arc());
        }
    }
    let value = arg_value(py, "model", obj)?;
    crate::model::model_from_value(py, &value)
}

fn agent_of(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<PyReActAgent> {
    if let Ok(agent) = obj.extract::<PyRef<PyReActAgent>>() {
        return Ok(agent.clone());
    }
    let card: AgentCard = arg!(py, "agent", obj)?;
    Ok(PyReActAgent { card, config: None })
}

fn string_result_doc(result: &Arc<dyn RResult<String>>) -> Value {
    match result.get_value() {
        Some(value) => json!({"ok": true, "value": value}),
        None => json!({
            "ok": false,
            "error": result.get_error().map(|e| e.to_map()),
        }),
    }
}

// ---------------------------------------------------------------- callback framework

/// `CallbackFramework` handle (process-global, `Runner.callback_framework()`).
#[pyclass(name = "CallbackFramework", dict)]
pub struct PyCallbackFramework {
    pub(crate) inner: Arc<CallbackFramework>,
}

fn py_callback(func: PyObject) -> Arc<dyn Fn(HashMap<String, Value>) -> Value + Send + Sync> {
    Arc::new(move |kwargs: HashMap<String, Value>| {
        Python::with_gil(|py| {
            let payload = match value_to_py(py, &json!(kwargs)) {
                Ok(value) => value,
                Err(_) => return Value::Null,
            };
            match func.bind(py).call1((payload,)) {
                Ok(result) => crate::util::py_to_value(py, &result).unwrap_or(Value::Null),
                Err(err) => json!({"error": err.to_string()}),
            }
        })
    })
}

#[pymethods]
impl PyCallbackFramework {
    /// 兼容旧版 Runner 以方法访问全局句柄的写法。
    fn __call__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn events(&self, py: Python<'_>) -> Vec<String> {
        let inner = self.inner.clone();
        block(py, async move { inner.events().await })
    }

    fn event_count(&self, py: Python<'_>) -> usize {
        let inner = self.inner.clone();
        block(py, async move { inner.event_count().await })
    }

    fn callback_count(&self, py: Python<'_>) -> usize {
        let inner = self.inner.clone();
        block(py, async move { inner.callback_count().await })
    }

    /// `register(event, callback, name="", priority=0)`.
    #[pyo3(signature = (event, callback, name="", priority=0))]
    fn register(
        &self,
        py: Python<'_>,
        event: &str,
        callback: PyObject,
        name: &str,
        priority: i32,
    ) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let event = event.to_string();
        let name = name.to_string();
        let cb = py_callback(callback);
        let info = block(py, async move {
            inner.register_simple(event, cb, priority, name).await
        });
        value_to_py(
            py,
            &json!({
                "priority": info.priority,
                "namespace": info.namespace,
                "enabled": info.enabled,
                "once": info.once,
                "tags": info.tags,
            }),
        )
    }

    fn unregister(&self, py: Python<'_>, event: &str, key: &str) {
        let inner = self.inner.clone();
        let event = event.to_string();
        let key = key.to_string();
        block(py, async move { inner.unregister(&event, &key).await });
    }

    fn unregister_event(&self, py: Python<'_>, event: &str) {
        let inner = self.inner.clone();
        let event = event.to_string();
        block(py, async move { inner.unregister_event(&event).await });
    }

    #[pyo3(signature = (namespace=None))]
    fn list_events(&self, py: Python<'_>, namespace: Option<&str>) -> Vec<String> {
        let inner = self.inner.clone();
        let namespace = namespace.map(str::to_string);
        block(py, async move {
            inner.list_events(namespace.as_deref()).await
        })
    }

    fn list_callbacks(&self, py: Python<'_>, event: &str) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let event = event.to_string();
        let list = block(py, async move { inner.list_callbacks(&event).await });
        value_to_py(py, &json!(list))
    }

    fn statistics(&self, py: Python<'_>) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let stats = block(py, async move { inner.statistics().await });
        value_to_py(py, &json!(stats))
    }

    /// 异步派发 JSON 事件，使用与同步 trigger_event 相同的 Core 注册表。
    #[pyo3(signature = (event, *args, **kwargs))]
    fn trigger(
        &self,
        py: Python<'_>,
        event: String,
        args: &Bound<'_, pyo3::types::PyTuple>,
        kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
    ) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let args = arg!(py, "args", args)?;
        let kwargs = match kwargs {
            Some(fields) => arg!(py, "kwargs", fields)?,
            None => HashMap::new(),
        };
        crate::bridge::into_coroutine(py, async move {
            let values = inner.trigger(&event, args, kwargs).await;
            Python::with_gil(|py| value_to_py(py, &json!(values)))
        })
    }

    fn trigger_event(&self, py: Python<'_>, event: &str) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let event = event.to_string();
        let values = block(py, async move { inner.trigger_event(&event).await });
        value_to_py(py, &json!(values))
    }
}

// ---------------------------------------------------------------- runner

/// `Runner` - process-global agent entry points.
#[pyclass(name = "Runner")]
pub struct PyRunner;

#[pymethods]
impl PyRunner {
    #[new]
    fn new() -> Self {
        Self
    }

    #[staticmethod]
    fn start() {
        Runner::start();
    }

    #[staticmethod]
    fn stop() {
        Runner::stop();
    }

    #[staticmethod]
    fn is_started() -> bool {
        Runner::is_started()
    }

    #[staticmethod]
    fn is_stopped() -> bool {
        Runner::is_stopped()
    }

    #[staticmethod]
    fn set_config(py: Python<'_>, config: &Bound<'_, PyAny>) -> PyResult<()> {
        let config: RunnerConfig = arg!(py, "config", config)?;
        let _ = py;
        Runner::set_config(config);
        Ok(())
    }

    #[staticmethod]
    fn get_config(py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &Runner::get_config())
    }

    #[classattr]
    fn resource_mgr() -> PyResourceMgr {
        PyResourceMgr
    }

    #[staticmethod]
    #[pyo3(signature = (workflow_id, workflow_version=None))]
    fn generate_workflow_key(workflow_id: &str, workflow_version: Option<&str>) -> String {
        Runner::generate_workflow_key(workflow_id, workflow_version)
    }

    /// Run a registered agent once (`Runner::run_agent`).
    ///
    /// `agent` is a registered id or a `ReActAgent` handle; the handle is
    /// rebuilt into a fresh instance from its card + config and handed over as
    /// `AgentRef::Instance`, which is what `AgentRef::Id` resolves to.
    #[staticmethod]
    #[pyo3(signature = (agent, inputs=None, session_id=None))]
    fn run_agent(
        py: Python<'_>,
        agent: &Bound<'_, PyAny>,
        inputs: Option<&Bound<'_, PyAny>>,
        session_id: Option<&str>,
    ) -> PyResult<PyObject> {
        let agent_ref = match agent.extract::<String>() {
            Ok(id) => AgentRef::Id(id),
            Err(_) => {
                let instance = agent_of(py, agent)?;
                AgentRef::Instance(build_agent(instance.card, instance.config))
            }
        };
        let inputs = match inputs {
            Some(obj) if !obj.is_none() => arg_value(py, "inputs", obj)?,
            _ => json!({}),
        };
        let session = session_id.map(|id| create_agent_session(Some(id), None));
        let outcome = block(py, async move { Runner::run_agent(agent_ref, inputs, session).await });
        match outcome.get_value() {
            Some(value) => value_to_py(py, value),
            None => match outcome.get_error() {
                Some(error) => Err(crate::common::base_error_to_py(error)),
                None => Err(PyValueError::new_err("run_agent returned no value and no error")),
            },
        }
    }

    /// Run a workflow (the core workflow engine is a ConfigError stub).
    #[staticmethod]
    #[pyo3(signature = (workflow=None, inputs=None, session_id=None))]
    fn run_workflow(
        py: Python<'_>,
        workflow: Option<&Bound<'_, PyAny>>,
        inputs: Option<&Bound<'_, PyAny>>,
        session_id: Option<&str>,
    ) -> PyResult<PyObject> {
        let workflow = match workflow {
            Some(obj) if !obj.is_none() => arg_value(py, "workflow", obj)?,
            _ => Value::Null,
        };
        let inputs = match inputs {
            Some(obj) if !obj.is_none() => arg_value(py, "inputs", obj)?,
            _ => json!({}),
        };
        let session_id = session_id.map(str::to_string);
        let output = block(py, async move {
            Runner::run_workflow(&workflow, &inputs, session_id.as_deref()).await
        })
        .map_err(err)?;
        value_to_py(py, &output)
    }

    #[classattr]
    fn callback_framework() -> PyCallbackFramework {
        PyCallbackFramework {
            inner: Runner::callback_framework(),
        }
    }

    #[staticmethod]
    fn release(py: Python<'_>, session_id: &str) {
        let session_id = session_id.to_string();
        block(py, async move { Runner::release(&session_id).await });
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(register_remote_client, m)?)?;
    m.add_function(wrap_pyfunction!(create_remote_client, m)?)?;
    m.add_function(wrap_pyfunction!(remote_client_invoke, m)?)?;
    m.add_function(wrap_pyfunction!(remote_client_start, m)?)?;
    m.add_function(wrap_pyfunction!(remote_client_stop, m)?)?;
    m.add_class::<PyToolCard>()?;
    m.add_class::<PyTool>()?;
    m.add_class::<PyLocalFunction>()?;
    m.add_class::<PyPromptTemplate>()?;
    m.add_class::<PyReActAgent>()?;
    m.add_class::<PyResourceMgr>()?;
    m.add_class::<PyCallbackFramework>()?;
    m.add_class::<PyRunner>()?;
    Ok(())
}
