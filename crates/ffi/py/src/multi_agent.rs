//! Multi-agent bindings (`openjiuwen.core.multi_agent`).
//!
//! Covers the "仅修改 FFI" rows of the 2026-12-09 alignment sheet for the
//! `multi_agent` module: `TeamRuntime`, `TeamSession` (the Python `Session` of
//! `multi_agent/__init__.py`), `TeamConfig`, `MessageEnvelope`,
//! `CommunicableAgent`, `BaseTeam`, `HandoffRequest`, `HandoffOrchestrator`,
//! `ContainerAgent`, `HandoffTeam`, `HierarchicalTeam` (`hierarchical_msgbus`
//! and `hierarchical_tools`), `P2PAbilityManager` and `SupervisorAgent`.
//!
//! Conventions (shared with the rest of this crate):
//!
//! - JSON-ish values cross the boundary as JSON documents or Python
//!   dictionaries ([`crate::util::arg_value`] accepts both).
//! - Methods the Python API declares `async` run to completion on the shared
//!   runtime ([`block`]); Python sees a synchronous call.
//! - `provider` arguments accept either a `ReActAgent` handle (crate
//!   [`crate::runner::PyReActAgent`]) or a provider handle string handed out by
//!   [`PySupervisorAgent::create`]. Python callables are not wrapped: the core
//!   factory signature returns a concrete `Box<dyn BaseAgent>`, which a Python
//!   object cannot satisfy.
//! - Teams whose `stream` consumes `Box<Self>` in core (`HandoffTeam`,
//!   `HierarchicalTeam` ×2, `ContainerAgent`) drain their frame stream into a
//!   list and leave the handle consumed; a later call on that handle reports a
//!   clear runtime error instead of pretending to work.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use futures::StreamExt;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use serde_json::{json, Map, Value};

use openjiuwen_core::agents::rail::AgentCallbackContext;
use openjiuwen_core::agents::{AbilityManager, AgentCard, BaseAgent, ReActAgent, ReActConfig};
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::models::{ModelClientConfig, ModelRequestConfig, ToolCall};
use openjiuwen_core::multi_agent::team_runtime::{
    CommunicableAgent, MessageEnvelope, RuntimeConfig, TeamRuntime,
};
use openjiuwen_core::multi_agent::teams::hierarchical_msgbus::P2PAbilityManager;
use openjiuwen_core::multi_agent::teams::hierarchical_tools::HierarchicalTeamConfig as ToolsTeamConfig;
use openjiuwen_core::multi_agent::teams::{
    ContainerAgent, CoordinatorLookup, HandoffConfig, HandoffOrchestrator, HandoffRequest,
    HandoffTeam, HandoffTeamConfig, HierarchicalMsgbusTeam, HierarchicalTeamConfig,
    HierarchicalToolsTeam, SupervisorAgent,
};
use openjiuwen_core::multi_agent::{AgentRef, BaseTeam, TeamCard, TeamConfig, TeamCore};
use openjiuwen_core::session::{SessionApi, TeamSession};

use crate::runner::PyReActAgent;
use crate::util::{arg, arg_value, block, err, to_py, value_to_py};

// ---------------------------------------------------------------- shared helpers

/// Agent factory as the core registry stores it: a zero-arg callable producing
/// a live agent. Spelled out because the core alias `AgentFactory` lives in a
/// crate-private module.
type ProviderFactory = Arc<dyn Fn() -> Box<dyn BaseAgent> + Send + Sync>;

/// Provider handles handed to Python (`SupervisorAgent.create`).
///
/// The core team/agent registration takes a `Fn() -> Box<dyn BaseAgent>`
/// factory; Rust closures cannot cross into Python, so a factory produced
/// inside the FFI is parked here and referenced by an opaque string that every
/// `add_agent` / `register_agent` accepts as its `provider` argument.
fn providers() -> &'static Mutex<HashMap<String, ProviderFactory>> {
    static PROVIDERS: OnceLock<Mutex<HashMap<String, ProviderFactory>>> = OnceLock::new();
    PROVIDERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn park_provider(
    factory: impl Fn() -> Box<dyn BaseAgent> + Send + Sync + 'static,
) -> PyResult<String> {
    let handle = format!("provider_{}", uuid::Uuid::new_v4());
    providers()
        .lock()
        .map_err(|e| PyRuntimeError::new_err(format!("provider registry lock: {e}")))?
        .insert(handle.clone(), Arc::new(factory));
    Ok(handle)
}

/// Turn a Python `provider` argument into the core agent factory.
///
/// Accepted shapes: a `ReActAgent` handle (rebuilt per call, like Python's
/// `lambda: ReActAgent(card=…)`) or a provider handle string produced by
/// [`PySupervisorAgent::create`].
fn agent_factory_from(
    _py: Python<'_>,
    what: &str,
    obj: &Bound<'_, PyAny>,
) -> PyResult<ProviderFactory> {
    if let Ok(agent) = obj.extract::<PyRef<PyReActAgent>>() {
        let card = agent.card.clone();
        let config = agent.config.clone();
        return Ok(Arc::new(move || match config.clone() {
            Some(config) => {
                Box::new(ReActAgent::with_config(card.clone(), config)) as Box<dyn BaseAgent>
            }
            None => Box::new(ReActAgent::new(card.clone())) as Box<dyn BaseAgent>,
        }));
    }
    if let Ok(handle) = obj.extract::<String>() {
        return providers()
            .lock()
            .map_err(|e| PyRuntimeError::new_err(format!("provider registry lock: {e}")))?
            .get(&handle)
            .cloned()
            .ok_or_else(|| {
                PyValueError::new_err(format!("{what}: unknown provider handle {handle:?}"))
            });
    }
    Err(PyValueError::new_err(format!(
        "{what}: expected a ReActAgent handle or a provider handle from SupervisorAgent.create()"
    )))
}

