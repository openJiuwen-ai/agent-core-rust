//! Session-related Python bindings.
//!
//! Two layers live here:
//! - the flat `openjiuwen.core.session` helpers (`build_key`,
//!   `create_*_session`, the thread-bound current session);
//! - the checkpointer / storage handles (`openjiuwen.core.session.checkpointer`),
//!   which wrap the `openjiuwen_core::store::checkpoint` traits. The
//!   checkpointer hooks take a `CheckpointSession`. They accept a live agent
//!   session or a value-backed view, such as a session id or a dict with
//!   `session_id` and `state`.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyString};
use serde_json::{Map, Value};

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::store::checkpoint::persistence::{
    PersistenceAgentStorage, PersistenceAgentTeamStorage, PersistenceCheckpointer,
    PersistenceCheckpointerProvider, PersistenceWorkflowStorage,
};
use openjiuwen_core::store::checkpoint::{
    self, CheckpointSession, CheckpointerConfig, CheckpointerFactory, CheckpointerProvider,
    GraphStore, SharedCheckpointer, Storage, TYPE_IN_MEMORY, TYPE_PERSISTENCE, TYPE_REDIS,
    TYPE_REDIS_CLUSTER,
};
use openjiuwen_core::store::kv::{InProcessRedisClient, SqliteKVStore};
use openjiuwen_core::store::BaseKVStore;

use crate::util::{arg, arg_value, block, err, value_to_py};

/// `build_key(parts)` — join checkpoint key parts with `:`.
#[pyfunction]
fn build_key(parts: Vec<String>) -> String {
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    openjiuwen_core::store::checkpoint::build_key(&refs)
}

/// `build_key_with_namespace(session_id, namespace, entity_id, suffixes)`.
#[pyfunction]
fn build_key_with_namespace(
    session_id: &str,
    namespace: &str,
    entity_id: &str,
    suffixes: Vec<String>,
) -> String {
    let refs: Vec<&str> = suffixes.iter().map(String::as_str).collect();
    openjiuwen_core::store::checkpoint::build_key_with_namespace(
        session_id, namespace, entity_id, &refs,
    )
}

/// `create_agent_session(session_id=None, agent_id=None) -> session_id`.
#[pyfunction]
#[pyo3(signature = (session_id=None, agent_id=None))]
fn create_agent_session(session_id: Option<&str>, agent_id: Option<&str>) -> String {
    let session = openjiuwen_core::session::create_agent_session(session_id, agent_id);
    session.get_session_id().to_string()
}

/// `create_workflow_session(session_id=None) -> session_id`.
#[pyfunction]
#[pyo3(signature = (session_id=None))]
fn create_workflow_session(session_id: Option<&str>) -> String {
    let id = session_id
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let _ = openjiuwen_core::session::create_workflow_session(Some(&id));
    id
}

/// `create_agent_team_session(session_id=None, envs=None, team_id=None, source_metadata=True)`.
#[pyfunction]
#[pyo3(signature = (session_id=None, envs_json=None, team_id=None, source_metadata=true))]
fn create_agent_team_session(
    session_id: Option<&str>,
    envs_json: Option<&str>,
    team_id: Option<&str>,
    source_metadata: bool,
) -> PyResult<String> {
    let envs: Option<HashMap<String, Value>> = match envs_json {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(text)
            .map_err(|e| PyValueError::new_err(format!("envs_json: {e}")))?,
        _ => None,
    };
    let session = openjiuwen_core::session::create_agent_team_session(
        session_id,
        envs.as_ref(),
        team_id,
        source_metadata,
    );
    Ok(session.get_session_id().to_string())
}

/// `get_current_session() -> session_id | None`.
#[pyfunction]
fn get_current_session() -> Option<String> {
    openjiuwen_core::session::get_current_session()
        .map(|session| session.get_session_id().to_string())
}

/// Bind a session id to the current thread (Python `with_session` primitive).
#[pyfunction]
fn with_session(session_id: &str) -> String {
    let mut session = openjiuwen_core::session::Session::new(Some(session_id));
    session.set_checkpointer(Some(python_checkpointer(None)));
    openjiuwen_core::session::set_current_session(Some(Arc::new(session)));
    session_id.to_string()
}

/// Clear the thread-bound session.
#[pyfunction]
fn clear_current_session() {
    openjiuwen_core::session::clear_current_session();
}

// ---------------------------------------------------------------------------
// Checkpointer (Python `openjiuwen.core.session.checkpointer`)
// ---------------------------------------------------------------------------

/// 工作流恢复时 `InteractiveInput` 写回状态分区的键（core
/// `common::constants::INTERACTIVE_INPUT` 的字面量复刻：该模块 crate 内可见）。
const INTERACTIVE_INPUT_KEY: &str = "__interactive_input__";

/// Value-backed [`CheckpointSession`] for the FFI.
///
/// The checkpointer seam is value-only by design (`store/checkpoint/mod.rs`:
/// "no session-domain type crosses the seam"), so the FFI host supplies this
/// replaceable session view instead of a live `Session`/`WorkflowSession`.
/// It mirrors what the seam reads from a real session: the state map (plus the
/// optional pending-commit map), the three id projections, and the
/// force-delete env flag.
pub(crate) struct FfiSession {
    session_id: String,
    state: Mutex<Map<String, Value>>,
    /// `Some` only when the caller supplied `state_updates` — mirrors a
    /// workflow session's commit buffers (`CheckpointSession::state_updates_map`).
    state_updates: Option<Mutex<Map<String, Value>>>,
    workflow_id: String,
    agent_id: String,
    team_id: String,
    force_delete_workflow_state: bool,
}

impl FfiSession {
    fn new(session_id: &str) -> Self {
        Self {
            session_id: session_id.to_string(),
            state: Mutex::new(Map::new()),
            state_updates: None,
            workflow_id: session_id.to_string(),
            agent_id: session_id.to_string(),
            team_id: session_id.to_string(),
            force_delete_workflow_state: false,
        }
    }

    fn state_map_snapshot(&self) -> Map<String, Value> {
        self.state
            .lock()
            .map(|state| state.clone())
            .unwrap_or_default()
    }
}

impl CheckpointSession for FfiSession {
    fn session_id(&self) -> &str {
        &self.session_id
    }

    fn state_map(&self) -> Map<String, Value> {
        self.state_map_snapshot()
    }

    fn set_state_map(&self, state: Map<String, Value>) {
        if let Ok(mut current) = self.state.lock() {
            *current = state;
        }
    }

