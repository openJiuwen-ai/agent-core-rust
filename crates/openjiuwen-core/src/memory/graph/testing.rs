//! In-memory double for face 10 (plan §3.2, §7.2).
//!
//! [`InMemoryGraphStore`] is the graph engine's stand-in for a Milvus-backed
//! [`MemoryGraphStore`]: three row maps keyed by collection and uuid, no
//! vectors, no index, no ranking. It exists so `graph_memory`'s tests (and,
//! later, the main-path cases of Y21) can drive the engine end to end without
//! a database — the same role [`crate::memory::storage::testing`] plays for
//! faces 2-7.
//!
//! It lives here rather than in `storage/testing.rs` because its face does
//! (§3.2 row 10: graph-only vocabulary), following the precedent the lite
//! engine set when it kept its workspace double beside its consumer (Y14).
//!
//! # Faithfulness
//!
//! The double models what the engine *observes*: rows survive an add and come
//! back from a query, `is_empty` answers, a delete removes, and a search
//! returns the rows whose text mentions the query. It does not model
//! embeddings, similarity, ranking, BFS expansion, `expr` filtering or
//! optimistic concurrency — all of those are the backend's own contract,
//! tested where the backend lives.
//!
//! # Divergences (documented)
//!
//! 1. **`upsert` is not enforced.** A real backend rejects a duplicate uuid
//!    when `upsert=False`; the double always replaces. Every caller in the
//!    ported range has already de-duplicated its uuids through
//!    `ensure_unique_uuids`, so the rejection is unreachable there and only a
//!    backend's own test can observe it.
//! 2. **`expr` is not evaluated.** `query`'s id filter and `limit` are, so
//!    the shapes the engine reads back are right, but a filtered query answers
//!    more rows than Milvus would. `_fetch_relevant_entities`'s exact/infix
//!    name match (`base.py:799-810`) is the one caller that depends on it.
//! 3. **`search` is substring matching, not hybrid retrieval.** A row scores
//!    `1.0` when its `content` or `name` mentions the query, `0.0` otherwise
//!    and is dropped; `ranker_config`, `reranker`, `bfs_depth`, `bfs_k`,
//!    `query_embedding`, `language` and `min_score` are read by nothing. The
//!    `distance` member `base.py:633` pops is the score.
//! 4. **`refresh` does nothing, and `delete` answers a count.** Neither can
//!    fail here, so both answer the shape a caller destructures rather than a
//!    backend's own result document.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{Map, Value};

use super::graph_object::{Entity, Episode, Relation};
use super::memory_graph_store::{
    GraphAddOptions, GraphDeleteRequest, GraphQuery, GraphSearchRequest, GraphStoreConfig,
    MemoryGraphStore, COLLECTIONS, ENTITY_COLLECTION, EPISODE_COLLECTION, RELATION_COLLECTION,
};
use crate::common::exception::BaseError;
use crate::memory::storage::embedding::EmbeddingBackend;

/// One collection's rows, keyed by uuid.
type CollectionRows = BTreeMap<String, Map<String, Value>>;

/// The in-memory [`MemoryGraphStore`] (see the module docs).
pub struct InMemoryGraphStore {
    /// `collection -> uuid -> row`, the three of them.
    rows: Mutex<BTreeMap<String, CollectionRows>>,
    /// `attach_embedder`'s slot.
    embedder: Mutex<Option<Arc<dyn EmbeddingBackend>>>,
    /// The `config` property.
    config: GraphStoreConfig,
    /// `return_similarity_score` — settable so a test can drive the engine's
    /// distance-versus-similarity branch (`base.py:139`).
    similarity: bool,
}

impl Default for InMemoryGraphStore {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryGraphStore {
    /// An empty store with upstream's default config and scores read as
    /// similarities.
    pub fn new() -> Self {
        Self::with_config(GraphStoreConfig::default())
    }