fn team_card_of(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<TeamCard> {
    arg!(py, "card", obj)
}

/// Accept a `TeamConfig` handle or a dict / JSON document.
fn team_config_of(_py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<TeamConfig> {
    if let Ok(config) = obj.extract::<PyRef<PyTeamConfig>>() {
        return Ok(config.inner.clone());
    }
    arg!(_py, "config", obj)
}

fn agent_card_of(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<AgentCard> {
    arg!(py, "card", obj)
}

fn value_of(py: Python<'_>, what: &str, obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    arg_value(py, what, obj)
}

fn opt_value_to_py(py: Python<'_>, value: Option<Value>) -> PyResult<PyObject> {
    match value {
        Some(value) => value_to_py(py, &value),
        None => Ok(py.None()),
    }
}

/// `(name, added, reason)` document for a core ability-addition result.
///
/// The core `AddAbilityResult` lives in a crate-private module, so its fields
/// are read where the value is obtained instead of through a named helper.

/// `SessionApi` over a team session, for the orchestrator's
/// `save_to_session` / `restore_from_session` (the core keeps its own adapter
/// `pub(crate)`; this is the FFI-side twin).
struct TeamSessionApiRef<'a>(&'a TeamSession);

impl SessionApi for TeamSessionApiRef<'_> {
    fn get_session_id(&self) -> &str {
        self.0.get_session_id()
    }

    fn get_state(&self, key: &str) -> Option<Value> {
        self.0.get_state(key)
    }

    fn update_state(&self, state: &HashMap<String, Value>) -> Result<(), BaseError> {
        self.0.update_state(state);
        Ok(())
    }
}

// ---------------------------------------------------------------- TeamConfig

/// `TeamConfig` - the mutable team runtime parameter bag.
#[pyclass(name = "TeamConfig")]
#[derive(Clone)]
pub struct PyTeamConfig {
    pub(crate) inner: TeamConfig,
}

#[pymethods]
impl PyTeamConfig {
    /// `TeamConfig(config=None)`: `config` is a dict / JSON document; absent
    /// fields keep the Python defaults (10 agents, 100 concurrent messages,
    /// 30 s timeout).
    #[new]
    #[pyo3(signature = (config=None))]
    fn new(py: Python<'_>, config: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let inner = match config {
            Some(obj) if !obj.is_none() => arg!(py, "config", obj)?,
            _ => TeamConfig::new(),
        };
        Ok(Self { inner })
    }

    /// Build from a dict / JSON document.
    #[staticmethod]
    fn from_dict(py: Python<'_>, config: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            inner: arg!(py, "config", config)?,
        })
    }

    fn to_dict(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner)
    }

    #[getter]
    fn max_agents(&self) -> i64 {
        self.inner.max_agents
    }

    #[getter]
    fn max_concurrent_messages(&self) -> i64 {
        self.inner.max_concurrent_messages
    }

    #[getter]
    fn message_timeout(&self) -> f64 {
        self.inner.message_timeout
    }

    /// Python `configure_max_agents(max_agents)` - mutates and returns `self`.
    fn configure_max_agents(mut slf: PyRefMut<'_, Self>, max_agents: i64) -> PyRefMut<'_, Self> {
        let inner = std::mem::replace(&mut slf.inner, TeamConfig::default())
            .configure_max_agents(max_agents);
        slf.inner = inner;
        slf
    }

    /// Python `configure_timeout(timeout)` - mutates and returns `self`.
    fn configure_timeout(mut slf: PyRefMut<'_, Self>, timeout: f64) -> PyRefMut<'_, Self> {
        let inner =
            std::mem::replace(&mut slf.inner, TeamConfig::default()).configure_timeout(timeout);
        slf.inner = inner;
        slf
    }

    /// Python `configure_concurrency(max_concurrent)` - mutates and returns
    /// `self`.
    fn configure_concurrency(
        mut slf: PyRefMut<'_, Self>,
        max_concurrent: i64,
    ) -> PyRefMut<'_, Self> {
        let inner = std::mem::replace(&mut slf.inner, TeamConfig::default())
            .configure_concurrency(max_concurrent);
        slf.inner = inner;
        slf
    }

    fn __repr__(&self) -> String {
        format!(
            "TeamConfig(max_agents={}, max_concurrent_messages={}, message_timeout={})",
            self.inner.max_agents, self.inner.max_concurrent_messages, self.inner.message_timeout
        )
    }
}

// ---------------------------------------------------------------- MessageEnvelope

/// `MessageEnvelope` - the routed message container.
#[pyclass(name = "MessageEnvelope")]
#[derive(Clone)]
pub struct PyMessageEnvelope {
    pub(crate) inner: MessageEnvelope,
}

#[pymethods]
impl PyMessageEnvelope {
    /// `MessageEnvelope(message_id, message, ...)`.
    ///
    /// `message` follows the crate convention: a Python dict / list / scalar
    /// becomes that JSON value, while a Python `str` is read as a JSON
    /// *document* (pass `'"payload"'`  or `json.dumps(...)` for a literal
    /// string).
    #[new]
    #[pyo3(signature = (message_id, message, sender=None, recipient=None, topic_id=None, session_id=None, metadata=None))]
    fn new(
        py: Python<'_>,
        message_id: &str,
        message: &Bound<'_, PyAny>,
        sender: Option<&str>,
        recipient: Option<&str>,
        topic_id: Option<&str>,
        session_id: Option<&str>,
        metadata: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let message = value_of(py, "message", message)?;
        let mut inner = MessageEnvelope::new(message_id, message);
        if let Some(sender) = sender {
            inner = inner.with_sender(sender);
        }
        if let Some(recipient) = recipient {
            inner = inner.with_recipient(recipient);
        }
        if let Some(topic_id) = topic_id {
            inner = inner.with_topic_id(topic_id);
        }
        if let Some(session_id) = session_id {
            inner = inner.with_session_id(session_id);
        }
        if let Some(metadata) = metadata.filter(|obj| !obj.is_none()) {
            let metadata: HashMap<String, Value> = arg!(py, "metadata", metadata)?;
            inner = inner.with_metadata(metadata);
        }
        Ok(Self { inner })
    }

    #[staticmethod]
    fn from_dict(py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<Self> {
        Ok(Self {
            inner: arg!(py, "envelope", value)?,
        })
    }

    fn to_dict(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner)
    }

    #[getter]
    fn message_id(&self) -> String {
        self.inner.message_id.clone()
    }

    #[getter]
    fn message(&self, py: Python<'_>) -> PyResult<PyObject> {
        value_to_py(py, &self.inner.message)
    }

    #[getter]
    fn sender(&self) -> Option<String> {
        self.inner.sender.clone()
    }

    #[getter]
    fn recipient(&self) -> Option<String> {
        self.inner.recipient.clone()
    }

    #[getter]
    fn topic_id(&self) -> Option<String> {
        self.inner.topic_id.clone()
    }

    #[getter]
    fn session_id(&self) -> Option<String> {
        self.inner.session_id.clone()
    }

    #[getter]
    fn metadata(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner.metadata)
    }

    /// Python `is_p2p`: a recipient is set.
    fn is_p2p(&self) -> bool {
        self.inner.is_p2p()
    }

    /// Python `is_pubsub`: a topic id is set.
    fn is_pubsub(&self) -> bool {
        self.inner.is_pubsub()
    }

    fn __repr__(&self) -> String {
        format!(
            "MessageEnvelope(message_id={:?}, sender={:?}, recipient={:?}, topic_id={:?})",
            self.inner.message_id, self.inner.sender, self.inner.recipient, self.inner.topic_id
        )
    }
}

// ---------------------------------------------------------------- TeamSession

/// `TeamSession` - the agent-team session (Python `multi_agent.Session`).
///
/// The core names the type `TeamSession` (the bare `Session` name belongs to
/// the agent session); the Python layer re-exports it as `Session` as well.
#[pyclass(name = "TeamSession")]
#[derive(Clone)]
pub struct PyTeamSession {
    pub(crate) inner: Arc<TeamSession>,
}

#[pymethods]
impl PyTeamSession {
    /// `TeamSession(session_id=None, envs=None, team_id=None, source_metadata_enabled=True)`.
    #[new]
    #[pyo3(signature = (session_id=None, envs=None, team_id=None, source_metadata_enabled=true))]
    fn new(
        py: Python<'_>,
        session_id: Option<&str>,
        envs: Option<&Bound<'_, PyAny>>,
        team_id: Option<&str>,
        source_metadata_enabled: bool,
    ) -> PyResult<Self> {
        let envs: Option<HashMap<String, Value>> = match envs {
            Some(obj) if !obj.is_none() => {
                let value = arg_value(py, "envs", obj)?;
                Some(
                    serde_json::from_value(value)
                        .map_err(|e| PyValueError::new_err(format!("envs: {e}")))?,
                )
            }
            _ => None,
        };
        Ok(Self {
            inner: Arc::new(TeamSession::new(
                session_id,
                envs.as_ref(),
                team_id,
                source_metadata_enabled,
            )),
        })
    }

    fn get_session_id(&self) -> String {
        self.inner.get_session_id().to_string()
    }

    fn get_team_id(&self) -> String {
        self.inner.get_team_id().to_string()
    }

    /// Python `update_state(data)`: merge `data` into the global state.
    fn update_state(&self, py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<()> {
        let data: HashMap<String, Value> = arg!(py, "data", data)?;
        self.inner.update_state(&data);
        Ok(())
    }

    /// Python `get_state(key=None)`: `key` given -> that value or `None`;
    /// omitted -> the whole global state snapshot (Python's
    /// `state().get_global(None)`).
    #[pyo3(signature = (key=None))]
    fn get_state(&self, py: Python<'_>, key: Option<&str>) -> PyResult<PyObject> {
        match key {
            Some(key) => opt_value_to_py(py, self.inner.get_state(key)),
            None => to_py!(py, &self.inner.dump_state()),
        }
    }

    fn dump_state(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner.dump_state())
    }

