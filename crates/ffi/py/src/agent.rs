//! 常驻有状态 `RustReActAgent` PyO3 绑定。
//!
//! 持有 `Arc<tokio::sync::Mutex<openjiuwen_core::agents::ReActAgent>>`，将
//! `configure` / `set_llm` / `ability_manager` / `prompt_builder` / `register_rail` /
//! `invoke` / `stream` 以原生协程 + 有状态句柄形式暴露给 `openjiuwen_py.single_agent`。

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use pyo3::exceptions::{PyRuntimeError, PyStopAsyncIteration, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use serde_json::Value;

use openjiuwen_core::agents::rail::{AgentRail, InvocationContext};
use openjiuwen_core::agents::{
    AbilityManager, AgentCard, BaseAgent, PromptSection, ReActAgent, ReActConfig,
};
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::session::{OutputSchema, Session};

use crate::bridge;
use crate::rail_bridge::{PyInvokeState, PyRailBridge, PY_INVOKE_STATE_KEY};
use crate::session::{PySession, SessionReceiver};
use crate::tool_bridge::{read_card, PyToolBridge, PythonDispatch};
use crate::util::{arg, arg_value, block, err, to_py, value_to_py};

/// 从 `inputs` 参数提取 `(query, conversation_id, query_payload)`。
fn parse_invoke_inputs(
    py: Python<'_>,
    inputs: &Bound<'_, PyAny>,
) -> PyResult<(String, Option<String>, Option<Value>)> {
    if let Ok(text) = inputs.extract::<String>() {
        return Ok((text, None, None));
    }
    let value = arg_value(py, "inputs", inputs)?;
    match value {
        Value::String(text) => Ok((text, None, None)),
        Value::Object(ref map) => {
            let query_val = map.get("query");
            let query = match query_val {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            };
            let conversation_id = map
                .get("conversation_id")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            Ok((query, conversation_id, Some(value)))
        }
        other => Ok((other.to_string(), None, Some(other))),
    }
}

/// 解析 `session` 参数：支持 Python `openjiuwen_py.session.Session`（带 `_inner`）或底层 `_rust.Session`。
fn extract_core_session(obj: &Bound<'_, PyAny>) -> PyResult<(Arc<Session>, SessionReceiver)> {
    if let Ok(py_sess) = obj.extract::<PyRef<'_, PySession>>() {
        return Ok((Arc::clone(&py_sess.inner), Arc::clone(&py_sess.receiver)));
    }
    if let Ok(inner) = obj.getattr("_inner") {
        if let Ok(py_sess) = inner.extract::<PyRef<'_, PySession>>() {
            return Ok((Arc::clone(&py_sess.inner), Arc::clone(&py_sess.receiver)));
        }
    }
    Err(PyValueError::new_err(
        "session must be an openjiuwen_py Session instance or None",
    ))
}

/// 常驻有状态 Rust `ReActAgent` 句柄。
#[pyclass(name = "RustReActAgent")]
pub struct PyRustReActAgent {
    inner: Arc<tokio::sync::Mutex<ReActAgent>>,
    // 只在持有 inner 锁时登记或销毁标记。清理后同名会话会分配新的标记。
    context_lifetimes: Mutex<HashMap<String, Arc<()>>>,
    card: AgentCard,
    config: Mutex<ReActConfig>,
    prompt: Mutex<(String, HashSet<String>)>,
}

impl PyRustReActAgent {
    // Python 同步入口不能阻塞等待正在调用 Python 回调的 Agent。
    fn idle(&self) -> PyResult<tokio::sync::MutexGuard<'_, ReActAgent>> {
        self.inner
            .try_lock()
            .map_err(|_| PyRuntimeError::new_err("ReActAgent is running"))
    }

    fn prepare_run(
        &self,
        py: Python<'_>,
        inputs: &Bound<'_, PyAny>,
        session: Option<&Bound<'_, PyAny>>,
        py_agent: Option<PyObject>,
        py_session: Option<PyObject>,
        streaming: bool,
    ) -> PyResult<AgentRun> {
        let (query, conversation_id, query_payload) = parse_invoke_inputs(py, inputs)?;
        let session = session.filter(|s| !s.is_none());
        let managed = session.is_none();
        let session = match session {
            Some(session) => session.clone(),
            None => {
                let kwargs = PyDict::new_bound(py);
                kwargs.set_item("session_id", conversation_id)?;
                kwargs.set_item("agent_id", self.card.id())?;
                if let Some(parent) = query_payload
                    .as_ref()
                    .and_then(|v| v.get("parent_session_id"))
                    .and_then(Value::as_str)
                {
                    kwargs.set_item("parent_session_id", parent)?;
                }
                py.import_bound("openjiuwen_py.session")?
                    .getattr("create_agent_session")?
                    .call((), Some(&kwargs))?
            }
        };
        let (core_session, receiver) = extract_core_session(&session)?;
        let invoke_state = Arc::new(PyInvokeState::new(
            py,
            py_agent,
            Some(py_session.unwrap_or_else(|| session.unbind())),
            streaming,
            query_payload.as_ref(),
        )?);
        Ok(AgentRun {
            inner: Arc::clone(&self.inner),
            core_session,
            receiver,
            managed,
            streaming,
            query,
            query_payload,
            invoke_state,
        })
    }
}