    /// An empty store carrying `config`.
    pub fn with_config(config: GraphStoreConfig) -> Self {
        let mut rows = BTreeMap::new();
        for collection in COLLECTIONS {
            rows.insert(collection.to_string(), CollectionRows::new());
        }
        Self {
            rows: Mutex::new(rows),
            embedder: Mutex::new(None),
            config,
            similarity: true,
        }
    }

    /// Whether a search score counts as a similarity (the
    /// `return_similarity_score` property).
    pub fn set_similarity(&mut self, similarity: bool) {
        self.similarity = similarity;
    }

    /// The uuids of `collection`, in order.
    pub fn uuids(&self, collection: &str) -> Vec<String> {
        self.with_collection(collection, |rows| rows.keys().cloned().collect())
    }

    /// The stored row for `uuid`, if any.
    pub fn row(&self, collection: &str, uuid: &str) -> Option<Map<String, Value>> {
        self.with_collection(collection, |rows| rows.get(uuid).cloned())
    }

    /// How many rows `collection` holds.
    pub fn len(&self, collection: &str) -> usize {
        self.with_collection(collection, CollectionRows::len)
    }

    /// Whether `collection` holds no row.
    pub fn is_empty_collection(&self, collection: &str) -> bool {
        self.with_collection(collection, CollectionRows::is_empty)
    }

    /// Every row of `collection`, in uuid order.
    pub fn rows(&self, collection: &str) -> Vec<Map<String, Value>> {
        self.with_collection(collection, |rows| rows.values().cloned().collect())
    }

    /// Run `read` over one collection's rows. A collection nobody has written
    /// to reads as empty rather than as an error, the way an empty Milvus
    /// collection does.
    fn with_collection<T>(&self, collection: &str, read: impl FnOnce(&CollectionRows) -> T) -> T {
        static EMPTY: CollectionRows = BTreeMap::new();
        let rows = self.row_table();
        read(rows.get(collection).unwrap_or(&EMPTY))
    }

    /// Insert one row under its `uuid` member.
    fn put(&self, collection: &str, row: Map<String, Value>) {
        let uuid = row
            .get("uuid")
            .and_then(Value::as_str)
            .expect("every graph row carries its uuid")
            .to_string();
        self.row_table()
            .entry(collection.to_string())
            .or_default()
            .insert(uuid, row);
    }

    /// The row table.
    fn row_table(&self) -> MutexGuard<'_, BTreeMap<String, CollectionRows>> {
        self.rows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The rows a [`GraphQuery`] selects: the id filter, then `limit`, then
    /// the projection.
    fn select(&self, request: &GraphQuery) -> Vec<Map<String, Value>> {
        let mut rows: Vec<Map<String, Value>> = match &request.ids {
            Some(ids) => ids
                .iter()
                .filter_map(|id| self.row(&request.collection, id))
                .collect(),
            None => self.rows(&request.collection),
        };
        if let Some(limit) = request.limit {
            rows.truncate(limit.max(0) as usize);
        }
        if let Some(fields) = &request.output_fields {
            rows = rows
                .into_iter()
                .map(|row| {
                    fields
                        .iter()
                        .filter_map(|field| {
                            row.get(field).map(|value| (field.clone(), value.clone()))
                        })
                        .collect()
                })
                .collect();
        }
        rows
    }

    /// The rows of `collection` whose `content` or `name` mentions `query`,
    /// best first, cut to `k` (divergence 3).
    fn matches(&self, collection: &str, query: &str, k: i64) -> Vec<Map<String, Value>> {
        let needle = query.to_lowercase();
        self.rows(collection)
            .into_iter()
            .filter(|row| {
                let field = |name: &str| {
                    row.get(name)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_lowercase()
                };
                !needle.is_empty()
                    && (field("content").contains(&needle) || field("name").contains(&needle))
            })
            .take(k.max(0) as usize)
            .map(|mut row| {
                // `base.py:633` pops this member off every row it is handed.
                row.insert("distance".to_string(), Value::from(1.0));
                row
            })
            .collect()
    }
}

/// A graph row as its stored map.
fn row_of<T: Serialize>(row: &T) -> Map<String, Value> {
    match serde_json::to_value(row).expect("a graph row serializes") {
        Value::Object(object) => object,
        other => panic!("a graph row is an object, got {other}"),
    }
}

#[async_trait]
impl MemoryGraphStore for InMemoryGraphStore {
    fn config(&self) -> &GraphStoreConfig {
        &self.config
    }

