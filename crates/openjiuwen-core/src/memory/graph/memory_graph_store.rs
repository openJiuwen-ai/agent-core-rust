//! Face 10 — `foundation.store.graph.GraphStore`, the vector store the graph
//! engine is written against (plan §3.2, §7.2).
//!
//! The last of the ten injected faces, and the only one that is graph-only
//! vocabulary: the other nine sit in [`crate::memory::storage`] because E, G
//! and L share them, while this one is reached by `graph_memory` and nothing
//! else. It therefore lives beside the rest of the graph subsystem, the same
//! 归属 rule the Y18 row records for the four `foundation/store/graph/**`
//! mirrors around it.
//!
//! Two upstream modules are folded in here:
//!
//! | upstream | here |
//! |---|---|
//! | `foundation/store/graph/base_graph_store.py` — the `GraphStore` Protocol | [`MemoryGraphStore`] |
//! | `foundation/store/graph/constants.py` — the three collection names | [`ENTITY_COLLECTION`] et al. |
//! | `foundation/store/graph/config.py` — `GraphConfig` | [`GraphStoreConfig`] |
//!
//! # The mirrored subset
//!
//! §3.2 mirrors the interface **as the ported code uses it**, not the whole
//! Protocol. `graph_memory` reaches `config`, `embedder` / `attach_embedder`,
//! `return_similarity_score`, `is_empty`, `query`, `search`, `add_entity`,
//! `add_relation`, `add_episode`, `delete` and `refresh`. Left out:
//!
//! - **`from_config` / `GraphStoreFactory`** — the port injects the store
//!   instead of building one (D6), so a backend registry has nothing to do.
//!   `GraphMemory` holds an `Arc<dyn MemoryGraphStore>` the caller supplies.
//! - **`add_data`, `rebuild`, `close`, `semophore`** — no caller in the
//!   ported range (checked over `memory/graph/**`: zero hits). `rebuild` and
//!   `close` are backend lifecycle, `add_data` the raw escape hatch behind the
//!   three typed `add_*` calls, `semophore` the Milvus concurrency limiter
//!   whose job `GraphMemory` does with its own semaphore (`base.py:148`).
//! - **the `GraphConfig` fields the engine never reads** (`uri`, `name`,
//!   `token`, `timeout`, `extras`, `embed_dim`, `db_embed_config`,
//!   `embedding_model`). They configure a *backend*; the port has none. What
//!   the engine reads is [`GraphStoreConfig`]'s four fields — see there.
//!
//! # Divergences (documented)
//!
//! 1. **The store is injected, and every mutating call takes `&self`.** The
//!    caller supplies the implementation (face 10 of D2); `attach_embedder` is
//!    the one upstream method that writes, and the port keeps it on `&self` by
//!    leaving the interior mutability to the implementation — the treatment
//!    [`MemoryGraphStore::embedder`] and `rerank` get in
//!    `storage/reranker.rs`.
//! 2. **The keyword arguments become request structs.** Upstream's calls mix
//!    positional with keyword (`query(collection, ids=…, expr=…, limit=…)`,
//!    `add_entity(entities=…, upsert=…, flush=…, no_embed=…)`) and every
//!    `**kwargs` reaches the backend untyped. Rust has no default arguments,
//!    so each such call is one struct, as [`VectorSearchRequest`] and
//!    [`RerankRequest`] are for faces 2 and 7.
//! 3. **A row is a [`Map`], not a dict.** `query` answers `list[dict]` and
//!    `search` a `dict[collection, list[dict]]`; the port answers
//!    `Vec<Map<String, Value>>` / `BTreeMap<String, Vec<Map<String, Value>>>`.
//!    Both are the JSON shape a row is stored as, which is what every caller
//!    feeds straight into a graph object (`states.py:41`, `base.py:633`).
//! 4. **`is_empty` is synchronous.** It is `def`, not `async def`, upstream —
//!    the only non-async member of the Protocol besides the properties — and
//!    the engine calls it that way (`base.py:609`).
//! 5. **`GraphStoreConfig` is the used subset of `GraphConfig`.** Upstream's
//!    `GraphConfig` carries eleven fields; four reach the engine —
//!    `backend` (through the factory the port drops, divergence 1),
//!    `max_concurrent` (`base.py:148`), `embed_batch_size` (`base.py:1023`,
//!    `states.py:259`) and `request_max_retries` (`base.py:498`,
//!    `states.py:256`), plus `db_storage_config` (`base.py:129,563`). The rest
//!    belong to a backend this batch does not have.
//! 6. **`GraphStoreStorageConfig` is trimmed to the two columns read.** Of its
//!    nine storage limits the engine reads `language` (`base.py:129`, the
//!    language code's max width) and `user_id` (`base.py:563`, the
//!    `validate_add_memory_input` bound). Upstream's other seven are the Milvus
//!    `varchar`/`array` widths of a schema the port never builds.
//! 7. **`check_validity` is gone.** Upstream's `@model_validator` either
//!    `makedirs` a file-path `uri` or opens a socket to a `://` one
//!    (`config.py:47-73`) — both are "does this backend's address resolve",
//!    which an injected store has already answered by existing.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::common::exception::BaseError;
use crate::memory::graph::graph_object::{Entity, Episode, Relation};
use crate::memory::graph::query_expr::QueryExpr;
use crate::memory::graph::result_ranking::RankConfig;
use crate::memory::storage::embedding::EmbeddingBackend;
use crate::memory::storage::reranker::Reranker;

