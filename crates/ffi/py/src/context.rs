//! Context-engine bindings: `ContextEngine`, `ModelContext`, `ContextWindow`
//! and `ContextProcessor`, plus the provider cache-usage helper.
//!
//! The Python core keys its context pool by `f"{session_id}_{context_id}"`,
//! while the Rust engine is keyed by a single session string. The FFI layer
//! reproduces the Python keying at the boundary: the composite key is what
//! crosses into the core as the "session", and the real `session_id` /
//! `context_id` are carried by the [`ContextHandle`] wrapper so callers see
//! the same identity they passed in.
//!
//! Live contexts are shared through `Arc<tokio::sync::Mutex<ModelContext>>`
//! because `add_messages`/`get_context_window` are `async` (processors may
//! call a model) and the guard is held across the `.await`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use openjiuwen_core::agents::ReActAgent;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use serde_json::{json, Value};
use tokio::sync::{MappedMutexGuard, MutexGuard};

use openjiuwen_core::context::{
    create_processor, offload_messages as core_offload_messages, ContextEngine,
    ContextEngineConfig, ContextProcessor, ContextWindow, ModelContext, OffloadType, ProcessResult,
    ProcessorSpec,
};
use openjiuwen_core::models::BaseMessage;
use openjiuwen_core::tools::ToolInfo;

use crate::util::{arg, block, err, to_py, value_to_py};

/// Serialize the optional `ContextEvent` of a `ProcessResult` (a macro because
/// `ContextEvent` is not on the `openjiuwen_core::context` facade and `serde`
/// is not a direct dependency here).
macro_rules! event_to_py {
    ($py:expr, $event:expr) => {
        match $event {
            Some(event) => Some(to_py!($py, &event)?),
            None => None,
        }
    };
}

// ---------------------------------------------------------------- helpers

/// Collapse a null/blank id onto its core default (mirrors the Python
/// `process_context_id` / `"default_session_id"` fallbacks).
fn normalize_id(value: Option<&str>, default: &str) -> String {
    match value.map(str::trim) {
        None | Some("") | Some("null") => default.to_string(),
        Some(other) => other.to_string(),
    }
}

/// Python pool key `{session_id}_{context_id}` (the core engine is keyed by a
/// single session string, so the composite key is what it sees).
fn context_key(session_id: &str, context_id: &str) -> String {
    format!("{session_id}_{context_id}")
}

/// Parse a `Vec<BaseMessage>` argument (JSON document or Python object).
///
/// 单条消息（带 `role` 的对象 / dict）自动包成列表，对齐 openjiuwen
/// `ModelContext.add_messages(message)` 的单条写法。
pub(crate) fn messages_arg(
    py: Python<'_>,
    what: &str,
    obj: &Bound<'_, PyAny>,
) -> PyResult<Vec<BaseMessage>> {
    let value = crate::util::arg_value(py, what, obj)?;
    let mut value = if value.is_object() && value.get("role").is_some() {
        Value::Array(vec![value])
    } else {
        value
    };
    if let Some(items) = value.as_array_mut() {
        for item in items {
            crate::model_bridge::pack_tool_ids(item);
        }
    }
    serde_json::from_value(value).map_err(|e| PyValueError::new_err(format!("{what}: {e}")))
}

fn messages_wire(messages: &[BaseMessage]) -> PyResult<Value> {
    let mut wire = serde_json::to_value(messages)
        .map_err(|e| PyValueError::new_err(format!("serialize messages: {e}")))?;
    if let Some(items) = wire.as_array_mut() {
        for item in items {
            crate::model_bridge::restore_tool_ids(item);
        }
    }
    Ok(wire)
}

/// Parse a `Vec<ToolInfo>` argument; `None`/`null` yields an empty list.
fn tools_arg(py: Python<'_>, obj: Option<&Bound<'_, PyAny>>) -> PyResult<Vec<ToolInfo>> {
    match obj.filter(|obj| !obj.is_none()) {
        Some(obj) => {
            let mut value = crate::util::arg_value(py, "tools", obj)?;
            crate::util::normalize_tool_info(&mut value);
            serde_json::from_value(value).map_err(|e| PyValueError::new_err(format!("tools: {e}")))
        }
        None => Ok(Vec::new()),
    }
}