    fn embedder(&self) -> Option<Arc<dyn EmbeddingBackend>> {
        self.embedder
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn attach_embedder(&self, embedder: Arc<dyn EmbeddingBackend>) {
        *self
            .embedder
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(embedder);
    }

    fn return_similarity_score(&self) -> bool {
        self.similarity
    }

    fn is_empty(&self, collection: &str) -> bool {
        self.is_empty_collection(collection)
    }

    async fn query(&self, request: GraphQuery) -> Result<Vec<Map<String, Value>>, BaseError> {
        Ok(self.select(&request))
    }

    async fn search(
        &self,
        request: GraphSearchRequest,
    ) -> Result<BTreeMap<String, Vec<Map<String, Value>>>, BaseError> {
        let mut answer = BTreeMap::new();
        answer.insert(
            request.collection.clone(),
            self.matches(&request.collection, &request.query, request.k),
        );
        Ok(answer)
    }

    async fn add_entity(
        &self,
        entities: &[Entity],
        _options: GraphAddOptions,
    ) -> Result<(), BaseError> {
        for entity in entities {
            self.put(ENTITY_COLLECTION, row_of(entity));
        }
        Ok(())
    }

    async fn add_relation(
        &self,
        relations: &[Relation],
        _options: GraphAddOptions,
    ) -> Result<(), BaseError> {
        for relation in relations {
            self.put(RELATION_COLLECTION, row_of(relation));
        }
        Ok(())
    }

    async fn add_episode(
        &self,
        episodes: &[Episode],
        _options: GraphAddOptions,
    ) -> Result<(), BaseError> {
        for episode in episodes {
            self.put(EPISODE_COLLECTION, row_of(episode));
        }
        Ok(())
    }

    async fn delete(&self, request: GraphDeleteRequest) -> Result<Map<String, Value>, BaseError> {
        let ids = request.ids.unwrap_or_default();
        let mut deleted = 0;
        {
            let mut rows = self.row_table();
            let collection = rows.entry(request.collection.clone()).or_default();
            for id in &ids {
                if collection.remove(id).is_some() {
                    deleted += 1;
                }
            }
        }
        let mut answer = Map::new();
        answer.insert("delete_count".to_string(), Value::from(deleted));
        Ok(answer)
    }

    async fn refresh(&self, _skip_compact: bool) -> Result<(), BaseError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::graph::result_ranking::RankConfig;
    use crate::memory::storage::testing::DeterministicEmbedding;
    use serde_json::json;

    fn entity(uuid: &str, name: &str, content: &str) -> Entity {
        let mut entity = Entity::new(uuid, 0);
        entity.name = name.to_string();
        entity.content = content.to_string();
        entity
    }

    #[test]
    fn the_store_starts_empty_and_keeps_the_three_collections() {
        let store = InMemoryGraphStore::new();
        for collection in COLLECTIONS {
            assert!(store.is_empty(collection), "{collection}");
        }
        assert!(store.return_similarity_score());
        assert!(store.embedder().is_none());
        assert_eq!(store.config().embed_batch_size, 10);
    }

    #[tokio::test]
    async fn an_added_entity_comes_back_from_a_query() {
        let store = InMemoryGraphStore::new();
        store
            .add_entity(
                &[entity("e1", "Alice", "a person")],
                GraphAddOptions::default(),
            )
            .await
            .expect("adds");
        assert!(!store.is_empty(ENTITY_COLLECTION));

        let rows = store
            .query(GraphQuery::ids(ENTITY_COLLECTION, vec!["e1".to_string()]))
            .await
            .expect("queries");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["name"], "Alice");

        // `ensure_unique_uuids` asks for the uuid column only.
        let projected = store
            .query(GraphQuery {
                collection: ENTITY_COLLECTION.to_string(),
                ids: Some(vec!["e1".to_string()]),
                output_fields: Some(vec!["uuid".to_string()]),
                ..GraphQuery::default()
            })
            .await
            .expect("queries");
        assert_eq!(Value::Object(projected[0].clone()), json!({"uuid": "e1"}));
    }