// ---- the collection names (constants.py:11-13) ----

/// `ENTITY_COLLECTION` (`constants.py:11`) — the node collection.
pub const ENTITY_COLLECTION: &str = "ENTITY_COLLECTION";

/// `RELATION_COLLECTION` (`constants.py:12`) — the edge collection.
pub const RELATION_COLLECTION: &str = "RELATION_COLLECTION";

/// `EPISODE_COLLECTION` (`constants.py:13`) — the source-fragment collection.
pub const EPISODE_COLLECTION: &str = "EPISODE_COLLECTION";

/// The three names in the order `GraphMemory.search`'s `_perform_search`
/// indexes them by (`base.py:645`).
pub const COLLECTIONS: [&str; 3] = [ENTITY_COLLECTION, RELATION_COLLECTION, EPISODE_COLLECTION];

// ---- GraphStoreStorageConfig (database_config.py:36) ----

/// Python `GraphStoreStorageConfig` (`database_config.py:36`) — the storage
/// limits the engine reads (divergence 6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphStoreStorageConfig {
    /// `language` (`:41`), default 10 — the language column's width, which
    /// bounds a language code in [`ensure_valid_language`].
    ///
    /// [`ensure_valid_language`]: crate::memory::graph::extraction::prompts::entity_extraction_base::ensure_valid_language
    #[serde(default = "default_language_width")]
    pub language: usize,
    /// `user_id` (`:42`), default 32 — the `user_id` bound
    /// `validate_add_memory_input` is given.
    #[serde(default = "default_user_id_width")]
    pub user_id: usize,
}

/// `language = Field(default=10)` (`database_config.py:41`).
fn default_language_width() -> usize {
    10
}

/// `user_id = Field(default=32)` (`database_config.py:42`).
fn default_user_id_width() -> usize {
    32
}

impl Default for GraphStoreStorageConfig {
    fn default() -> Self {
        Self {
            language: default_language_width(),
            user_id: default_user_id_width(),
        }
    }
}

// ---- GraphStoreConfig (config.py:23) ----

/// Python `GraphConfig` (`config.py:23`) as the graph engine reads it
/// (divergences 5, 6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphStoreConfig {
    /// `backend` (`:30`), default `"milvus"` — which backend the config asked
    /// for. The port keeps it as provenance only: the store arrives injected.
    #[serde(default = "default_backend")]
    pub backend: String,
    /// `max_concurrent` (`:35`), default 10 — the cap `GraphMemory`'s own
    /// semaphore is built from (`base.py:148`, `or 8` when falsy).
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: i64,
    /// `embed_batch_size` (`:37`), default 10 — passed to `embed_documents`.
    #[serde(default = "default_embed_batch_size")]
    pub embed_batch_size: i64,
    /// `request_max_retries` (`:41`), default 5 — the LLM and embedding retry
    /// budget (`base.py:498`, `states.py:256,271`).
    #[serde(default = "default_request_max_retries")]
    pub request_max_retries: i64,
    /// `db_storage_config` (`:39`).
    #[serde(default)]
    pub db_storage_config: GraphStoreStorageConfig,
}

