//! Memory bindings: config objects, the long-term engine, the graph prompt
//! manager, and the memory provider.

use std::sync::Arc;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use serde_json::Value;

use openjiuwen_core::memory::external::{
    MemoryProvider, OpenJiuwenMemoryProvider, ProviderCallContext,
};
use openjiuwen_core::memory::graph::PromptManager;
use openjiuwen_core::memory::long_term::{
    AgentMemoryConfig, LongTermMemory, MemoryEngineConfig, MemoryScopeConfig, RecentMessagesRequest,
    UpdateMemRequest, UserMemPageRequest, VariableNames,
};
use openjiuwen_core::memory::long_term_memory_contract::{
    AddMessagesRequest, MemInfo, MemResult, MemorySearchRequest, MemoryType,
};
use openjiuwen_core::models::{BaseMessage, Model, ModelClientConfig, ModelRequestConfig};
use openjiuwen_core::store::kv::InProcessRedisClient;
use openjiuwen_core::store::{
    BaseKVStore, BaseMemoryIndex, BaseMessageStore, BaseVectorStore, InMemoryMessageStore,
    InMemoryVectorStore, SimpleMemoryIndex,
};

use crate::runner::PyPromptTemplate;
use crate::util::{arg, arg_value, block, err, to_py, value_to_py};

// ---------------------------------------------------------------- configs

/// Shared shape for the three pydantic-style config objects: built from a
/// dict / JSON document, mutable through `set`, readable through `to_dict`.
macro_rules! config_class {
    ($name:ident, $py_name:literal, $core:ty, $doc:literal) => {
        #[doc = $doc]
        #[pyclass(name = $py_name)]
        #[derive(Clone)]
        pub struct $name {
            pub(crate) inner: $core,
        }

        #[pymethods]
        impl $name {
            #[new]
            #[pyo3(signature = (value=None, **kwargs))]
            fn new(
                py: Python<'_>,
                value: Option<&Bound<'_, PyAny>>,
                kwargs: Option<&Bound<'_, PyDict>>,
            ) -> PyResult<Self> {
                let mut document = match value {
                    Some(obj) if !obj.is_none() => arg_value(py, "config", obj)?,
                    _ => serde_json::json!({}),
                };
                if let Some(kwargs) = kwargs {
                    let extra = crate::util::py_to_value(py, kwargs.as_any())?;
                    if let (Some(map), Some(fields)) = (document.as_object_mut(), extra.as_object()) {
                        for (key, value) in fields {
                            map.insert(key.clone(), value.clone());
                        }
                    }
                }
                Ok(Self {
                    inner: serde_json::from_value(document)
                        .map_err(|e| PyValueError::new_err(format!("config: {e}")))?,
                })
            }

            #[staticmethod]
            fn from_dict(py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<Self> {
                Ok(Self {
                    inner: arg!(py, "config", value)?,
                })
            }

            fn to_dict(&self, py: Python<'_>) -> PyResult<PyObject> {
                to_py!(py, &self.inner)
            }

            /// Merge a dict / JSON document into this config.
            fn update(&mut self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
                let mut document = serialize_config!(&self.inner)?;
                let extra = arg_value(py, "config", value)?;
                if let (Some(map), Some(fields)) = (document.as_object_mut(), extra.as_object()) {
                    for (key, value) in fields {
                        map.insert(key.clone(), value.clone());
                    }
                }
                self.inner = serde_json::from_value(document)
                    .map_err(|e| PyValueError::new_err(format!("config: {e}")))?;
                Ok(())
            }

            fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
                let document = serialize_config!(&self.inner)?;
                Ok(format!("{}({})", $py_name, document))
            }
        }
    };
}

/// `serialize_config!(&value)` - a macro because `serde` is not a direct
/// dependency of this crate.
macro_rules! serialize_config {
    ($value:expr) => {
        serde_json::to_value($value)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(format!(
                "serialize config: {}",
                e
            )))
    };
}