    /// Python `await write_stream(data)` - one frame on the main output stream.
    fn write_stream(&self, py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<()> {
        let data = value_of(py, "data", data)?;
        let session = Arc::clone(&self.inner);
        block(py, async move { session.write_stream(data).await }).map_err(PyRuntimeError::new_err)
    }

    /// Python `await write_custom_stream(data)`.
    fn write_custom_stream(&self, py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<()> {
        let data = value_of(py, "data", data)?;
        let session = Arc::clone(&self.inner);
        block(py, async move { session.write_custom_stream(data).await })
            .map_err(PyRuntimeError::new_err)
    }

    /// Python `await close_stream()`.
    fn close_stream(&self, py: Python<'_>) -> PyResult<()> {
        let session = Arc::clone(&self.inner);
        block(py, async move { session.close_stream().await });
        Ok(())
    }

    fn __repr__(&self) -> String {
        format!(
            "TeamSession(session_id={:?}, team_id={:?})",
            self.inner.get_session_id(),
            self.inner.get_team_id()
        )
    }
}

// ---------------------------------------------------------------- TeamRuntime

/// `TeamRuntime` - the self-contained multi-agent message runtime.
#[pyclass(name = "TeamRuntime")]
#[derive(Clone)]
pub struct PyTeamRuntime {
    pub(crate) inner: Arc<TeamRuntime>,
}

#[pymethods]
impl PyTeamRuntime {
    /// `TeamRuntime(config=None)`: `config` is a `RuntimeConfig` dict / JSON
    /// document (`team_id`, `message_bus`, `p2p_timeout`).
    #[new]
    #[pyo3(signature = (config=None))]
    fn new(py: Python<'_>, config: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let config: Option<RuntimeConfig> = match config {
            Some(obj) if !obj.is_none() => Some(arg!(py, "config", obj)?),
            _ => None,
        };
        Ok(Self {
            inner: TeamRuntime::new(config),
        })
    }

    fn is_running(&self) -> bool {
        self.inner.is_running()
    }

    /// Python `await start()`.
    fn start(&self, py: Python<'_>) {
        let runtime = Arc::clone(&self.inner);
        block(py, async move { runtime.start().await });
    }

    /// Python `await stop()`.
    fn stop(&self, py: Python<'_>) {
        let runtime = Arc::clone(&self.inner);
        block(py, async move { runtime.stop().await });
    }

    /// Python `register_agent(card, provider)`.
    fn register_agent(
        &self,
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        provider: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let card = agent_card_of(py, card)?;
        let provider = agent_factory_from(py, "provider", provider)?;
        let runtime = Arc::clone(&self.inner);
        block(
            py,
            async move { runtime.register_agent(card, provider).await },
        )
        .map_err(err)
    }

    /// Python `unregister_agent(agent_id) -> AgentCard | None`.
    fn unregister_agent(&self, py: Python<'_>, agent_id: &str) -> PyResult<PyObject> {
        match self.inner.unregister_agent(agent_id) {
            Some(card) => to_py!(py, &card),
            None => Ok(py.None()),
        }
    }

    fn has_agent(&self, agent_id: &str) -> bool {
        self.inner.has_agent(agent_id)
    }

    fn get_agent_card(&self, py: Python<'_>, agent_id: &str) -> PyResult<PyObject> {
        match self.inner.get_agent_card(agent_id) {
            Some(card) => to_py!(py, &card),
            None => Ok(py.None()),
        }
    }

    fn list_agents(&self) -> Vec<String> {
        self.inner.list_agents()
    }

    fn get_agent_count(&self) -> usize {
        self.inner.get_agent_count()
    }

    /// Python `await send(message, recipient, sender, session_id=None, timeout=None)`.
    #[pyo3(signature = (message, recipient, sender, session_id=None, timeout=None))]
    fn send(
        &self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        recipient: &str,
        sender: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
    ) -> PyResult<PyObject> {
        let message = value_of(py, "message", message)?;
        let recipient = recipient.to_string();
        let sender = sender.to_string();
        let session_id = session_id.map(str::to_string);
        let runtime = Arc::clone(&self.inner);
        let reply = block(py, async move {
            runtime
                .send(message, &recipient, &sender, session_id.as_deref(), timeout)
                .await
        })
        .map_err(err)?;
        value_to_py(py, &reply)
    }

    /// Python `await publish(message, topic_id, sender, session_id=None)`.
    #[pyo3(signature = (message, topic_id, sender, session_id=None))]
    fn publish(
        &self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        topic_id: &str,
        sender: &str,
        session_id: Option<&str>,
    ) -> PyResult<()> {
        let message = value_of(py, "message", message)?;
        let topic_id = topic_id.to_string();
        let sender = sender.to_string();
        let session_id = session_id.map(str::to_string);
        let runtime = Arc::clone(&self.inner);
        block(py, async move {
            runtime
                .publish(message, &topic_id, &sender, session_id.as_deref())
                .await
        })
        .map_err(err)
    }

    /// Python `await subscribe(agent_id, topic)`.
    fn subscribe(&self, py: Python<'_>, agent_id: &str, topic: &str) -> PyResult<()> {
        let agent_id = agent_id.to_string();
        let topic = topic.to_string();
        let runtime = Arc::clone(&self.inner);
        block(
            py,
            async move { runtime.subscribe(&agent_id, &topic).await },
        )
        .map_err(err)
    }

    /// Python `await unsubscribe(agent_id, topic)`.
    fn unsubscribe(&self, py: Python<'_>, agent_id: &str, topic: &str) -> PyResult<()> {
        let agent_id = agent_id.to_string();
        let topic = topic.to_string();
        let runtime = Arc::clone(&self.inner);
        block(
            py,
            async move { runtime.unsubscribe(&agent_id, &topic).await },
        )
        .map_err(err)
    }

    /// Python `list_subscriptions(agent_id=None)`.
    #[pyo3(signature = (agent_id=None))]
    fn list_subscriptions(&self, py: Python<'_>, agent_id: Option<&str>) -> PyResult<PyObject> {
        let state = self.inner.list_subscriptions(agent_id);
        value_to_py(py, &state)
    }

    fn get_subscription_count(&self) -> usize {
        self.inner.get_subscription_count()
    }

    fn __repr__(&self) -> String {
        format!(
            "TeamRuntime(team_id={:?}, running={})",
            self.inner.team_id(),
            self.inner.is_running()
        )
    }
}

// ---------------------------------------------------------------- CommunicableAgent

/// `CommunicableAgent` - the mixin that gives an agent P2P / pub-sub access.
#[pyclass(name = "CommunicableAgent")]
#[derive(Clone, Default)]
pub struct PyCommunicableAgent {
    pub(crate) inner: CommunicableAgent,
}

#[pymethods]
impl PyCommunicableAgent {
    #[new]
    fn new() -> Self {
        Self {
            inner: CommunicableAgent::new(),
        }
    }

    /// Python `bind_runtime(runtime, agent_id)`: idempotent, rebinding warns.
    fn bind_runtime(&mut self, runtime: PyRef<'_, PyTeamRuntime>, agent_id: &str) {
        self.inner.bind_runtime(&runtime.inner, agent_id);
    }

    fn is_bound(&self) -> bool {
        self.inner.is_bound()
    }

    /// Bound runtime, or `None` when unbound / already dropped.
    fn runtime(&self) -> Option<PyTeamRuntime> {
        self.inner
            .runtime()
            .ok()
            .map(|inner| PyTeamRuntime { inner })
    }

    /// Bound agent id, or `None` when unbound.
    fn agent_id(&self) -> Option<String> {
        self.inner.agent_id().ok().map(str::to_string)
    }

    /// Python `await send(message, recipient, session_id=None, timeout=None)`.
    #[pyo3(signature = (message, recipient, session_id=None, timeout=None))]
    fn send(
        &self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        recipient: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
    ) -> PyResult<PyObject> {
        let message = value_of(py, "message", message)?;
        let recipient = recipient.to_string();
        let session_id = session_id.map(str::to_string);
        let comm = self.inner.clone();
        let reply = block(py, async move {
            comm.send(message, &recipient, session_id.as_deref(), timeout)
                .await
        })
        .map_err(err)?;
        value_to_py(py, &reply)
    }