/// `backend = Field(default="milvus")` (`config.py:30`).
fn default_backend() -> String {
    "milvus".to_string()
}

/// `max_concurrent = Field(default=10)` (`config.py:35`).
fn default_max_concurrent() -> i64 {
    10
}

/// `embed_batch_size = Field(default=10)` (`config.py:37`).
fn default_embed_batch_size() -> i64 {
    10
}

/// `request_max_retries = Field(default=5)` (`config.py:41`).
fn default_request_max_retries() -> i64 {
    5
}

impl Default for GraphStoreConfig {
    fn default() -> Self {
        Self {
            backend: default_backend(),
            max_concurrent: default_max_concurrent(),
            embed_batch_size: default_embed_batch_size(),
            request_max_retries: default_request_max_retries(),
            db_storage_config: GraphStoreStorageConfig::default(),
        }
    }
}

// ---- the request structs (divergence 2) ----

/// One `query` call (`base_graph_store.py:119`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphQuery {
    /// `collection` — one of [`COLLECTIONS`].
    pub collection: String,
    /// `ids` — the uuids to fetch. `None` means "every row", as upstream's
    /// `ids=None` does.
    pub ids: Option<Vec<String>>,
    /// `expr` — the filter (the mirrored expression tree, `query_expr.rs`).
    pub expr: Option<QueryExpr>,
    /// `silence_errors` — swallow the failure and answer no rows
    /// (`base.py:804,809` pass `True`).
    pub silence_errors: bool,
    /// `limit` — upstream passes it through `**kwargs`
    /// (`base.py:803,808`).
    pub limit: Option<i64>,
    /// `output_fields` — the columns to answer. Only `["uuid"]` is passed, by
    /// `ensure_unique_uuids` (`store/graph/utils.py:97`).
    pub output_fields: Option<Vec<String>>,
}

impl GraphQuery {
    /// A bare `query(collection, ids)` call.
    pub fn ids(collection: &str, ids: Vec<String>) -> Self {
        Self {
            collection: collection.to_string(),
            ids: Some(ids),
            ..Self::default()
        }
    }
}

/// One `search` call (`base_graph_store.py:157`).
///
/// `Clone` only: the `reranker` is a trait object, so neither `Debug` nor
/// `PartialEq` can be derived — the same shape [`RerankRequest`] has.
///
/// [`RerankRequest`]: crate::memory::storage::reranker::RerankRequest
#[derive(Clone)]
pub struct GraphSearchRequest {
    /// `query` — the search text.
    pub query: String,
    /// `k` — how many rows.
    pub k: i64,
    /// `collection` — one of [`COLLECTIONS`].
    pub collection: String,
    /// `ranker_config` — the ranking the backend should apply.
    pub ranker_config: RankConfig,
    /// `reranker` — the cross-encoder, when the strategy enabled `rerank`.
    pub reranker: Option<Arc<dyn Reranker>>,
    /// `bfs_depth` — how far to walk the graph from a hit.
    pub bfs_depth: i64,
    /// `bfs_k` — the walk's breadth.
    pub bfs_k: i64,
    /// `filter_expr`.
    pub filter_expr: Option<QueryExpr>,
    /// `output_fields`.
    pub output_fields: Option<Vec<String>>,
    /// `query_embedding` — a pre-computed query vector, which skips the
    /// embedder.
    pub query_embedding: Option<Vec<f64>>,
    /// `language` (`**kwargs`) — the reranker's instruction language,
    /// default `"en"`.
    pub language: String,
    /// `min_score` (`**kwargs`) — the cut-off the backend applies,
    /// default 0.0.
    pub min_score: f64,
}