    fn update_state(&self, data: Map<String, Value>) -> std::result::Result<(), BaseError> {
        let mut current = self.state.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("session state lock: {e}"))
        })?;
        for (key, value) in data {
            current.insert(key, value);
        }
        Ok(())
    }

    fn state_updates_map(&self) -> Option<Map<String, Value>> {
        self.state_updates
            .as_ref()
            .and_then(|updates| updates.lock().ok().map(|updates| updates.clone()))
    }

    fn set_state_updates_map(&self, updates: Map<String, Value>) {
        if let Some(current) = &self.state_updates {
            if let Ok(mut current) = current.lock() {
                *current = updates;
            }
        }
    }

    /// 与 core `route_interactive_inputs`（`session/internal.rs`）的 `raw_inputs`
    /// 分支同义：把原始输入写入工作流状态分区（键为核心常量
    /// `common::constants::INTERACTIVE_INPUT`，该模块 crate 内可见，此处以
    /// 字面量复刻同一线上键名）。逐节点的 `user_inputs` 需要节点作用域状态，
    /// 值视图无法表达，因此明确报错而不是静默丢弃调用方输入。
    fn seed_interactive_inputs(&self, inputs: &Value) -> std::result::Result<(), BaseError> {
        let Some(fields) = inputs.as_object() else {
            return Err(build_error(
                StatusCode::SessionError,
                "malformed interactive input on workflow resume",
            ));
        };
        if let Some(raw) = fields.get("raw_inputs").filter(|raw| !raw.is_null()) {
            let mut state = self.state.lock().map_err(|e| {
                build_error(StatusCode::SessionError, format!("session state lock: {e}"))
            })?;
            state.insert(INTERACTIVE_INPUT_KEY.to_string(), raw.clone());
            return Ok(());
        }
        let has_node_inputs = fields
            .get("user_inputs")
            .and_then(|value| value.as_object())
            .is_some_and(|user_inputs| !user_inputs.is_empty());
        if has_node_inputs {
            return Err(build_error(
                StatusCode::SessionError,
                "per-node interactive input (user_inputs) needs a live workflow session",
            ));
        }
        Ok(())
    }

    fn force_delete_workflow_state(&self) -> bool {
        self.force_delete_workflow_state
    }

    fn workflow_id(&self) -> &str {
        &self.workflow_id
    }

    fn agent_id(&self) -> &str {
        &self.agent_id
    }

    fn team_id(&self) -> &str {
        &self.team_id
    }
}

/// Parse a Python session view into an [`FfiSession`].
///
/// Accepted shapes (matching how the checkpointer hooks treat a session):
/// - `str` — session id only (workflow / agent / team ids default to it);
/// - `dict` / JSON document — `session_id` (or `id`) plus optional `state`,
///   `state_updates`, `workflow_id`, `agent_id`, `team_id`,
///   `force_delete_workflow_state`.
fn session_view(what: &str, obj: &Bound<'_, PyAny>) -> PyResult<FfiSession> {
    if let Ok(text) = obj.downcast::<PyString>() {
        return Ok(FfiSession::new(text.to_str()?));
    }
    let py = obj.py();
    let value = arg_value(py, what, obj)?;
    let Value::Object(mut fields) = value else {
        return Err(PyTypeError::new_err(format!(
            "{what}: expected a session id or an object with session_id/state"
        )));
    };
    let session_id = fields
        .remove("session_id")
        .or_else(|| fields.remove("id"))
        .and_then(|value| value.as_str().map(str::to_string))
        .ok_or_else(|| PyValueError::new_err(format!("{what}: session_id is required")))?;
    let mut session = FfiSession::new(&session_id);
    session.state = Mutex::new(match fields.remove("state") {
        Some(Value::Object(state)) => state,
        None | Some(Value::Null) => Map::new(),
        Some(other) => {
            return Err(PyValueError::new_err(format!(
                "{what}: state must be a dict, got {other}"
            )))
        }
    });
    if let Some(Value::Object(updates)) = fields.remove("state_updates") {
        session.state_updates = Some(Mutex::new(updates));
    }
    for (field, slot) in [
        ("workflow_id", &mut session.workflow_id),
        ("agent_id", &mut session.agent_id),
        ("team_id", &mut session.team_id),
    ] {
        if let Some(value) = fields
            .remove(field)
            .and_then(|v| v.as_str().map(str::to_string))
        {
            *slot = value;
        }
    }
    session.force_delete_workflow_state = fields
        .remove("force_delete_workflow_state")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    Ok(session)
}

/// 保留真实会话的状态分区及恢复时的原地写回。旧的字符串和字典仍使用值视图。
fn checkpoint_session(obj: &Bound<'_, PyAny>) -> PyResult<Arc<dyn CheckpointSession>> {
    if let Ok(session) = obj.extract::<PyRef<'_, PySession>>() {
        return Ok(session.inner.clone());
    }
    if let Ok(inner) = obj.getattr("_inner") {
        if let Ok(session) = inner.extract::<PyRef<'_, PySession>>() {
            return Ok(session.inner.clone());
        }
    }
    Ok(Arc::new(session_view("session", obj)?))
}

/// The state map a hook left on the session view, as a Python dict.
fn session_state_out(py: Python<'_>, session: &dyn CheckpointSession) -> PyResult<PyObject> {
    value_to_py(py, &Value::Object(session.state_map()))
}