    /// Python `await publish(message, topic_id, session_id=None)`.
    #[pyo3(signature = (message, topic_id, session_id=None))]
    fn publish(
        &self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        topic_id: &str,
        session_id: Option<&str>,
    ) -> PyResult<()> {
        let message = value_of(py, "message", message)?;
        let topic_id = topic_id.to_string();
        let session_id = session_id.map(str::to_string);
        let comm = self.inner.clone();
        block(py, async move {
            comm.publish(message, &topic_id, session_id.as_deref())
                .await
        })
        .map_err(err)
    }

    /// Python `await subscribe(topic)`.
    fn subscribe(&self, py: Python<'_>, topic: &str) -> PyResult<()> {
        let topic = topic.to_string();
        let comm = self.inner.clone();
        block(py, async move { comm.subscribe(&topic).await }).map_err(err)
    }

    /// Python `await unsubscribe(topic)`.
    fn unsubscribe(&self, py: Python<'_>, topic: &str) -> PyResult<()> {
        let topic = topic.to_string();
        let comm = self.inner.clone();
        block(py, async move { comm.unsubscribe(&topic).await }).map_err(err)
    }

    fn __repr__(&self) -> String {
        format!(
            "CommunicableAgent(agent_id={:?}, bound={})",
            self.inner.agent_id().ok(),
            self.inner.is_bound()
        )
    }
}

// ---------------------------------------------------------------- P2PAbilityManager

fn tool_calls_of(py: Python<'_>, obj: &Bound<'_, PyAny>) -> PyResult<Vec<ToolCall>> {
    let value = arg_value(py, "tool_calls", obj)?;
    let items = match value {
        Value::Array(items) => items,
        single => vec![single],
    };
    items
        .into_iter()
        .map(|item| {
            serde_json::from_value::<ToolCall>(item)
                .map_err(|e| PyValueError::new_err(format!("tool_calls: {e}")))
        })
        .collect()
}

/// `P2PAbilityManager` - the supervisor's ability manager (agent cards become
/// P2P-dispatched tools).
#[pyclass(name = "P2PAbilityManager")]
pub struct PyP2PAbilityManager {
    inner: P2PAbilityManager,
}

#[pymethods]
impl PyP2PAbilityManager {
    /// `P2PAbilityManager(supervisor=None, max_parallel_sub_agents=10)`.
    ///
    /// `supervisor` is the [`PyCommunicableAgent`] the manager dispatches
    /// through; without one, agent-card calls report the core "not bound"
    /// error while non-agent calls keep working.
    #[new]
    #[pyo3(signature = (supervisor=None, max_parallel_sub_agents=10))]
    fn new(
        supervisor: Option<PyRef<'_, PyCommunicableAgent>>,
        max_parallel_sub_agents: usize,
    ) -> Self {
        let link = supervisor
            .map(|agent| agent.inner.clone())
            .unwrap_or_default();
        Self {
            inner: P2PAbilityManager::with_max_parallel_sub_agents(link, max_parallel_sub_agents),
        }
    }

    /// Python `add(card) -> None`; returns `{name, added, reason}` so a
    /// duplicate registration is observable.
    fn add(&mut self, py: Python<'_>, card: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        let card = agent_card_of(py, card)?;
        let result = self.inner.add(card);
        let doc = json!({
            "name": result.name,
            "added": result.added,
            "reason": result.reason,
        });
        value_to_py(py, &doc)
    }

    /// Python `await execute(tool_calls, session, tag=None, parallel_tool_calls=True)`.
    ///
    /// Runs with a fresh default callback context and no agent session; the
    /// result list carries `{result, tool_message}` in call order.
    #[pyo3(signature = (tool_calls, tag=None, parallel_tool_calls=true))]
    fn execute(
        &self,
        py: Python<'_>,
        tool_calls: &Bound<'_, PyAny>,
        tag: Option<&str>,
        parallel_tool_calls: bool,
    ) -> PyResult<PyObject> {
        if !parallel_tool_calls {
            return Err(PyValueError::new_err(
                "P2PAbilityManager's execute() must have parallel_tool_calls enabled",
            ));
        }
        let calls = tool_calls_of(py, tool_calls)?;
        let tag = tag.map(str::to_string);
        let manager = &self.inner;
        let entries = block(py, async move {
            let ctx = AgentCallbackContext::default();
            manager.execute(&ctx, &calls, None, tag.as_deref()).await
        });
        let mut output = Vec::with_capacity(entries.len());
        for entry in entries {
            let mut map = Map::new();
            map.insert("result".to_string(), entry.result);
            map.insert(
                "tool_message".to_string(),
                match entry.tool_message {
                    Some(message) => serde_json::to_value(&message).unwrap_or(Value::Null),
                    None => Value::Null,
                },
            );
            output.push(Value::Object(map));
        }
        value_to_py(py, &Value::Array(output))
    }

    /// Registered sub-agent cards, sorted by id.
    fn list_agent_cards(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.inner.list_agent_cards())
    }
}

// ---------------------------------------------------------------- SupervisorAgent

/// `SupervisorAgent` - ReAct agent + communicable mixin + P2P dispatch.
#[pyclass(name = "SupervisorAgent")]
pub struct PySupervisorAgent {
    inner: SupervisorAgent,
}

#[pymethods]
impl PySupervisorAgent {
    /// `SupervisorAgent(card, config=None, max_parallel_sub_agents=10)`.
    #[new]
    #[pyo3(signature = (card, config=None, max_parallel_sub_agents=10))]
    fn new(
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        config: Option<&Bound<'_, PyAny>>,
        max_parallel_sub_agents: usize,
    ) -> PyResult<Self> {
        let card = agent_card_of(py, card)?;
        let config: Option<ReActConfig> = match config {
            Some(obj) if !obj.is_none() => Some(arg!(py, "config", obj)?),
            _ => None,
        };
        Ok(Self {
            inner: SupervisorAgent::new(card, config, max_parallel_sub_agents),
        })
    }

    /// Python `register_sub_agent_card(card)`; returns `{name, added, reason}`.
    fn register_sub_agent_card(
        &mut self,
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
    ) -> PyResult<PyObject> {
        let card = agent_card_of(py, card)?;
        let result = self.inner.register_sub_agent_card(card);
        let doc = json!({
            "name": result.name,
            "added": result.added,
            "reason": result.reason,
        });
        value_to_py(py, &doc)
    }

    /// Python `configure(config) -> self`; a `None` config is a no-op.
    #[pyo3(signature = (config=None))]
    fn configure<'a>(
        mut slf: PyRefMut<'a, Self>,
        py: Python<'_>,
        config: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyRefMut<'a, Self>> {
        let config: Option<ReActConfig> = match config {
            Some(obj) if !obj.is_none() => Some(arg!(py, "config", obj)?),
            _ => None,
        };
        slf.inner.configure(config);
        Ok(slf)
    }

    /// Python `SupervisorAgent.create(agents, *, model_client_config,
    /// model_request_config, agent_card, system_prompt, max_iterations=5,
    /// max_parallel_sub_agents=10)`.
    ///
    /// Returns `(agent_card, provider_handle)`; hand the handle to
    /// `HierarchicalTeam.add_agent(card, provider)`.
    #[staticmethod]
    #[pyo3(signature = (agents, *, model_client_config, model_request_config, agent_card, system_prompt, max_iterations=5, max_parallel_sub_agents=10))]
    #[allow(clippy::too_many_arguments)]
    fn create(
        py: Python<'_>,
        agents: &Bound<'_, PyAny>,
        model_client_config: &Bound<'_, PyAny>,
        model_request_config: &Bound<'_, PyAny>,
        agent_card: &Bound<'_, PyAny>,
        system_prompt: &str,
        max_iterations: u32,
        max_parallel_sub_agents: usize,
    ) -> PyResult<(PyObject, String)> {
        let agents: Vec<AgentCard> = arg!(py, "agents", agents)?;
        let model_client_config: ModelClientConfig =
            arg!(py, "model_client_config", model_client_config)?;
        let model_request_config: ModelRequestConfig =
            arg!(py, "model_request_config", model_request_config)?;
        let agent_card = agent_card_of(py, agent_card)?;
        let (card, provider) = SupervisorAgent::create(
            agents,
            model_client_config,
            model_request_config,
            agent_card,
            system_prompt,
            max_iterations,
            max_parallel_sub_agents,
        )
        .map_err(err)?;
        let handle = park_provider(move || provider())?;
        Ok((to_py!(py, &card)?, handle))
    }

    fn __repr__(&self) -> String {
        "SupervisorAgent".to_string()
    }
}

