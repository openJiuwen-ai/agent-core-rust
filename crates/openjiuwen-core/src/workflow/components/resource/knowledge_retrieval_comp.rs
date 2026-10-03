//! `resource/knowledge_retrieval_comp.py` — `KnowledgeRetrievalComponent`.
//!
//! A RAG front end: the node lazily builds one knowledge base per
//! `ComponentKBConfig`, retrieves for the incoming query, and answers the
//! retrieved texts plus their `\n\n`-joined context.
//!
//! # Python → Rust mapping (knowledge_retrieval_comp.py)
//!
//! | Python | here |
//! |---|---|
//! | `ComponentKBConfig` (42-46) | [`ComponentKBConfig`] |
//! | `KnowledgeRetrievalCompConfig` (49-56) | [`KnowledgeRetrievalCompConfig`] |
//! | `KnowledgeRetrievalInput` (59-61) | [`KnowledgeRetrievalInput`] |
//! | `KnowledgeRetrievalOutput` (64-66) | [`KnowledgeRetrievalOutput`] |
//! | `KnowledgeRetrievalExecutable` (70) | [`KnowledgeRetrievalExecutable`] |
//! | `invoke` (80-143) | [`KnowledgeRetrievalExecutable::invoke_impl`] |
//! | `_set_session` (145-146) | **dropped** (see divergences) |
//! | `_initialize_if_needed` (148-164) | [`KnowledgeRetrievalExecutable::initialize_if_needed`] |
//! | `_create_knowledge_bases` (166-214) | [`KnowledgeRetrievalExecutable::create_knowledge_bases`] |
//! | `_create_llm_instance` (216-227) | [`KnowledgeRetrievalExecutable::create_llm_instance`] |
//! | `validate_inputs` (230-239) | [`KnowledgeRetrievalExecutable::validate_inputs`] |
//! | `_format_output` (241-250) | [`KnowledgeRetrievalOutput::model_dump`] |
//! | `KnowledgeRetrievalComponent` (253-262) | [`KnowledgeRetrievalComponent`] |
//! | the `retrieval` imports (25-36) | [`super::retrieval_backend`] (injected) |
//!
//! # Divergences (documented)
//!
//! 1. **The retrieval subsystem is injected, not imported.** See
//!    [`super::retrieval_backend`] — the config carries a
//!    [`KnowledgeRetrievalBackend`] where upstream reaches module globals.
//! 2. **`_session` is dropped.** Upstream stores the node session in
//!    `_set_session` and reads it only inside `workflow_logger.*` calls
//!    (`component_id` / `session_id`); this port has no structured-logger port
//!    (C34.2's convention), so the field and its setter have no reader. The
//!    `invoke` session parameter is likewise unused.
//! 3. **`except Exception` cannot nest.** Upstream's errors carry `cause=e`;
//!    [`BaseError`] has no nested-cause plumbing reachable here, so
//!    `_initialize_if_needed`'s wrapper keeps the fixed message
//!    ("Failed to initialise knowledge retrieval component") and drops the
//!    cause — the code (`…_INVOKE_CALL_FAILED`) is what callers match on, and
//!    it is preserved. The inner `…_EMBED_MODEL_INIT_ERROR` raised by
//!    `_create_knowledge_bases` is therefore *also* only observable as
//!    `…_INVOKE_CALL_FAILED`, which is what upstream's own wrap produces (the
//!    upstream test accepts either code).
//! 4. **`llm`/`kbs` are committed together.** Upstream assigns `self._llm`
//!    before building the knowledge bases, so a failed initialisation leaves
//!    `_llm` set while `_initialized` stays `False`. Nothing reads the field
//!    between the failure and the next call (which re-runs the whole
//!    initialisation), so the port builds both into locals and commits them on
//!    success.
//! 5. **`KnowledgeRetrievalComponent(component_config=None)` has no Rust
//!    analogue** — the config is required (Python's `to_executable()` would
//!    fail on `None.component_kb_configs`). Same divergence as
//!    `IntentDetectionComponent`.
//! 6. **`to_executable` is not memoized** (upstream's builds a fresh executable
//!    per call) — [`KnowledgeRetrievalComponent::executable`] is the inherent
//!    form of the trait method, kept so tests can name the executable type
//!    without downcasting.
//! 7. **`extra="allow"` on the input** accepts unknown keys upstream and
//!    exposes them as attributes; [`KnowledgeRetrievalInput::model_validate`]
//!    ignores them (the port's input models are closed structs).
//! 8. **`filters: Dict[str, Any]` reaches the backend untouched** as part of
//!    [`RetrievalConfig`]; the component itself never reads it.
//! 9. **The pydantic-dataclass validation of the nested configs is an explicit
//!    [`KnowledgeRetrievalCompConfig::validate`]** — see the design doc §9.4
//!    note ([`super::retrieval_backend`] divergence 5).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::graph::executable::Executable;
use crate::models::model::Model;
use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::session::node_session_api::NodeSessionApi;
use crate::workflow::components::base::ComponentConfig;
use crate::workflow::components::component::{ComponentComposable, ComponentExecutable};

use super::retrieval_backend::{
    EmbeddingConfig, KnowledgeBaseConfig, KnowledgeBaseHandle, KnowledgeBaseIndexType,
    KnowledgeBaseRequest, KnowledgeRetrievalBackend, MultiKBRetrievalResult, RetrievalConfig,
    VectorStoreConfig,
};