/// Accept either a bound `ContextWindow` or a JSON-compatible document.
fn window_arg(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<ContextWindow> {
    if let Ok(window) = obj.extract::<PyRef<'_, PyContextWindow>>() {
        return Ok(window.inner.clone());
    }
    arg!(py, "context_window", obj)
}

/// Run `f` against the live context, blocking on the shared runtime.
fn with_context<T: Send>(
    py: Python<'_>,
    handle: &ContextHandle,
    f: impl FnOnce(&mut ModelContext) -> T + Send,
) -> PyResult<T> {
    block(py, async move {
        let mut guard = handle.lock().await?;
        Ok(f(&mut guard))
    })
}

// ---------------------------------------------------------------- context window

/// A snapshot of the messages + tools sent to the model (`ContextWindow`).
#[pyclass(name = "ContextWindow")]
#[derive(Clone)]
pub struct PyContextWindow {
    pub(crate) inner: ContextWindow,
}

#[pymethods]
impl PyContextWindow {
    #[new]
    #[pyo3(signature = (system_messages=None, context_messages=None, tools=None))]
    fn new(
        py: Python<'_>,
        system_messages: Option<&Bound<'_, PyAny>>,
        context_messages: Option<&Bound<'_, PyAny>>,
        tools: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let messages =
            |what: &str, value: Option<&Bound<'_, PyAny>>| -> PyResult<Vec<BaseMessage>> {
                match value.filter(|obj| !obj.is_none()) {
                    Some(obj) => messages_arg(py, what, obj),
                    None => Ok(Vec::new()),
                }
            };
        Ok(Self {
            inner: ContextWindow {
                system_messages: messages("system_messages", system_messages)?,
                context_messages: messages("context_messages", context_messages)?,
                tools: tools_arg(py, tools)?,
                statistic: Default::default(),
            },
        })
    }

    /// `get_messages()` — system messages followed by context messages.
    fn get_messages(&self, py: Python<'_>) -> PyResult<PyObject> {
        value_to_py(py, &messages_wire(&self.inner.get_messages())?)
    }

    /// `get_tools()` — the core accessor is named `get_tool_list`.
    fn get_tools(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, self.inner.get_tool_list())
    }

    #[getter]
    fn system_messages(&self, py: Python<'_>) -> PyResult<PyObject> {
        value_to_py(py, &messages_wire(&self.inner.system_messages)?)
    }

    #[getter]
    fn context_messages(&self, py: Python<'_>) -> PyResult<PyObject> {
        value_to_py(py, &messages_wire(&self.inner.context_messages)?)
    }

    #[getter(tools)]
    fn tools_field(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner.tools)
    }

    #[getter]
    fn statistic(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner.statistic)
    }

    fn to_dict(&self, py: Python<'_>) -> PyResult<PyObject> {
        let mut wire = serde_json::to_value(&self.inner)
            .map_err(|e| PyValueError::new_err(format!("serialize window: {e}")))?;
        for key in ["system_messages", "context_messages"] {
            if let Some(items) = wire[key].as_array_mut() {
                for item in items {
                    crate::model_bridge::restore_tool_ids(item);
                }
            }
        }
        value_to_py(py, &wire)
    }

    fn __repr__(&self) -> String {
        format!(
            "ContextWindow(system_messages={}, context_messages={}, tools={})",
            self.inner.system_messages.len(),
            self.inner.context_messages.len(),
            self.inner.tools.len()
        )
    }
}

// ---------------------------------------------------------------- model context

/// Shared handle to a live core `ModelContext` plus the Python-side identity
/// (`session_id` / `context_id`) that the core folds into its pool key.
#[derive(Clone)]
pub(crate) struct ContextHandle {
    source: ContextSource,
    pub(crate) session_id: String,
    pub(crate) context_id: String,
}

#[derive(Clone)]
enum ContextSource {
    Shared(Arc<tokio::sync::Mutex<ModelContext>>),
    Agent {
        owner: Arc<tokio::sync::Mutex<ReActAgent>>,
        lifetime: Weak<()>,
    },
}