fn dispatch(agent: &mut ReActAgent) -> Option<&mut PythonDispatch> {
    agent.tool_dispatch_mut()?.as_any_mut().downcast_mut()
}

fn snapshot(agent: &ReActAgent) -> (String, HashSet<String>) {
    let builder = agent.prompt_builder();
    (
        builder.build(),
        builder.get_all_sections().into_keys().collect(),
    )
}

#[pymethods]
impl PyRustReActAgent {
    #[new]
    #[pyo3(signature = (card, config=None, *, managed_dispatch=false))]
    fn new(
        py: Python<'_>,
        card: &Bound<'_, PyAny>,
        config: Option<&Bound<'_, PyAny>>,
        managed_dispatch: bool,
    ) -> PyResult<Self> {
        let card: AgentCard = arg!(py, "card", card)?;
        let config: Option<ReActConfig> = match config {
            Some(obj) if !obj.is_none() => Some(arg!(py, "config", obj)?),
            _ => None,
        };
        let stored_cfg = config.clone().unwrap_or_default();
        let mut agent = match config {
            Some(cfg) => ReActAgent::with_config(card.clone(), cfg),
            None => ReActAgent::new(card.clone()),
        };
        // 禁止注入内部键 `_ojw_host_tool_call_id`、禁用全局工具回退。
        agent.ability_manager_mut().inject_host_tool_call_id(false);
        agent.ability_manager_mut().allow_global_tools(false);

        if managed_dispatch {
            let mut manager = openjiuwen_core::agents::BaseAbilityManager::new();
            manager.inject_host_tool_call_id(false);
            manager.allow_global_tools(false);
            agent.set_tool_dispatch(Box::new(PythonDispatch(manager)));
        }
        Ok(Self {
            prompt: Mutex::new(snapshot(&agent)),
            inner: Arc::new(tokio::sync::Mutex::new(agent)),
            context_lifetimes: Mutex::new(HashMap::new()),
            card,
            config: Mutex::new(stored_cfg),
        })
    }

    #[getter]
    fn card(&self, py: Python<'_>) -> PyResult<PyObject> {
        to_py!(py, &self.card)
    }

    #[getter]
    fn agent_id(&self) -> String {
        self.card.id().to_string()
    }

    /// 配置 `ReActConfig`。
    fn configure(&self, py: Python<'_>, config: &Bound<'_, PyAny>) -> PyResult<()> {
        let cfg: ReActConfig = arg!(py, "config", config)?;
        let mut guard = self.idle()?;
        {
            let mut previous = self
                .config
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            // Core 仅在上下文配置变更时重建整池，普通配置更新仍沿用已有句柄。
            if previous.context_engine_config != cfg.context_engine_config {
                self.context_lifetimes
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clear();
            }
            *previous = cfg.clone();
        }
        guard.configure(cfg);
        guard.ability_manager_mut().inject_host_tool_call_id(false);
        guard.ability_manager_mut().allow_global_tools(false);
        *self.prompt.lock().unwrap_or_else(|p| p.into_inner()) = snapshot(&guard);
        Ok(())
    }

    /// 获取当前 `ReActConfig` 字典。
    fn get_config(&self, py: Python<'_>) -> PyResult<PyObject> {
        let cfg = self
            .config
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        to_py!(py, &cfg)
    }

    /// 注入模型实例（支持原生 `openjiuwen_py.model.Model`、实例级 monkeypatch 或鸭子类型模型）。
    fn set_llm(&self, py: Python<'_>, model: &Bound<'_, PyAny>) -> PyResult<()> {
        let core_model = if model.is_none() {
            None
        } else {
            Some(crate::model::core_model_from_py(py, model)?)
        };
        self.idle()?.set_llm(core_model);
        Ok(())
    }