/// `build_error(COMPONENT_KNOWLEDGE_RETRIEVAL_*_INPUT_PARAM_ERROR, error_msg=…)`.
fn input_param_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentKnowledgeRetrievalInputParamError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// An initialisation failure that would be `…_INVOKE_CALL_FAILED` once wrapped.
fn invoke_call_failed(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentKnowledgeRetrievalInvokeCallFailed,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_KNOWLEDGE_RETRIEVAL_EMBED_MODEL_INIT_ERROR, error_msg=…)`
/// (knowledge_retrieval_comp.py:180, 190).
fn embed_model_init_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentKnowledgeRetrievalEmbedModelInitError,
        "",
        &[("error_msg", json!(message))],
    )
}

/// `build_error(COMPONENT_KNOWLEDGE_RETRIEVAL_LLM_MODEL_INIT_ERROR, error_msg=…)`
/// (knowledge_retrieval_comp.py:220).
fn llm_model_init_error(message: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::ComponentKnowledgeRetrievalLlmModelInitError,
        "",
        &[("error_msg", json!(message))],
    )
}

// ---- ComponentKBConfig (knowledge_retrieval_comp.py:42-46) ----

/// Python `ComponentKBConfig` (knowledge_retrieval_comp.py:42) — one knowledge
/// base's construction inputs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentKBConfig {
    /// `kb_config`.
    pub kb_config: KnowledgeBaseConfig,
    /// `vector_store_config`.
    pub vector_store_config: VectorStoreConfig,
    /// `embed_config`, default `None` — required for a `vector`/`hybrid`
    /// index (checked in [`KnowledgeRetrievalExecutable::create_knowledge_bases`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embed_config: Option<EmbeddingConfig>,
    /// `embed_additional_config`, default `{}` — splatted into the embedding
    /// constructor upstream.
    #[serde(default)]
    pub embed_additional_config: Map<String, Value>,
}

// ---- KnowledgeRetrievalCompConfig (knowledge_retrieval_comp.py:49-56) ----

/// Python `KnowledgeRetrievalCompConfig` (knowledge_retrieval_comp.py:49) — the
/// pydantic dataclass, with the injected backend of divergence 1.
///
/// Not `Serialize`/`Deserialize`/`Debug`: the [`KnowledgeRetrievalBackend`]
/// field is a trait object (the same stance as
/// `SubWorkflowComponent`'s config-holding `Workflow` field).
#[derive(Clone)]
pub struct KnowledgeRetrievalCompConfig {
    /// The inherited `ComponentConfig` half.
    pub base: ComponentConfig,
    /// `component_kb_configs`.
    pub component_kb_configs: Vec<ComponentKBConfig>,
    /// `vector_store_connection_config` — splatted into `create_vector_store`
    /// upstream, forwarded through [`KnowledgeBaseRequest`].
    pub vector_store_connection_config: Map<String, Value>,
    /// `retrieval_config`.
    pub retrieval_config: RetrievalConfig,
    /// `model_id` — the resource-manager lookup key, when set.
    pub model_id: Option<String>,
    /// `model_client_config` — the direct-construction half.
    pub model_client_config: Option<ModelClientConfig>,
    /// `model_config` — the direct-construction half.
    pub model_config: Option<ModelRequestConfig>,
    /// **Not a Python field.** The `retrieval` package's five module-level
    /// symbols, injected (divergence 1).
    pub backend: Arc<dyn KnowledgeRetrievalBackend>,
}

impl KnowledgeRetrievalCompConfig {
    /// The pydantic dataclass validates the nested models at construction
    /// (design doc §9.4's "补齐校验"); the port exposes it explicitly.
    pub fn validate(&self) -> Result<(), String> {
        for component_kb in &self.component_kb_configs {
            component_kb.vector_store_config.validate()?;
        }
        Ok(())
    }
}

// ---- KnowledgeRetrievalInput / KnowledgeRetrievalOutput (59-66) ----

/// Python `KnowledgeRetrievalInput` (knowledge_retrieval_comp.py:59): `query`
/// plus `extra="allow"` (divergence 7 — extras are ignored here).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeRetrievalInput {
    /// `query`.
    pub query: String,
}

impl KnowledgeRetrievalInput {
    /// Python `KnowledgeRetrievalInput.model_validate(inputs)`; the `Err` text
    /// is `ExceptionUtils.format_validation_error`'s shape.
    pub fn model_validate(value: &Value) -> Result<Self, String> {
        let Value::Object(map) = value else {
            return Err(
                ": Input should be a valid dictionary or instance of KnowledgeRetrievalInput"
                    .to_string(),
            );
        };
        match map.get("query") {
            None => Err("query: Field required".to_string()),
            Some(Value::String(text)) => Ok(Self {
                query: text.clone(),
            }),
            Some(_) => Err("query: Input should be a valid string".to_string()),
        }
    }
}

/// Python `KnowledgeRetrievalOutput` (knowledge_retrieval_comp.py:64).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeRetrievalOutput {
    /// `results`, default `[]`.
    #[serde(default)]
    pub results: Vec<String>,
    /// `context`, default `""`.
    #[serde(default)]
    pub context: String,
}

impl KnowledgeRetrievalOutput {
    /// Python `output.model_dump()` (knowledge_retrieval_comp.py:250). Built
    /// key-by-key so the declaration order survives (`serde_json::Map` is
    /// ordered, but `json!` over a struct's own serialization would need a
    /// fallible round trip).
    pub fn model_dump(&self) -> Value {
        let mut map = Map::new();
        map.insert("results".to_string(), json!(self.results));
        map.insert("context".to_string(), json!(self.context));
        Value::Object(map)
    }
}

// ---- KnowledgeRetrievalExecutable (knowledge_retrieval_comp.py:70-250) ----

/// Python `KnowledgeRetrievalExecutable` (knowledge_retrieval_comp.py:70).
///
/// The lazy state is upstream's `_kbs` / `_llm` / `_initialized` / `_lock`
/// (74-78). `_initialized` is an [`AtomicBool`] for the fast path and the
/// `asyncio.Lock`'s double-check becomes a `tokio` mutex (whose guard is
/// `Send`, unlike `std`'s).
pub struct KnowledgeRetrievalExecutable {
    /// `self._config`.
    config: KnowledgeRetrievalCompConfig,
    /// `self._kbs`.
    kbs: Mutex<Vec<KnowledgeBaseHandle>>,
    /// `self._llm`.
    llm: Mutex<Option<Arc<Model>>>,
    /// `self._initialized`.
    initialized: AtomicBool,
    /// `self._lock`.
    init_lock: tokio::sync::Mutex<()>,
}

impl KnowledgeRetrievalExecutable {
    /// Python `__init__` (knowledge_retrieval_comp.py:71-78).
    pub fn new(config: KnowledgeRetrievalCompConfig) -> Self {
        Self {
            config,
            kbs: Mutex::new(Vec::new()),
            llm: Mutex::new(None),
            initialized: AtomicBool::new(false),
            init_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// Python's `_config` attribute.
    pub fn config(&self) -> &KnowledgeRetrievalCompConfig {
        &self.config
    }

    /// Python `validate_inputs` (knowledge_retrieval_comp.py:230-239).
    pub fn validate_inputs(inputs: &Value) -> Result<KnowledgeRetrievalInput, BaseError> {
        KnowledgeRetrievalInput::model_validate(inputs)
            .map_err(|message| input_param_error(&message))
    }

    fn lock_kbs(&self) -> std::sync::MutexGuard<'_, Vec<KnowledgeBaseHandle>> {
        self.kbs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_llm(&self) -> std::sync::MutexGuard<'_, Option<Arc<Model>>> {
        self.llm
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Python `_initialize_if_needed` (knowledge_retrieval_comp.py:148-164) —
    /// the double-checked lazy build, with the whole body wrapped into
    /// `…_INVOKE_CALL_FAILED` (divergence 3).
    pub async fn initialize_if_needed(&self) -> Result<(), BaseError> {
        if self.initialized.load(Ordering::SeqCst) {
            return Ok(());
        }
        let _guard = self.init_lock.lock().await;
        if self.initialized.load(Ordering::SeqCst) {
            return Ok(());
        }
        match self.build_backend_state().await {
            Ok((llm, kbs)) => {
                *self.lock_llm() = llm;
                *self.lock_kbs() = kbs;
                self.initialized.store(true, Ordering::SeqCst);
                Ok(())
            }
            Err(_cause) => Err(invoke_call_failed(
                "Failed to initialise knowledge retrieval component",
            )),
        }
    }

    /// The `try` body of `_initialize_if_needed` (155-158): the optional
    /// agentic LLM, then the knowledge bases.
    async fn build_backend_state(
        &self,
    ) -> Result<(Option<Arc<Model>>, Vec<KnowledgeBaseHandle>), BaseError> {
        let llm = if self.config.retrieval_config.agentic {
            Some(self.create_llm_instance().await?)
        } else {
            None
        };
        let kbs = self.create_knowledge_bases(llm.as_ref()).await?;
        Ok((llm, kbs))
    }

    /// Python `_create_knowledge_bases` (knowledge_retrieval_comp.py:166-214).
    ///
    /// `use_graph` comes from the **retrieval** config (167), not the
    /// per-KB `kb_config.use_graph`; `None` is falsy upstream, hence
    /// `unwrap_or(false)`.
    pub async fn create_knowledge_bases(
        &self,
        llm: Option<&Arc<Model>>,
    ) -> Result<Vec<KnowledgeBaseHandle>, BaseError> {
        let use_graph = self.config.retrieval_config.use_graph.unwrap_or(false);
        let mut kbs = Vec::with_capacity(self.config.component_kb_configs.len());
        for component_kb in &self.config.component_kb_configs {
            // knowledge_retrieval_comp.py:177-182 — the component's own check,
            // the one construction step that is not the backend's.
            if component_kb.embed_config.is_none()
                && matches!(
                    component_kb.kb_config.index_type,
                    KnowledgeBaseIndexType::Vector | KnowledgeBaseIndexType::Hybrid
                )
            {
                return Err(embed_model_init_error(
                    "Embedding config is required for vector or hybrid index type",
                ));
            }
            let handle = self
                .config
                .backend
                .create_knowledge_base(KnowledgeBaseRequest {
                    kb_config: &component_kb.kb_config,
                    vector_store_config: &component_kb.vector_store_config,
                    vector_store_connection_config: &self.config.vector_store_connection_config,
                    embed_config: component_kb.embed_config.as_ref(),
                    embed_additional_config: &component_kb.embed_additional_config,
                    use_graph,
                    llm_client: llm,
                })
                .await?;
            kbs.push(handle);
        }
        Ok(kbs)
    }

    /// Python `_create_llm_instance` (knowledge_retrieval_comp.py:216-227): a
    /// direct `Model(client_config, model_config)` for the agentic path, or
    /// the `model_id` entry — the latter through
    /// [`crate::global_model_registry`] (the port of Python's
    /// `Runner.resource_mgr.get_model`; `workflow` must not name `runner`).
    pub async fn create_llm_instance(&self) -> Result<Arc<Model>, BaseError> {
        let Some(model_id) = self.config.model_id.as_deref() else {
            let (Some(client_config), Some(model_config)) = (
                self.config.model_client_config.as_ref(),
                self.config.model_config.as_ref(),
            ) else {
                return Err(llm_model_init_error(
                    "LLM model config is required for agentic retrieval",
                ));
            };
            return Ok(Arc::new(Model::new(
                client_config.clone(),
                Some(model_config.clone()),
            )?));
        };
        let Some(registry) = crate::global_model_registry::global() else {
            return Err(llm_model_init_error("failed to create llm instance"));
        };
        let guard = registry.read().await;
        guard
            .get_model(model_id)
            .ok_or_else(|| llm_model_init_error("failed to create llm instance"))
    }

    /// Python `invoke` (knowledge_retrieval_comp.py:80-143) — batch in, batch
    /// out. The logging blocks (95-106, 115-122, 131-141) are the port's
    /// dropped-logging divergence, and `_set_session` (82) has no reader
    /// (divergence 2).
    async fn invoke_impl(&self, inputs: Value) -> Result<Value, BaseError> {
        self.initialize_if_needed().await?;

        let retrieval_input = Self::validate_inputs(&inputs)?;
        let query = retrieval_input.query;
        if query.trim().is_empty() {
            return Err(input_param_error("Query must be a non-empty string"));
        }

        let kbs = self.lock_kbs().clone();
        let results = self
            .config
            .backend
            .retrieve_multi_kb_with_source(&kbs, &query, &self.config.retrieval_config)
            .await
            .map_err(|_cause| invoke_call_failed("Knowledge retrieval retrieve call failed"))?;

        Ok(format_output(&results))
    }
}

/// Python `_format_output` (knowledge_retrieval_comp.py:241-250): the texts,
/// plus their `"\n\n"` join (`KnowledgeRetrievalOutput.model_dump()`).
fn format_output(results: &[MultiKBRetrievalResult]) -> Value {
    let texts: Vec<String> = results.iter().map(|result| result.text.clone()).collect();
    let context = texts.join("\n\n");
    KnowledgeRetrievalOutput {
        results: texts,
        context,
    }
    .model_dump()
}

#[async_trait]
impl ComponentExecutable for KnowledgeRetrievalExecutable {
    /// Python `invoke` (knowledge_retrieval_comp.py:80-143).
    async fn invoke(
        &self,
        inputs: Value,
        _session: NodeSessionApi,
        _ctx: Option<&Value>,
    ) -> Result<Value, BaseError> {
        self.invoke_impl(inputs).await
    }

    /// Python's base `component_type` resolves to `""`; this port's convention
    /// is the component class name (the sibling LLM components do the same).
    fn component_type(&self) -> &str {
        "KnowledgeRetrievalComponent"
    }

    /// Python `type(executable).__name__` (vertex.py:88).
    fn class_name(&self) -> &str {
        "KnowledgeRetrievalExecutable"
    }
}

// ---- KnowledgeRetrievalComponent (knowledge_retrieval_comp.py:253-262) ----

/// Python `KnowledgeRetrievalComponent` (knowledge_retrieval_comp.py:253).
pub struct KnowledgeRetrievalComponent {
    /// `self._config`.
    config: KnowledgeRetrievalCompConfig,
}

impl KnowledgeRetrievalComponent {
    /// Python `__init__` (knowledge_retrieval_comp.py:254-256); the
    /// `component_config=None` default has no Rust analogue (divergence 5).
    pub fn new(config: KnowledgeRetrievalCompConfig) -> Self {
        Self { config }
    }

    /// Python's `_config` attribute.
    pub fn config(&self) -> &KnowledgeRetrievalCompConfig {
        &self.config
    }

    /// Python `to_executable` (knowledge_retrieval_comp.py:261-262) — a fresh
    /// executable per call (divergence 6).
    pub fn executable(&self) -> Arc<KnowledgeRetrievalExecutable> {
        Arc::new(KnowledgeRetrievalExecutable::new(self.config.clone()))
    }
}

impl ComponentComposable for KnowledgeRetrievalComponent {
    /// Python `to_executable` (knowledge_retrieval_comp.py:261-262).
    fn to_executable(&self) -> Arc<dyn Executable> {
        self.executable()
    }

    // `add_component` is upstream's explicit override with a body identical to
    // the `ComponentComposable` default (knowledge_retrieval_comp.py:258-259 vs
    // component.py:235-248), so the trait default stands in for it (same as
    // `ReActAgentComp`).
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::graph::graph::PregelGraph;
    use crate::graph::EdgeSource;
    use crate::session::internal::{BaseSession, NodeSession, WorkflowSession};
    use crate::workflow::base::{WorkflowCard, WorkflowExecutionState};
    use crate::workflow::components::condition::testing::mock_session;
    use crate::workflow::components::flow::{End, Start};
    use crate::workflow::engine::AddWorkflowCompArgs;
    use crate::workflow::Workflow;

    use super::super::retrieval_backend::{DistanceMetric, StoreType};
    use super::*;

    /// The Python test's `_make_retrieval_results` helper
    /// (`test_knowledge_retrieval_comp.py:67-81`).
    fn results(texts: &[&str]) -> Vec<MultiKBRetrievalResult> {
        texts
            .iter()
            .enumerate()
            .map(|(index, text)| {
                let score = 0.9 - index as f64 * 0.1;
                MultiKBRetrievalResult {
                    text: (*text).to_string(),
                    score,
                    raw_score: score,
                    raw_score_scaled: score,
                    kb_ids: vec![json!("test_kb")],
                    metadata: serde_json::from_value(json!({"source": "test"})).unwrap(),
                }
            })
            .collect()
    }

    fn embedding_config() -> EmbeddingConfig {
        EmbeddingConfig {
            model_name: "text-embedding-test".to_string(),
            base_url: "http://fake-embed.api.com".to_string(),
            api_key: Some("fake-embed-key".to_string()),
        }
    }

    fn kb_config(kb_id: &str, collection: &str) -> ComponentKBConfig {
        ComponentKBConfig {
            kb_config: KnowledgeBaseConfig {
                kb_id: kb_id.to_string(),
                index_type: KnowledgeBaseIndexType::Vector,
                use_graph: false,
                chunk_size: 512,
                chunk_overlap: 50,
                use_caption_for_images: false,
            },
            vector_store_config: VectorStoreConfig {
                store_provider: StoreType::Chroma,
                database_name: String::new(),
                collection_name: collection.to_string(),
                distance_metric: DistanceMetric::Cosine,
            },
            embed_config: Some(embedding_config()),
            embed_additional_config: Map::new(),
        }
    }

    /// The Python test's `_default_kr_config`
    /// (`test_knowledge_retrieval_comp.py:84-109`), with the backend injected.
    fn config(backend: Arc<FakeBackend>) -> KnowledgeRetrievalCompConfig {
        KnowledgeRetrievalCompConfig {
            base: ComponentConfig::default(),
            component_kb_configs: vec![kb_config("test_kb", "test_collection")],
            vector_store_connection_config: Map::new(),
            retrieval_config: RetrievalConfig {
                top_k: 3,
                ..Default::default()
            },
            model_id: None,
            model_client_config: None,
            model_config: None,
            backend,
        }
    }

    /// The port of the four `patch(...)` targets in the Python test: what the
    /// fake `create_vector_store` / `OpenAIEmbedding` / `SimpleKnowledgeBase` /
    /// `retrieve_multi_kb_with_source` recorded and answered.
    #[derive(Default)]
    struct FakeBackend {
        /// Every `create_knowledge_base` request, in call order.
        kb_requests: Mutex<Vec<RecordedKbRequest>>,
        /// `retrieve_multi_kb_with_source`'s answer.
        results: Mutex<Vec<MultiKBRetrievalResult>>,
        /// When set, every call fails with it.
        failure: Mutex<Option<String>>,
        /// The handle counter (see [`KnowledgeBaseHandle`]).
        next_handle: Mutex<u64>,
        /// The queries the retrieve call saw.
        queries: Mutex<Vec<String>>,
    }

    /// A `create_knowledge_base` call, flattened for assertions.
    #[derive(Clone, Debug, PartialEq)]
    struct RecordedKbRequest {
        kb_id: String,
        collection_name: String,
        embed_model_name: Option<String>,
        use_graph: bool,
        has_llm_client: bool,
    }

    impl FakeBackend {
        fn with_results(texts: &[&str]) -> Arc<Self> {
            let backend = Self::default();
            *backend
                .results
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = results(texts);
            Arc::new(backend)
        }

        fn failing(message: &str) -> Arc<Self> {
            let backend = Self::default();
            *backend
                .failure
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(message.to_string());
            Arc::new(backend)
        }

        fn failure(&self) -> Option<String> {
            self.failure
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }

        fn recorded(&self) -> Vec<RecordedKbRequest> {
            self.kb_requests
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }

        fn queries(&self) -> Vec<String> {
            self.queries
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }
    }

    #[async_trait]
    impl KnowledgeRetrievalBackend for FakeBackend {
        async fn create_knowledge_base(
            &self,
            request: KnowledgeBaseRequest<'_>,
        ) -> Result<KnowledgeBaseHandle, BaseError> {
            if let Some(message) = self.failure() {
                return Err(invoke_call_failed(&message));
            }
            self.kb_requests
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(RecordedKbRequest {
                    kb_id: request.kb_config.kb_id.clone(),
                    collection_name: request.vector_store_config.collection_name.clone(),
                    embed_model_name: request.embed_config.map(|config| config.model_name.clone()),
                    use_graph: request.use_graph,
                    has_llm_client: request.llm_client.is_some(),
                });
            let mut next = self
                .next_handle
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *next += 1;
            Ok(KnowledgeBaseHandle::new(*next))
        }

        async fn retrieve_multi_kb_with_source(
            &self,
            kbs: &[KnowledgeBaseHandle],
            query: &str,
            _config: &RetrievalConfig,
        ) -> Result<Vec<MultiKBRetrievalResult>, BaseError> {
            if let Some(message) = self.failure() {
                return Err(invoke_call_failed(&message));
            }
            assert!(
                !kbs.is_empty(),
                "the component must have built its knowledge bases first"
            );
            self.queries
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(query.to_string());
            Ok(self
                .results
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone())
        }
    }

    /// The Python tests' `_mock_session()` / `_mock_context()`
    /// (`test_knowledge_retrieval_comp.py:112-122`) — the session is unused
    /// (divergence 2), so the port only needs a well-formed one.
    fn session() -> NodeSessionApi {
        let (session, _state) = mock_session();
        NodeSessionApi::new(NodeSession::new(session, "kr_test", None, false), false)
    }

    async fn invoke(
        executable: &KnowledgeRetrievalExecutable,
        inputs: Value,
    ) -> Result<Value, BaseError> {
        executable.invoke(inputs, session(), None).await
    }

    // ---- KnowledgeRetrievalInput (test_knowledge_retrieval_comp.py:154-164) ----

    /// `test_valid_input` (156-159).
    #[test]
    fn input_valid() {
        let input = KnowledgeRetrievalInput::model_validate(&json!({"query": "test query"}))
            .expect("valid");
        assert_eq!(input.query, "test query");
        // A missing query is required, a non-string is a type error.
        assert_eq!(
            KnowledgeRetrievalInput::model_validate(&json!({})),
            Err("query: Field required".to_string())
        );
        assert_eq!(
            KnowledgeRetrievalInput::model_validate(&json!({"query": 7})),
            Err("query: Input should be a valid string".to_string())
        );
    }

    /// `test_extra_fields_allowed` (161-164) — the extra key is accepted and
    /// dropped (divergence 7: upstream exposes it as an attribute).
    #[test]
    fn input_extra_fields_allowed() {
        let input =
            KnowledgeRetrievalInput::model_validate(&json!({"query": "q", "extra_field": "extra"}))
                .expect("valid");
        assert_eq!(input.query, "q");
    }

    // ---- KnowledgeRetrievalOutput (test_knowledge_retrieval_comp.py:170-184) ----

    /// `test_defaults` (172-176).
    #[test]
    fn output_defaults() {
        assert_eq!(
            KnowledgeRetrievalOutput::default().model_dump(),
            json!({"results": [], "context": ""})
        );
    }

    /// `test_with_values` (178-184).
    #[test]
    fn output_with_values() {
        let output = KnowledgeRetrievalOutput {
            results: vec!["text1".to_string(), "text2".to_string()],
            context: "text1\n\ntext2".to_string(),
        };
        assert_eq!(
            output.model_dump(),
            json!({"results": ["text1", "text2"], "context": "text1\n\ntext2"})
        );
    }

    // ---- KnowledgeRetrievalExecutable (test_knowledge_retrieval_comp.py:190-441) ----

    /// `test_invoke_returns_results` (196-213).
    #[tokio::test]
    async fn invoke_returns_results_and_joined_context() {
        let backend = FakeBackend::with_results(&["doc A", "doc B"]);
        let executable = KnowledgeRetrievalExecutable::new(config(backend));
        let output = invoke(&executable, json!({"query": "test query"}))
            .await
            .expect("retrieval succeeds");
        assert_eq!(output["results"], json!(["doc A", "doc B"]));
        assert!(output["context"].as_str().unwrap().contains("doc A"));
        assert!(output["context"].as_str().unwrap().contains("doc B"));
        // `assert "results_with_metadata" not in output`.
        assert!(output.get("results_with_metadata").is_none());
    }

    /// `test_invoke_empty_query_raises` (215-233).
    #[tokio::test]
    async fn invoke_empty_query_raises() {
        let backend = FakeBackend::with_results(&["doc"]);
        let executable = KnowledgeRetrievalExecutable::new(config(backend.clone()));
        let error = invoke(&executable, json!({"query": "   "}))
            .await
            .expect_err("blank query");
        assert_eq!(
            error.code(),
            StatusCode::ComponentKnowledgeRetrievalInputParamError.code()
        );
        assert_eq!(backend.queries(), Vec::<String>::new());
    }

    /// `test_invoke_missing_query_raises` (235-253).
    #[tokio::test]
    async fn invoke_missing_query_raises() {
        let backend = FakeBackend::with_results(&["doc"]);
        let executable = KnowledgeRetrievalExecutable::new(config(backend.clone()));
        let error = invoke(&executable, json!({"not_query": "value"}))
            .await
            .expect_err("missing query");
        assert_eq!(
            error.code(),
            StatusCode::ComponentKnowledgeRetrievalInputParamError.code()
        );
        assert_eq!(backend.queries(), Vec::<String>::new());
    }

    /// `test_invoke_retrieval_failure` (255-274).
    #[tokio::test]
    async fn retrieve_failure_becomes_invoke_call_failed() {
        let backend = FakeBackend::failing("connection timeout");
        let executable = KnowledgeRetrievalExecutable::new(config(backend));
        let error = invoke(&executable, json!({"query": "fail query"}))
            .await
            .expect_err("retrieve failure");
        assert_eq!(
            error.code(),
            StatusCode::ComponentKnowledgeRetrievalInvokeCallFailed.code()
        );
    }

    /// `test_embed_config_required_for_vector_index` (276-307) — the inner
    /// `…_EMBED_MODEL_INIT_ERROR` is wrapped into `…_INVOKE_CALL_FAILED` by
    /// `_initialize_if_needed` (divergence 3), which is exactly the pair the
    /// upstream test accepts.
    #[tokio::test]
    async fn vector_index_without_an_embed_config_fails() {
        let backend = Arc::new(FakeBackend::default());
        let mut config = config(backend);
        config.component_kb_configs[0].embed_config = None;
        let executable = KnowledgeRetrievalExecutable::new(config);
        let error = invoke(&executable, json!({"query": "should fail"}))
            .await
            .expect_err("embedding config missing");
        let code = error.code();
        assert!(
            code == StatusCode::ComponentKnowledgeRetrievalEmbedModelInitError.code()
                || code == StatusCode::ComponentKnowledgeRetrievalInvokeCallFailed.code(),
            "unexpected code: {code}"
        );
    }

    /// `test_embed_model_init_failure` (309-322): the backend's embedding
    /// construction fails, and the wrap answers `…_INVOKE_CALL_FAILED`.
    #[tokio::test]
    async fn backend_construction_failure_becomes_invoke_call_failed() {
        let backend = FakeBackend::failing("embed init failed");
        let executable = KnowledgeRetrievalExecutable::new(config(backend));
        let error = invoke(&executable, json!({"query": "embed failure"}))
            .await
            .expect_err("embedding init failure");
        assert_eq!(
            error.code(),
            StatusCode::ComponentKnowledgeRetrievalInvokeCallFailed.code()
        );
    }

    /// `test_invoke_empty_results` (324-344).
    #[tokio::test]
    async fn empty_results_answer_empty_lists_and_context() {
        let backend = FakeBackend::with_results(&[]);
        let executable = KnowledgeRetrievalExecutable::new(config(backend));
        let output = invoke(&executable, json!({"query": "no results query"}))
            .await
            .expect("empty retrieval");
        assert_eq!(output["results"], json!([]));
        assert_eq!(output["context"], json!(""));
    }

    /// `test_invoke_context_joined_with_default_separator` (346-366) — the
    /// separator is the blank line.
    #[tokio::test]
    async fn context_is_joined_with_a_blank_line() {
        let backend = FakeBackend::with_results(&["A", "B", "C"]);
        let executable = KnowledgeRetrievalExecutable::new(config(backend));
        let output = invoke(&executable, json!({"query": "sep query"}))
            .await
            .expect("retrieval");
        assert_eq!(output["context"], json!("A\n\nB\n\nC"));
        assert_eq!(output["results"], json!(["A", "B", "C"]));
    }

    /// `test_invoke_multiple_kb_configs` (368-417) — one knowledge base per
    /// `ComponentKBConfig`.
    #[tokio::test]
    async fn multiple_kb_configs_build_multiple_knowledge_bases() {
        let backend = FakeBackend::with_results(&["from_kb1", "from_kb2"]);
        let mut config = config(backend.clone());
        config.component_kb_configs =
            vec![kb_config("kb_1", "coll_1"), kb_config("kb_2", "coll_2")];
        let executable = KnowledgeRetrievalExecutable::new(config);
        let output = invoke(&executable, json!({"query": "multi kb query"}))
            .await
            .expect("retrieval");
        assert_eq!(backend.recorded().len(), 2);
        assert_eq!(
            backend
                .recorded()
                .iter()
                .map(|request| request.collection_name.clone())
                .collect::<Vec<_>>(),
            vec!["coll_1".to_string(), "coll_2".to_string()]
        );
        assert_eq!(output["results"], json!(["from_kb1", "from_kb2"]));
    }

    /// `test_lazy_initialisation_only_once` (419-441) — the second `invoke`
    /// reuses the first call's build.
    #[tokio::test]
    async fn lazy_initialisation_runs_once() {
        let backend = FakeBackend::with_results(&["doc"]);
        let executable = KnowledgeRetrievalExecutable::new(config(backend.clone()));
        invoke(&executable, json!({"query": "first"}))
            .await
            .expect("first");
        invoke(&executable, json!({"query": "second"}))
            .await
            .expect("second");
        assert_eq!(backend.recorded().len(), 1, "built once");
        assert_eq!(
            backend.queries(),
            vec!["first".to_string(), "second".to_string()]
        );
    }

    /// The construction request carries the pieces upstream threads into
    /// `create_vector_store` / `OpenAIEmbedding` / `SimpleKnowledgeBase`
    /// (knowledge_retrieval_comp.py:171-212).
    #[tokio::test]
    async fn the_knowledge_base_request_carries_the_upstream_inputs() {
        let backend = FakeBackend::with_results(&["doc"]);
        let executable = KnowledgeRetrievalExecutable::new(config(backend.clone()));
        invoke(&executable, json!({"query": "q"}))
            .await
            .expect("retrieval");
        assert_eq!(
            backend.recorded(),
            vec![RecordedKbRequest {
                kb_id: "test_kb".to_string(),
                collection_name: "test_collection".to_string(),
                embed_model_name: Some("text-embedding-test".to_string()),
                use_graph: false,
                has_llm_client: false,
            }]
        );
    }

    /// `use_graph` is read from the **retrieval** config
    /// (knowledge_retrieval_comp.py:167) and `agentic` decides whether an LLM
    /// is built and handed to the knowledge base (156, 201/210).
    #[tokio::test]
    async fn use_graph_comes_from_the_retrieval_config() {
        let backend = FakeBackend::with_results(&["doc"]);
        let mut config = config(backend.clone());
        config.retrieval_config.use_graph = Some(true);
        // `agentic` with no model config fails the initialisation, so this
        // stays `agentic = false`: the llm_client stays absent while
        // `use_graph` still reaches the backend.
        let executable = KnowledgeRetrievalExecutable::new(config);
        invoke(&executable, json!({"query": "q"}))
            .await
            .expect("retrieval");
        let request = backend.recorded().into_iter().next().expect("one request");
        assert!(request.use_graph);
        assert!(!request.has_llm_client);
    }

    /// `agentic = true` without a model config is the upstream
    /// `…_LLM_MODEL_INIT_ERROR`, wrapped into `…_INVOKE_CALL_FAILED`
    /// (knowledge_retrieval_comp.py:217-222 + 159-164).
    #[tokio::test]
    async fn agentic_without_a_model_config_fails() {
        let backend = FakeBackend::with_results(&["doc"]);
        let mut config = config(backend.clone());
        config.retrieval_config.agentic = true;
        let executable = KnowledgeRetrievalExecutable::new(config);
        let error = invoke(&executable, json!({"query": "q"}))
            .await
            .expect_err("no model config");
        assert_eq!(
            error.code(),
            StatusCode::ComponentKnowledgeRetrievalInvokeCallFailed.code()
        );
        assert!(backend.recorded().is_empty());
    }

    /// The `_create_llm_instance` direct-construction half
    /// (knowledge_retrieval_comp.py:218-223).
    #[tokio::test]
    async fn create_llm_instance_builds_from_the_client_and_request_configs() {
        let backend = FakeBackend::with_results(&["doc"]);
        let mut config = config(backend);
        config.model_client_config = Some(ModelClientConfig::new(
            "OpenAI",
            "fake-key",
            "http://fake.api.com",
        ));
        config.model_config = Some(ModelRequestConfig::new("fake-model"));
        let executable = KnowledgeRetrievalExecutable::new(config);
        executable
            .create_llm_instance()
            .await
            .expect("the direct-construction path");
    }

    // ---- KnowledgeRetrievalComponent (test_knowledge_retrieval_comp.py:447-463) ----

    /// `test_to_executable_returns_correct_type` (448-454).
    ///
    /// The probe methods are read through `dyn Executable` (both `Executable`
    /// and `ComponentExecutable` declare `class_name`/`component_type`, so a
    /// concrete-type call would be ambiguous).
    #[test]
    fn to_executable_returns_a_knowledge_retrieval_executable() {
        let component = KnowledgeRetrievalComponent::new(config(FakeBackend::with_results(&[])));
        let as_executable: Arc<dyn Executable> = component.to_executable();
        assert_eq!(as_executable.class_name(), "KnowledgeRetrievalExecutable");
        assert_eq!(
            as_executable.component_type(),
            "KnowledgeRetrievalComponent"
        );
        // Divergence 6: a fresh executable per call, as upstream.
        let first = component.executable();
        let second = component.executable();
        assert!(!Arc::ptr_eq(&first, &second));
    }

    /// `test_add_component_to_graph` (456-463) — against the real builder the
    /// Python test's `MagicMock` stands in for.
    #[test]
    fn add_component_registers_the_node() {
        let component = KnowledgeRetrievalComponent::new(config(FakeBackend::with_results(&[])));
        let mut graph = PregelGraph::new();
        component
            .add_component(&mut graph, "kr_node", false)
            .expect("add component");
        assert!(graph.get_nodes().contains_key("kr_node"));
    }

    // ---- TestKnowledgeRetrievalInWorkflow (test_knowledge_retrieval_comp.py:469-538) ----

    /// Python's `create_workflow_session(session_id=…)`
    /// (`test_knowledge_retrieval_comp.py:110`), a fresh id per call.
    fn workflow_session() -> Arc<dyn BaseSession> {
        Arc::new(WorkflowSession::new(
            None,
            None,
            Some(&uuid::Uuid::new_v4().to_string()),
            None,
            None,
        ))
    }

    /// The `Start → KnowledgeRetrieval → End` shape both workflow tests build
    /// (test_knowledge_retrieval_comp.py:481-499 / 506-530).
    fn build_flow(backend: Arc<FakeBackend>) -> (Workflow, Arc<KnowledgeRetrievalComponent>) {
        let component = Arc::new(KnowledgeRetrievalComponent::new(config(backend)));
        let end = End::new(Some(json!({"responseTemplate": "{{context}}"})))
            .expect("End({\"responseTemplate\": \"{{context}}\"})");

        let mut flow = Workflow::new(WorkflowCard::default());
        flow.set_start_comp(
            "start",
            &Start,
            Some(json!({"query": "${query}"})),
            None,
            None,
        )
        .expect("set start");
        flow.add_workflow_comp(
            "kr",
            component.as_ref(),
            AddWorkflowCompArgs {
                inputs_schema: Some(json!({"query": "${start.query}"})),
                ..Default::default()
            },
        )
        .expect("add kr");
        flow.set_end_comp(
            "end",
            &end,
            Some(json!({"context": "${kr.context}"})),
            None,
            None,
            None,
            None,
            None,
        )
        .expect("set end");
        flow.add_connection(EdgeSource::Single("start".into()), "kr")
            .expect("start -> kr");
        flow.add_connection(EdgeSource::Single("kr".into()), "end")
            .expect("kr -> end");
        (flow, component)
    }

    /// `test_start_kr_end_workflow` (473-501): the run completes and the End
    /// template rendered the retrieved context.
    #[tokio::test]
    async fn start_kr_end_workflow() {
        let backend = FakeBackend::with_results(&["retrieved doc 1", "retrieved doc 2"]);
        let (mut flow, component) = build_flow(backend.clone());
        let result = flow
            .invoke(
                json!({"query": "test workflow query"}),
                workflow_session(),
                None,
            )
            .await
            .expect("workflow invoke");

        assert_eq!(result.state, WorkflowExecutionState::Completed);
        let response = result
            .result
            .get("response")
            .and_then(Value::as_str)
            .unwrap_or("");
        assert!(response.contains("retrieved doc 1"), "{response}");
        assert!(response.contains("retrieved doc 2"), "{response}");
        // The node's own query reached the backend through the `${start.query}`
        // wiring (test_knowledge_retrieval_comp.py:501 area).
        assert_eq!(backend.queries(), vec!["test workflow query".to_string()]);
        // `component` is kept alive by the flow's executable; the binding
        // documents that the node ran the instance built from `config`.
        assert_eq!(component.config().retrieval_config.top_k, 3);
    }

    /// `test_start_kr_end_workflow_empty_results` (503-538): no results still
    /// completes, with the End template rendering the empty context.
    #[tokio::test]
    async fn start_kr_end_workflow_empty_results() {
        let (mut flow, _component) = build_flow(FakeBackend::with_results(&[]));
        let result = flow
            .invoke(json!({"query": "nothing"}), workflow_session(), None)
            .await
            .expect("workflow invoke");
        assert_eq!(result.state, WorkflowExecutionState::Completed);
        assert_eq!(
            result.result.get("response").and_then(Value::as_str),
            Some("")
        );
    }
}