// ---------------------------------------------------------------- BaseTeam

/// `BaseTeam` - the shared team surface over [`TeamCore`].
///
/// The core `BaseTeam` is a trait whose `invoke` / `stream` are implemented by
/// the concrete teams; the constructible, trait-independent state is
/// [`TeamCore`], which is what this handle wraps. Use `HandoffTeam` /
/// `HierarchicalTeam` for the executing teams.
#[pyclass(name = "BaseTeam")]
pub struct PyBaseTeam {
    inner: TeamCore,
}

#[pymethods]
impl PyBaseTeam {
    /// `BaseTeam(card, config=None, runtime=None)`.
    #[new]
    #[pyo3(signature = (card, config=None, runtime=None))]
    fn new(
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        config: Option<&Bound<'_, PyAny>>,
        runtime: Option<PyRef<'_, PyTeamRuntime>>,
    ) -> PyResult<Self> {
        let card = team_card_of(py, card)?;
        let config: Option<TeamConfig> = match config {
            Some(obj) if !obj.is_none() => Some(team_config_of(py, obj)?),
            _ => None,
        };
        Ok(Self {
            inner: TeamCore::with_parts(card, config, runtime.map(|rt| Arc::clone(&rt.inner))),
        })
    }

    #[getter]
    fn card(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, self.inner.card())
    }

    #[getter]
    fn team_id(&self) -> String {
        self.inner.team_id().to_string()
    }

    #[getter]
    fn config(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, self.inner.config())
    }

    /// The team's runtime handle.
    #[getter]
    fn runtime(&self) -> PyTeamRuntime {
        PyTeamRuntime {
            inner: Arc::clone(self.inner.runtime()),
        }
    }

    /// Python `configure(config)` - mutates and returns `self`.
    fn configure<'a>(
        mut slf: PyRefMut<'a, Self>,
        py: Python<'_>,
        config: &Bound<'_, PyAny>,
    ) -> PyResult<PyRefMut<'a, Self>> {
        let config: TeamConfig = team_config_of(py, config)?;
        slf.inner.configure(config);
        Ok(slf)
    }

    /// Python `add_agent(card, provider)`.
    fn add_agent(
        &mut self,
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        provider: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let card = agent_card_of(py, card)?;
        let provider = agent_factory_from(py, "provider", provider)?;
        let core = &mut self.inner;
        block(py, async move { core.add_agent(card, provider).await }).map_err(err)
    }

    /// Python `remove_agent(agent_id_or_card)`.
    fn remove_agent(&mut self, py: Python<'_>, agent: &Bound<'_, PyAny>) -> PyResult<()> {
        match agent.extract::<String>() {
            Ok(agent_id) => self.inner.remove_agent(AgentRef::Id(&agent_id)),
            Err(_) => {
                let card = agent_card_of(py, agent)?;
                self.inner.remove_agent(AgentRef::Card(&card));
            }
        }
        Ok(())
    }

    /// Python `await subscribe(agent_id, topic)`.
    fn subscribe(&self, py: Python<'_>, agent_id: &str, topic: &str) -> PyResult<()> {
        let agent_id = agent_id.to_string();
        let topic = topic.to_string();
        let core = &self.inner;
        block(py, async move { core.subscribe(&agent_id, &topic).await }).map_err(err)
    }

    /// Python `await unsubscribe(agent_id, topic)`.
    fn unsubscribe(&self, py: Python<'_>, agent_id: &str, topic: &str) -> PyResult<()> {
        let agent_id = agent_id.to_string();
        let topic = topic.to_string();
        let core = &self.inner;
        block(py, async move { core.unsubscribe(&agent_id, &topic).await }).map_err(err)
    }

    fn get_agent_card(&self, py: Python<'_>, agent_id: &str) -> PyResult<PyObject> {
        match self.inner.get_agent_card(agent_id) {
            Some(card) => to_py!(py, &card),
            None => Ok(py.None()),
        }
    }

    fn get_agent_count(&self) -> usize {
        self.inner.get_agent_count()
    }

    fn list_agents(&self) -> Vec<String> {
        self.inner.list_agents()
    }

    /// Python `await send(message, recipient, sender, session_id=None, timeout=None)`.
    #[pyo3(signature = (message, recipient, sender, session_id=None, timeout=None))]
    fn send(
        &self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        recipient: &str,
        sender: &str,
        session_id: Option<&str>,
        timeout: Option<f64>,
    ) -> PyResult<PyObject> {
        let message = value_of(py, "message", message)?;
        let recipient = recipient.to_string();
        let sender = sender.to_string();
        let session_id = session_id.map(str::to_string);
        let core = &self.inner;
        let reply = block(py, async move {
            core.send(message, &recipient, &sender, session_id.as_deref(), timeout)
                .await
        })
        .map_err(err)?;
        value_to_py(py, &reply)
    }

    /// Python `await publish(message, topic_id, sender, session_id=None)`.
    #[pyo3(signature = (message, topic_id, sender, session_id=None))]
    fn publish(
        &self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        topic_id: &str,
        sender: &str,
        session_id: Option<&str>,
    ) -> PyResult<()> {
        let message = value_of(py, "message", message)?;
        let topic_id = topic_id.to_string();
        let sender = sender.to_string();
        let session_id = session_id.map(str::to_string);
        let core = &self.inner;
        block(py, async move {
            core.publish(message, &topic_id, &sender, session_id.as_deref())
                .await
        })
        .map_err(err)
    }

    fn __repr__(&self) -> String {
        format!(
            "BaseTeam(team_id={:?}, agents={})",
            self.inner.team_id(),
            self.inner.get_agent_count()
        )
    }
}

// ---------------------------------------------------------------- HandoffRequest

/// `HandoffRequest` - the driving message the handoff chain passes along.
#[pyclass(name = "HandoffRequest")]
#[derive(Clone)]
pub struct PyHandoffRequest {
    pub(crate) inner: HandoffRequest,
}

#[pymethods]
impl PyHandoffRequest {
    /// `HandoffRequest(input_message, history=None, session=None)`.
    #[new]
    #[pyo3(signature = (input_message, history=None, session=None))]
    fn new(
        py: Python<'_>,
        input_message: &Bound<'_, PyAny>,
        history: Option<&Bound<'_, PyAny>>,
        session: Option<PyRef<'_, PyTeamSession>>,
    ) -> PyResult<Self> {
        let input_message = value_of(py, "input_message", input_message)?;
        let history: Vec<Map<String, Value>> = match history {
            Some(obj) if !obj.is_none() => arg!(py, "history", obj)?,
            _ => Vec::new(),
        };
        Ok(Self {
            inner: HandoffRequest::with_parts(
                input_message,
                history,
                session.map(|session| Arc::clone(&session.inner)),
            ),
        })
    }

    /// Python `session_id`: derived from the attached session, `""` without one.
    fn session_id(&self) -> String {
        self.inner.session_id()
    }

    #[getter]
    fn input_message(&self, py: Python<'_>) -> PyResult<PyObject> {
        value_to_py(py, &self.inner.input_message)
    }

    #[getter]
    fn history(&self, py: Python<'_>) -> PyResult<PyObject> {
        let history: Vec<Value> = self
            .inner
            .history
            .iter()
            .cloned()
            .map(Value::Object)
            .collect();
        value_to_py(py, &Value::Array(history))
    }