    /// 仅注册工具卡片元数据。
    fn add_tool_card(&self, py: Python<'_>, card: &Bound<'_, PyAny>) -> PyResult<bool> {
        let card = read_card(py, card)?;
        let mut agent = self.idle()?;
        if let Some(manager) = dispatch(&mut agent) {
            manager.0.add(card.clone());
        }
        let added = agent.ability_manager_mut().add(card).added;
        Ok(added)
    }

    /// 注册可执行 Python 工具（经 `PyToolBridge` 适配）。
    fn add_tool(&self, py: Python<'_>, tool: &Bound<'_, PyAny>) -> PyResult<bool> {
        let bridged = Arc::new(PyToolBridge::new(py, tool)?);
        let mut agent = self.idle()?;
        // 调度器读取 Agent 的工具卡决定资源屏障，实际执行由派发适配器委托给 Core。
        if let Some(manager) = dispatch(&mut agent) {
            manager.0.add_tool(bridged.clone());
        }
        let added = agent.ability_manager_mut().add_tool(bridged).added;
        Ok(added)
    }

    /// 按名称移除已注册工具/能力。
    fn remove_ability(&self, name: &str) -> PyResult<bool> {
        let mut agent = self.idle()?;
        if let Some(manager) = dispatch(&mut agent) {
            manager.0.remove_ability(name);
        }
        Ok(agent.ability_manager_mut().remove_ability(name))
    }

    /// 返回当前已注册工具卡片列表（按注册顺序）。
    fn list_abilities(&self, py: Python<'_>) -> PyResult<PyObject> {
        let cards = self
            .idle()?
            .ability_manager()
            .list()
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        to_py!(py, &cards)
    }

    /// 返回当前已注册工具的 `ToolInfo` 列表。
    fn list_tool_info(&self, py: Python<'_>) -> PyResult<PyObject> {
        let infos = self.idle()?.ability_manager().list_tool_info();
        to_py!(py, &infos)
    }

    /// 注册 Python rail（经 `PyRailBridge`），返回供 `unregister_rail` 使用的 key。
    fn register_rail(&self, py: Python<'_>, rail: &Bound<'_, PyAny>) -> PyResult<usize> {
        let boxed: Box<dyn AgentRail> = Box::new(PyRailBridge::new(py, rail)?);
        let key = {
            let rail_ref: &dyn AgentRail = boxed.as_ref();
            rail_ref as *const dyn AgentRail as *const () as usize
        };
        let mut agent = self.idle()?;
        block(py, agent.register_rail(boxed)).map_err(err)?;
        Ok(key)
    }

    /// 按 key 注销 rail（原生协程，支持异步 drain）。
    fn unregister_rail_async(&self, py: Python<'_>, key: usize) -> PyResult<PyObject> {
        let inner = Arc::clone(&self.inner);
        bridge::into_coroutine(py, async move {
            inner
                .try_lock()
                .map_err(|_| PyRuntimeError::new_err("ReActAgent is running"))?
                .unregister_rail_by_key(key)
                .await
                .map_err(err)?;
            Ok(Python::with_gil(|py| py.None()))
        })
    }

    /// 新增、覆盖或移除（`content=None`）系统提示词 section。
    ///
    /// 对齐 `openjiuwen.core` 与 `skill_rail.py:110` 语义：传入 `content=None` 时移除指定 section。
    #[pyo3(signature = (name, content=None, priority=50))]
    fn add_prompt_builder_section(
        &self,
        name: &str,
        content: Option<&Bound<'_, PyAny>>,
        priority: i32,
    ) -> PyResult<()> {
        let section_name = name.to_string();
        let parsed_section: Option<PromptSection> = match content {
            None => None,
            Some(obj) if obj.is_none() => None,
            Some(obj) => {
                if let Ok(text) = obj.extract::<String>() {
                    Some(PromptSection::single("cn", &section_name, text, priority))
                } else if let Ok(dict) = obj.downcast::<PyDict>() {
                    let mut map = HashMap::new();
                    for (k, v) in dict.iter() {
                        map.insert(
                            k.str()?.to_str()?.to_string(),
                            v.str()?.to_str()?.to_string(),
                        );
                    }
                    Some(PromptSection::new(&section_name, map, priority))
                } else {
                    Some(PromptSection::single(
                        "cn",
                        &section_name,
                        obj.str()?.to_str()?.to_string(),
                        priority,
                    ))
                }
            }
        };

        let mut guard = self.idle()?;
        match parsed_section {
            Some(section) => {
                guard.prompt_builder_mut().add_section(section);
            }
            None => {
                guard.prompt_builder_mut().remove_section(&section_name);
            }
        }
        *self.prompt.lock().unwrap_or_else(|p| p.into_inner()) = snapshot(&guard);
        Ok(())
    }