impl ContextHandle {
    // 会话句柄每次都从所属 Agent 定位当前上下文，避免克隆后修改无法保存。
    // Agent 调用期间只允许使用回调提供的共享句柄，等待 Agent 锁会导致自锁。
    async fn lock(&self) -> PyResult<MappedMutexGuard<'_, ModelContext>> {
        match &self.source {
            ContextSource::Shared(context) => Ok(MutexGuard::map(context.lock().await, |ctx| ctx)),
            ContextSource::Agent { owner, lifetime } => {
                let agent = owner
                    .try_lock()
                    .map_err(|_| PyRuntimeError::new_err("ReActAgent is running"))?;
                // 必须先取得 Agent 锁再核对标记，防止验证和读取之间发生同名会话替换。
                MutexGuard::try_map(agent, |agent| {
                    lifetime.upgrade()?;
                    agent.session_context_mut(&self.session_id)
                })
                .map_err(|_| PyRuntimeError::new_err("session context has been cleared"))
            }
        }
    }
}

pub(crate) fn agent_model_context(
    owner: Arc<tokio::sync::Mutex<ReActAgent>>,
    session_id: String,
    lifetime: Weak<()>,
) -> PyModelContext {
    PyModelContext {
        handle: ContextHandle {
            source: ContextSource::Agent { owner, lifetime },
            session_id,
            context_id: "default_context_id".to_owned(),
        },
    }
}

/// 把 core 共享的 `Arc<tokio::sync::Mutex<ModelContext>>` 包装为 Python `openjiuwen_py.context.ModelContext`。
pub(crate) fn wrap_shared_model_context(
    py: Python<'_>,
    shared: Arc<tokio::sync::Mutex<ModelContext>>,
    session_id: String,
    context_id: String,
) -> PyResult<PyObject> {
    let rust_ctx = Py::new(
        py,
        PyModelContext {
            handle: ContextHandle {
                source: ContextSource::Shared(shared),
                session_id,
                context_id,
            },
        },
    )?;
    let context_mod = py.import_bound("openjiuwen_py.context")?;
    let wrapper = context_mod.getattr("ModelContext")?.call1((rust_ctx,))?;
    Ok(wrapper.unbind())
}

/// The return type of `ContextEngine.create_context` / `get_context`.
///
/// Two `ModelContext` objects for the same pool entry share state (they wrap
/// the same `Arc`), matching the Python identity semantics.
#[pyclass(name = "ModelContext")]
pub struct PyModelContext {
    pub(crate) handle: ContextHandle,
}

#[pymethods]
impl PyModelContext {
    #[getter]
    fn session_id(&self) -> String {
        self.handle.session_id.clone()
    }

    #[getter]
    fn context_id(&self) -> String {
        self.handle.context_id.clone()
    }