    /// Wire form handed to the container agents.
    fn to_wire(&self, py: Python<'_>) -> PyResult<PyObject> {
        value_to_py(py, &self.inner.to_wire())
    }

    #[staticmethod]
    fn from_wire(py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<Option<Self>> {
        let value = value_of(py, "value", value)?;
        Ok(HandoffRequest::from_wire(&value).map(|inner| Self { inner }))
    }
}

// ---------------------------------------------------------------- HandoffOrchestrator

/// `HandoffOrchestrator` - per-session handoff coordinator.
#[pyclass(name = "HandoffOrchestrator")]
#[derive(Clone)]
pub struct PyHandoffOrchestrator {
    pub(crate) inner: Arc<HandoffOrchestrator>,
}

#[pymethods]
impl PyHandoffOrchestrator {
    /// `HandoffOrchestrator(start_agent_id, registered_agents, config=None)`.
    #[new]
    #[pyo3(signature = (start_agent_id, registered_agents, config=None))]
    fn new(
        py: Python<'_>,
        start_agent_id: &str,
        registered_agents: Vec<String>,
        config: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let config: Option<HandoffConfig> = match config {
            Some(obj) if !obj.is_none() => Some(arg!(py, "config", obj)?),
            _ => None,
        };
        Ok(Self {
            inner: Arc::new(HandoffOrchestrator::new(
                start_agent_id,
                &registered_agents,
                config.as_ref(),
            )),
        })
    }

    /// Python `build_route_graph(agents, routes)` (`@staticmethod`):
    /// `{source: [target, ...]}` (Python returns sets; JSON has none).
    #[staticmethod]
    #[pyo3(signature = (agents, routes=None))]
    fn build_route_graph(
        py: Python<'_>,
        agents: Vec<String>,
        routes: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyObject> {
        let routes: Vec<openjiuwen_core::multi_agent::teams::HandoffRoute> = match routes {
            Some(obj) if !obj.is_none() => arg!(py, "routes", obj)?,
            _ => Vec::new(),
        };
        let graph = HandoffOrchestrator::build_route_graph(&agents, &routes);
        let mut doc = Map::new();
        for (source, targets) in graph {
            let mut targets: Vec<String> = targets.into_iter().collect();
            targets.sort();
            doc.insert(source, json!(targets));
        }
        value_to_py(py, &Value::Object(doc))
    }

    /// Python `await request_handoff(target_id, reason=None) -> bool`.
    #[pyo3(signature = (target_id, reason=None))]
    fn request_handoff(&self, py: Python<'_>, target_id: &str, reason: Option<&str>) -> bool {
        let target_id = target_id.to_string();
        let reason = reason.map(str::to_string);
        let coordinator = Arc::clone(&self.inner);
        block(py, async move {
            coordinator
                .request_handoff(&target_id, reason.as_deref())
                .await
        })
    }

    /// Python `await complete(result) -> bool` (first write wins).
    fn complete(&self, py: Python<'_>, result: &Bound<'_, PyAny>) -> PyResult<bool> {
        let result = value_of(py, "result", result)?;
        Ok(self.inner.complete(result))
    }

    /// Python `await error(exception) -> bool`; a string is taken as the
    /// message, any other object through `str()`.
    fn error(&self, exception: &Bound<'_, PyAny>) -> PyResult<bool> {
        let message = match exception.extract::<String>() {
            Ok(message) => message,
            Err(_) => exception.str()?.to_string(),
        };
        let error = build_error(StatusCode::AgentGroupExecutionError, message);
        Ok(self.inner.error(error))
    }

    /// Python `save_to_session(session)`.
    fn save_to_session(&self, session: PyRef<'_, PyTeamSession>) {
        self.inner
            .save_to_session(&TeamSessionApiRef(&session.inner));
    }

    /// Python `restore_from_session(session, start_agent_id, registered_agents, config=None)`.
    #[staticmethod]
    #[pyo3(signature = (session, start_agent_id, registered_agents, config=None))]
    fn restore_from_session(
        py: Python<'_>,
        session: PyRef<'_, PyTeamSession>,
        start_agent_id: &str,
        registered_agents: Vec<String>,
        config: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let config: Option<HandoffConfig> = match config {
            Some(obj) if !obj.is_none() => Some(arg!(py, "config", obj)?),
            _ => None,
        };
        let inner = HandoffOrchestrator::restore_from_session(
            &TeamSessionApiRef(&session.inner),
            start_agent_id,
            &registered_agents,
            config.as_ref(),
        );
        Ok(Self {
            inner: Arc::new(inner),
        })
    }

    #[getter]
    fn handoff_count(&self) -> i64 {
        self.inner.handoff_count()
    }

    #[getter]
    fn current_agent_id(&self) -> String {
        self.inner.current_agent_id()
    }

    fn is_done(&self) -> bool {
        self.inner.completion().is_done()
    }

    fn __repr__(&self) -> String {
        format!(
            "HandoffOrchestrator(current_agent_id={:?}, handoff_count={})",
            self.inner.current_agent_id(),
            self.inner.handoff_count()
        )
    }
}

// ---------------------------------------------------------------- ContainerAgent

/// `ContainerAgent` - the handoff shell around one target agent.
#[pyclass(name = "ContainerAgent")]
pub struct PyContainerAgent {
    inner: Option<ContainerAgent>,
}

impl PyContainerAgent {
    fn agent_mut(&mut self) -> PyResult<&mut ContainerAgent> {
        self.inner.as_mut().ok_or_else(|| {
            PyRuntimeError::new_err("ContainerAgent was consumed by stream(); create a new one")
        })
    }

    fn take_agent(&mut self) -> PyResult<ContainerAgent> {
        self.inner.take().ok_or_else(|| {
            PyRuntimeError::new_err("ContainerAgent was consumed by stream(); create a new one")
        })
    }
}

fn coordinator_lookup_of(obj: Option<&Bound<'_, PyAny>>) -> PyResult<Option<CoordinatorLookup>> {
    let Some(obj) = obj.filter(|obj| !obj.is_none()) else {
        return Ok(None);
    };
    if !obj.is_callable() {
        return Err(PyValueError::new_err(
            "coordinator_lookup must be a callable(session_id) -> HandoffOrchestrator | None",
        ));
    }
    let callback = obj.clone().unbind();
    Ok(Some(Arc::new(move |session_id: &str| {
        Python::with_gil(|py| {
            let result = callback.bind(py).call1((session_id,)).ok()?;
            let coordinator = result.extract::<PyRef<PyHandoffOrchestrator>>().ok()?;
            Some(Arc::clone(&coordinator.inner))
        })
    })))
}

#[pymethods]
impl PyContainerAgent {
    /// `ContainerAgent(target_card, target_provider, allowed_targets, coordinator_lookup=None)`.
    #[new]
    #[pyo3(signature = (target_card, target_provider, allowed_targets, coordinator_lookup=None))]
    fn new(
        py: Python<'_>,
        target_card: &Bound<'_, PyAny>,
        target_provider: &Bound<'_, PyAny>,
        allowed_targets: Vec<String>,
        coordinator_lookup: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let card = agent_card_of(py, target_card)?;
        let provider = agent_factory_from(py, "target_provider", target_provider)?;
        let lookup = coordinator_lookup_of(coordinator_lookup)?;
        Ok(Self {
            inner: Some(ContainerAgent::new(card, provider, allowed_targets, lookup)),
        })
    }

    /// Bind the runtime (Python inherits this from `CommunicableAgent`).
    fn bind_runtime(&mut self, runtime: PyRef<'_, PyTeamRuntime>, agent_id: &str) -> PyResult<()> {
        self.agent_mut()?.bind_runtime(&runtime.inner, agent_id);
        Ok(())
    }