    /// 移除提示段，并更新回调可读取的快照。
    fn remove_prompt_builder_section(&self, name: &str) -> PyResult<bool> {
        let mut guard = self.idle()?;
        let existed = guard.prompt_builder().has_section(name);
        guard.prompt_builder_mut().remove_section(name);
        *self.prompt.lock().unwrap_or_else(|p| p.into_inner()) = snapshot(&guard);
        Ok(existed)
    }

    /// 不持有运行中的 Agent 锁，允许回调读取提示。
    fn prompt_builder_build(&self) -> String {
        self.prompt
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .0
            .clone()
    }

    fn prompt_builder_has_section(&self, name: &str) -> bool {
        self.prompt
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .1
            .contains(name)
    }

    /// 注册技能目录路径（`str` 或 `list[str]`）。
    fn register_skill(&self, py: Python<'_>, skill_path: &Bound<'_, PyAny>) -> PyResult<()> {
        let value: Value = match skill_path.downcast::<pyo3::types::PyString>() {
            Ok(text) => Value::String(text.to_str()?.to_string()),
            Err(_) => arg_value(py, "skill_path", skill_path)?,
        };
        self.idle()?.register_skill(&value);
        Ok(())
    }

    /// 查询已加载的会话。句柄跨轮次可用，清理该会话或重建上下文引擎后失效。
    fn session_context(
        &self,
        session_id: &str,
    ) -> PyResult<Option<crate::context::PyModelContext>> {
        let mut agent = self.idle()?;
        if agent.session_context_mut(session_id).is_none() {
            return Ok(None);
        }
        let mut lifetimes = self
            .context_lifetimes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let lifetime = lifetimes.entry(session_id.to_owned()).or_default();
        Ok(Some(crate::context::agent_model_context(
            Arc::clone(&self.inner),
            session_id.to_owned(),
            Arc::downgrade(lifetime),
        )))
    }

    /// 只清除当前 Agent 已加载的上下文，不删除持久化检查点。
    fn clear_session_context(&self, session_id: &str) -> PyResult<()> {
        let mut agent = self.idle()?;
        agent.clear_session_context(session_id);
        self.context_lifetimes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(session_id);
        Ok(())
    }

    /// 将宿主修改的上下文写回原会话。
    fn save_session_context_async(
        &self,
        py: Python<'_>,
        session: &Bound<'_, PyAny>,
    ) -> PyResult<PyObject> {
        let (session, _) = extract_core_session(session)?;
        let inner = Arc::clone(&self.inner);
        bridge::into_coroutine(py, async move {
            inner
                .try_lock()
                .map_err(|_| PyRuntimeError::new_err("ReActAgent is running"))?
                .save_session_context(&session)
                .await
                .map_err(err)?;
            Ok(Python::with_gil(|py| py.None()))
        })
    }

    /// 执行单轮推理。显式传入会话时调用方自行负责 pre_run 和 post_run。
    #[pyo3(signature = (inputs, session=None, py_agent=None, py_session=None, *, streaming=false))]
    fn invoke_async(
        &self,
        py: Python<'_>,
        inputs: &Bound<'_, PyAny>,
        session: Option<&Bound<'_, PyAny>>,
        py_agent: Option<PyObject>,
        py_session: Option<PyObject>,
        streaming: bool,
    ) -> PyResult<PyObject> {
        let run = self.prepare_run(py, inputs, session, py_agent, py_session, streaming)?;
        let mut invocation = InvocationContext::default();
        let cancel = invocation.cancellation_token();
        bridge::into_coroutine_with_cancel(
            py,
            async move {
                let mut rx = run.receiver.try_lock().map_err(|_| receiver_in_use())?;
                let output = drive_session(&mut rx, None, run.execute(invocation))
                    .await
                    .map_err(|e| {
                        Python::with_gil(|py| restore_py_error(py, e, &run.invoke_state))
                    })?;
                Python::with_gil(|py| value_to_py(py, &output))
            },
            Some(Box::new(move || cancel.cancel())),
        )
    }