    /// Number of messages currently held (`len(context)`).
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        with_context(py, &self.handle, |context| context.get_messages().len())
    }

    /// `get_messages()` — all context messages in order.
    fn get_messages(&self, py: Python<'_>) -> PyResult<PyObject> {
        let messages = with_context(py, &self.handle, |context| context.get_messages().to_vec())?;
        value_to_py(py, &messages_wire(&messages)?)
    }

    /// `get_messages(size=None, with_history=True)` — optional tail slice.
    #[pyo3(signature = (size=None, with_history=true))]
    fn get_messages_with(
        &self,
        py: Python<'_>,
        size: Option<usize>,
        with_history: bool,
    ) -> PyResult<PyObject> {
        let messages = with_context(py, &self.handle, |context| {
            context.get_messages_with(size, with_history)
        })?;
        value_to_py(py, &messages_wire(&messages)?)
    }

    /// `set_messages(messages)` — replace the whole message list.
    fn set_messages(&self, py: Python<'_>, messages: &Bound<'_, PyAny>) -> PyResult<()> {
        let messages = messages_arg(py, "messages", messages)?;
        with_context(py, &self.handle, |context| context.set_messages(messages))?;
        Ok(())
    }

    /// `add_messages(messages)` — append (through the processor pipeline) and
    /// return the batch that was actually stored（同步入口）。
    fn add_messages(&self, py: Python<'_>, messages: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        let messages = messages_arg(py, "messages", messages)?;
        let handle = self.handle.clone();
        let added = block(py, async move {
            let mut context = handle.lock().await?;
            Ok::<_, PyErr>(context.add_messages(messages).await)
        })?;
        value_to_py(py, &messages_wire(&added)?)
    }

    /// 异步写入单条或多条消息，在调用方事件循环返回结果。
    fn add_messages_async(
        &self,
        py: Python<'_>,
        messages: &Bound<'_, PyAny>,
    ) -> PyResult<PyObject> {
        let messages = messages_arg(py, "messages", messages)?;
        let handle = self.handle.clone();
        crate::bridge::into_coroutine(py, async move {
            let added = handle.lock().await?.add_messages(messages).await;
            Python::with_gil(|py| value_to_py(py, &messages_wire(&added)?))
        })
    }

    /// `clear_messages()` — drop the current message list.
    fn clear_messages(&self, py: Python<'_>) -> PyResult<()> {
        with_context(py, &self.handle, |context| context.clear_messages())
    }

    fn get_tools(&self, py: Python<'_>) -> PyResult<PyObject> {
        let tools = with_context(py, &self.handle, |context| context.get_tools().to_vec())?;
        to_py!(py, &tools)
    }

    fn set_tools(&self, py: Python<'_>, tools: &Bound<'_, PyAny>) -> PyResult<()> {
        let tools = tools_arg(py, Some(tools))?;
        with_context(py, &self.handle, |context| context.set_tools(tools))?;
        Ok(())
    }

    /// `get_context_window(system_messages=None, tools=None, window_size=None,
    /// dialogue_round=None)` — build the model-bound window.
    #[pyo3(signature = (system_messages=None, tools=None, window_size=None, dialogue_round=None))]
    fn get_context_window(
        &self,
        py: Python<'_>,
        system_messages: Option<&Bound<'_, PyAny>>,
        tools: Option<&Bound<'_, PyAny>>,
        window_size: Option<u32>,
        dialogue_round: Option<u32>,
    ) -> PyResult<PyContextWindow> {
        // The core asserts > 0 (it panics); report it as an argument error.
        if window_size == Some(0) {
            return Err(PyValueError::new_err("window_size must be larger than 0"));
        }
        if dialogue_round == Some(0) {
            return Err(PyValueError::new_err(
                "dialogue_round must be larger than 0",
            ));
        }
        let system_messages = match system_messages.filter(|obj| !obj.is_none()) {
            Some(obj) => messages_arg(py, "system_messages", obj)?,
            None => Vec::new(),
        };
        let tools = tools_arg(py, tools)?;
        let handle = self.handle.clone();
        let window = block(py, async move {
            let mut context = handle.lock().await?;
            Ok::<_, PyErr>(
                context
                    .get_context_window(
                        system_messages,
                        tools,
                        window_size,
                        dialogue_round,
                        &mut HashMap::new(),
                    )
                    .await,
            )
        })?;
        Ok(PyContextWindow { inner: window })
    }

    /// JSON-friendly snapshot of the context identity, messages and tools.
    fn to_dict(&self, py: Python<'_>) -> PyResult<PyObject> {
        let (messages, tools) = with_context(py, &self.handle, |context| {
            (
                context.get_messages().to_vec(),
                context.get_tools().to_vec(),
            )
        })?;
        let value = json!({
            "session_id": self.handle.session_id,
            "context_id": self.handle.context_id,
            "messages": messages_wire(&messages)?,
            "tools": serde_json::to_value(tools).unwrap_or(Value::Null),
        });
        value_to_py(py, &value)
    }

    fn __repr__(&self) -> String {
        format!(
            "ModelContext(session_id={:?}, context_id={:?})",
            self.handle.session_id, self.handle.context_id
        )
    }
}

// ---------------------------------------------------------------- context engine

/// `ContextEngine` — per-session `ModelContext` pool + processor specs.
#[pyclass(name = "ContextEngine")]
pub struct PyContextEngine {
    engine: Mutex<ContextEngine>,
    /// Live contexts by pool key (`{session_id}_{context_id}`); the engine's
    /// own pool is only consulted when a key is first created.
    contexts: Mutex<HashMap<String, ContextHandle>>,
}

impl PyContextEngine {
    fn handle_for(&self, session_id: &str, context_id: &str) -> Option<ContextHandle> {
        let key = context_key(session_id, context_id);
        self.contexts.lock().unwrap().get(&key).cloned()
    }
}

