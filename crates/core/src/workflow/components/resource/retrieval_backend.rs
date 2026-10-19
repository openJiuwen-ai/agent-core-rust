//! The `retrieval` subsystem as [`knowledge_retrieval_comp`] needs it — the
//! mirrors of the upstream types plus the injected backend trait.
//!
//! `super::knowledge_retrieval_comp` (Python `knowledge_retrieval_comp.py`)
//! reaches five module-level symbols of the upstream `retrieval` package, none
//! of which this crate ports (the subsystem is 84 files / ~13,180 lines and
//! outside the graph/workflow scope):
//!
//! | Python | here |
//! |---|---|
//! | `create_vector_store` (knowledge_retrieval_comp.py:171) | [`KnowledgeRetrievalBackend::create_knowledge_base`] |
//! | `OpenAIEmbedding` (185) | same (see divergences) |
//! | `SimpleKnowledgeBase` / `GraphKnowledgeBase` (196-212) | same |
//! | `retrieve_multi_kb_with_source` (109) | [`KnowledgeRetrievalBackend::retrieve_multi_kb_with_source`] |
//! | `MultiKBRetrievalResult` (109) | [`MultiKBRetrievalResult`] |
//!
//! # Divergences (documented)
//!
//! 1. **No `use` of the subsystem — the backend is injected.** Upstream calls
//!    the module globals directly; here they are one
//!    [`KnowledgeRetrievalBackend`] held by the component's config, and the
//!    caller supplies the implementation (this port's tests supply a double,
//!    exactly as `test_knowledge_retrieval_comp.py` patches all four symbols
//!    out). Recorded in `jiuwen-core-openjiuwen-core-structure-rules.md` §3.
//! 2. **The three construction steps are one trait method.** Upstream builds a
//!    vector store, then an embedding model, then the knowledge base — but the
//!    component never inspects any of the three results, and
//!    `_initialize_if_needed`'s `except Exception` wraps every one of their
//!    failures into the same `…_INVOKE_CALL_FAILED` code, so the port collapses
//!    them into [`KnowledgeRetrievalBackend::create_knowledge_base`]. The one
//!    construction step that is *not* the backend's is the component's own
//!    "embedding config is required for vector/hybrid" check
//!    (knowledge_retrieval_comp.py:177-182), which stays in the component.
//! 3. **Opaque handles instead of objects.** A vector store / embedding model /
//!    knowledge base is only ever threaded from one call into the next, so the
//!    backend answers a [`KnowledgeBaseHandle`] token rather than a Rust object
//!    — the port has no reflection/downcasting to unwrap a type-erased handle.
//! 4. **Only the types the component touches are mirrored.** `IndexConfig`,
//!    `SearchResult`, `RetrievalResult` and `RerankerConfig` (`config.py` /
//!    `retrieval_result.py`) have no reader in `knowledge_retrieval_comp.py`
//!    and are not mirrored. `MultiKBRetrievalResult` is mirrored in full even
//!    though `_format_output` reads only `.text`, because it is the currency of
//!    the backend trait's return type.
//! 5. **`VectorStoreConfig.database_name`'s pydantic `pattern` is an explicit
//!    [`VectorStoreConfig::validate`]** — Rust's derive-only structs do not
//!    validate on construction (the design doc §9.4 note); the check is
//!    available but, as upstream, is not re-run by the executable.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::common::exception::BaseError;
use crate::models::model::Model;

// ---- StoreType (retrieval/common/config.py:67-72) ----

/// Python `StoreType` (retrieval/common/config.py:67) — the vector-store
/// provider names. Serialised lower-case (`pgvector`, not `pg_vector`), which
/// is `StoreType.PGVector.value` upstream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StoreType {
    Milvus,
    Chroma,
    PgVector,
}

// ---- EmbeddingConfig (foundation/store/base_embedding.py:16-21) ----

/// Python `EmbeddingConfig` (`foundation/store/base_embedding.py:16`) — the
/// embedding-model half of a `ComponentKBConfig`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingConfig {
    /// `model_name`.
    pub model_name: String,
    /// `base_url`.
    pub base_url: String,
    /// `api_key`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
}