config_class!(
    PyAgentMemoryConfig,
    "AgentMemoryConfig",
    AgentMemoryConfig,
    "`AgentMemoryConfig` - the per-call memory switch block (`add_messages`)."
);
config_class!(
    PyMemoryEngineConfig,
    "MemoryEngineConfig",
    MemoryEngineConfig,
    "`MemoryEngineConfig` - the long-term engine configuration."
);
config_class!(
    PyMemoryScopeConfig,
    "MemoryScopeConfig",
    MemoryScopeConfig,
    "`MemoryScopeConfig` - the per-scope model / client overrides."
);

// ---------------------------------------------------------------- prompt manager

/// `PromptManager` (Python `ThreadSafePromptManager`) for graph prompts.
#[pyclass(name = "PromptManager")]
pub struct PyPromptManager {
    pub(crate) inner: Arc<PromptManager>,
}

#[pymethods]
impl PyPromptManager {
    #[new]
    fn new() -> Self {
        Self {
            inner: Arc::new(PromptManager::new()),
        }
    }

    fn get(&self, name: &str) -> Option<PyPromptTemplate> {
        self.inner
            .get(name)
            .map(|inner| PyPromptTemplate { inner })
    }

    fn contains(&self, name: &str) -> bool {
        self.inner.contains(name)
    }

    fn names(&self) -> Vec<String> {
        self.inner.names()
    }

    /// `register_in_bulk(name, templates)`; `templates` is `{name: content}`
    /// or a list of `(name, content)` pairs.
    fn register_in_bulk(
        &self,
        py: Python<'_>,
        name: &str,
        templates: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let mut pairs: Vec<(String, String)> = Vec::new();
        if let Ok(dict) = templates.downcast::<PyDict>() {
            for (key, value) in dict.iter() {
                pairs.push((key.extract()?, value.extract()?));
            }
        } else if let Ok(list) = templates.downcast::<PyList>() {
            for item in list.iter() {
                pairs.push(item.extract()?);
            }
        } else {
            return Err(PyValueError::new_err(
                "templates must be a dict or a list of (name, content) pairs",
            ));
        }
        let borrowed: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(name, content)| (name.as_str(), content.as_str()))
            .collect();
        let _ = py;
        self.inner.register_in_bulk(name, &borrowed).map_err(err)
    }

    /// `load_pr_content` - parse a `.pr.md` document into messages.
    #[staticmethod]
    fn load_pr_content(py: Python<'_>, content: &str) -> PyResult<PyObject> {
        let messages = PromptManager::load_pr_content(content);
        to_py!(py, &messages)
    }
}

// ---------------------------------------------------------------- long-term memory

/// Build an in-process engine (KV + vector index + message store in memory).
fn in_memory_index() -> (Arc<dyn BaseKVStore>, Arc<dyn BaseMemoryIndex>) {
    let kv: Arc<dyn BaseKVStore> = Arc::new(InProcessRedisClient::default());
    let vector: Arc<dyn BaseVectorStore> = Arc::new(InMemoryVectorStore::new());
    let index: Arc<dyn BaseMemoryIndex> = Arc::new(SimpleMemoryIndex::new(kv.clone(), vector));
    (kv, index)
}

fn in_memory_message_store() -> Arc<dyn BaseMessageStore> {
    Arc::new(InMemoryMessageStore::new())
}

fn model_of_args(
    client: Option<&Bound<'_, PyAny>>,
    request: Option<&Bound<'_, PyAny>>,
) -> PyResult<Model> {
    let client = client
        .filter(|obj| !obj.is_none())
        .ok_or_else(|| PyValueError::new_err("LongTermMemory requires `model_client_config`"))?;
    let client_config: ModelClientConfig = crate::util::arg_value(
        client.py(),
        "model_client_config",
        client,
    )
    .and_then(|value| {
        serde_json::from_value(value)
            .map_err(|e| PyValueError::new_err(format!("model_client_config: {e}")))
    })?;
    let request_config: Option<ModelRequestConfig> = match request {
        Some(obj) if !obj.is_none() => {
            let value = crate::util::arg_value(obj.py(), "model_config", obj)?;
            Some(
                serde_json::from_value(value)
                    .map_err(|e| PyValueError::new_err(format!("model_config: {e}")))?,
            )
        }
        _ => None,
    };
    Model::new(client_config, request_config).map_err(err)
}