    /// Python `await invoke(inputs, session=None)`; `inputs` is a
    /// `HandoffRequest` (or its wire dict).
    #[pyo3(signature = (inputs, session=None))]
    fn invoke(
        &mut self,
        py: Python<'_>,
        inputs: &Bound<'_, PyAny>,
        session: Option<PyRef<'_, PyTeamSession>>,
    ) -> PyResult<PyObject> {
        let _ = session;
        let inputs = match inputs.extract::<PyRef<PyHandoffRequest>>() {
            Ok(request) => request.inner.to_wire(),
            Err(_) => value_of(py, "inputs", inputs)?,
        };
        let agent = self.agent_mut()?;
        let output = block(
            py,
            async move { BaseAgent::invoke(agent, inputs, None).await },
        )
        .map_err(err)?;
        value_to_py(py, &output)
    }

    /// Python `await stream(inputs, session=None)` - drains the single frame
    /// into a list.
    #[pyo3(signature = (inputs, session=None))]
    fn stream(
        &mut self,
        py: Python<'_>,
        inputs: &Bound<'_, PyAny>,
        session: Option<PyRef<'_, PyTeamSession>>,
    ) -> PyResult<PyObject> {
        let _ = session;
        let inputs = match inputs.extract::<PyRef<PyHandoffRequest>>() {
            Ok(request) => request.inner.to_wire(),
            Err(_) => value_of(py, "inputs", inputs)?,
        };
        let agent = self.take_agent()?;
        let frames = block(py, async move {
            let mut stream = BaseAgent::stream(Box::new(agent), inputs, None);
            let mut frames: Vec<Value> = Vec::new();
            while let Some(frame) = stream.next().await {
                frames.push(Value::Object(frame.to_map()));
            }
            frames
        });
        value_to_py(py, &Value::Array(frames))
    }

    fn __repr__(&self) -> String {
        match self.inner.as_ref() {
            Some(agent) => format!("ContainerAgent(target={:?})", agent.card().id()),
            None => "ContainerAgent(consumed)".to_string(),
        }
    }
}

// ---------------------------------------------------------------- HandoffTeam

fn team_session_of(session: Option<PyRef<'_, PyTeamSession>>) -> Option<Arc<TeamSession>> {
    session.map(|session| Arc::clone(&session.inner))
}

/// `HandoffTeam` - the event-driven sequential handoff team.
#[pyclass(name = "HandoffTeam")]
pub struct PyHandoffTeam {
    inner: Option<HandoffTeam>,
}

impl PyHandoffTeam {
    fn team_mut(&mut self) -> PyResult<&mut HandoffTeam> {
        self.inner.as_mut().ok_or_else(|| {
            PyRuntimeError::new_err("HandoffTeam was consumed by stream(); create a new one")
        })
    }

    fn take_team(&mut self) -> PyResult<HandoffTeam> {
        self.inner.take().ok_or_else(|| {
            PyRuntimeError::new_err("HandoffTeam was consumed by stream(); create a new one")
        })
    }
}

#[pymethods]
impl PyHandoffTeam {
    /// `HandoffTeam(card, config=None)`.
    #[new]
    #[pyo3(signature = (card, config=None))]
    fn new(
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        config: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let card = team_card_of(py, card)?;
        let config: Option<HandoffTeamConfig> = match config {
            Some(obj) if !obj.is_none() => Some(arg!(py, "config", obj)?),
            _ => None,
        };
        Ok(Self {
            inner: Some(HandoffTeam::new(card, config)),
        })
    }

    /// Card id of the agent that starts the chain.
    fn start_agent_id(&self) -> PyResult<String> {
        Ok(self
            .inner
            .as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("HandoffTeam was consumed by stream()"))?
            .start_agent_id())
    }

    /// Python `add_agent(card, provider)`.
    fn add_agent(
        &mut self,
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        provider: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let card = agent_card_of(py, card)?;
        let provider = agent_factory_from(py, "provider", provider)?;
        let team = self.team_mut()?;
        block(py, async move { team.add_agent(card, provider).await }).map_err(err)
    }

    /// Python `await invoke(message, session=None)`.
    #[pyo3(signature = (message, session=None))]
    fn invoke(
        &mut self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        session: Option<PyRef<'_, PyTeamSession>>,
    ) -> PyResult<PyObject> {
        let message = value_of(py, "message", message)?;
        let session = team_session_of(session);
        let team = self.team_mut()?;
        let output = block(
            py,
            async move { BaseTeam::invoke(team, message, session).await },
        )
        .map_err(err)?;
        value_to_py(py, &output)
    }

    /// Python `stream(message, session=None)` - the chain consumes the team, so
    /// the frames are drained into a list and this handle must not be reused.
    #[pyo3(signature = (message, session=None))]
    fn stream(
        &mut self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        session: Option<PyRef<'_, PyTeamSession>>,
    ) -> PyResult<PyObject> {
        let message = value_of(py, "message", message)?;
        let session = team_session_of(session);
        let team = self.take_team()?;
        let frames = block(py, async move {
            let mut stream = BaseTeam::stream(Box::new(team), message, session);
            let mut frames: Vec<Value> = Vec::new();
            while let Some(frame) = stream.next().await {
                frames.push(frame);
            }
            frames
        });
        value_to_py(py, &Value::Array(frames))
    }

    fn __repr__(&self) -> String {
        match self.inner.as_ref() {
            Some(team) => format!("HandoffTeam(start_agent_id={:?})", team.start_agent_id()),
            None => "HandoffTeam(consumed)".to_string(),
        }
    }
}

// ---------------------------------------------------------------- HierarchicalTeam (msgbus)

/// `HierarchicalTeam` (`hierarchical_msgbus`) - supervisor + P2P-dispatched
/// sub-agents.
#[pyclass(name = "HierarchicalTeam")]
pub struct PyHierarchicalTeam {
    inner: Option<HierarchicalMsgbusTeam>,
}

impl PyHierarchicalTeam {
    fn team_mut(&mut self) -> PyResult<&mut HierarchicalMsgbusTeam> {
        self.inner.as_mut().ok_or_else(|| {
            PyRuntimeError::new_err("HierarchicalTeam was consumed by stream(); create a new one")
        })
    }

    fn take_team(&mut self) -> PyResult<HierarchicalMsgbusTeam> {
        self.inner.take().ok_or_else(|| {
            PyRuntimeError::new_err("HierarchicalTeam was consumed by stream(); create a new one")
        })
    }
}

#[pymethods]
impl PyHierarchicalTeam {
    /// `HierarchicalTeam(card, config, runtime=None)`; `config` must carry
    /// `supervisor_agent`.
    #[new]
    #[pyo3(signature = (card, config, runtime=None))]
    fn new(
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        config: &Bound<'_, PyAny>,
        runtime: Option<PyRef<'_, PyTeamRuntime>>,
    ) -> PyResult<Self> {
        let card = team_card_of(py, card)?;
        let config: HierarchicalTeamConfig = arg!(py, "config", config)?;
        Ok(Self {
            inner: Some(HierarchicalMsgbusTeam::with_runtime(
                card,
                config,
                runtime.map(|rt| Arc::clone(&rt.inner)),
            )),
        })
    }

    /// Python `add_agent(card, provider)`.
    fn add_agent(
        &mut self,
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        provider: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let card = agent_card_of(py, card)?;
        let provider = agent_factory_from(py, "provider", provider)?;
        let team = self.team_mut()?;
        block(py, async move { team.add_agent(card, provider).await }).map_err(err)
    }

    /// Configured supervisor id, or `None`.
    fn supervisor_id(&self) -> PyResult<Option<String>> {
        Ok(self
            .inner
            .as_ref()
            .ok_or_else(|| PyRuntimeError::new_err("HierarchicalTeam was consumed by stream()"))?
            .supervisor_id()
            .map(str::to_string))
    }