    #[tokio::test]
    async fn an_unknown_id_is_not_a_row() {
        let store = InMemoryGraphStore::new();
        store
            .add_entity(&[entity("e1", "Alice", "")], GraphAddOptions::default())
            .await
            .expect("adds");
        let rows = store
            .query(GraphQuery::ids(ENTITY_COLLECTION, vec!["nope".to_string()]))
            .await
            .expect("queries");
        assert!(rows.is_empty());
    }

    #[tokio::test]
    async fn the_three_adds_land_in_their_own_collections() {
        let store = InMemoryGraphStore::new();
        store
            .add_entity(&[entity("e1", "Alice", "")], GraphAddOptions::default())
            .await
            .expect("adds");
        store
            .add_relation(&[Relation::new("r1", 0)], GraphAddOptions::buffered(false))
            .await
            .expect("adds");
        store
            .add_episode(&[Episode::new("p1", 0)], GraphAddOptions::buffered(false))
            .await
            .expect("adds");
        assert_eq!(store.len(ENTITY_COLLECTION), 1);
        assert_eq!(store.len(RELATION_COLLECTION), 1);
        assert_eq!(store.len(EPISODE_COLLECTION), 1);

        assert_eq!(store.uuids(RELATION_COLLECTION), vec!["r1".to_string()]);
        assert_eq!(
            store.row(EPISODE_COLLECTION, "p1").expect("stored")["obj_type"],
            "Episode"
        );
    }

    #[tokio::test]
    async fn a_delete_removes_the_named_rows() {
        let store = InMemoryGraphStore::new();
        store
            .add_entity(
                &[entity("e1", "Alice", ""), entity("e2", "Bob", "")],
                GraphAddOptions::default(),
            )
            .await
            .expect("adds");
        let answer = store
            .delete(GraphDeleteRequest {
                collection: ENTITY_COLLECTION.to_string(),
                ids: Some(vec!["e1".to_string(), "missing".to_string()]),
                expr: None,
            })
            .await
            .expect("deletes");
        assert_eq!(answer["delete_count"], 1);
        assert_eq!(store.uuids(ENTITY_COLLECTION), vec!["e2".to_string()]);
    }

    #[tokio::test]
    async fn a_search_answers_the_rows_that_mention_the_query() {
        let store = InMemoryGraphStore::new();
        store
            .add_episode(
                &[
                    {
                        let mut episode = Episode::new("p1", 0);
                        episode.content = "Alice met Bob".to_string();
                        episode
                    },
                    {
                        let mut episode = Episode::new("p2", 0);
                        episode.content = "Carol stayed home".to_string();
                        episode
                    },
                ],
                GraphAddOptions::default(),
            )
            .await
            .expect("adds");

        let answer = store
            .search(GraphSearchRequest::new(
                "Bob",
                3,
                EPISODE_COLLECTION,
                RankConfig::default(),
            ))
            .await
            .expect("searches");
        // `base.py:628` indexes the answer by the collection it asked for.
        let hits = &answer[EPISODE_COLLECTION];
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["uuid"], "p1");
        // `base.py:633` reads the score off each row.
        assert_eq!(hits[0]["distance"], 1.0);
    }

    #[test]
    fn an_attached_embedder_is_read_back() {
        let store = InMemoryGraphStore::new();
        let embedder: Arc<dyn EmbeddingBackend> = Arc::new(DeterministicEmbedding::new(4));
        store.attach_embedder(embedder);
        assert_eq!(store.embedder().expect("attached").dimension(), 4);
    }
}