impl GraphSearchRequest {
    /// A `search(query, k, collection, ranker_config)` call with every
    /// keyword at its upstream default.
    pub fn new(
        query: impl Into<String>,
        k: i64,
        collection: &str,
        ranker_config: RankConfig,
    ) -> Self {
        Self {
            query: query.into(),
            k,
            collection: collection.to_string(),
            ranker_config,
            reranker: None,
            bfs_depth: 0,
            bfs_k: 0,
            filter_expr: None,
            output_fields: None,
            query_embedding: None,
            language: "en".to_string(),
            min_score: 0.0,
        }
    }
}

/// What one `add_entity` / `add_relation` / `add_episode` call carries
/// (`base_graph_store.py:65`).
///
/// The three names are upstream's, with upstream's defaults: `flush` and
/// `upsert` true, `no_embed` false. Every call in the graph engine overrides
/// all three.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphAddOptions {
    /// `flush` — write through instead of buffering.
    pub flush: bool,
    /// `upsert` — replace a row that already carries the uuid.
    pub upsert: bool,
    /// `no_embed` — the caller embedded the row already, so skip it here.
    pub no_embed: bool,
}

impl Default for GraphAddOptions {
    fn default() -> Self {
        Self {
            flush: true,
            upsert: false,
            no_embed: false,
        }
    }
}

impl GraphAddOptions {
    /// The shape every `persist_to_db` call uses: buffered, chosen upsert,
    /// never re-embedded (`states.py:289-307`).
    pub fn buffered(upsert: bool) -> Self {
        Self {
            flush: false,
            upsert,
            no_embed: true,
        }
    }
}

/// One `delete(collection, ids=…)` call (`base_graph_store.py:143`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphDeleteRequest {
    /// `collection` — one of [`COLLECTIONS`].
    pub collection: String,
    /// `ids` — the uuids to drop.
    pub ids: Option<Vec<String>>,
    /// `expr` — the filter form of the same call.
    pub expr: Option<QueryExpr>,
}

// ---- the injected store ----

/// The upstream `GraphStore` Protocol as the graph engine uses it
/// (divergences 1-4).
///
/// Every method is the shape the callers in `graph_memory` need; a
/// `Result<_, BaseError>` replaces upstream's untyped propagation, as every
/// ported face does (§5.3).
#[async_trait]
pub trait MemoryGraphStore: Send + Sync {
    /// `config` (`base_graph_store.py:28`) — the storage and retry knobs.
    fn config(&self) -> &GraphStoreConfig;

    /// `embedder` (`:36`) — the attached embedding model, `None` until
    /// [`attach_embedder`](MemoryGraphStore::attach_embedder) is called.
    fn embedder(&self) -> Option<Arc<dyn EmbeddingBackend>>;

    /// `attach_embedder` (`:216`) — set the model entities, relations and
    /// episodes are embedded with.
    fn attach_embedder(&self, embedder: Arc<dyn EmbeddingBackend>);

    /// `return_similarity_score` (`:41`) — whether a search score is a
    /// similarity (higher is better) or a distance (lower is better). The
    /// engine turns this into `GraphMemory::metric_is_sim` (`base.py:139`).
    fn return_similarity_score(&self) -> bool;

    /// `is_empty` (`:104`) — whether a collection holds no row (divergence 4).
    fn is_empty(&self, collection: &str) -> bool;

    /// `query` (`:119`) — fetch rows by id or filter.
    async fn query(&self, request: GraphQuery) -> Result<Vec<Map<String, Value>>, BaseError>;

    /// `search` (`:157`) — hybrid retrieval, answering one row list per
    /// collection name.
    async fn search(
        &self,
        request: GraphSearchRequest,
    ) -> Result<BTreeMap<String, Vec<Map<String, Value>>>, BaseError>;

    /// `add_entity` (`:65`).
    async fn add_entity(
        &self,
        entities: &[Entity],
        options: GraphAddOptions,
    ) -> Result<(), BaseError>;