#[pymethods]
impl PyContextEngine {
    /// `ContextEngine(config=None)` — `config` is a dict / JSON document or a
    /// `ContextEngineConfig`; omitted means the core defaults.
    #[new]
    #[pyo3(signature = (config=None))]
    fn new(py: Python<'_>, config: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let config = match config.filter(|obj| !obj.is_none()) {
            Some(obj) => arg!(py, "config", obj)?,
            None => ContextEngineConfig::default(),
        };
        Ok(Self {
            engine: Mutex::new(ContextEngine::new(config)),
            contexts: Mutex::new(HashMap::new()),
        })
    }

    /// `create_context(context_id="default_context_id", session_id=None, *,
    /// processors=None, history_messages=None)` — create or reuse a context.
    ///
    /// `processors` is a list of `{"processor_type": ..., "config": ...}`
    /// documents (or `[type, config]` pairs). The Rust engine holds processor
    /// specs engine-wide, so a supplied list applies to every context created
    /// afterwards (mirrors the Java `createContext(..., specs)` behavior).
    #[pyo3(signature = (context_id="default_context_id", session_id=None, *, processors=None, history_messages=None))]
    fn create_context(
        &self,
        py: Python<'_>,
        context_id: &str,
        session_id: Option<&str>,
        processors: Option<&Bound<'_, PyAny>>,
        history_messages: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyModelContext> {
        let session_id = normalize_id(session_id, "default_session_id");
        let context_id = normalize_id(Some(context_id), "default_context_id");
        if let Some(handle) = self.handle_for(&session_id, &context_id) {
            return Ok(PyModelContext { handle });
        }

        let specs: Option<Vec<ProcessorSpec>> = match processors.filter(|obj| !obj.is_none()) {
            Some(obj) => Some(processor_specs_arg(py, obj)?),
            None => None,
        };
        let history = match history_messages.filter(|obj| !obj.is_none()) {
            Some(obj) => messages_arg(py, "history_messages", obj)?,
            None => Vec::new(),
        };

        let key = context_key(&session_id, &context_id);
        let context = {
            let mut engine = self.engine.lock().unwrap();
            if let Some(specs) = specs {
                engine.set_processor_specs(specs);
            }
            engine.create_context(&key)
        };
        let mut context = context;
        context.set_context_id(context_id.clone());
        if !history.is_empty() {
            context.set_messages(history);
        }

        let handle = ContextHandle {
            source: ContextSource::Shared(Arc::new(tokio::sync::Mutex::new(context))),
            session_id,
            context_id,
        };
        self.contexts.lock().unwrap().insert(key, handle.clone());
        Ok(PyModelContext { handle })
    }

    /// `get_context(context_id="default_context_id", session_id=None)` — the
    /// live context, or `None` when it was never created / was cleared.
    #[pyo3(signature = (context_id="default_context_id", session_id=None))]
    fn get_context(&self, context_id: &str, session_id: Option<&str>) -> Option<PyModelContext> {
        let session_id = normalize_id(session_id, "default_session_id");
        let context_id = normalize_id(Some(context_id), "default_context_id");
        self.handle_for(&session_id, &context_id)
            .map(|handle| PyModelContext { handle })
    }

    /// `clear_context(context_id=None, session_id=None)` — drop one context,
    /// every context of a session, or every context (Python semantics).
    #[pyo3(signature = (context_id=None, session_id=None))]
    fn clear_context(&self, context_id: Option<&str>, session_id: Option<&str>) {
        let session_id = session_id
            .map(str::trim)
            .filter(|id| !id.is_empty() && *id != "null");
        let context_id = context_id
            .map(str::trim)
            .filter(|id| !id.is_empty() && *id != "null");

        let mut handles = self.contexts.lock().unwrap();
        let mut engine = self.engine.lock().unwrap();
        let doomed: Vec<String> = match (session_id, context_id) {
            (None, _) => handles.keys().cloned().collect(),
            (Some(sid), None) => handles
                .iter()
                .filter(|(_, handle)| handle.session_id == sid)
                .map(|(key, _)| key.clone())
                .collect(),
            (Some(sid), Some(cid)) => vec![context_key(sid, cid)],
        };
        for key in doomed {
            handles.remove(&key);
            engine.clear_context(&key);
        }
    }

    fn __repr__(&self) -> String {
        format!(
            "ContextEngine(contexts={})",
            self.contexts.lock().unwrap().len()
        )
    }
}