    /// Python `await invoke(message, session=None, timeout=None)`.
    #[pyo3(signature = (message, session=None, timeout=None))]
    fn invoke(
        &mut self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        session: Option<PyRef<'_, PyTeamSession>>,
        timeout: Option<f64>,
    ) -> PyResult<PyObject> {
        let message = value_of(py, "message", message)?;
        let session = team_session_of(session);
        let team = self.team_mut()?;
        let output = block(py, async move {
            team.invoke_with_timeout(message, session, timeout).await
        })
        .map_err(err)?;
        value_to_py(py, &output)
    }

    /// Python `stream(message, session=None, timeout=None)` - drained into a
    /// list; the team is consumed.
    #[pyo3(signature = (message, session=None, timeout=None))]
    fn stream(
        &mut self,
        py: Python<'_>,
        message: &Bound<'_, PyAny>,
        session: Option<PyRef<'_, PyTeamSession>>,
        timeout: Option<f64>,
    ) -> PyResult<PyObject> {
        let message = value_of(py, "message", message)?;
        let session = team_session_of(session);
        let team = self.take_team()?;
        let frames = block(py, async move {
            let mut stream = Box::new(team).stream_with_timeout(message, session, timeout);
            let mut frames: Vec<Value> = Vec::new();
            while let Some(frame) = stream.next().await {
                frames.push(frame);
            }
            frames
        });
        value_to_py(py, &Value::Array(frames))
    }

    fn __repr__(&self) -> String {
        match self.inner.as_ref() {
            Some(team) => format!("HierarchicalTeam(supervisor_id={:?})", team.supervisor_id()),
            None => "HierarchicalTeam(consumed)".to_string(),
        }
    }
}

// ---------------------------------------------------------------- HierarchicalTeam (tools)

/// `HierarchicalTeam` (`hierarchical_tools`) - root agent + sub-agents wired in
/// as tools.
#[pyclass(name = "HierarchicalToolsTeam")]
pub struct PyHierarchicalToolsTeam {
    inner: Option<HierarchicalToolsTeam>,
}

impl PyHierarchicalToolsTeam {
    fn team_mut(&mut self) -> PyResult<&mut HierarchicalToolsTeam> {
        self.inner.as_mut().ok_or_else(|| {
            PyRuntimeError::new_err(
                "HierarchicalToolsTeam was consumed by stream(); create a new one",
            )
        })
    }

    fn take_team(&mut self) -> PyResult<HierarchicalToolsTeam> {
        self.inner.take().ok_or_else(|| {
            PyRuntimeError::new_err(
                "HierarchicalToolsTeam was consumed by stream(); create a new one",
            )
        })
    }
}

#[pymethods]
impl PyHierarchicalToolsTeam {
    /// `HierarchicalTeam(card, config, runtime=None)`; `config` must carry
    /// `root_agent`.
    #[new]
    #[pyo3(signature = (card, config, runtime=None))]
    fn new(
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        config: &Bound<'_, PyAny>,
        runtime: Option<PyRef<'_, PyTeamRuntime>>,
    ) -> PyResult<Self> {
        let card = team_card_of(py, card)?;
        let config: ToolsTeamConfig = arg!(py, "config", config)?;
        Ok(Self {
            inner: Some(HierarchicalToolsTeam::new(
                card,
                config,
                runtime.map(|rt| Arc::clone(&rt.inner)),
            )),
        })
    }

    /// Python `add_agent(card, provider, parent_agent_id=None)`.
    #[pyo3(signature = (card, provider, parent_agent_id=None))]
    fn add_agent(
        &mut self,
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        provider: &Bound<'_, PyAny>,
        parent_agent_id: Option<&str>,
    ) -> PyResult<()> {
        let card = agent_card_of(py, card)?;
        let provider = agent_factory_from(py, "provider", provider)?;
        let parent_agent_id = parent_agent_id.map(str::to_string);
        let team = self.team_mut()?;
        block(py, async move {
            team.add_agent(card, provider, parent_agent_id.as_deref())
                .await
        })
        .map_err(err)
    }

    /// Id of the root (entry) agent, fixed at construction.
    fn root_agent_id(&self) -> PyResult<String> {
        Ok(self
            .inner
            .as_ref()
            .ok_or_else(|| {
                PyRuntimeError::new_err("HierarchicalToolsTeam was consumed by stream()")
            })?
            .root_agent_id()
            .to_string())
    }

    /// Python `await invoke(inputs, session=None)`.
    #[pyo3(signature = (inputs, session=None))]
    fn invoke(
        &mut self,
        py: Python<'_>,
        inputs: &Bound<'_, PyAny>,
        session: Option<PyRef<'_, PyTeamSession>>,
    ) -> PyResult<PyObject> {
        let message = value_of(py, "inputs", inputs)?;
        let session = team_session_of(session);
        let team = self.team_mut()?;
        let output = block(
            py,
            async move { BaseTeam::invoke(team, message, session).await },
        )
        .map_err(err)?;
        value_to_py(py, &output)
    }

    /// Python `stream(inputs, session=None)` - drained into a list; the team is
    /// consumed.
    #[pyo3(signature = (inputs, session=None))]
    fn stream(
        &mut self,
        py: Python<'_>,
        inputs: &Bound<'_, PyAny>,
        session: Option<PyRef<'_, PyTeamSession>>,
    ) -> PyResult<PyObject> {
        let message = value_of(py, "inputs", inputs)?;
        let session = team_session_of(session);
        let team = self.take_team()?;
        let frames = block(py, async move {
            let mut stream = BaseTeam::stream(Box::new(team), message, session);
            let mut frames: Vec<Value> = Vec::new();
            while let Some(frame) = stream.next().await {
                frames.push(frame);
            }
            frames
        });
        value_to_py(py, &Value::Array(frames))
    }

    fn __repr__(&self) -> String {
        match self.inner.as_ref() {
            Some(team) => format!(
                "HierarchicalToolsTeam(root_agent_id={:?})",
                team.root_agent_id()
            ),
            None => "HierarchicalToolsTeam(consumed)".to_string(),
        }
    }
}

// ---------------------------------------------------------------- module functions

/// `make_team_session(card, message) -> session_id`.
#[pyfunction]
fn make_team_session(card_json: &str, message_json: &str) -> PyResult<String> {
    let card: TeamCard = serde_json::from_str(card_json)
        .map_err(|e| PyValueError::new_err(format!("card_json: {e}")))?;
    let message: Value = serde_json::from_str(message_json)
        .map_err(|e| PyValueError::new_err(format!("message_json: {e}")))?;
    let session = openjiuwen_core::multi_agent::teams::make_team_session(&card, &message);
    Ok(session.get_session_id().to_string())
}

/// `extract_handoff_signal(result)` — JSON in, JSON signal or `None`.
#[pyfunction]
fn extract_handoff_signal(result_json: &str) -> PyResult<Option<String>> {
    let result: Value = serde_json::from_str(result_json)
        .map_err(|e| PyValueError::new_err(format!("result_json: {e}")))?;
    match openjiuwen_core::multi_agent::teams::extract_handoff_signal(&result, None) {
        Some(signal) => serde_json::to_string(&signal)
            .map(Some)
            .map_err(|e| PyValueError::new_err(format!("serialize handoff signal: {e}"))),
        None => Ok(None),
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyBaseTeam>()?;
    m.add_class::<PyCommunicableAgent>()?;
    m.add_class::<PyContainerAgent>()?;
    m.add_class::<PyHandoffOrchestrator>()?;
    m.add_class::<PyHandoffRequest>()?;
    m.add_class::<PyHandoffTeam>()?;
    m.add_class::<PyHierarchicalTeam>()?;
    m.add_class::<PyHierarchicalToolsTeam>()?;
    m.add_class::<PyMessageEnvelope>()?;
    m.add_class::<PyP2PAbilityManager>()?;
    m.add_class::<PySupervisorAgent>()?;
    m.add_class::<PyTeamConfig>()?;
    m.add_class::<PyTeamRuntime>()?;
    m.add_class::<PyTeamSession>()?;
    m.add_function(wrap_pyfunction!(extract_handoff_signal, m)?)?;
    m.add_function(wrap_pyfunction!(make_team_session, m)?)?;
    Ok(())
}