// ---- KnowledgeBaseConfig (retrieval/common/config.py:28-40) ----

/// Python `KnowledgeBaseConfig.index_type`'s
/// `Literal["hybrid", "bm25", "vector"]` (retrieval/common/config.py:32).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KnowledgeBaseIndexType {
    /// The dataclass default.
    #[default]
    Hybrid,
    Bm25,
    Vector,
}

/// Python `KnowledgeBaseConfig` (retrieval/common/config.py:28).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeBaseConfig {
    /// `kb_id` — required (no default) upstream.
    pub kb_id: String,
    /// `index_type`, default `hybrid`.
    #[serde(default)]
    pub index_type: KnowledgeBaseIndexType,
    /// `use_graph`, default `False`.
    #[serde(default)]
    pub use_graph: bool,
    /// `chunk_size`, default `512`.
    #[serde(default = "default_chunk_size")]
    pub chunk_size: i64,
    /// `chunk_overlap`, default `50`.
    #[serde(default = "default_chunk_overlap")]
    pub chunk_overlap: i64,
    /// `use_caption_for_images`, default `False`.
    #[serde(default)]
    pub use_caption_for_images: bool,
}

fn default_chunk_size() -> i64 {
    512
}

fn default_chunk_overlap() -> i64 {
    50
}

// ---- VectorStoreConfig (retrieval/common/config.py:75-81) ----

/// Python `VectorStoreConfig.distance_metric`'s
/// `Literal["cosine", "euclidean", "dot"]` (config.py:81).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DistanceMetric {
    /// The dataclass default.
    #[default]
    Cosine,
    Euclidean,
    Dot,
}

/// Python `VectorStoreConfig` (retrieval/common/config.py:75).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VectorStoreConfig {
    /// `store_provider` — required upstream.
    pub store_provider: StoreType,
    /// `database_name`, default `""`; pydantic constrains it to
    /// `^[A-Za-z0-9_]*$` (see [`VectorStoreConfig::validate`]).
    #[serde(default)]
    pub database_name: String,
    /// `collection_name` — required upstream.
    pub collection_name: String,
    /// `distance_metric`, default `cosine`.
    #[serde(default)]
    pub distance_metric: DistanceMetric,
}

impl VectorStoreConfig {
    /// Pydantic's `pattern=r"^[A-Za-z0-9_]*$"` on `database_name`
    /// (config.py:79). Answers pydantic's `string_pattern_mismatch` text
    /// verbatim so a caller can render it like a validation error.
    pub fn validate(&self) -> Result<(), String> {
        if self
            .database_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Ok(());
        }
        Err("database_name: String should match pattern '^[A-Za-z0-9_]*$'".to_string())
    }
}

// ---- RetrievalConfig (retrieval/common/config.py:43-53) ----

/// Python `RetrievalConfig` (retrieval/common/config.py:43) — the retrieval
/// knobs. `top_k` reaches the component's log line, `agentic` decides whether
/// an LLM is built, `use_graph` picks the knowledge-base flavour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetrievalConfig {
    /// `top_k`, default `5`.
    #[serde(default = "default_top_k")]
    pub top_k: i64,
    /// `score_threshold`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score_threshold: Option<f64>,
    /// `use_graph`, default `None` ("None uses default config").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_graph: Option<bool>,
    /// `agentic`, default `False`.
    #[serde(default)]
    pub agentic: bool,
    /// `graph_expansion`, default `False`.
    #[serde(default)]
    pub graph_expansion: bool,
    /// `filters`, default `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Map<String, Value>>,
}

fn default_top_k() -> i64 {
    5
}

impl Default for RetrievalConfig {
    /// The pydantic field defaults.
    fn default() -> Self {
        Self {
            top_k: default_top_k(),
            score_threshold: None,
            use_graph: None,
            agentic: false,
            graph_expansion: false,
            filters: None,
        }
    }
}

// ---- MultiKBRetrievalResult (retrieval/common/retrieval_result.py:34-41) ----