/// Parse `processors` into specs: `{"processor_type", "config"}` documents or
/// `[processor_type, config]` pairs.
fn processor_specs_arg(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Vec<ProcessorSpec>> {
    let value: Value = crate::util::arg_value(py, "processors", obj)?;
    let items = value
        .as_array()
        .ok_or_else(|| PyValueError::new_err("processors: expected a list"))?;
    let mut specs = Vec::with_capacity(items.len());
    for item in items {
        let spec = match item {
            Value::Array(pair) if pair.len() == 2 => {
                let processor_type = pair[0].as_str().ok_or_else(|| {
                    PyValueError::new_err("processors: pair entry must start with a type name")
                })?;
                ProcessorSpec::new(processor_type, pair[1].clone())
            }
            other => serde_json::from_value(other.clone())
                .map_err(|e| PyValueError::new_err(format!("processors: {e}")))?,
        };
        specs.push(spec);
    }
    Ok(specs)
}

// ---------------------------------------------------------------- context processor

/// A registered `ContextProcessor` instance (built from the processor
/// registry) whose lifecycle hooks can be driven directly.
#[pyclass(name = "ContextProcessor")]
pub struct PyContextProcessor {
    inner: Arc<tokio::sync::Mutex<Box<dyn ContextProcessor + Send>>>,
}

#[pymethods]
impl PyContextProcessor {
    /// `ContextProcessor(processor_type, config=None)` — resolve the type
    /// through the core processor registry (built-ins are registered by
    /// `ContextEngine`), raising `ValueError` for an unknown type.
    #[new]
    #[pyo3(signature = (processor_type, config=None))]
    fn new(
        py: Python<'_>,
        processor_type: &str,
        config: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let config = match config.filter(|obj| !obj.is_none()) {
            Some(obj) => crate::util::arg_value(py, "config", obj)?,
            None => Value::Null,
        };
        let spec = ProcessorSpec::new(processor_type, config);
        // `ContextEngine::new` installs the built-in factories; make sure they
        // exist even when the caller never built an engine.
        let _ = ContextEngine::new(ContextEngineConfig::default());
        let processor = create_processor(&spec).map_err(err)?;
        Ok(Self {
            inner: Arc::new(tokio::sync::Mutex::new(processor)),
        })
    }

    /// Registered processor type string.
    fn processor_type(&self, py: Python<'_>) -> String {
        let inner = self.inner.clone();
        block(py, async move {
            inner.lock().await.processor_type().to_string()
        })
    }

    /// Whether the processor wants to intervene before messages are added.
    fn trigger_add_messages(
        &self,
        py: Python<'_>,
        context: &Bound<'_, PyAny>,
        messages: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        let messages = messages_arg(py, "messages", messages)?;
        let handle = context_handle_arg(context)?;
        let processor = self.inner.clone();
        block(py, async move {
            let mut processor = processor.lock().await;
            let context = handle.lock().await?;
            Ok(processor.trigger_add_messages(&*context, &messages))
        })
    }

    /// Transform/filter an incoming message batch: `(event, messages)`.
    fn on_add_messages(
        &self,
        py: Python<'_>,
        context: &Bound<'_, PyAny>,
        messages: &Bound<'_, PyAny>,
    ) -> PyResult<(Option<PyObject>, PyObject)> {
        let messages = messages_arg(py, "messages", messages)?;
        let handle = context_handle_arg(context)?;
        let processor = self.inner.clone();
        let original = messages.clone();
        let result = block(py, async move {
            let mut processor = processor.lock().await;
            let mut context = handle.lock().await?;
            Ok::<_, PyErr>(processor.on_add_messages(&mut *context, messages).await)
        })?;
        let ProcessResult {
            event,
            messages: batch,
            ..
        } = result;
        let messages = batch.unwrap_or(original);
        Ok((
            event_to_py!(py, event),
            value_to_py(py, &messages_wire(&messages)?)?,
        ))
    }

    /// Whether the processor wants to intervene before a window is returned.
    fn trigger_get_context_window(
        &self,
        py: Python<'_>,
        context: &Bound<'_, PyAny>,
        context_window: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        let window = window_arg(py, context_window)?;
        let handle = context_handle_arg(context)?;
        let processor = self.inner.clone();
        block(py, async move {
            let mut processor = processor.lock().await;
            let context = handle.lock().await?;
            Ok(processor.trigger_get_context_window(&*context, &window))
        })
    }

    /// Mutate an outgoing window: `(event, context_window)`.
    fn on_get_context_window(
        &self,
        py: Python<'_>,
        context: &Bound<'_, PyAny>,
        context_window: &Bound<'_, PyAny>,
    ) -> PyResult<(Option<PyObject>, PyContextWindow)> {
        let window = window_arg(py, context_window)?;
        let handle = context_handle_arg(context)?;
        let processor = self.inner.clone();
        let original = window.clone();
        let result = block(py, async move {
            let mut processor = processor.lock().await;
            let mut context = handle.lock().await?;
            Ok::<_, PyErr>(processor.on_get_context_window(&mut *context, window).await)
        })?;
        let ProcessResult {
            event,
            context_window,
            ..
        } = result;
        let window = context_window.unwrap_or(original);
        Ok((event_to_py!(py, event), PyContextWindow { inner: window }))
    }

    /// `offload_messages(role, content, messages, context, offload_handle=None,
    /// offload_type="in_memory", path=None, extra_fields=None)` — the core
    /// offload helper (a free function in Rust); returns the replacement
    /// marker message, or `None` for an empty batch / unsupported context.
    #[staticmethod]
    #[pyo3(signature = (role, content, messages, context, offload_handle=None, offload_type="in_memory", path=None, extra_fields=None))]
    fn offload_messages(
        py: Python<'_>,
        role: &str,
        content: &str,
        messages: &Bound<'_, PyAny>,
        context: &Bound<'_, PyAny>,
        offload_handle: Option<&str>,
        offload_type: &str,
        path: Option<&str>,
        extra_fields: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Option<PyObject>> {
        let messages = messages_arg(py, "messages", messages)?;
        let offload = match offload_type.trim().to_ascii_lowercase().as_str() {
            "" | "in_memory" | "memory" => OffloadType::InMemory,
            "filesystem" | "file" => OffloadType::Filesystem {
                path: path.map(str::to_string),
            },
            other => {
                return Err(PyValueError::new_err(format!(
                    "offload_type must be 'in_memory' or 'filesystem', got {other:?}"
                )))
            }
        };
        let extra: HashMap<String, Value> = match extra_fields.filter(|obj| !obj.is_none()) {
            Some(obj) => arg!(py, "extra_fields", obj)?,
            None => HashMap::new(),
        };
        let handle = context_handle_arg(context)?;
        let role = role.to_string();
        let content = content.to_string();
        let offload_handle = offload_handle.map(str::to_string);
        let message = block(py, async move {
            let mut context = handle.lock().await?;
            Ok::<_, PyErr>(core_offload_messages(
                &role,
                &content,
                &messages,
                &mut *context,
                offload_handle.as_deref(),
                &offload,
                &extra,
            ))
        })?;
        match message {
            Some(message) => Ok(Some(to_py!(py, &message)?)),
            None => Ok(None),
        }
    }

    fn __repr__(&self) -> String {
        "ContextProcessor".to_string()
    }
}

/// Extract the context handle behind a `ModelContext` argument.
///
/// 同时接受 Rust `PyModelContext` 与 Python 包装层
/// （`openjiuwen_py.context.ModelContext`，通过 `_inner` 暴露底层对象）。
fn context_handle_arg(context: &Bound<'_, PyAny>) -> PyResult<ContextHandle> {
    if let Ok(context) = context.extract::<PyRef<'_, PyModelContext>>() {
        return Ok(context.handle.clone());
    }
    if let Ok(inner) = context.getattr("_inner") {
        if let Ok(context) = inner.extract::<PyRef<'_, PyModelContext>>() {
            return Ok(context.handle.clone());
        }
    }
    Err(PyValueError::new_err("context must be a ModelContext"))
}