    /// `add_relation` (`:78`).
    async fn add_relation(
        &self,
        relations: &[Relation],
        options: GraphAddOptions,
    ) -> Result<(), BaseError>;

    /// `add_episode` (`:91`).
    async fn add_episode(
        &self,
        episodes: &[Episode],
        options: GraphAddOptions,
    ) -> Result<(), BaseError>;

    /// `delete` (`:143`).
    async fn delete(&self, request: GraphDeleteRequest) -> Result<Map<String, Value>, BaseError>;

    /// `refresh` (`:60`) — flush and compact.
    async fn refresh(&self, skip_compact: bool) -> Result<(), BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_collection_names_match_upstream() {
        // constants.py:11-13.
        assert_eq!(ENTITY_COLLECTION, "ENTITY_COLLECTION");
        assert_eq!(RELATION_COLLECTION, "RELATION_COLLECTION");
        assert_eq!(EPISODE_COLLECTION, "EPISODE_COLLECTION");
        // base.py:645 indexes the three by collection position.
        assert_eq!(COLLECTIONS[0], ENTITY_COLLECTION);
        assert_eq!(COLLECTIONS[2], EPISODE_COLLECTION);
    }

    #[test]
    fn the_config_defaults_match_upstream() {
        // config.py:23-51, database_config.py:36-51.
        let config = GraphStoreConfig::default();
        assert_eq!(config.backend, "milvus");
        assert_eq!(config.max_concurrent, 10);
        assert_eq!(config.embed_batch_size, 10);
        assert_eq!(config.request_max_retries, 5);
        assert_eq!(config.db_storage_config.language, 10);
        assert_eq!(config.db_storage_config.user_id, 32);
    }

    #[test]
    fn a_config_round_trips_and_defaults_its_missing_members() {
        // The four `Field(default=…)`s survive a partial document.
        let config: GraphStoreConfig =
            serde_json::from_value(json!({"embed_batch_size": 4})).unwrap();
        assert_eq!(config.embed_batch_size, 4);
        assert_eq!(config.max_concurrent, 10);
        assert_eq!(config.db_storage_config.user_id, 32);

        let value = serde_json::to_value(&config).unwrap();
        assert_eq!(value["backend"], "milvus");
        assert_eq!(value["db_storage_config"]["language"], 10);
    }

    #[test]
    fn the_add_options_defaults_are_upstreams() {
        // base_graph_store.py:65 — `flush: bool = True, upsert: bool = False,
        // no_embed: bool = False`.
        let options = GraphAddOptions::default();
        assert!(options.flush);
        assert!(!options.upsert);
        assert!(!options.no_embed);

        // states.py:289-307 — every persist call is buffered + pre-embedded.
        let buffered = GraphAddOptions::buffered(true);
        assert!(!buffered.flush);
        assert!(buffered.upsert);
        assert!(buffered.no_embed);
    }

    #[test]
    fn a_search_request_defaults_its_keyword_arguments() {
        // base_graph_store.py:157-176 — `bfs_depth=0`, `bfs_k=0`,
        // `language="en"`, `min_score=0.0`.
        let request = GraphSearchRequest::new("q", 3, ENTITY_COLLECTION, RankConfig::default());
        assert_eq!(request.k, 3);
        assert_eq!(request.bfs_depth, 0);
        assert_eq!(request.bfs_k, 0);
        assert_eq!(request.language, "en");
        assert_eq!(request.min_score, 0.0);
        assert!(request.reranker.is_none());
        assert!(request.filter_expr.is_none());
    }

    #[test]
    fn a_query_carries_the_ids_it_was_built_with() {
        let request = GraphQuery::ids(ENTITY_COLLECTION, vec!["a".to_string()]);
        assert_eq!(request.collection, ENTITY_COLLECTION);
        assert_eq!(request.ids.as_deref(), Some(&["a".to_string()][..]));
        assert!(!request.silence_errors);
        assert!(request.limit.is_none());
        assert!(request.output_fields.is_none());
    }
}