    /// 启动流式推理，流的生产者统一管理显式会话和自动创建的会话。
    #[pyo3(signature = (inputs, session=None, py_agent=None, py_session=None))]
    fn stream_async(
        &self,
        py: Python<'_>,
        inputs: &Bound<'_, PyAny>,
        session: Option<&Bound<'_, PyAny>>,
        py_agent: Option<PyObject>,
        py_session: Option<PyObject>,
    ) -> PyResult<PyObject> {
        let mut run = self.prepare_run(py, inputs, session, py_agent, py_session, true)?;
        run.managed = true;
        let stream = PyAgentStream {
            state: Arc::new(tokio::sync::Mutex::new(StreamState::Pending(Some(run)))),
        };
        Ok(Py::new(py, stream)?.into_any())
    }

    fn __repr__(&self) -> String {
        format!("RustReActAgent(id={:?})", self.card.id())
    }
}

/// 将 `BaseError` 还原为 Python 异常（优先还原 `asyncio.CancelledError`，其次取回原始 Python 异常）。
fn restore_py_error(
    py: Python<'_>,
    error: openjiuwen_core::common::exception::BaseError,
    state: &PyInvokeState,
) -> PyErr {
    let original = error
        .details()
        .and_then(|d| d.get("python_exception"))
        .and_then(|pe| pe.get("id"))
        .and_then(Value::as_u64)
        .and_then(|id| {
            state
                .exceptions
                .take(id)
                .or_else(|| crate::errors::take_exception(id))
        })
        .map(|obj| obj.into_bound(py));
    if openjiuwen_core::agents::is_cancelled_error(&error) {
        // 保留主动取消的原异常。对宿主取消或跨线程 Future 的取消统一回传 asyncio 类型。
        if let Ok(cancelled_cls) = py
            .import_bound("asyncio")
            .and_then(|m| m.getattr("CancelledError"))
        {
            if let Some(obj) = &original {
                if obj.is_instance(&cancelled_cls).unwrap_or(false) {
                    return PyErr::from_value_bound(obj.clone());
                }
            }
            if let Ok(inst) = cancelled_cls.call1((error.message(),)) {
                return PyErr::from_value_bound(inst);
            }
        }
    }
    if let Some(obj) = original {
        return PyErr::from_value_bound(obj);
    }
    err(error)
}

fn receiver_in_use() -> PyErr {
    PyRuntimeError::new_err("session stream already has an active consumer")
}

struct AgentRun {
    inner: Arc<tokio::sync::Mutex<ReActAgent>>,
    core_session: Arc<Session>,
    receiver: SessionReceiver,
    managed: bool,
    streaming: bool,
    query: String,
    query_payload: Option<Value>,
    invoke_state: Arc<PyInvokeState>,
}

impl AgentRun {
    async fn execute(&self, mut invocation: InvocationContext) -> Result<Value, BaseError> {
        let token = invocation.cancellation_token();
        let mut agent = tokio::select! {
            biased;
            _ = token.cancelled() => return Ok(Value::Null),
            guard = self.inner.lock() => guard,
        };
        if self.managed && self.streaming {
            // 持有接收器的独占锁，每次 stream 都是一轮新的托管执行。
            let inputs = self
                .query_payload
                .clone()
                .unwrap_or_else(|| Value::String(self.query.clone()));
            self.core_session.begin_turn(Some(&inputs))?;
        } else if self.managed {
            self.core_session
                .pre_run(self.query_payload.clone())
                .await?;
        }
        invocation.query_payload = self.query_payload.clone();
        invocation.insert(PY_INVOKE_STATE_KEY, Arc::clone(&self.invoke_state));
        let result = crate::rail_bridge::with_invoke_state(Arc::clone(&self.invoke_state), async {
            if self.streaming {
                agent
                    .react_loop_stream_shared_session(&self.core_session, &self.query, invocation)
                    .await
            } else {
                agent
                    .react_loop_invoke_shared_session(&self.core_session, &self.query, invocation)
                    .await
            }
        })
        .await;
        // 显式 invoke 的状态由宿主提交。失败时 Core 已单独处理获准执行的对话历史，
        // 不能再把未通过 BeforeInvoke 的输入或宿主暂存的改动写进检查点。
        if self.managed {
            if result.is_ok() {
                self.core_session.post_run().await?;
            } else {
                self.core_session.close_stream().await;
            }
        }
        result
    }
}