/// `LongTermMemory` - the long-term memory engine (in-process backends).
#[pyclass(name = "LongTermMemory")]
pub struct PyLongTermMemory {
    pub(crate) inner: Arc<tokio::sync::Mutex<LongTermMemory>>,
}

#[pymethods]
impl PyLongTermMemory {
    #[new]
    #[pyo3(signature = (model_client_config=None, model_config=None, config=None))]
    fn new(
        py: Python<'_>,
        model_client_config: Option<&Bound<'_, PyAny>>,
        model_config: Option<&Bound<'_, PyAny>>,
        config: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let model = model_of_args(model_client_config, model_config)?;
        let config: MemoryEngineConfig = match config {
            Some(obj) if !obj.is_none() => arg!(py, "config", obj)?,
            _ => MemoryEngineConfig::default(),
        };
        let (kv, index) = in_memory_index();
        let message_store = in_memory_message_store();
        let engine = block(py, async move {
            LongTermMemory::builder()
                .kv_store(kv)
                .memory_index(index)
                .message_store(message_store)
                .model(model)
                .config(config)
                .build()
                .await
        })
        .map_err(err)?;
        Ok(Self {
            inner: Arc::new(tokio::sync::Mutex::new(engine)),
        })
    }

    /// `set_config`
    fn set_config(&self, py: Python<'_>, config: &Bound<'_, PyAny>) -> PyResult<()> {
        let config: MemoryEngineConfig = arg!(py, "config", config)?;
        let inner = self.inner.clone();
        block(py, async move {
            let mut engine = inner.lock().await;
            engine.set_config(config)
        })
        .map_err(err)
    }

    /// `set_scope_config`
    fn set_scope_config(
        &self,
        py: Python<'_>,
        scope_id: &str,
        config: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        let config: MemoryScopeConfig = match config.extract::<PyRef<PyMemoryScopeConfig>>() {
            Ok(wrapped) => wrapped.inner.clone(),
            Err(_) => arg!(py, "config", config)?,
        };
        let inner = self.inner.clone();
        let scope_id = scope_id.to_string();
        block(py, async move {
            let engine = inner.lock().await;
            engine.set_scope_config(&scope_id, &config).await
        })
        .map_err(err)
    }

    /// `get_scope_config`
    fn get_scope_config(&self, py: Python<'_>, scope_id: &str) -> PyResult<Option<PyObject>> {
        let inner = self.inner.clone();
        let scope_id = scope_id.to_string();
        let found = block(py, async move {
            let engine = inner.lock().await;
            engine.get_scope_config(&scope_id).await
        })
        .map_err(err)?;
        match found {
            Some(config) => to_py!(py, &config).map(Some),
            None => Ok(None),
        }
    }

    /// `delete_scope_config`
    fn delete_scope_config(&self, py: Python<'_>, scope_id: &str) -> PyResult<bool> {
        let inner = self.inner.clone();
        let scope_id = scope_id.to_string();
        block(py, async move {
            let engine = inner.lock().await;
            engine.delete_scope_config(&scope_id).await
        })
        .map_err(err)
    }

    /// `delete_mem_by_scope`
    fn delete_mem_by_scope(&self, py: Python<'_>, scope_id: &str) -> PyResult<bool> {
        let inner = self.inner.clone();
        let scope_id = scope_id.to_string();
        block(py, async move {
            let engine = inner.lock().await;
            engine.delete_mem_by_scope(&scope_id).await
        })
        .map_err(err)
    }