/// An optional Python value (`None` / omitted -> `None`).
fn optional_value(
    py: Python<'_>,
    what: &str,
    obj: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<Value>> {
    match obj {
        Some(obj) if !obj.is_none() => Ok(Some(arg_value(py, what, obj)?)),
        _ => Ok(None),
    }
}

/// Map a Python exception argument onto the core [`BaseError`] the hook takes.
fn exception_of(obj: &Bound<'_, PyAny>) -> PyResult<Option<BaseError>> {
    if obj.is_none() {
        return Ok(None);
    }
    let message: String = match obj.downcast::<PyString>() {
        Ok(text) => text.to_str()?.to_string(),
        Err(_) => obj.str()?.to_string(),
    };
    Ok(Some(build_error(StatusCode::SessionError, message)))
}

/// `Checkpointer` — handle over `openjiuwen_core::store::checkpoint::Checkpointer`.
///
/// `Checkpointer()` wraps a fresh in-memory checkpointer; obtain other backends
/// from `CheckpointerFactory.get_checkpointer` / `CheckpointerFactory.create` /
/// `PersistenceCheckpointer.as_checkpointer`.
#[pyclass(name = "Checkpointer")]
pub struct PyCheckpointer {
    pub(crate) inner: SharedCheckpointer,
}

impl PyCheckpointer {
    pub(crate) fn from_shared(inner: SharedCheckpointer) -> Self {
        Self { inner }
    }
}

#[pymethods]
impl PyCheckpointer {
    #[new]
    fn new() -> Self {
        Self {
            inner: openjiuwen_core::store::checkpoint::default_inmemory(),
        }
    }

    /// `get_thread_id(session)` — `"{session_id}:{workflow_id}"`.
    ///
    /// Python's static method reads the live session; the FFI takes the two ids
    /// directly (workflow id defaults to the session id, matching sessions
    /// without a workflow lineage).
    #[staticmethod]
    #[pyo3(signature = (session_id, workflow_id=None))]
    fn get_thread_id(session_id: &str, workflow_id: Option<&str>) -> String {
        format!("{session_id}:{}", workflow_id.unwrap_or(session_id))
    }

    /// Recover workflow state before execution; returns the restored state map.
    ///
    /// `inputs` is the interactive-resume input (`InteractiveInput` wire shape).
    /// A value-backed session cannot route per-node `user_inputs` back into
    /// node scopes, so that branch errors like any session without interactive
    /// support; `raw_inputs` is applied to the workflow state.
    #[pyo3(signature = (session, inputs=None))]
    fn pre_workflow_execute(
        &self,
        py: Python<'_>,
        session: &Bound<'_, PyAny>,
        inputs: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyObject> {
        let session = checkpoint_session(session)?;
        let inputs = optional_value(py, "inputs", inputs)?;
        py.allow_threads(|| {
            self.inner
                .pre_workflow_execute(session.as_ref(), inputs.as_ref())
        })
        .map_err(err)?;
        session_state_out(py, session.as_ref())
    }

    /// Save on interrupt / exception, clear on completion.
    ///
    /// `exception` accepts an exception object or its message; it is carried as
    /// a core `BaseError` (status `SessionError`).
    #[pyo3(signature = (session, result=None, exception=None))]
    fn post_workflow_execute(
        &self,
        py: Python<'_>,
        session: &Bound<'_, PyAny>,
        result: Option<&Bound<'_, PyAny>>,
        exception: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let session = checkpoint_session(session)?;
        let result = optional_value(py, "result", result)?;
        let exception = match exception {
            Some(obj) => exception_of(obj)?,
            None => None,
        };
        py.allow_threads(|| {
            self.inner
                .post_workflow_execute(session.as_ref(), result.as_ref(), exception.as_ref())
        })
        .map_err(err)
    }

    /// Recover agent state before execution; returns the restored state map.
    #[pyo3(signature = (session, inputs=None))]
    fn pre_agent_execute(
        &self,
        py: Python<'_>,
        session: &Bound<'_, PyAny>,
        inputs: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyObject> {
        let session = checkpoint_session(session)?;
        let inputs = optional_value(py, "inputs", inputs)?;
        py.allow_threads(|| {
            self.inner
                .pre_agent_execute(session.as_ref(), inputs.as_ref())
        })
        .map_err(err)?;
        session_state_out(py, session.as_ref())
    }

    /// Save the agent checkpoint on interrupt.
    fn interrupt_agent_execute(&self, session: &Bound<'_, PyAny>) -> PyResult<()> {
        let inner = checkpoint_session(session)?;
        session
            .py()
            .allow_threads(|| self.inner.interrupt_agent_execute(inner.as_ref()))
            .map_err(err)
    }

    /// Save the agent checkpoint on completion.
    fn post_agent_execute(&self, session: &Bound<'_, PyAny>) -> PyResult<()> {
        let inner = checkpoint_session(session)?;
        session
            .py()
            .allow_threads(|| self.inner.post_agent_execute(inner.as_ref()))
            .map_err(err)
    }

    /// 恢复按团队 ID 保存的全局状态，返回恢复后的状态快照。
    #[pyo3(signature = (session, inputs=None))]
    fn pre_agent_team_execute(
        &self,
        py: Python<'_>,
        session: &Bound<'_, PyAny>,
        inputs: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyObject> {
        let session = checkpoint_session(session)?;
        let inputs = optional_value(py, "inputs", inputs)?;
        py.allow_threads(|| {
            self.inner
                .pre_agent_team_execute(session.as_ref(), inputs.as_ref())
        })
        .map_err(err)?;
        session_state_out(py, session.as_ref())
    }

    /// 保存当前团队的全局状态。
    fn post_agent_team_execute(&self, session: &Bound<'_, PyAny>) -> PyResult<()> {
        let inner = checkpoint_session(session)?;
        session
            .py()
            .allow_threads(|| self.inner.post_agent_team_execute(inner.as_ref()))
            .map_err(err)
    }

    /// Whether any checkpointed state exists for `session_id`.
    fn session_exists(&self, py: Python<'_>, session_id: &str) -> PyResult<bool> {
        let checkpointer = self.inner.clone();
        let session_id = session_id.to_string();
        block(
            py,
            async move { checkpointer.session_exists(&session_id).await },
        )
        .map_err(err)
    }

    /// Release the agent and workflow channel state for `session_id`.
    fn release(&self, py: Python<'_>, session_id: &str) -> PyResult<()> {
        let checkpointer = self.inner.clone();
        let session_id = session_id.to_string();
        block(py, async move { checkpointer.release(&session_id).await }).map_err(err)
    }

    /// 异步检查任意通道是否含有指定会话的检查点。
    fn session_exists_async(&self, py: Python<'_>, session_id: String) -> PyResult<PyObject> {
        let checkpointer = self.inner.clone();
        crate::bridge::into_coroutine(py, async move {
            let exists = checkpointer
                .session_exists(&session_id)
                .await
                .map_err(err)?;
            Ok(Python::with_gil(|py| exists.into_py(py)))
        })
    }

    /// 异步释放指定会话的所有检查点通道。
    fn release_async(&self, py: Python<'_>, session_id: String) -> PyResult<PyObject> {
        let checkpointer = self.inner.clone();
        crate::bridge::into_coroutine(py, async move {
            checkpointer.release(&session_id).await.map_err(err)?;
            Ok(Python::with_gil(|py| py.None()))
        })
    }

    /// The workflow-graph checkpoint store, when the backend has one.
    fn graph_store(&self) -> Option<PyGraphStore> {
        self.inner.graph_store().map(|inner| PyGraphStore { inner })
    }

    fn __repr__(&self) -> String {
        "Checkpointer()".to_string()
    }
}

/// `GraphStore` — `Checkpointer.graph_store()` handle
/// (`openjiuwen_core::store::checkpoint::GraphStore`).
#[pyclass(name = "GraphStore")]
pub struct PyGraphStore {
    pub(crate) inner: Arc<dyn GraphStore>,
}

#[pymethods]
impl PyGraphStore {
    /// `GraphStore()` — a fresh in-memory store (`inmemory::InMemoryStore`).
    #[new]
    fn new() -> Self {
        Self {
            inner: Arc::new(openjiuwen_core::store::checkpoint::inmemory::InMemoryStore::new()),
        }
    }

    /// The blob saved under `(session_id, ns)`, or `None`.
    fn get(&self, py: Python<'_>, session_id: &str, ns: &str) -> PyResult<Option<PyObject>> {
        match self.inner.get(session_id, ns) {
            Some(state) => Ok(Some(value_to_py(py, &state)?)),
            None => Ok(None),
        }
    }

    /// Store `state` under `(session_id, ns)`.
    fn save(
        &self,
        py: Python<'_>,
        session_id: &str,
        ns: &str,
        state: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let state = arg_value(py, "state", state)?;
        self.inner.save(session_id, ns, state);
        Ok(())
    }

    /// Delete one namespaced blob (`ns` given) or the whole session (`None`).
    #[pyo3(signature = (session_id, ns=None))]
    fn delete(&self, session_id: &str, ns: Option<&str>) {
        self.inner.delete(session_id, ns);
    }
}

/// `CheckpointerConfig` — `openjiuwen_core::store::checkpoint::CheckpointerConfig`.
#[pyclass(name = "CheckpointerConfig")]
#[derive(Clone)]
pub struct PyCheckpointerConfig {
    pub(crate) inner: CheckpointerConfig,
}

#[pymethods]
impl PyCheckpointerConfig {
    /// `CheckpointerConfig(type="in_memory", conf={})`.
    #[new]
    #[pyo3(signature = (type_ = None, conf = None, **kwargs))]
    fn new(
        py: Python<'_>,
        type_: Option<&str>,
        conf: Option<&Bound<'_, PyAny>>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        let mut type_name = type_.map(str::to_string);
        let mut conf_map = match conf {
            Some(obj) if !obj.is_none() => arg!(py, "conf", obj)?,
            _ => HashMap::new(),
        };
        if let Some(kwargs) = kwargs {
            if let Some(value) = kwargs.get_item("type")? {
                type_name = Some(value.extract()?);
            }
            if let Some(value) = kwargs.get_item("type_")? {
                type_name = Some(value.extract()?);
            }
            if let Some(value) = kwargs.get_item("conf")? {
                conf_map = arg!(py, "conf", &value)?;
            }
        }
        Ok(Self {
            inner: CheckpointerConfig::with(type_name.as_deref(), Some(conf_map)),
        })
    }

    #[getter]
    #[pyo3(name = "type")]
    fn type_(&self) -> String {
        self.inner.type_().to_string()
    }

    #[setter]
    #[pyo3(name = "type")]
    fn set_type_(&mut self, value: &str) {
        self.inner.set_type(value);
    }

    #[getter]
    fn conf(&self, py: Python<'_>) -> PyResult<PyObject> {
        value_to_py(
            py,
            &Value::Object(self.inner.conf().clone().into_iter().collect()),
        )
    }

    #[setter]
    fn set_conf(&mut self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.inner.set_conf(arg!(py, "conf", value)?);
        Ok(())
    }

    fn __repr__(&self) -> String {
        format!(
            "CheckpointerConfig(type='{}', conf={})",
            self.inner.type_(),
            Value::Object(self.inner.conf().clone().into_iter().collect())
        )
    }

    fn __str__(&self) -> String {
        format!(
            "type='{}' conf={}",
            self.inner.type_(),
            Value::Object(self.inner.conf().clone().into_iter().collect())
        )
    }
}

// Python 的默认内存会话、工厂和内存提供者共享一个后端。独立的 Checkpointer()
// 及匿名调用仍各用自己的内存实例，避免按会话 ID 清理时波及其他宿主。
static PYTHON_MEMORY: LazyLock<SharedCheckpointer> = LazyLock::new(checkpoint::default_inmemory);

struct PythonMemoryProvider;

impl CheckpointerProvider for PythonMemoryProvider {
    fn type_name(&self) -> &str {
        TYPE_IN_MEMORY
    }

    fn create(&self, _conf: &HashMap<String, Value>) -> Result<SharedCheckpointer, BaseError> {
        Ok(Arc::clone(&PYTHON_MEMORY))
    }
}

// Python 允许覆盖默认值，Core 的进程默认值只接受首次安装。将显式配置保留
// 在绑定层，避免影响同进程其他宿主。未覆盖的提供者仍可由 Runner 注册。
#[derive(Default)]
struct PythonCheckpointers {
    default: Option<SharedCheckpointer>,
    by_type: HashMap<String, SharedCheckpointer>,
    providers: HashMap<String, Arc<dyn CheckpointerProvider>>,
}

fn python_checkpointers() -> std::sync::MutexGuard<'static, PythonCheckpointers> {
    static REGISTRY: LazyLock<Mutex<PythonCheckpointers>> = LazyLock::new(Mutex::default);
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

fn python_checkpointer(store_type: Option<&str>) -> SharedCheckpointer {
    let registry = python_checkpointers();
    if let Some(name) = store_type {
        if let Some(cp) = registry.by_type.get(name) {
            return Arc::clone(cp);
        }
        if name == TYPE_IN_MEMORY {
            return Arc::clone(&PYTHON_MEMORY);
        }
    }
    if let Some(cp) = &registry.default {
        return Arc::clone(cp);
    }
    if checkpoint::has_persistent_default() {
        return checkpoint::get_default_checkpointer();
    }
    Arc::clone(&PYTHON_MEMORY)
}

fn create_checkpointer(
    name: &str,
    conf: &HashMap<String, Value>,
) -> Result<SharedCheckpointer, BaseError> {
    // 打开持久化后端时不占用注册表锁。
    let provider = python_checkpointers().providers.get(name).cloned();
    match provider {
        Some(provider) => provider.create(conf),
        None if name == TYPE_IN_MEMORY => PythonMemoryProvider.create(conf),
        None => CheckpointerFactory::create(name, conf),
    }
}

/// `CheckpointerProvider` — handle over a core provider.
///
/// Python's `CheckpointerProvider` is an ABC for subclassing; the FFI exposes
/// the built-in providers core ships: `"in_memory"` and `"persistence"`
/// (with an optional kv store).
#[pyclass(name = "CheckpointerProvider")]
pub struct PyCheckpointerProvider {
    pub(crate) inner: Arc<dyn CheckpointerProvider>,
}

#[pymethods]
impl PyCheckpointerProvider {
    /// `CheckpointerProvider(type_name="persistence", kv_store=None)`.
    #[new]
    #[pyo3(signature = (type_name = "persistence", kv_store = None))]
    fn new(type_name: &str, kv_store: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let provider: Arc<dyn CheckpointerProvider> = match type_name.trim() {
            TYPE_IN_MEMORY => Arc::new(PythonMemoryProvider),
            "persistence" | "redis" | "redis_checkpointer_cluster" => {
                let provider = match kv_store {
                    Some(obj) if !obj.is_none() => {
                        PersistenceCheckpointerProvider::with_kv_store(kv_store_arg(obj)?)
                    }
                    _ => PersistenceCheckpointerProvider::new(),
                };
                Arc::new(provider)
            }
            other => {
                return Err(PyValueError::new_err(format!(
                    "unknown checkpointer provider type: {other:?} \
                     (expected 'in_memory' or 'persistence')"
                )))
            }
        };
        Ok(Self { inner: provider })
    }

    /// The provider type name (`"in_memory"` / `"persistence"`).
    #[getter]
    fn type_name(&self) -> String {
        self.inner.type_name().to_string()
    }

    /// Build a checkpointer from a config dict (Python: `async create(conf)`).
    #[pyo3(signature = (conf=None))]
    fn create(&self, py: Python<'_>, conf: Option<&Bound<'_, PyAny>>) -> PyResult<PyCheckpointer> {
        let conf: HashMap<String, Value> = match conf {
            Some(obj) if !obj.is_none() => arg!(py, "conf", obj)?,
            _ => HashMap::new(),
        };
        self.inner
            .create(&conf)
            .map(PyCheckpointer::from_shared)
            .map_err(err)
    }
}

/// `CheckpointerFactory` — Python's provider registry and session defaults.
#[pyclass(name = "CheckpointerFactory")]
pub struct PyCheckpointerFactory;

#[pymethods]
impl PyCheckpointerFactory {
    #[new]
    fn new() -> Self {
        Self
    }

    /// Register `provider` under `name` (overwrites, Java parity).
    #[staticmethod]
    fn register(provider_name: &str, provider: &Bound<'_, PyAny>) -> PyResult<()> {
        let provider = provider.extract::<PyRef<'_, PyCheckpointerProvider>>()?;
        let mut registry = python_checkpointers();
        let providers = &mut registry.providers;
        providers.insert(provider_name.to_owned(), Arc::clone(&provider.inner));
        // 保持 Core 对 Redis 提供者的别名解析顺序，已注册的别名优先。
        if matches!(
            provider_name,
            TYPE_PERSISTENCE | TYPE_REDIS | TYPE_REDIS_CLUSTER
        ) {
            for alias in [TYPE_REDIS, TYPE_REDIS_CLUSTER] {
                providers
                    .entry(alias.to_owned())
                    .or_insert_with(|| Arc::clone(&provider.inner));
            }
        }
        Ok(())
    }

    /// `create(checkpointer_conf)` — a checkpointer for a `CheckpointerConfig`
    /// (or a type name plus optional conf dict).
    #[staticmethod]
    #[pyo3(signature = (config, conf=None))]
    fn create(
        py: Python<'_>,
        config: &Bound<'_, PyAny>,
        conf: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyCheckpointer> {
        if let Ok(config) = config.extract::<PyRef<'_, PyCheckpointerConfig>>() {
            return create_checkpointer(config.inner.type_(), config.inner.conf())
                .map(PyCheckpointer::from_shared)
                .map_err(err);
        }
        let type_name: &str = config.extract().map_err(|_| {
            PyTypeError::new_err("config must be a CheckpointerConfig or a provider type name")
        })?;
        let conf: HashMap<String, Value> = match conf {
            Some(obj) if !obj.is_none() => arg!(py, "conf", obj)?,
            _ => HashMap::new(),
        };
        create_checkpointer(type_name, &conf)
            .map(PyCheckpointer::from_shared)
            .map_err(err)
    }

    /// Set the default for new Python sessions. None clears the override.
    #[staticmethod]
    #[pyo3(signature = (checkpointer))]
    fn set_default_checkpointer(checkpointer: Option<&PyCheckpointer>) {
        python_checkpointers().default = checkpointer.map(|cp| Arc::clone(&cp.inner));
    }

    /// Bind a pre-built checkpointer to `store_type`.
    #[staticmethod]
    fn set_checkpointer(store_type: &str, checkpointer: &PyCheckpointer) {
        python_checkpointers()
            .by_type
            .insert(store_type.to_owned(), Arc::clone(&checkpointer.inner));
    }

    /// Resolve a checkpointer for `store_type` (default: the in-memory fallback).
    #[staticmethod]
    #[pyo3(signature = (store_type=None))]
    fn get_checkpointer(store_type: Option<&str>) -> PyCheckpointer {
        PyCheckpointer::from_shared(python_checkpointer(store_type))
    }
}

/// `PersistenceCheckpointer` — the KV-backed checkpointer
/// (`openjiuwen_core::store::checkpoint::persistence::PersistenceCheckpointer`).
#[pyclass(name = "PersistenceCheckpointer")]
pub struct PyPersistenceCheckpointer {
    pub(crate) inner: Arc<PersistenceCheckpointer>,
}

impl PyPersistenceCheckpointer {
    fn shared(&self) -> SharedCheckpointer {
        self.inner.clone()
    }
}

#[pymethods]
impl PyPersistenceCheckpointer {
    /// `PersistenceCheckpointer(kv_store=None)`.
    ///
    /// `kv_store` is `None` / `"memory"` (a shared in-process KV store) or
    /// `"sqlite:<path>"`.
    #[new]
    #[pyo3(signature = (kv_store=None))]
    fn new(kv_store: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let kv = match kv_store {
            Some(obj) if !obj.is_none() => kv_store_arg(obj)?,
            _ => default_kv_store(),
        };
        Ok(Self {
            inner: Arc::new(PersistenceCheckpointer::new(kv)),
        })
    }

    /// This checkpointer as a plain `Checkpointer` handle.
    fn as_checkpointer(&self) -> PyCheckpointer {
        PyCheckpointer::from_shared(self.shared())
    }

    /// Synchronous existence check (prefix scan over `session_id:`).
    fn session_exists_sync(&self, session_id: &str) -> bool {
        self.inner.session_exists_sync(session_id)
    }

    /// The workflow-graph checkpoint store.
    fn graph_store(&self) -> Option<PyGraphStore> {
        self.shared()
            .graph_store()
            .map(|inner| PyGraphStore { inner })
    }
}

/// `Storage` — agent / agent-team / workflow state storage
/// (`openjiuwen_core::store::checkpoint::Storage`).
///
/// Python's `Storage` is an ABC; the FFI constructs the core persistence
/// storages by kind: `"agent"`, `"agent_team"` (or `"team"`), `"workflow"`.
#[pyclass(name = "Storage")]
pub struct PyStorage {
    pub(crate) inner: Arc<dyn Storage>,
}

#[pymethods]
impl PyStorage {
    /// `Storage(kind="agent", kv_store=None)`.
    #[new]
    #[pyo3(signature = (kind = "agent", kv_store = None))]
    fn new(kind: &str, kv_store: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let kv = match kv_store {
            Some(obj) if !obj.is_none() => kv_store_arg(obj)?,
            _ => default_kv_store(),
        };
        let storage: Arc<dyn Storage> = match kind.trim() {
            "agent" => Arc::new(PersistenceAgentStorage::new(kv)),
            "agent_team" | "team" => Arc::new(PersistenceAgentTeamStorage::new(kv)),
            "workflow" => Arc::new(PersistenceWorkflowStorage::new(kv)),
            other => {
                return Err(PyValueError::new_err(format!(
                    "unknown storage kind: {other:?} \
                     (expected 'agent', 'agent_team' or 'workflow')"
                )))
            }
        };
        Ok(Self { inner: storage })
    }

    /// Persist the session's state map.
    fn save(&self, session: &Bound<'_, PyAny>) -> PyResult<()> {
        let session = session_view("session", session)?;
        self.inner.save(&session).map_err(err)
    }

    /// Restore the session's state map; returns the restored state.
    #[pyo3(signature = (session, inputs=None))]
    fn recover(
        &self,
        py: Python<'_>,
        session: &Bound<'_, PyAny>,
        inputs: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyObject> {
        let session = session_view("session", session)?;
        let inputs = optional_value(py, "inputs", inputs)?;
        self.inner.recover(&session, inputs.as_ref()).map_err(err)?;
        session_state_out(py, &session)
    }

    /// Clear by id. Core's `Storage::clear` is a documented no-op (Java parity:
    /// clearing needs the entity id *and* the session id — the real clear is
    /// the checkpointer's `release`).
    fn clear(&self, session_id: &str) -> PyResult<()> {
        self.inner.clear(session_id).map_err(err)
    }

    /// Whether a checkpoint exists for the session.
    fn exists(&self, session: &Bound<'_, PyAny>) -> PyResult<bool> {
        let session = session_view("session", session)?;
        self.inner.is_exists(&session).map_err(err)
    }
}

/// Process-wide in-process KV store shared by the default constructors, so a
/// `PersistenceCheckpointer()` and a `Storage()` see the same data.
fn default_kv_store() -> Arc<dyn BaseKVStore> {
    static DEFAULT: OnceLock<Arc<dyn BaseKVStore>> = OnceLock::new();
    DEFAULT
        .get_or_init(|| Arc::new(InProcessRedisClient::default()))
        .clone()
}

/// Parse a `kv_store` argument: `"memory"` / `"in_process"` or `"sqlite:<path>"`.
fn kv_store_arg(obj: &Bound<'_, PyAny>) -> PyResult<Arc<dyn BaseKVStore>> {
    let spec: String = obj.extract().map_err(|_| {
        PyTypeError::new_err("kv_store must be 'memory'/'in_process' or 'sqlite:<path>'")
    })?;
    let spec = spec.trim();
    match spec {
        "" | "memory" | "in_process" | "in-memory" => Ok(default_kv_store()),
        _ => match spec.strip_prefix("sqlite:") {
            Some(path) if !path.is_empty() => SqliteKVStore::new(path)
                .map(|store| Arc::new(store) as Arc<dyn BaseKVStore>)
                .map_err(|e| PyValueError::new_err(format!("kv_store: {e}"))),
            _ => Err(PyValueError::new_err(format!(
                "kv_store must be 'memory'/'in_process' or 'sqlite:<path>', got {spec:?}"
            ))),
        },
    }
}

// ---------------------------------------------------------------- single_agent API
//
// `openjiuwen.core.single_agent` carriers: the `Session` handle, the
// `BaseAgent` facade and the tool-call interrupt request. The concrete agent
// behind `BaseAgent` is the core `ReActAgent` — the only concrete
// `dyn BaseAgent` the core exposes — so `BaseAgent(card)` behaves like
// `ReActAgent(card)` for the trait surface bound here.

/// Python `Session._normalize_output_stream` (`session/agent.py:412`): a
/// document carrying the `type` / `index` / `payload` triple is taken as an
/// [`OutputSchema`](openjiuwen_core::session::OutputSchema) as-is; anything
/// else is wrapped into a `message` frame.
fn session_output_schema(value: Value) -> PyResult<openjiuwen_core::session::OutputSchema> {
    let is_schema = matches!(
        &value,
        Value::Object(map)
            if map.contains_key("type") && map.contains_key("index") && map.contains_key("payload")
    );
    if is_schema {
        return serde_json::from_value(value)
            .map_err(|e| PyValueError::new_err(format!("data: {e}")));
    }
    Ok(openjiuwen_core::session::OutputSchema::new(
        "message", 0, value,
    ))
}

type StreamReceiver = tokio::sync::mpsc::Receiver<openjiuwen_core::session::OutputSchema>;
pub(crate) type SessionReceiver = Arc<tokio::sync::Mutex<StreamReceiver>>;

/// 在两次读取之间也持有接收器，避免其他迭代器或 Agent 消费半条消息流。
#[pyclass]
struct SessionStreamReader {
    receiver: Arc<Mutex<Option<tokio::sync::OwnedMutexGuard<StreamReceiver>>>>,
}

#[pymethods]
impl SessionStreamReader {
    /// 收到结束标记后返回 None，不把内部控制帧暴露给 Python。
    fn read(&self, py: Python<'_>) -> PyResult<PyObject> {
        let receiver = Arc::clone(&self.receiver);
        crate::bridge::into_coroutine(py, async move {
            // 只在 poll 期间短暂加锁。取消时 Python 可以同步归还接收器，
            // 无需等到 Tokio 调度被取消的任务并销毁其 future。
            let frame = std::future::poll_fn(|cx| {
                let mut guard = receiver.lock().unwrap_or_else(|e| e.into_inner());
                match guard.as_mut() {
                    Some(rx) => rx.poll_recv(cx),
                    None => std::task::Poll::Ready(None),
                }
            })
            .await;
            Python::with_gil(|py| match frame {
                Some(chunk) if chunk.type_ != "end_frame" => crate::util::to_py!(py, &chunk),
                _ => Ok(py.None()),
            })
        })
    }

    /// 即使等待中的读取任务尚未销毁，也立即解除独占。
    fn close(&self) {
        self.receiver
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
}

/// `openjiuwen.core.single_agent.Session` — the agent session carrier.
///
/// Construction mirrors Python's `Session(session_id=None, envs=None,
/// card=None)`: a missing id gets a fresh UUID, `envs` seed the session
/// config, and `card` supplies the owner agent id. The Python wrapper keeps
/// process-local stream writers and cache runtimes outside the Rust handle.
#[pyclass(name = "Session")]
pub struct PySession {
    pub(crate) receiver: SessionReceiver,
    pub(crate) inner: Arc<openjiuwen_core::session::Session>,
}

#[pymethods]
impl PySession {
    #[new]
    #[pyo3(signature = (session_id=None, envs=None, card=None, *, agent_id=None,
        checkpointer=None, close_stream_on_post_run=true, source_metadata=None))]
    fn new(
        py: Python<'_>,
        session_id: Option<&str>,
        envs: Option<&Bound<'_, PyAny>>,
        card: Option<&Bound<'_, PyAny>>,
        agent_id: Option<String>,
        checkpointer: Option<&PyCheckpointer>,
        close_stream_on_post_run: bool,
        source_metadata: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let card: Option<openjiuwen_core::agents::AgentCard> = match card {
            Some(obj) if !obj.is_none() => Some(crate::util::arg!(py, "card", obj)?),
            _ => None,
        };
        let agent_id = agent_id.or_else(|| card.as_ref().map(|card| card.id().to_string()));
        let metadata = match source_metadata {
            Some(obj) => crate::util::arg!(py, "source_metadata", obj)?,
            None => Map::new(),
        };
        let mut session = match agent_id {
            Some(id) => openjiuwen_core::session::Session::with_agent(session_id, &id),
            None => openjiuwen_core::session::Session::new(session_id),
        }
        .with_stream_options(close_stream_on_post_run, metadata);
        let backend = checkpointer
            .map(|cp| Arc::clone(&cp.inner))
            .unwrap_or_else(|| python_checkpointer(None));
        session.set_checkpointer(Some(backend));
        if let Some(envs) = envs {
            if !envs.is_none() {
                let envs: HashMap<String, Value> = crate::util::arg!(py, "envs", envs)?;
                session.config().set_envs(&envs);
            }
        }
        let rx = session
            .take_stream_rx()
            .ok_or_else(|| PyRuntimeError::new_err("session receiver already taken"))?;
        Ok(Self {
            inner: Arc::new(session),
            receiver: Arc::new(tokio::sync::Mutex::new(rx)),
        })
    }

    /// `get_session_id()` — the session id.
    fn get_session_id(&self) -> String {
        self.inner.get_session_id().to_string()
    }

    #[getter]
    fn agent_id(&self) -> Option<String> {
        self.inner.agent_id().map(str::to_string)
    }

    /// 获取当前会话使用的检查点后端，自动会话也可能有独立后端。
    fn checkpointer(&self) -> Option<PyCheckpointer> {
        self.inner.checkpointer().map(PyCheckpointer::from_shared)
    }

    /// 为缓存亲和配置写入宿主绑定的父会话 ID。
    fn _bind_parent(&self, parent: String) {
        self.inner
            .config()
            .set_env("kv_cache_affinity_parent_session_id", Value::String(parent));
    }

    /// `get_env(key, default=None)` — read one config env value.
    #[pyo3(signature = (key, default=None))]
    fn get_env(
        &self,
        py: Python<'_>,
        key: &str,
        default: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyObject> {
        if let Some(value) = self.inner.config().get_env(key) {
            return value_to_py(py, &value);
        }
        match default {
            Some(obj) => Ok(obj.to_object(py)),
            None => Ok(py.None()),
        }
    }

    /// 读取当前会话配置的环境变量快照，包含宿主创建会话时写入的值。
    fn get_envs(&self, py: Python<'_>) -> PyResult<PyObject> {
        crate::util::to_py!(py, &self.inner.config().get_envs())
    }

    /// `update_state(data)` — merge `data` into the session global state.
    fn update_state(&self, py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<()> {
        let data: HashMap<String, Value> = crate::util::arg!(py, "data", data)?;
        <openjiuwen_core::session::Session as openjiuwen_core::session::SessionApi>::update_state(
            self.inner.as_ref(),
            &data,
        )
        .map_err(err)
    }

    /// `get_state(key=None)` — one global value, or the whole global map.
    #[pyo3(signature = (key=None))]
    fn get_state(&self, py: Python<'_>, key: Option<&str>) -> PyResult<PyObject> {
        match key {
            Some(key) => match self.inner.get_state(key) {
                Some(value) => value_to_py(py, &value),
                None => Ok(py.None()),
            },
            None => crate::util::to_py!(py, &self.inner.dump_state()),
        }
    }

    /// `dump_state()` — snapshot of the session global state.
    fn dump_state(&self, py: Python<'_>) -> PyResult<PyObject> {
        crate::util::to_py!(py, &self.inner.dump_state())
    }

    /// `write_stream(data)` — emit one output frame.
    fn write_stream(&self, py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<()> {
        let value = arg_value(py, "data", data)?;
        let schema = session_output_schema(value)?;
        let session = Arc::clone(&self.inner);
        block(py, async move { session.write_stream(schema).await })
            .map_err(|e| PyRuntimeError::new_err(format!("write_stream: {e}")))
    }

    /// `write_custom_stream(data)` — emit one custom frame.
    fn write_custom_stream(&self, py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<()> {
        let value = arg_value(py, "data", data)?;
        let session = Arc::clone(&self.inner);
        block(py, async move { session.write_custom_stream(value).await })
            .map_err(|e| PyRuntimeError::new_err(format!("write_custom_stream: {e}")))
    }

    /// 在 Tokio 上等待流队列可写，不阻塞负责消费流的 Python 事件循环。
    fn write_stream_async(&self, py: Python<'_>, data: &Bound<'_, PyAny>) -> PyResult<PyObject> {
        let schema = session_output_schema(arg_value(py, "data", data)?)?;
        let session = Arc::clone(&self.inner);
        crate::bridge::into_coroutine(py, async move {
            session
                .write_stream(schema)
                .await
                .map_err(PyRuntimeError::new_err)?;
            Ok(Python::with_gil(|py| py.None()))
        })
    }

    /// 将自定义流数据异步写入会话。
    fn write_custom_stream_async(
        &self,
        py: Python<'_>,
        data: &Bound<'_, PyAny>,
    ) -> PyResult<PyObject> {
        let value = arg_value(py, "data", data)?;
        let session = Arc::clone(&self.inner);
        crate::bridge::into_coroutine(py, async move {
            session
                .write_custom_stream(value)
                .await
                .map_err(PyRuntimeError::new_err)?;
            Ok(Python::with_gil(|py| py.None()))
        })
    }

    /// 流迭代器和 Agent 运行期共享同一接收器，重复消费时立即报错。
    fn _stream_reader(&self) -> PyResult<SessionStreamReader> {
        let guard = self.receiver.clone().try_lock_owned().map_err(|_| {
            PyRuntimeError::new_err("session stream already has an active consumer")
        })?;
        Ok(SessionStreamReader {
            receiver: Arc::new(Mutex::new(Some(guard))),
        })
    }

    /// 结束当前输出流，不提交检查点。
    fn close_stream_async(&self, py: Python<'_>) -> PyResult<PyObject> {
        let session = Arc::clone(&self.inner);
        crate::bridge::into_coroutine(py, async move {
            session.close_stream().await;
            Ok(Python::with_gil(|py| py.None()))
        })
    }

    /// 保存当前会话状态，不关闭输出流。
    fn commit_async(&self, py: Python<'_>) -> PyResult<PyObject> {
        let session = Arc::clone(&self.inner);
        crate::bridge::into_coroutine(py, async move {
            session.commit().map_err(err)?;
            Ok(Python::with_gil(|py| py.None()))
        })
    }

    /// `pre_run(inputs=None)` — checkpointer `pre_agent_execute` hook. Idempotent.
    #[pyo3(signature = (inputs=None))]
    fn pre_run(&self, py: Python<'_>, inputs: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let inputs = match inputs {
            Some(obj) if !obj.is_none() => Some(arg_value(py, "inputs", obj)?),
            _ => None,
        };
        let session = Arc::clone(&self.inner);
        block(py, async move { session.pre_run(inputs).await }).map_err(err)
    }

    /// `pre_run_async(inputs=None)` — 原生协程入口（跨事件循环可复用）。
    #[pyo3(signature = (inputs=None))]
    fn pre_run_async(
        &self,
        py: Python<'_>,
        inputs: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyObject> {
        let inputs = match inputs {
            Some(obj) if !obj.is_none() => Some(arg_value(py, "inputs", obj)?),
            _ => None,
        };
        let session = Arc::clone(&self.inner);
        crate::bridge::into_coroutine(py, async move {
            session.pre_run(inputs).await.map_err(err)?;
            Ok(Python::with_gil(|py| py.None()))
        })
    }

    /// `post_run()` — close the stream (standalone sessions) then commit. Idempotent.
    fn post_run(&self, py: Python<'_>) -> PyResult<()> {
        let session = Arc::clone(&self.inner);
        block(py, async move { session.post_run().await }).map_err(err)
    }

    /// `post_run_async()` — 原生协程入口（跨事件循环可复用）。
    fn post_run_async(&self, py: Python<'_>) -> PyResult<PyObject> {
        let session = Arc::clone(&self.inner);
        crate::bridge::into_coroutine(py, async move {
            session.post_run().await.map_err(err)?;
            Ok(Python::with_gil(|py| py.None()))
        })
    }

    fn __repr__(&self) -> String {
        format!("Session(id={:?})", self.inner.get_session_id())
    }
}

/// `openjiuwen.core.single_agent.BaseAgent` — the agent base facade.
///
/// The core `BaseAgent` is a trait; this handle backs it with the core
/// `ReActAgent` so the trait surface (`card`, `register_skill`) is callable
/// from Python. `invoke` / `stream` stay on the `ReActAgent` handle, which
/// already binds them.
#[pyclass(name = "BaseAgent")]
pub struct PyBaseAgent {
    inner: Box<dyn openjiuwen_core::agents::BaseAgent>,
}

#[pymethods]
impl PyBaseAgent {
    /// `BaseAgent(card, config=None)`; `card` / `config` are dicts or JSON.
    #[new]
    #[pyo3(signature = (card, config=None))]
    fn new(
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        config: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let card: openjiuwen_core::agents::AgentCard = crate::util::arg!(py, "card", card)?;
        let agent = match config {
            Some(obj) if !obj.is_none() => {
                let (cfg, options) = crate::agent::parse_agent_config(py, obj)?;
                let mut agent = openjiuwen_core::agents::ReActAgent::new(card);
                agent.configure_execution(Some(options)).configure(cfg);
                agent
            }
            _ => openjiuwen_core::agents::ReActAgent::new(card),
        };
        Ok(Self {
            inner: Box::new(agent),
        })
    }

    #[getter]
    fn card(&self, py: Python<'_>) -> PyResult<PyObject> {
        crate::util::to_py!(py, self.inner.card())
    }

    #[getter]
    fn agent_id(&self) -> String {
        self.inner.card().id().to_string()
    }

    /// `register_skill(skill_path)` — a path (`str`) or a list of paths.
    fn register_skill(&mut self, py: Python<'_>, skill_path: &Bound<'_, PyAny>) -> PyResult<()> {
        // A plain `str` is a filesystem path, not a JSON document, so it is
        // taken literally; every other shape goes through the JSON bridge.
        let value: Value = match skill_path.downcast::<pyo3::types::PyString>() {
            Ok(text) => Value::String(text.to_str()?.to_string()),
            Err(_) => arg_value(py, "skill_path", skill_path)?,
        };
        self.inner.register_skill(&value);
        Ok(())
    }

    fn __repr__(&self) -> String {
        format!("BaseAgent(id={:?})", self.inner.card().id())
    }
}

/// `ToolCallInterruptRequest.from_tool_call(request, tool_call)`.
///
/// Returns the core [`ToolCallInterruptRequest`](openjiuwen_core::agents::ToolCallInterruptRequest)
/// document: the base interrupt fields plus `tool_call_id` / `tool_name`. The
/// Python-only extras (`tool_args` / `index` / `metadata`) are added by the
/// Python wrapper, which calls this function for the core-owned fields.
#[pyfunction]
#[pyo3(signature = (request=None, tool_call=None))]
fn tool_call_interrupt_request_from_tool_call(
    py: Python<'_>,
    request: Option<&Bound<'_, PyAny>>,
    tool_call: Option<&Bound<'_, PyAny>>,
) -> PyResult<PyObject> {
    let request: Option<openjiuwen_core::agents::InterruptRequest> = match request {
        Some(obj) if !obj.is_none() => Some(crate::util::arg!(py, "request", obj)?),
        _ => None,
    };
    let tool_call: Option<openjiuwen_core::models::ToolCall> = match tool_call {
        Some(obj) if !obj.is_none() => {
            let mut value = arg_value(py, "tool_call", obj)?;
            if let Some(map) = value.as_object_mut() {
                // Python tool calls carry `arguments` as parsed JSON; the core
                // `ToolCall` keeps the OpenAI wire form (a JSON string).
                if let Some(arguments) = map.get("arguments") {
                    if !arguments.is_string() {
                        map.insert("arguments".into(), Value::String(arguments.to_string()));
                    }
                }
            }
            Some(
                serde_json::from_value(value)
                    .map_err(|e| PyValueError::new_err(format!("tool_call: {e}")))?,
            )
        }
        _ => None,
    };
    let enriched = openjiuwen_core::agents::ToolCallInterruptRequest::from_tool_call(
        request.as_ref(),
        tool_call.as_ref(),
    );
    crate::util::to_py!(py, &enriched)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(build_key, m)?)?;
    m.add_function(wrap_pyfunction!(build_key_with_namespace, m)?)?;
    m.add_function(wrap_pyfunction!(create_agent_session, m)?)?;
    m.add_function(wrap_pyfunction!(create_workflow_session, m)?)?;
    m.add_function(wrap_pyfunction!(create_agent_team_session, m)?)?;
    m.add_function(wrap_pyfunction!(get_current_session, m)?)?;
    m.add_function(wrap_pyfunction!(with_session, m)?)?;
    m.add_function(wrap_pyfunction!(clear_current_session, m)?)?;
    m.add_class::<PySession>()?;
    m.add_class::<PyBaseAgent>()?;
    m.add_function(wrap_pyfunction!(
        tool_call_interrupt_request_from_tool_call,
        m
    )?)?;
    m.add_class::<PyCheckpointer>()?;
    m.add_class::<PyCheckpointerConfig>()?;
    m.add_class::<PyCheckpointerFactory>()?;
    m.add_class::<PyCheckpointerProvider>()?;
    m.add_class::<PyPersistenceCheckpointer>()?;
    m.add_class::<PyStorage>()?;
    m.add_class::<PyGraphStore>()?;
    Ok(())
}