// 在同一个 future 里驱动生产和消费，取消时一并释放接收器借用，避免残留转发任务。
async fn drive_session<T>(
    rx: &mut tokio::sync::mpsc::Receiver<openjiuwen_core::session::OutputSchema>,
    tx: Option<&tokio::sync::mpsc::UnboundedSender<StreamItem>>,
    work: impl std::future::Future<Output = T>,
) -> T {
    while rx.try_recv().is_ok() {}
    let forward = |chunk: OutputSchema| {
        if chunk.type_ == "end_frame" {
            return;
        }
        if let Some(tx) = tx {
            if let Ok(value) = serde_json::to_value(chunk) {
                let _ = tx.send(StreamItem::Chunk(value));
            }
        }
    };
    tokio::pin!(work);
    let result = loop {
        tokio::select! {
            result = &mut work => break result,
            Some(chunk) = rx.recv() => forward(chunk),
        }
    };
    while let Ok(chunk) = rx.try_recv() {
        forward(chunk);
    }
    result
}

enum StreamItem {
    Chunk(Value),
    Err(PyErr),
}

enum StreamState {
    Pending(Option<AgentRun>),
    Running {
        rx: tokio::sync::mpsc::UnboundedReceiver<StreamItem>,
        // 迭代器被丢弃或显式关闭时均通知生产任务，避免继续占用会话。
        cancel_on_drop: Box<dyn Send>,
        task: tokio::task::JoinHandle<()>,
    },
    Closed,
}

#[pyclass(name = "AgentStream")]
pub struct PyAgentStream {
    state: Arc<tokio::sync::Mutex<StreamState>>,
}

#[pymethods]
impl PyAgentStream {
    fn __aiter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __anext__(&self, py: Python<'_>) -> PyResult<PyObject> {
        let state = Arc::clone(&self.state);
        bridge::into_coroutine(py, async move {
            let mut guard = state.lock().await;
            if let StreamState::Pending(slot) = &mut *guard {
                let Some(pending) = slot.take() else {
                    *guard = StreamState::Closed;
                    return Err(PyStopAsyncIteration::new_err(()));
                };
                let mut receiver = pending
                    .receiver
                    .clone()
                    .try_lock_owned()
                    .map_err(|_| receiver_in_use())?;
                let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
                let mut invocation = InvocationContext::default();
                let token = invocation.cancellation_token();
                let cancel_on_drop = Box::new(token.drop_guard());
                let task = crate::runtime::runtime().spawn(bridge::with_caller_loop_and_context(
                    bridge::current_caller_loop(),
                    bridge::current_caller_context(),
                    async move {
                        let result =
                            drive_session(&mut receiver, Some(&tx), pending.execute(invocation))
                                .await;
                        drop(receiver);
                        if let Err(e) = result {
                            // 在状态释放前取回主异常，未传播的收尾异常由状态统一回收。
                            let error = Python::with_gil(|py| {
                                restore_py_error(py, e, &pending.invoke_state)
                            });
                            drop(pending);
                            let _ = tx.send(StreamItem::Err(error));
                        }
                    },
                ));
                *guard = StreamState::Running {
                    rx,
                    cancel_on_drop,
                    task,
                };
            }

            match &mut *guard {
                StreamState::Running { rx, .. } => match rx.recv().await {
                    Some(StreamItem::Chunk(val)) => Python::with_gil(|py| value_to_py(py, &val)),
                    Some(StreamItem::Err(e)) => {
                        *guard = StreamState::Closed;
                        Err(e)
                    }
                    None => {
                        let done = std::mem::replace(&mut *guard, StreamState::Closed);
                        drop(guard);
                        if let StreamState::Running { task, .. } = done {
                            task.await
                                .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
                        }
                        Err(PyStopAsyncIteration::new_err(()))
                    }
                },
                StreamState::Closed | StreamState::Pending(_) => {
                    Err(PyStopAsyncIteration::new_err(()))
                }
            }
        })
    }

    fn aclose(&self, py: Python<'_>) -> PyResult<PyObject> {
        let state = Arc::clone(&self.state);
        bridge::into_coroutine(py, async move {
            let mut guard = state.lock().await;
            let previous = std::mem::replace(&mut *guard, StreamState::Closed);
            drop(guard);
            if let StreamState::Running {
                cancel_on_drop,
                task,
                ..
            } = previous
            {
                drop(cancel_on_drop);
                task.await
                    .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
            }
            Ok(Python::with_gil(|py| py.None()))
        })
    }
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyRustReActAgent>()?;
    m.add_class::<PyAgentStream>()?;
    Ok(())
}