    /// `add_messages(messages, agent_config, *, user_id, scope_id, session_id,
    /// timestamp=None, gen_mem=True, gen_mem_with_history_msg_num=2)`.
    #[pyo3(signature = (messages, agent_config, *, user_id="", scope_id="", session_id="", timestamp=None, gen_mem=true, gen_mem_with_history_msg_num=2))]
    fn add_messages(
        &self,
        py: Python<'_>,
        messages: &Bound<'_, PyAny>,
        agent_config: &Bound<'_, PyAny>,
        user_id: &str,
        scope_id: &str,
        session_id: &str,
        timestamp: Option<&str>,
        gen_mem: bool,
        gen_mem_with_history_msg_num: i64,
    ) -> PyResult<PyObject> {
        let messages: Vec<BaseMessage> = match messages.extract::<String>() {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| PyValueError::new_err(format!("messages: {e}")))?,
            Err(_) => arg!(py, "messages", messages)?,
        };
        let agent_config: AgentMemoryConfig = match agent_config.extract::<PyRef<PyAgentMemoryConfig>>() {
            Ok(wrapped) => wrapped.inner.clone(),
            Err(_) => arg!(py, "agent_config", agent_config)?,
        };
        // Parsed through serde so the wire type (`DateTime<Utc>`) stays a
        // core detail this crate does not name.
        let timestamp = match timestamp {
            Some(text) => Some(
                serde_json::from_value(serde_json::Value::String(text.to_string()))
                    .map_err(|e| PyValueError::new_err(format!("timestamp: {e}")))?,
            ),
            None => None,
        };
        let inner = self.inner.clone();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        let session_id = session_id.to_string();
        let result = block(py, async move {
            let engine = inner.lock().await;
            engine
                .add_messages_full(AddMessagesRequest {
                    messages: &messages,
                    agent_config: &agent_config,
                    user_id: &user_id,
                    scope_id: &scope_id,
                    session_id: &session_id,
                    timestamp,
                    gen_mem,
                    gen_mem_with_history_msg_num,
                })
                .await
        })
        .map_err(err)?;
        to_py!(py, &result)
    }

    /// `get_recent_messages(user_id, scope_id, session_id, num=10)`
    #[pyo3(signature = (user_id="", scope_id="", session_id="", num=10))]
    fn get_recent_messages(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        session_id: &str,
        num: i64,
    ) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        let session_id = session_id.to_string();
        let messages = block(py, async move {
            let engine = inner.lock().await;
            engine
                .get_recent_messages(RecentMessagesRequest {
                    user_id: &user_id,
                    scope_id: &scope_id,
                    session_id: &session_id,
                    num,
                })
                .await
        })
        .map_err(err)?;
        to_py!(py, &messages)
    }

    /// `get_message_by_id(msg_id)` -> `{message, timestamp}`.
    fn get_message_by_id(&self, py: Python<'_>, msg_id: &str) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let msg_id = msg_id.to_string();
        let found = block(py, async move {
            let engine = inner.lock().await;
            engine.get_message_by_id(&msg_id).await
        })
        .map_err(err)?;
        let (message, timestamp) = found;
        let document = serde_json::json!({
            "message": serde_json::to_value(&message)
                .map_err(|e| PyValueError::new_err(format!("serialize message: {e}")))?,
            "timestamp": serde_json::to_value(timestamp)
                .map_err(|e| PyValueError::new_err(format!("serialize timestamp: {e}")))?,
        });
        value_to_py(py, &document)
    }

    /// `delete_mem_by_id(mem_id, user_id, scope_id)`
    #[pyo3(signature = (mem_id, user_id="", scope_id=""))]
    fn delete_mem_by_id(&self, py: Python<'_>, mem_id: &str, user_id: &str, scope_id: &str) -> PyResult<()> {
        let inner = self.inner.clone();
        let mem_id = mem_id.to_string();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        block(py, async move {
            let engine = inner.lock().await;
            engine.delete_mem_by_id(&mem_id, &user_id, &scope_id).await
        })
        .map_err(err)
    }

    /// `delete_mem_by_user_id(user_id, scope_id)`
    #[pyo3(signature = (user_id, scope_id=""))]
    fn delete_mem_by_user_id(&self, py: Python<'_>, user_id: &str, scope_id: &str) -> PyResult<()> {
        let inner = self.inner.clone();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        block(py, async move {
            let engine = inner.lock().await;
            engine.delete_mem_by_user_id(&user_id, &scope_id).await
        })
        .map_err(err)
    }

    /// `update_mem_by_id(mem_id, memory, user_id, scope_id)`
    #[pyo3(signature = (mem_id, memory, user_id="", scope_id=""))]
    fn update_mem_by_id(
        &self,
        py: Python<'_>,
        mem_id: &str,
        memory: &str,
        user_id: &str,
        scope_id: &str,
    ) -> PyResult<()> {
        let inner = self.inner.clone();
        let mem_id = mem_id.to_string();
        let memory = memory.to_string();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        block(py, async move {
            let engine = inner.lock().await;
            engine
                .update_mem_by_id(UpdateMemRequest {
                    mem_id: &mem_id,
                    memory: &memory,
                    user_id: &user_id,
                    scope_id: &scope_id,
                })
                .await
        })
        .map_err(err)
    }

    /// `get_variables(names=None, user_id, scope_id)` - `names` is `None`,
    /// a string, or a list of strings.
    #[pyo3(signature = (names=None, user_id="", scope_id=""))]
    fn get_variables(
        &self,
        py: Python<'_>,
        names: Option<&Bound<'_, PyAny>>,
        user_id: &str,
        scope_id: &str,
    ) -> PyResult<PyObject> {
        let owned: Vec<String> = match names {
            None => Vec::new(),
            Some(obj) if obj.is_none() => Vec::new(),
            Some(obj) => match obj.extract::<String>() {
                Ok(name) => vec![name],
                Err(_) => obj.extract()?,
            },
        };
        let has_names = !owned.is_empty();
        let single = matches!(names, Some(obj) if obj.extract::<String>().is_ok());
        let inner = self.inner.clone();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        let variables = block(py, async move {
            let engine = inner.lock().await;
            let names = if owned.is_empty() {
                VariableNames::All
            } else if single {
                VariableNames::One(&owned[0])
            } else {
                VariableNames::Many(&owned)
            };
            let _ = has_names;
            engine.get_variables(names, &user_id, &scope_id).await
        })
        .map_err(err)?;
        to_py!(py, &variables)
    }

    /// `search_user_mem(query, num, user_id, scope_id, threshold=0.3)`
    #[pyo3(signature = (query, num, user_id="", scope_id="", threshold=0.3))]
    fn search_user_mem(
        &self,
        py: Python<'_>,
        query: &str,
        num: i64,
        user_id: &str,
        scope_id: &str,
        threshold: f64,
    ) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let query = query.to_string();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        let results: Vec<MemResult> = block(py, async move {
            let engine = inner.lock().await;
            engine
                .search_user_mem(MemorySearchRequest {
                    query: &query,
                    num,
                    user_id: &user_id,
                    scope_id: &scope_id,
                    threshold,
                })
                .await
        })
        .map_err(err)?;
        to_py!(py, &results)
    }

    /// `search_user_history_summary(query, num, user_id, scope_id, threshold=0.3)`
    #[pyo3(signature = (query, num, user_id="", scope_id="", threshold=0.3))]
    fn search_user_history_summary(
        &self,
        py: Python<'_>,
        query: &str,
        num: i64,
        user_id: &str,
        scope_id: &str,
        threshold: f64,
    ) -> PyResult<PyObject> {
        let inner = self.inner.clone();
        let query = query.to_string();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        let results: Vec<MemResult> = block(py, async move {
            let engine = inner.lock().await;
            engine
                .search_user_history_summary(MemorySearchRequest {
                    query: &query,
                    num,
                    user_id: &user_id,
                    scope_id: &scope_id,
                    threshold,
                })
                .await
        })
        .map_err(err)?;
        to_py!(py, &results)
    }

    /// `user_mem_total_num(user_id, scope_id)`
    #[pyo3(signature = (user_id="", scope_id=""))]
    fn user_mem_total_num(&self, py: Python<'_>, user_id: &str, scope_id: &str) -> PyResult<usize> {
        let inner = self.inner.clone();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        block(py, async move {
            let engine = inner.lock().await;
            engine.user_mem_total_num(&user_id, &scope_id).await
        })
        .map_err(err)
    }

    /// `get_user_mem_by_page(user_id, scope_id, page_size=10, page_idx=1,
    /// memory_type="unknown")`
    #[pyo3(signature = (user_id="", scope_id="", page_size=10, page_idx=1, memory_type="unknown"))]
    fn get_user_mem_by_page(
        &self,
        py: Python<'_>,
        user_id: &str,
        scope_id: &str,
        page_size: i64,
        page_idx: i64,
        memory_type: &str,
    ) -> PyResult<PyObject> {
        let memory_type = parse_memory_type(memory_type)?;
        let inner = self.inner.clone();
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        let infos: Vec<MemInfo> = block(py, async move {
            let engine = inner.lock().await;
            engine
                .get_user_mem_by_page(UserMemPageRequest {
                    user_id: &user_id,
                    scope_id: &scope_id,
                    page_size,
                    page_idx,
                    memory_type,
                })
                .await
        })
        .map_err(err)?;
        to_py!(py, &infos)
    }
}