/// Python `MultiKBRetrievalResult` (retrieval/common/retrieval_result.py:34) —
/// what one retrieval call answers. `_format_output` reads only `.text`; the
/// rest is carried because it is the backend trait's currency.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MultiKBRetrievalResult {
    /// `text`.
    pub text: String,
    /// `score`.
    pub score: f64,
    /// `raw_score`.
    pub raw_score: f64,
    /// `raw_score_scaled` — "between 0 and 1" per the upstream annotation (not
    /// validated).
    pub raw_score_scaled: f64,
    /// `kb_ids: list` (untyped upstream — the port keeps the members as
    /// [`Value`]).
    #[serde(default)]
    pub kb_ids: Vec<Value>,
    /// `metadata`.
    #[serde(default)]
    pub metadata: Map<String, Value>,
}

// ---- the injected backend ----

/// A knowledge base as the component sees it — the port of "a
/// `SimpleKnowledgeBase`/`GraphKnowledgeBase` instance the component threads
/// from `_create_knowledge_bases` into `retrieve_multi_kb_with_source`".
///
/// Divergence 3: an opaque token, not a Rust object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KnowledgeBaseHandle(u64);

impl KnowledgeBaseHandle {
    /// Wrap a backend-chosen id.
    pub fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// The wrapped id.
    pub fn raw(&self) -> u64 {
        self.0
    }
}

/// One `ComponentKBConfig`'s worth of work for `_create_knowledge_bases`
/// (knowledge_retrieval_comp.py:166-214).
///
/// Carries the three upstream calls' inputs: `create_vector_store`'s
/// `vector_store_config` + `**vector_store_connection_config`,
/// `OpenAIEmbedding`'s `embed_config` + `**embed_additional_config`, and the
/// `use_graph`/`llm_client` pair that picks between `GraphKnowledgeBase` and
/// `SimpleKnowledgeBase`.
pub struct KnowledgeBaseRequest<'a> {
    /// `component_kb_config.kb_config`.
    pub kb_config: &'a KnowledgeBaseConfig,
    /// `component_kb_config.vector_store_config`.
    pub vector_store_config: &'a VectorStoreConfig,
    /// `**self._config.vector_store_connection_config`.
    pub vector_store_connection_config: &'a Map<String, Value>,
    /// `component_kb_config.embed_config` — `None` means "no embedding model"
    /// (the component has already rejected the vector/hybrid case).
    pub embed_config: Option<&'a EmbeddingConfig>,
    /// `**component_kb_config.embed_additional_config`.
    pub embed_additional_config: &'a Map<String, Value>,
    /// `self._config.retrieval_config.use_graph` — `GraphKnowledgeBase` when
    /// true, `SimpleKnowledgeBase` otherwise.
    pub use_graph: bool,
    /// `llm_client=self._llm` (knowledge_retrieval_comp.py:201/210) — present
    /// only when `retrieval_config.agentic` built one.
    pub llm_client: Option<&'a Arc<Model>>,
}

/// The upstream `retrieval` package as `knowledge_retrieval_comp.py` uses it.
///
/// Implemented by the caller (and by this port's test doubles); the component
/// never reaches a `retrieval` module.
#[async_trait]
pub trait KnowledgeRetrievalBackend: Send + Sync {
    /// `create_vector_store(...)` → `OpenAIEmbedding(...)` →
    /// `SimpleKnowledgeBase(...)`/`GraphKnowledgeBase(...)` for one
    /// `ComponentKBConfig` (divergence 2 merges the three).
    ///
    /// Every failure is wrapped by the component into
    /// `COMPONENT_KNOWLEDGE_RETRIEVAL_INVOKE_CALL_FAILED`, so the returned
    /// error's code does not surface.
    async fn create_knowledge_base(
        &self,
        request: KnowledgeBaseRequest<'_>,
    ) -> Result<KnowledgeBaseHandle, BaseError>;

    /// Python `retrieve_multi_kb_with_source(kbs=…, query=…, config=…)`
    /// (knowledge_retrieval_comp.py:109-113).
    async fn retrieve_multi_kb_with_source(
        &self,
        kbs: &[KnowledgeBaseHandle],
        query: &str,
        config: &RetrievalConfig,
    ) -> Result<Vec<MultiKBRetrievalResult>, BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn store_type_serialises_lower_case() {
        // `StoreType.PGVector.value == "pgvector"` — not `pg_vector`.
        assert_eq!(
            serde_json::to_value(StoreType::PgVector).unwrap(),
            json!("pgvector")
        );
        assert_eq!(
            serde_json::to_value(StoreType::Chroma).unwrap(),
            json!("chroma")
        );
        assert_eq!(
            serde_json::to_value(StoreType::Milvus).unwrap(),
            json!("milvus")
        );
    }