// ---------------------------------------------------------------- usage helper

/// `request_usage_from_metadata(usage)` — provider cache-usage fields.
#[pyfunction]
fn request_usage_from_metadata(metadata_json: &str) -> PyResult<String> {
    let usage: Value = if metadata_json.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(metadata_json)
            .map_err(|e| PyValueError::new_err(format!("metadata_json: {e}")))?
    };
    let number = |key: &str| usage.get(key).and_then(Value::as_i64);
    let input_tokens = number("input_tokens");
    let cache_read_tokens = number("cache_read_tokens")
        .or_else(|| number("cache_tokens").filter(|tokens| *tokens != 0));
    let cache_miss_tokens = number("cache_miss_tokens");
    let cache_write_tokens = number("cache_write_tokens");
    Ok(json!({
        "input_tokens": input_tokens,
        "cache_read_tokens": cache_read_tokens,
        "cache_miss_tokens": cache_miss_tokens,
        "cache_write_tokens": cache_write_tokens,
    })
    .to_string())
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(request_usage_from_metadata, m)?)?;
    m.add_class::<PyContextEngine>()?;
    m.add_class::<PyModelContext>()?;
    m.add_class::<PyContextWindow>()?;
    m.add_class::<PyContextProcessor>()?;
    Ok(())
}