fn parse_memory_type(name: &str) -> PyResult<MemoryType> {
    let normalized = name.trim().to_ascii_lowercase();
    for candidate in [
        MemoryType::UserProfile,
        MemoryType::SemanticMemory,
        MemoryType::EpisodicMemory,
        MemoryType::Variable,
        MemoryType::Summary,
        MemoryType::Unknown,
    ] {
        if candidate.as_str() == normalized {
            return Ok(candidate);
        }
    }
    Err(PyValueError::new_err(format!(
        "unknown memory type: {name:?} (expected user_profile/semantic_memory/episodic_memory/variable/summary/unknown)"
    )))
}

// ---------------------------------------------------------------- provider

/// `OpenJiuwenMemoryProvider` (Python `JiuwenMemoryProvider`) - the external
/// memory provider lifecycle.
#[pyclass(name = "OpenJiuwenMemoryProvider")]
pub struct PyMemoryProvider {
    pub(crate) inner: Arc<OpenJiuwenMemoryProvider>,
}

fn provider_context(
    user_id: Option<&str>,
    scope_id: Option<&str>,
    session_id: Option<&str>,
) -> ProviderCallContext {
    ProviderCallContext {
        user_id: user_id.map(str::to_string),
        scope_id: scope_id.map(str::to_string),
        session_id: session_id.map(str::to_string),
    }
}