    #[test]
    fn knowledge_base_config_defaults_match_the_pydantic_fields() {
        // config.py:28-40 — kb_id is required, everything else defaults.
        let missing: Result<KnowledgeBaseConfig, _> = serde_json::from_value(json!({}));
        assert!(missing.is_err(), "kb_id has no default");

        let config: KnowledgeBaseConfig = serde_json::from_value(json!({"kb_id": "kb1"})).unwrap();
        assert_eq!(config.index_type, KnowledgeBaseIndexType::Hybrid);
        assert!(!config.use_graph);
        assert_eq!(config.chunk_size, 512);
        assert_eq!(config.chunk_overlap, 50);
        assert!(!config.use_caption_for_images);
        // The literal spellings are the wire spellings.
        let config: KnowledgeBaseConfig =
            serde_json::from_value(json!({"kb_id": "kb1", "index_type": "bm25"})).unwrap();
        assert_eq!(config.index_type, KnowledgeBaseIndexType::Bm25);
        let config: KnowledgeBaseConfig =
            serde_json::from_value(json!({"kb_id": "kb1", "index_type": "vector"})).unwrap();
        assert_eq!(config.index_type, KnowledgeBaseIndexType::Vector);
    }

    #[test]
    fn vector_store_config_pattern_validation() {
        // config.py:79 — `database_name` matches `^[A-Za-z0-9_]*$`.
        let mut config = VectorStoreConfig {
            store_provider: StoreType::Chroma,
            database_name: "kb_2025".to_string(),
            collection_name: "test_collection".to_string(),
            distance_metric: DistanceMetric::Cosine,
        };
        assert_eq!(config.validate(), Ok(()));
        // The empty string matches (`*`).
        config.database_name = String::new();
        assert_eq!(config.validate(), Ok(()));
        // A dash does not.
        config.database_name = "kb-2025".to_string();
        assert_eq!(
            config.validate(),
            Err("database_name: String should match pattern '^[A-Za-z0-9_]*$'".to_string())
        );
    }

    #[test]
    fn distance_metric_and_retrieval_config_defaults() {
        let store: VectorStoreConfig = serde_json::from_value(json!({
            "store_provider": "milvus", "collection_name": "c"
        }))
        .unwrap();
        assert_eq!(store.distance_metric, DistanceMetric::Cosine);
        assert_eq!(store.database_name, "");

        let config = RetrievalConfig::default();
        assert_eq!(config.top_k, 5);
        assert_eq!(config.score_threshold, None);
        assert_eq!(config.use_graph, None);
        assert!(!config.agentic);
        assert!(!config.graph_expansion);
        assert_eq!(config.filters, None);
        // `use_graph` is a three-state (`None` means "use the default config").
        let config: RetrievalConfig =
            serde_json::from_value(json!({"top_k": 3, "use_graph": false})).unwrap();
        assert_eq!(config.top_k, 3);
        assert_eq!(config.use_graph, Some(false));
    }

    #[test]
    fn multi_kb_result_keeps_the_wire_shape() {
        // retrieval_result.py:34-41 — the helper in
        // `test_knowledge_retrieval_comp.py:67-81` builds exactly this.
        let result = MultiKBRetrievalResult {
            text: "doc A".to_string(),
            score: 0.9,
            raw_score: 0.9,
            raw_score_scaled: 0.9,
            kb_ids: vec![json!("test_kb")],
            metadata: serde_json::from_value(json!({"source": "test"})).unwrap(),
        };
        let value = serde_json::to_value(&result).unwrap();
        assert_eq!(value["kb_ids"], json!(["test_kb"]));
        assert_eq!(value["metadata"], json!({"source": "test"}));
        let back: MultiKBRetrievalResult = serde_json::from_value(value).unwrap();
        assert_eq!(back, result);
    }
}