#[pymethods]
impl PyMemoryProvider {
    /// An engine-only provider unless a config document is supplied.
    #[new]
    #[pyo3(signature = (config=None))]
    fn new(py: Python<'_>, config: Option<&Bound<'_, PyAny>>) -> PyResult<Self> {
        let Some(obj) = config.filter(|obj| !obj.is_none()) else {
            return Ok(Self {
                inner: Arc::new(OpenJiuwenMemoryProvider::empty()),
            });
        };
        let document = arg_value(py, "config", obj)?;
        let scope_config: Option<MemoryScopeConfig> = document
            .get("scope_config")
            .filter(|v| !v.is_null())
            .map(|v| {
                serde_json::from_value(v.clone())
                    .map_err(|e| PyValueError::new_err(format!("scope_config: {e}")))
            })
            .transpose()?;
        let agent_config: Option<AgentMemoryConfig> = document
            .get("agent_memory_config")
            .filter(|v| !v.is_null())
            .map(|v| {
                serde_json::from_value(v.clone())
                    .map_err(|e| PyValueError::new_err(format!("agent_memory_config: {e}")))
            })
            .transpose()?;
        let (kv, index) = in_memory_index();
        Ok(Self {
            inner: Arc::new(OpenJiuwenMemoryProvider::new(
                Some(kv),
                Some(index),
                None,
                None,
                scope_config,
                agent_config,
            )),
        })
    }

    fn name(&self) -> String {
        self.inner.name().to_string()
    }

    fn is_available(&self) -> bool {
        self.inner.is_available()
    }

    fn is_initialized(&self) -> bool {
        self.inner.is_initialized()
    }

    /// `initialize(ctx=None, *, user_id, scope_id, session_id)`
    #[pyo3(signature = (user_id=None, scope_id=None, session_id=None))]
    fn initialize(
        &self,
        py: Python<'_>,
        user_id: Option<&str>,
        scope_id: Option<&str>,
        session_id: Option<&str>,
    ) -> PyResult<()> {
        let context = provider_context(user_id, scope_id, session_id);
        let inner = self.inner.clone();
        block(py, async move { inner.initialize(&context).await }).map_err(err)
    }

    /// `shutdown()`
    fn shutdown(&self, py: Python<'_>) -> PyResult<()> {
        let inner = self.inner.clone();
        block(py, async move { inner.shutdown().await }).map_err(err)
    }

    /// `system_prompt_block()` - a `str`, or `{language: text}` for localized
    /// variants (Python's `str | dict[str, str]`).
    fn system_prompt_block(&self, py: Python<'_>) -> PyResult<PyObject> {
        match self.inner.system_prompt_block() {
            openjiuwen_core::memory::external::SystemPromptBlock::Text(text) => {
                Ok(text.into_py(py))
            }
            openjiuwen_core::memory::external::SystemPromptBlock::Localized(map) => {
                to_py!(py, &map)
            }
        }
    }

    /// `get_tool_schemas()`
    fn get_tool_schemas(&self, py: Python<'_>) -> PyResult<PyObject> {
        let schemas = self.inner.get_tool_schemas();
        to_py!(py, &schemas)
    }

    /// `prefetch(query, *, user_id, scope_id, session_id)`
    #[pyo3(signature = (query, user_id=None, scope_id=None, session_id=None))]
    fn prefetch(
        &self,
        py: Python<'_>,
        query: &str,
        user_id: Option<&str>,
        scope_id: Option<&str>,
        session_id: Option<&str>,
    ) -> PyResult<String> {
        let context = provider_context(user_id, scope_id, session_id);
        let inner = self.inner.clone();
        let query = query.to_string();
        block(py, async move { inner.prefetch(&query, &context).await }).map_err(err)
    }
}

#[pyfunction]
#[pyo3(signature = (language, max_len=64))]
fn ensure_valid_language(language: &str, max_len: usize) -> PyResult<String> {
    openjiuwen_core::memory::graph::ensure_valid_language(language, max_len)
        .map(|_| language.to_string())
        .map_err(|e| PyValueError::new_err(format!("{e}")))
}

#[pyfunction]
#[pyo3(signature = (language, history, content, source_description=None))]
fn get_formatting_kwargs(
    language: &str,
    history: &str,
    content: &str,
    source_description: Option<&str>,
) -> PyResult<String> {
    let table = openjiuwen_core::memory::graph::language_table(language)
        .ok_or_else(|| PyValueError::new_err(format!("unsupported language: {language}")))?;
    let kwargs = openjiuwen_core::memory::graph::get_formatting_kwargs(
        source_description,
        None,
        history,
        content,
        table,
    );
    serde_json::to_string(&kwargs)
        .map_err(|e| PyValueError::new_err(format!("serialize formatting kwargs: {e}")))
}

#[pyfunction]
#[pyo3(signature = (language="en"))]
fn format_relation_definitions(language: &str) -> PyResult<String> {
    let table = openjiuwen_core::memory::graph::language_table(language)
        .ok_or_else(|| PyValueError::new_err(format!("unsupported language: {language}")))?;
    Ok(openjiuwen_core::memory::graph::format_relation_definitions(
        &[], table,
    ))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(ensure_valid_language, m)?)?;
    m.add_function(wrap_pyfunction!(get_formatting_kwargs, m)?)?;
    m.add_function(wrap_pyfunction!(format_relation_definitions, m)?)?;
    m.add_class::<PyAgentMemoryConfig>()?;
    m.add_class::<PyMemoryEngineConfig>()?;
    m.add_class::<PyMemoryScopeConfig>()?;
    m.add_class::<PyPromptManager>()?;
    m.add_class::<PyLongTermMemory>()?;
    m.add_class::<PyMemoryProvider>()?;
    Ok(())
}
