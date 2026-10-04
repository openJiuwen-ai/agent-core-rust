//! In-memory doubles for the injected faces (plan §3.2, §4).
//!
//! The doubles are **shared** by tests and examples, so this module is
//! compiled unconditionally and is public — unlike a `#[cfg(test)]` fixture it
//! can be used from the integration test crate too.
//!
//! # Policy: a double lands with its first consumer
//!
//! Upstream memory defines its mocks ad hoc inside each test file (there is no
//! shared mock module for `memory`, only `tests/unit_tests/core/memory/lite/conftest.py`).
//! The port keeps that rule: a double is written here when a ported test or
//! ported implementation needs it, not in advance. These are the five whose
//! behavior a double can model faithfully without becoming a second
//! implementation of the thing under test:
//!
//! | double | face |
//! |---|---|
//! | [`InMemoryVectorStore`] | 2 — [`MemoryVectorStore`] |
//! | [`InMemoryMemoryIndex`] | 3 — [`MemoryIndex`] |
//! | [`DeterministicEmbedding`] | 4 — [`EmbeddingBackend`] |
//! | [`SqliteDbStore`] | 5 — [`MemoryDbStore`] |
//! | [`InMemoryMessageStore`] | 6 — [`MemoryMessageStore`] |
//! | [`StaticReranker`] | 7 — [`Reranker`] |
//!
//! The ninth face's double is **not** here: `lite`'s engine is driven by unit
//! tests inside the crate, so its workspace double lives with its consumer
//! under `cfg(test)` (`memory::lite::testing`, Y14) rather than in this
//! unconditionally-compiled module.
//!
//! # Faithfulness
//!
//! Each double documents its own divergences. As a rule they model the face's
//! observable contract — the shapes the ported callers read back — and skip
//! what only a real backend can do (ranking quality, distances, batching,
//! persistence).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use rusqlite::{params_from_iter, Connection};
use serde_json::{Map, Value};

use super::db_store::{DbRow, DbStatement, DbValue, MemoryDbStore};
use super::embedding::EmbeddingBackend;
use super::memory_index::{
    MemoryDoc, MemoryIndex, MemoryIndexListRequest, MemoryIndexSearchRequest, StorageCodec,
};
use super::message_store::{MemoryMessageStore, MessageAdd, MessageFilter, MessageMetadata};
use super::reranker::{RerankRequest, Reranker};
use super::vector_store::{
    CollectionSchema, MemoryVectorStore, VectorSearchRequest, VectorSearchResult,
};
use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::models::message::BaseMessage;

/// A validation failure, built the way the exception module expects.
fn invalid(message: impl Into<String>) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryStoreValidationInvalid)
        .with("error_msg", Value::String(message.into()))
        .build("in-memory double rejected the call")
}

/// A missing row, mirroring `MEMORY_GET_MEMORY_EXECUTION_ERROR`
/// (`sql_message_store.py:117-119`).
fn not_found(message: impl Into<String>) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryGetMemoryExecutionError)
        .with("reason", Value::String(message.into()))
        .build("in-memory double found no such row")
}

// ---- face 2: the vector store ----

/// One collection's contents.
#[derive(Clone, Debug, Default)]
struct Collection {
    schema: CollectionSchema,
    metadata: BTreeMap<String, Value>,
    /// The documents as they were added (`{"id": …, "embedding": […]}`, D11's
    /// shape). Kept as JSON so `add_docs`'s dynamic contract is exercised.
    docs: Vec<Value>,
}

/// An in-memory [`MemoryVectorStore`].
///
/// # Divergences
///
/// 1. **Scores are cosine similarities**, computed here rather than by a
///    backend. Real backends rank by their own metric (`milvus` defaults to
///    cosine); the double's ranking is only meaningful for tests, so it is
///    documented rather than hidden. Two vectors of different lengths score
///    `0.0` instead of being padded.
/// 2. **`fields` is the document minus `embedding`.** A backend returns the
///    fields it was asked for; the one caller (`semantic_store.py:248`) reads
///    `fields["id"]`, so the double returns every stored key but the vector.
/// 3. **Creating an existing collection fails**, and so does deleting or
///    re-describing an absent one. Upstream's callers guard with
///    `collection_exists` (`semantic_store.py:65,181,242`), so the strictness
///    only surfaces a double-use bug — which is what a double is for.
/// 4. **Nothing is persisted**; the store lives as long as its value.
#[derive(Default)]
pub struct InMemoryVectorStore {
    collections: Mutex<BTreeMap<String, Collection>>,
}

impl InMemoryVectorStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many documents a collection holds — for assertions.
    pub fn doc_count(&self, collection_name: &str) -> Option<usize> {
        self.collections
            .lock()
            .expect("lock")
            .get(collection_name)
            .map(|collection| collection.docs.len())
    }

    /// The schema a collection was created with — so a test can assert that
    /// `create_collection` kept it.
    pub fn collection_schema(&self, collection_name: &str) -> Option<CollectionSchema> {
        self.collections
            .lock()
            .expect("lock")
            .get(collection_name)
            .map(|collection| collection.schema.clone())
    }

    /// The metadata written to a collection — so a test can assert what
    /// `update_collection_metadata` kept.
    pub fn collection_metadata(&self, collection_name: &str) -> Option<BTreeMap<String, Value>> {
        self.collections
            .lock()
            .expect("lock")
            .get(collection_name)
            .map(|collection| collection.metadata.clone())
    }
}

/// Cosine similarity, `0.0` when either side is zero or the lengths differ.
fn cosine(left: &[f64], right: &[f64]) -> f64 {
    if left.len() != right.len() {
        return 0.0;
    }
    let (mut dot, mut left_norm, mut right_norm) = (0.0, 0.0, 0.0);
    for (a, b) in left.iter().zip(right) {
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    if left_norm == 0.0 || right_norm == 0.0 {
        return 0.0;
    }
    dot / (left_norm.sqrt() * right_norm.sqrt())
}

/// The vector stored under `embedding` in a document.
fn doc_vector(doc: &Value) -> Vec<f64> {
    doc.get("embedding")
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

#[async_trait]
impl MemoryVectorStore for InMemoryVectorStore {
    async fn create_collection(
        &self,
        collection_name: &str,
        schema: &CollectionSchema,
    ) -> Result<(), BaseError> {
        schema.validate()?;
        let mut collections = self.collections.lock().expect("lock");
        if collections.contains_key(collection_name) {
            return Err(invalid(format!(
                "collection {collection_name} already exists"
            )));
        }
        collections.insert(
            collection_name.to_string(),
            Collection {
                schema: schema.clone(),
                ..Collection::default()
            },
        );
        Ok(())
    }

    async fn delete_collection(&self, collection_name: &str) -> Result<(), BaseError> {
        let mut collections = self.collections.lock().expect("lock");
        match collections.remove(collection_name) {
            Some(_) => Ok(()),
            None => Err(invalid(format!(
                "collection {collection_name} does not exist"
            ))),
        }
    }

    async fn collection_exists(&self, collection_name: &str) -> Result<bool, BaseError> {
        Ok(self
            .collections
            .lock()
            .expect("lock")
            .contains_key(collection_name))
    }

    async fn add_docs(&self, collection_name: &str, docs: &[Value]) -> Result<(), BaseError> {
        let mut collections = self.collections.lock().expect("lock");
        let collection = collections
            .get_mut(collection_name)
            .ok_or_else(|| invalid(format!("collection {collection_name} does not exist")))?;
        collection.docs.extend(docs.iter().cloned());
        Ok(())
    }

    async fn search(
        &self,
        request: VectorSearchRequest<'_>,
    ) -> Result<Vec<VectorSearchResult>, BaseError> {
        let collections = self.collections.lock().expect("lock");
        let collection = collections.get(request.collection_name).ok_or_else(|| {
            invalid(format!(
                "collection {} does not exist",
                request.collection_name
            ))
        })?;

        let mut scored: Vec<(f64, VectorSearchResult)> = collection
            .docs
            .iter()
            .map(|doc| {
                let score = cosine(&doc_vector(doc), request.query_vector);
                let fields = doc
                    .as_object()
                    .map(|object| {
                        object
                            .iter()
                            .filter(|(key, _)| key.as_str() != "embedding")
                            .map(|(key, value)| (key.clone(), value.clone()))
                            .collect::<BTreeMap<String, Value>>()
                    })
                    .unwrap_or_default();
                (score, VectorSearchResult { score, fields })
            })
            .collect();

        // Best first, ties by insertion order (`sort_by` is stable).
        scored.sort_by(|left, right| {
            right
                .0
                .partial_cmp(&left.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let top_k = if request.top_k < 0 {
            0
        } else {
            request.top_k as usize
        };
        Ok(scored
            .into_iter()
            .take(top_k)
            .map(|(_, result)| result)
            .collect())
    }

    async fn delete_docs_by_ids(
        &self,
        ids: &[String],
        collection_name: &str,
    ) -> Result<(), BaseError> {
        let mut collections = self.collections.lock().expect("lock");
        let collection = collections
            .get_mut(collection_name)
            .ok_or_else(|| invalid(format!("collection {collection_name} does not exist")))?;
        collection.docs.retain(|doc| {
            doc.get("id")
                .and_then(Value::as_str)
                .map(|id| !ids.iter().any(|wanted| wanted == id))
                .unwrap_or(true)
        });
        Ok(())
    }

    async fn update_collection_metadata(
        &self,
        collection_name: &str,
        metadata: &BTreeMap<String, Value>,
    ) -> Result<(), BaseError> {
        let mut collections = self.collections.lock().expect("lock");
        let collection = collections
            .get_mut(collection_name)
            .ok_or_else(|| invalid(format!("collection {collection_name} does not exist")))?;
        collection.metadata.extend(metadata.clone());
        Ok(())
    }
}

// ---- face 3: the memory index ----

/// One stored document and the `(user_id, scope_id)` it belongs to.
#[derive(Clone, Debug)]
struct IndexedDoc {
    user_id: String,
    scope_id: String,
    /// `text` holds the encoded text, as upstream's KV value does; reads decode
    /// it.
    doc: MemoryDoc,
}

/// An in-memory [`MemoryIndex`].
///
/// # Divergences
///
/// 1. **One map, not a KV store plus a vector collection per type.** Upstream's
///    `SimpleMemoryIndex` keeps each document as a JSON blob under
///    `UMD/{user}/{scope}/{id}` and one id-tracking list per type; the double
///    keeps both halves in one insertion-ordered `Vec`. The observable contract
///    — add, overwrite by id, list in add order, filter by `mem_types` — is the
///    same.
/// 2. **`search` scores by word overlap**, not by vector distance, and ranks
///    every type's documents in one pass rather than per collection. Enough to
///    order documents a test composed; no similarity structure.
/// 3. **`add_memories` requires an embedding model, and `search` answers `[]`
///    without one** — both exactly upstream's guards (`simple_memory_index.py:255-263`,
///    `:296-302`). The model itself is never called (divergence 2).
/// 4. **`set_storage_codec` is honored** — text is encoded on write and decoded
///    on read through the injected codec, as `SimpleMemoryIndex` does
///    (`:276`, `:341`), so a test can observe the ciphertext.
/// 5. **`list_memories` sorts by `(type order, timestamp desc)` only when
///    `mem_types` is given**, as upstream does (`:452-454`); otherwise the add
///    order stands. `offset`/`limit` slice the result the way Python's
///    `docs[offset:offset + limit]` does, with negatives clamped to `0`.
/// 6. **Collections are not modeled**, so `_ensure_collection`'s schema work and
///    the per-type collection naming have no counterpart; nothing observable to
///    the managers crosses that boundary.
#[derive(Default)]
pub struct InMemoryMemoryIndex {
    docs: Mutex<Vec<IndexedDoc>>,
    codec: Mutex<Option<Arc<dyn StorageCodec>>>,
    embedding: Mutex<Option<Arc<dyn EmbeddingBackend>>>,
}

impl InMemoryMemoryIndex {
    /// An empty index, with no codec and no embedding model.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many documents the index holds, for assertions.
    pub fn len(&self) -> usize {
        self.docs.lock().expect("lock").len()
    }

    /// Whether the index holds no documents.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `AesStorageCodec.encode` as `add_memories` applies it (`:276`).
    fn encode(&self, text: &str) -> Result<String, BaseError> {
        match self.codec.lock().expect("lock").clone() {
            Some(codec) => codec.encode(text),
            None => Ok(text.to_string()),
        }
    }

    /// The decode half (`:341`), and the document text a read answers.
    fn decode(&self, text: &str) -> Result<String, BaseError> {
        match self.codec.lock().expect("lock").clone() {
            Some(codec) => codec.decode(text),
            None => Ok(text.to_string()),
        }
    }

    fn has_embedding(&self) -> bool {
        self.embedding.lock().expect("lock").is_some()
    }

    /// The stored documents of one `(user, scope)`, in add order.
    fn docs_for(&self, user_id: &str, scope_id: &str) -> Vec<MemoryDoc> {
        self.docs
            .lock()
            .expect("lock")
            .iter()
            .filter(|indexed| indexed.user_id == user_id && indexed.scope_id == scope_id)
            .map(|indexed| indexed.doc.clone())
            .collect()
    }

    /// Whether `mem_types` admits `mem_type` — the empty filter means "every
    /// type" (`:434`, `:452`).
    fn admits(mem_types: Option<&[String]>, mem_type: &str) -> bool {
        match mem_types {
            Some(types) => types.is_empty() || types.iter().any(|wanted| wanted == mem_type),
            None => true,
        }
    }
}

#[async_trait]
impl MemoryIndex for InMemoryMemoryIndex {
    fn set_storage_codec(&self, codec: Arc<dyn StorageCodec>) {
        *self.codec.lock().expect("lock") = Some(codec);
    }

    fn set_embedding_model(&self, model: Arc<dyn EmbeddingBackend>) {
        *self.embedding.lock().expect("lock") = Some(model);
    }

    async fn add_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        memories: &[MemoryDoc],
    ) -> Result<(), BaseError> {
        // `if not memories: return` (`:242-243`).
        if memories.is_empty() {
            return Ok(());
        }
        // `if self._embedding_model: … else: raise` (`:248-263`).
        if !self.has_embedding() {
            return Err(
                StatusCodeTemplate::new(StatusCode::MemoryAddMemoryExecutionError)
                    .with("memory_type", Value::String("vector store".to_string()))
                    .with(
                        "error_msg",
                        Value::String(
                            "vector store failed: embedding model not initialized".to_string(),
                        ),
                    )
                    .build("in-memory index has no embedding model"),
            );
        }

        for doc in memories {
            let mut stored = doc.clone();
            stored.text = self.encode(&doc.text)?;

            let mut docs = self.docs.lock().expect("lock");
            // The KV write overwrites by id and the id tracking keeps one entry
            // (`:270-281`, `:118-131`), so an existing id is replaced in place.
            match docs.iter_mut().find(|indexed| {
                indexed.user_id == user_id
                    && indexed.scope_id == scope_id
                    && indexed.doc.id == doc.id
            }) {
                Some(indexed) => indexed.doc = stored,
                None => docs.push(IndexedDoc {
                    user_id: user_id.to_string(),
                    scope_id: scope_id.to_string(),
                    doc: stored,
                }),
            }
        }
        Ok(())
    }

    async fn update_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        memories: &[MemoryDoc],
    ) -> Result<(), BaseError> {
        // `update_memories` deletes then adds (`:351-357`).
        if memories.is_empty() {
            return Ok(());
        }
        let ids: Vec<String> = memories.iter().map(|doc| doc.id.clone()).collect();
        self.delete_memories(user_id, scope_id, &ids).await?;
        self.add_memories(user_id, scope_id, memories).await
    }

    async fn delete_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        ids: &[String],
    ) -> Result<(), BaseError> {
        self.docs.lock().expect("lock").retain(|indexed| {
            !(indexed.user_id == user_id
                && indexed.scope_id == scope_id
                && ids.iter().any(|wanted| wanted == &indexed.doc.id))
        });
        Ok(())
    }

    async fn delete_by_user_and_scope(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<(), BaseError> {
        self.docs
            .lock()
            .expect("lock")
            .retain(|indexed| !(indexed.user_id == user_id && indexed.scope_id == scope_id));
        Ok(())
    }

    async fn search(
        &self,
        request: MemoryIndexSearchRequest<'_>,
    ) -> Result<Vec<(MemoryDoc, f64)>, BaseError> {
        // `if not self._embedding_model: … return []` (`:296-302`).
        if !self.has_embedding() {
            return Ok(Vec::new());
        }

        let mut results: Vec<(MemoryDoc, f64)> = Vec::new();
        for doc in self.docs_for(request.user_id, request.scope_id) {
            if !Self::admits(request.mem_types, &doc.type_) {
                continue;
            }
            let text = self.decode(&doc.text)?;
            let score = word_overlap(request.query, &text);
            results.push((MemoryDoc { text, ..doc }, score));
        }

        // Best first, ties by add order (`sort_by` is stable); `results[:top_k]`.
        results.sort_by(|left, right| {
            right
                .1
                .partial_cmp(&left.1)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let top_k = if request.top_k < 0 {
            0
        } else {
            request.top_k as usize
        };
        results.truncate(top_k);
        Ok(results)
    }

    async fn get_by_id(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<Option<MemoryDoc>, BaseError> {
        let stored = self
            .docs
            .lock()
            .expect("lock")
            .iter()
            .find(|indexed| {
                indexed.user_id == user_id
                    && indexed.scope_id == scope_id
                    && indexed.doc.id == mem_id
            })
            .map(|indexed| indexed.doc.clone());
        match stored {
            None => Ok(None),
            Some(doc) => Ok(Some(MemoryDoc {
                text: self.decode(&doc.text)?,
                ..doc
            })),
        }
    }

    async fn list_memories(
        &self,
        request: MemoryIndexListRequest<'_>,
    ) -> Result<Vec<MemoryDoc>, BaseError> {
        let mut docs = Vec::new();
        for doc in self.docs_for(request.user_id, request.scope_id) {
            // `if not mem_types or doc.type in mem_types` (`:452`).
            if !Self::admits(request.mem_types, &doc.type_) {
                continue;
            }
            docs.push(MemoryDoc {
                text: self.decode(&doc.text)?,
                ..doc
            });
        }

        // `if mem_types: docs.sort(key=lambda d: (type_order, -timestamp))`
        // (`:452-454`) — the type order is the caller's filter order.
        if let Some(types) = request.mem_types {
            if !types.is_empty() {
                let position = |mem_type: &str| {
                    types
                        .iter()
                        .position(|wanted| wanted == mem_type)
                        .unwrap_or(usize::MAX)
                };
                docs.sort_by(|left, right| {
                    position(&left.type_)
                        .cmp(&position(&right.type_))
                        .then(right.timestamp.cmp(&left.timestamp))
                });
            }
        }

        // `docs[offset:offset + limit]` (`:455`) — a negative bound is `0`.
        let start = if request.offset < 0 {
            0
        } else {
            request.offset as usize
        };
        let limit = if request.limit < 0 {
            0
        } else {
            request.limit as usize
        };
        Ok(docs.into_iter().skip(start).take(limit).collect())
    }

    async fn list_user_scopes(&self) -> Result<Vec<(String, String)>, BaseError> {
        let mut scopes: Vec<(String, String)> = Vec::new();
        for indexed in self.docs.lock().expect("lock").iter() {
            let pair = (indexed.user_id.clone(), indexed.scope_id.clone());
            if !scopes.contains(&pair) {
                scopes.push(pair);
            }
        }
        Ok(scopes)
    }
}

/// The share of the query's words that occur in `document` — the double's
/// stand-in for a similarity score, shared with [`StaticReranker`].
fn word_overlap(query: &str, document: &str) -> f64 {
    let query_words: Vec<&str> = query.split_whitespace().collect();
    if query_words.is_empty() {
        return 0.0;
    }
    let document_words: Vec<&str> = document.split_whitespace().collect();
    let hits = query_words
        .iter()
        .filter(|word| document_words.contains(word))
        .count();
    hits as f64 / query_words.len() as f64
}

// ---- face 4: the embedding model ----

/// A deterministic [`EmbeddingBackend`]: the same text always yields the same
/// vector, and different texts yield different ones.
///
/// # Divergences
///
/// 1. **Vectors are hashes, not embeddings** — no semantics, no similarity
///    structure; only determinism and text sensitivity, which is what a test
///    that must not call a model needs.
/// 2. **[`Self::embed_documents`] honors `batch_size` only by rejecting a
///    non-positive one** — the double computes each text independently, so
///    batching has nothing else to observe. The parameter keeps an effect so a
///    caller's mistake is still catchable.
pub struct DeterministicEmbedding {
    dimension: i64,
}

impl DeterministicEmbedding {
    /// A model of the given width.
    pub fn new(dimension: i64) -> Self {
        Self { dimension }
    }

    /// FNV-1a over the text and the component index, mapped to `[-1, 1)`.
    fn vector(&self, text: &str) -> Vec<f64> {
        (0..self.dimension)
            .map(|index| {
                let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
                for byte in text.as_bytes() {
                    hash ^= u64::from(*byte);
                    hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                }
                hash ^= index as u64;
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
                let unit = (hash >> 11) as f64 / (1u64 << 53) as f64;
                unit * 2.0 - 1.0
            })
            .collect()
    }
}

#[async_trait]
impl EmbeddingBackend for DeterministicEmbedding {
    async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
        Ok(self.vector(text))
    }

    async fn embed_documents(
        &self,
        texts: &[String],
        batch_size: Option<i64>,
    ) -> Result<Vec<Vec<f64>>, BaseError> {
        if let Some(size) = batch_size {
            if size <= 0 {
                return Err(invalid(format!("batch_size must be positive, got {size}")));
            }
        }
        Ok(texts.iter().map(|text| self.vector(text)).collect())
    }

    fn dimension(&self) -> i64 {
        self.dimension
    }
}

// ---- face 5: the SQL handle ----

/// A [`MemoryDbStore`] backed by an in-memory SQLite database.
///
/// # Divergences
///
/// 1. **It is a real SQL engine, not a recording stub.** Face 5 is one level
///    below the ported `SqlDbStore` (table-oriented CRUD), so implementing it
///    is not a second implementation of the thing under test — it is the
///    backend the injected face exists to let the caller supply, the same role
///    `store/kv/sqlite.rs` plays for the KV face. That makes it a double the
///    ported SQL modules can be tested *through*, rather than against expected
///    statement strings: the DDL [`create_tables`] renders has to be valid SQL
///    for a test to pass.
/// 2. **One connection, behind a `Mutex`.** `rusqlite::Connection` is not
///    `Sync`, and the ported callers hold one store; the lock is taken per
///    call, so a `transaction` is one unit only in the sense the trait asks for
///    (all-or-nothing, one connection).
/// 3. **Errors carry `MemoryConnectStoreExecutionError`** (158007) with
///    `store_type="sqlite"` — the memory band's store-failure template, which
///    this double borrows exactly as `storage/message_store.rs`'s double
///    borrows `MEMORY_GET_MEMORY_EXECUTION_ERROR`.
/// 4. **`new` cannot fail.** `Connection::open_in_memory` allocates and cannot
///    be told to fail from a test; the panic arm is unreachable in practice.
///
/// [`create_tables`]: crate::memory::long_term::manage::mem_model::db_model::create_tables
pub struct SqliteDbStore {
    conn: Mutex<Connection>,
}

impl Default for SqliteDbStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SqliteDbStore {
    /// An empty in-memory database, with no tables.
    pub fn new() -> Self {
        Self {
            conn: Mutex::new(Connection::open_in_memory().expect("open in-memory sqlite")),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// One [`DbValue`] as the driver's scalar.
fn to_sql(value: &DbValue) -> rusqlite::types::Value {
    match value {
        DbValue::Null => rusqlite::types::Value::Null,
        DbValue::Integer(value) => rusqlite::types::Value::Integer(*value),
        DbValue::Real(value) => rusqlite::types::Value::Real(*value),
        DbValue::Text(text) => rusqlite::types::Value::Text(text.clone()),
        DbValue::Blob(bytes) => rusqlite::types::Value::Blob(bytes.clone()),
    }
}

/// One driver scalar as a [`DbValue`].
fn from_sql(value: rusqlite::types::ValueRef<'_>) -> DbValue {
    match value {
        rusqlite::types::ValueRef::Null => DbValue::Null,
        rusqlite::types::ValueRef::Integer(value) => DbValue::Integer(value),
        rusqlite::types::ValueRef::Real(value) => DbValue::Real(value),
        rusqlite::types::ValueRef::Text(bytes) => {
            DbValue::Text(String::from_utf8_lossy(bytes).into_owned())
        }
        rusqlite::types::ValueRef::Blob(bytes) => DbValue::Blob(bytes.to_vec()),
    }
}

/// A failed SQL call, as the memory band reports a store failure
/// (divergence 3).
fn sql_error(error: rusqlite::Error) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryConnectStoreExecutionError)
        .with("store_type", Value::String("sqlite".to_string()))
        .with("error_msg", Value::String(error.to_string()))
        .build("sqlite handle rejected the statement")
}

#[async_trait]
impl MemoryDbStore for SqliteDbStore {
    async fn execute(&self, sql: &str, params: &[DbValue]) -> Result<usize, BaseError> {
        let conn = self.lock();
        conn.execute(sql, params_from_iter(params.iter().map(to_sql)))
            .map_err(sql_error)
    }

    async fn query(&self, sql: &str, params: &[DbValue]) -> Result<Vec<DbRow>, BaseError> {
        let conn = self.lock();
        let mut statement = conn.prepare(sql).map_err(sql_error)?;
        let columns: Vec<String> = statement
            .column_names()
            .iter()
            .map(|name| name.to_string())
            .collect();

        let mut rows = statement
            .query(params_from_iter(params.iter().map(to_sql)))
            .map_err(sql_error)?;
        let mut result = Vec::new();
        while let Some(row) = rows.next().map_err(sql_error)? {
            let mut values = BTreeMap::new();
            for (index, name) in columns.iter().enumerate() {
                let value = row.get_ref(index).map_err(sql_error)?;
                values.insert(name.clone(), from_sql(value));
            }
            result.push(DbRow(values));
        }
        Ok(result)
    }

    async fn transaction(&self, statements: &[DbStatement]) -> Result<usize, BaseError> {
        let mut conn = self.lock();
        let transaction = conn.transaction().map_err(sql_error)?;
        let mut affected = 0;
        for statement in statements {
            affected += transaction
                .execute(
                    &statement.sql,
                    params_from_iter(statement.params.iter().map(to_sql)),
                )
                .map_err(sql_error)?;
        }
        transaction.commit().map_err(sql_error)?;
        Ok(affected)
    }
}

// ---- face 6: the message store ----

/// One stored message: the body, its metadata, and the order it was added in.
#[derive(Clone, Debug)]
struct StoredMessage {
    message: BaseMessage,
    metadata: MessageMetadata,
    /// Insertion order — the tie-break for equal timestamps, so `get_messages`
    /// is deterministic.
    seq: u64,
}

/// An in-memory [`MemoryMessageStore`].
///
/// # Divergences
///
/// 1. **The body is kept, not its encoded content.** Upstream
///    `SqlMessageStore` runs `content` through the storage codec and rebuilds a
///    `BaseMessage` from the decoded string (`sql_message_store.py:120-127`),
///    which drops every field but `role` and `content`; the double clones the
///    whole message. The codec round-trip is the real store's business (Y09).
/// 2. **`message_type` is the message's role**, as upstream derives it
///    (`sql_message_store.py:135`).
/// 3. **Ids are `msg-<n>` from a counter** — deterministic, and unlike upstream
///    they are not uuid-shaped. Nothing parses them.
/// 4. **The order arguments default as the concrete store does** —
///    `order_by` → `"timestamp"`, `order_direction` → `"desc"`
///    (`sql_message_store.py:143-146`); any other `order_by` is rejected, since
///    there is one sortable column.
/// 5. **`update_message` stores the text as the new `content`**, mirroring the
///    concrete store's string form rather than a JSON structure.
#[derive(Default)]
pub struct InMemoryMessageStore {
    messages: Mutex<Vec<StoredMessage>>,
    schema_version: Mutex<Option<i64>>,
    next_id: Mutex<u64>,
}

impl InMemoryMessageStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// The stored rows, for assertions.
    pub fn len(&self) -> usize {
        self.messages.lock().expect("lock").len()
    }

    /// Whether the store holds no rows.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn matches(filter: &MessageFilter, metadata: &MessageMetadata) -> bool {
        filter
            .user_id
            .as_ref()
            .map(|value| value == &metadata.user_id)
            .unwrap_or(true)
            && filter
                .scope_id
                .as_ref()
                .map(|value| value == &metadata.scope_id)
                .unwrap_or(true)
            && filter
                .session_id
                .as_ref()
                .map(|value| value == &metadata.session_id)
                .unwrap_or(true)
    }
}

#[async_trait]
impl MemoryMessageStore for InMemoryMessageStore {
    async fn add_message(&self, message_add: &MessageAdd) -> Result<String, BaseError> {
        let mut next_id = self.next_id.lock().expect("lock");
        *next_id += 1;
        let message_id = format!("msg-{}", next_id);
        drop(next_id);

        let mut messages = self.messages.lock().expect("lock");
        let seq = messages.len() as u64;
        messages.push(StoredMessage {
            metadata: MessageMetadata {
                message_id: message_id.clone(),
                user_id: message_add.user_id.clone(),
                scope_id: message_add.scope_id.clone(),
                session_id: message_add.session_id.clone().unwrap_or_default(),
                timestamp: message_add.timestamp.unwrap_or_else(Utc::now),
                message_type: message_add.message.role.clone(),
            },
            message: message_add.message.clone(),
            seq,
        });
        Ok(message_id)
    }

    async fn add_messages(&self, message_adds: &[MessageAdd]) -> Result<Vec<String>, BaseError> {
        let mut ids = Vec::with_capacity(message_adds.len());
        for message_add in message_adds {
            ids.push(self.add_message(message_add).await?);
        }
        Ok(ids)
    }

    async fn get_message_by_id(
        &self,
        message_id: &str,
    ) -> Result<(BaseMessage, MessageMetadata), BaseError> {
        self.messages
            .lock()
            .expect("lock")
            .iter()
            .find(|stored| stored.metadata.message_id == message_id)
            .map(|stored| (stored.message.clone(), stored.metadata.clone()))
            .ok_or_else(|| not_found(format!("Message with id {message_id} not found")))
    }

    async fn get_messages(
        &self,
        filter: &MessageFilter,
        limit: i64,
        order_by: Option<&str>,
        order_direction: Option<&str>,
    ) -> Result<Vec<(BaseMessage, MessageMetadata)>, BaseError> {
        let order_by = order_by.unwrap_or("timestamp");
        if order_by != "timestamp" {
            return Err(invalid(format!(
                "the in-memory store sorts by timestamp only, got {order_by}"
            )));
        }
        let descending = !matches!(order_direction.unwrap_or("desc"), "asc" | "ASC");
        let limit = if limit < 0 { 0 } else { limit as usize };

        let messages = self.messages.lock().expect("lock");
        let mut rows: Vec<&StoredMessage> = messages
            .iter()
            .filter(|stored| Self::matches(filter, &stored.metadata))
            .collect();
        rows.sort_by(|left, right| {
            let order = left.metadata.timestamp.cmp(&right.metadata.timestamp);
            let order = if descending { order.reverse() } else { order };
            order.then(left.seq.cmp(&right.seq))
        });
        Ok(rows
            .into_iter()
            .take(limit)
            .map(|stored| (stored.message.clone(), stored.metadata.clone()))
            .collect())
    }

    async fn update_message(&self, message_id: &str, content: &str) -> Result<bool, BaseError> {
        let mut messages = self.messages.lock().expect("lock");
        match messages
            .iter_mut()
            .find(|stored| stored.metadata.message_id == message_id)
        {
            Some(stored) => {
                stored.message.content = Value::String(content.to_string());
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn delete_message_by_id(&self, message_id: &str) -> Result<bool, BaseError> {
        let mut messages = self.messages.lock().expect("lock");
        let before = messages.len();
        messages.retain(|stored| stored.metadata.message_id != message_id);
        Ok(messages.len() != before)
    }

    async fn delete_messages(&self, filter: &MessageFilter) -> Result<usize, BaseError> {
        let mut messages = self.messages.lock().expect("lock");
        let before = messages.len();
        messages.retain(|stored| !Self::matches(filter, &stored.metadata));
        Ok(before - messages.len())
    }

    async fn count_messages(&self, filter: &MessageFilter) -> Result<usize, BaseError> {
        Ok(self
            .messages
            .lock()
            .expect("lock")
            .iter()
            .filter(|stored| Self::matches(filter, &stored.metadata))
            .count())
    }

    async fn get_schema_version(&self) -> Result<Option<i64>, BaseError> {
        Ok(*self.schema_version.lock().expect("lock"))
    }

    async fn set_schema_version(&self, version: i64) -> Result<(), BaseError> {
        *self.schema_version.lock().expect("lock") = Some(version);
        Ok(())
    }
}

// ---- face 7: the reranker ----

/// A [`Reranker`] that scores by token overlap: the share of the query's words
/// that occur in the document.
///
/// # Divergences
///
/// 1. **The score is lexical overlap**, not a cross-encoder's judgement — the
///    double only has to order documents the way a test composed them.
/// 2. **Every requested document gets an entry**, `0.0` included. The one
///    caller indexes the result by each candidate
///    (`milvus_support.py:98`), so a missing key would fail there.
/// 3. **`instruction` and `language` are ignored** — there is no prompt to
///    build. They stay on the request so a test can assert what was passed.
#[derive(Default)]
pub struct StaticReranker;

impl StaticReranker {
    /// The double.
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Reranker for StaticReranker {
    async fn rerank(&self, request: RerankRequest<'_>) -> Result<BTreeMap<String, f64>, BaseError> {
        let mut scores = BTreeMap::new();
        for document in request.documents {
            let score = word_overlap(request.query, document);
            scores.insert(document.clone(), score);
        }
        Ok(scores)
    }
}

/// A convenience for building a document map in tests, mirroring the JSON shape
/// `add_docs` takes.
pub fn doc(id: &str, embedding: Vec<f64>) -> Value {
    let mut object = Map::new();
    object.insert("id".to_string(), Value::String(id.to_string()));
    object.insert(
        "embedding".to_string(),
        Value::Array(embedding.into_iter().map(Value::from).collect()),
    );
    Value::Object(object)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::storage::vector_store::{FieldSchema, VectorDataType};
    use chrono::DateTime;

    fn schema() -> CollectionSchema {
        let mut schema = CollectionSchema {
            description: Some("Semantic memory collection".to_string()),
            ..CollectionSchema::default()
        };
        schema.add_field(FieldSchema {
            name: "id".to_string(),
            dtype: VectorDataType::Varchar,
            is_primary: true,
            max_length: Some(256),
            auto_id: false,
            dim: None,
            element_type: None,
            max_capacity: None,
            description: None,
            default_value: None,
        });
        schema.add_field(FieldSchema {
            name: "embedding".to_string(),
            dtype: VectorDataType::FloatVector,
            is_primary: false,
            auto_id: false,
            max_length: None,
            dim: Some(3),
            element_type: None,
            max_capacity: None,
            description: None,
            default_value: None,
        });
        schema
    }

    #[tokio::test]
    async fn vector_store_ranks_by_cosine_and_honors_top_k() {
        let store = InMemoryVectorStore::new();
        store.create_collection("mem", &schema()).await.unwrap();
        assert!(store.collection_exists("mem").await.unwrap());
        assert_eq!(store.collection_schema("mem"), Some(schema()));
        assert_eq!(store.collection_schema("absent"), None);
        // Creating it twice is an error (divergence 3).
        assert!(store.create_collection("mem", &schema()).await.is_err());

        store
            .add_docs(
                "mem",
                &[
                    doc("aligned", vec![1.0, 0.0, 0.0]),
                    doc("orthogonal", vec![0.0, 1.0, 0.0]),
                ],
            )
            .await
            .unwrap();
        assert_eq!(store.doc_count("mem"), Some(2));

        let results = store
            .search(VectorSearchRequest {
                collection_name: "mem",
                query_vector: &[1.0, 0.0, 0.0],
                vector_field: "embedding",
                top_k: 1,
                filters: None,
            })
            .await
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].fields["id"],
            Value::String("aligned".to_string())
        );
        assert!((results[0].score - 1.0).abs() < 1e-9);

        // `delete_docs_by_ids` removes only the named document.
        store
            .delete_docs_by_ids(&["aligned".to_string()], "mem")
            .await
            .unwrap();
        assert_eq!(store.doc_count("mem"), Some(1));
    }

    #[tokio::test]
    async fn vector_store_rejects_a_schema_without_a_primary_key() {
        let store = InMemoryVectorStore::new();
        assert!(store
            .create_collection("bad", &CollectionSchema::default())
            .await
            .is_err());
        assert!(!store.collection_exists("bad").await.unwrap());
    }

    #[tokio::test]
    async fn embedding_is_deterministic_and_text_sensitive() {
        let model = DeterministicEmbedding::new(4);
        assert_eq!(model.dimension(), 4);
        let first = model.embed_query("hello").await.unwrap();
        assert_eq!(first.len(), 4);
        assert_eq!(first, model.embed_query("hello").await.unwrap());
        assert_ne!(first, model.embed_query("world").await.unwrap());

        let batch = model
            .embed_documents(&["a".to_string(), "b".to_string()], Some(2))
            .await
            .unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0], model.embed_query("a").await.unwrap());
        // A non-positive `batch_size` is the one thing the double can reject.
        assert!(model
            .embed_documents(&["a".to_string()], Some(0))
            .await
            .is_err());
    }

    fn add(role: &str, content: &str, user: &str, session: &str, at: i64) -> MessageAdd {
        MessageAdd {
            message: BaseMessage {
                role: role.to_string(),
                content: Value::String(content.to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            user_id: user.to_string(),
            scope_id: "s1".to_string(),
            session_id: Some(session.to_string()),
            timestamp: Some(DateTime::from_timestamp(at, 0).unwrap()),
        }
    }

    #[tokio::test]
    async fn message_store_filters_and_sorts_like_the_sql_store() {
        let store = InMemoryMessageStore::new();
        let older = store
            .add_message(&add("user", "old", "u1", "sess-a", 10))
            .await
            .unwrap();
        store
            .add_message(&add("assistant", "new", "u1", "sess-a", 20))
            .await
            .unwrap();
        store
            .add_message(&add("user", "other", "u2", "sess-b", 30))
            .await
            .unwrap();

        // `message_type` is the role (divergence 2).
        let (_, metadata) = store.get_message_by_id(&older).await.unwrap();
        assert_eq!(metadata.message_type, "user");

        // Default order is timestamp descending (`sql_message_store.py:143-146`).
        let all = store
            .get_messages(&MessageFilter::default(), 10, None, None)
            .await
            .unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].1.session_id, "sess-b");
        assert_eq!(all[2].0.content, Value::String("old".to_string()));

        // A filter narrows to one session, and `limit` caps the page.
        let filtered = store
            .get_messages(
                &MessageFilter {
                    user_id: Some("u1".to_string()),
                    session_id: Some("sess-a".to_string()),
                    ..MessageFilter::default()
                },
                1,
                Some("timestamp"),
                Some("asc"),
            )
            .await
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].0.content, Value::String("old".to_string()));

        assert_eq!(
            store
                .count_messages(&MessageFilter {
                    user_id: Some("u1".to_string()),
                    ..MessageFilter::default()
                })
                .await
                .unwrap(),
            2
        );
    }

    #[tokio::test]
    async fn message_store_updates_deletes_and_remembers_its_schema_version() {
        let store = InMemoryMessageStore::new();
        let id = store
            .add_message(&add("user", "before", "u1", "s1", 10))
            .await
            .unwrap();

        assert!(store.update_message(&id, "after").await.unwrap());
        assert!(!store.update_message("msg-absent", "after").await.unwrap());
        let (message, _) = store.get_message_by_id(&id).await.unwrap();
        assert_eq!(message.content, Value::String("after".to_string()));

        // A missing row is an error, as `sql_message_store.py:117` raises.
        assert!(store.get_message_by_id("msg-absent").await.is_err());

        assert_eq!(
            store
                .delete_messages(&MessageFilter::default())
                .await
                .unwrap(),
            1
        );
        assert!(!store.delete_message_by_id(&id).await.unwrap());
        assert!(store.is_empty());

        assert_eq!(store.get_schema_version().await.unwrap(), None);
        store.set_schema_version(2).await.unwrap();
        assert_eq!(store.get_schema_version().await.unwrap(), Some(2));
    }

    /// A codec the index's tests can decode — `encode` tags, `decode` untags
    /// (the real codec's shape is `AesStorageCodec`'s business).
    struct TagCodec;

    impl StorageCodec for TagCodec {
        fn encode(&self, text: &str) -> Result<String, BaseError> {
            Ok(format!("enc:{text}"))
        }

        fn decode(&self, data: &str) -> Result<String, BaseError> {
            Ok(data.strip_prefix("enc:").unwrap_or(data).to_string())
        }
    }

    fn memory_doc(id: &str, mem_type: &str, text: &str, at: i64) -> MemoryDoc {
        MemoryDoc {
            id: id.to_string(),
            text: text.to_string(),
            type_: mem_type.to_string(),
            timestamp: DateTime::from_timestamp(at, 0).unwrap(),
            fields: BTreeMap::new(),
        }
    }

    fn index_with_embedding() -> InMemoryMemoryIndex {
        let index = InMemoryMemoryIndex::new();
        index.set_embedding_model(Arc::new(DeterministicEmbedding::new(4)));
        index
    }

    #[tokio::test]
    async fn memory_index_stores_reads_and_overwrites_by_id() {
        let index = index_with_embedding();
        assert!(index.is_empty());

        index
            .add_memories(
                "u1",
                "s1",
                &[
                    memory_doc("m1", "summary", "they discussed tea", 10),
                    memory_doc("m2", "summary", "they discussed books", 20),
                ],
            )
            .await
            .unwrap();
        assert_eq!(index.len(), 2);

        let doc = index.get_by_id("u1", "s1", "m1").await.unwrap().unwrap();
        assert_eq!(doc.text, "they discussed tea");
        assert_eq!(doc.type_, "summary");
        assert!(index
            .get_by_id("u1", "s1", "absent")
            .await
            .unwrap()
            .is_none());
        assert!(index.get_by_id("u2", "s1", "m1").await.unwrap().is_none());

        // Re-adding an id overwrites in place (`:270-281`).
        index
            .add_memories("u1", "s1", &[memory_doc("m1", "summary", "rewritten", 30)])
            .await
            .unwrap();
        assert_eq!(index.len(), 2);
        assert_eq!(
            index
                .get_by_id("u1", "s1", "m1")
                .await
                .unwrap()
                .unwrap()
                .text,
            "rewritten"
        );

        // `list_user_scopes` (`:479`).
        assert_eq!(
            index.list_user_scopes().await.unwrap(),
            vec![("u1".to_string(), "s1".to_string())]
        );
    }

    #[tokio::test]
    async fn memory_index_guards_search_and_add_on_the_embedding_model() {
        // `:296-302` and `:255-263` (divergence 3).
        let index = InMemoryMemoryIndex::new();
        let results = index
            .search(MemoryIndexSearchRequest {
                user_id: "u1",
                scope_id: "s1",
                query: "tea",
                mem_types: None,
                top_k: 10,
            })
            .await
            .unwrap();
        assert!(results.is_empty());

        let err = index
            .add_memories("u1", "s1", &[memory_doc("m1", "summary", "text", 10)])
            .await
            .expect_err("no embedding model");
        assert_eq!(err.code(), 158002);
    }

    #[tokio::test]
    async fn memory_index_search_ranks_by_overlap_and_honors_top_k() {
        let index = index_with_embedding();
        index
            .add_memories(
                "u1",
                "s1",
                &[
                    memory_doc("m1", "summary", "tea and books", 10),
                    memory_doc("m2", "summary", "tea", 20),
                    memory_doc("m3", "user_profile", "books", 30),
                ],
            )
            .await
            .unwrap();

        let results = index
            .search(MemoryIndexSearchRequest {
                user_id: "u1",
                scope_id: "s1",
                query: "tea books",
                mem_types: Some(&["summary".to_string()]),
                top_k: 1,
            })
            .await
            .unwrap();

        // `m1` matches both query words; `m3` is filtered out by `mem_types`.
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0.id, "m1");
        assert_eq!(results[0].1, 1.0);
    }

    #[tokio::test]
    async fn memory_index_lists_in_add_order_or_by_type_then_time() {
        let index = index_with_embedding();
        index
            .add_memories(
                "u1",
                "s1",
                &[
                    memory_doc("m1", "summary", "old", 10),
                    memory_doc("m2", "user_profile", "p", 20),
                    memory_doc("m3", "summary", "new", 30),
                ],
            )
            .await
            .unwrap();

        // No `mem_types`: the add order stands (`:452`).
        let all = index
            .list_memories(MemoryIndexListRequest {
                user_id: "u1",
                scope_id: "s1",
                offset: 0,
                limit: 10,
                mem_types: None,
            })
            .await
            .unwrap();
        assert_eq!(
            all.iter().map(|doc| doc.id.as_str()).collect::<Vec<_>>(),
            vec!["m1", "m2", "m3"]
        );

        // With `mem_types`: their order first, then newest first (`:452-454`).
        let summaries = index
            .list_memories(MemoryIndexListRequest {
                user_id: "u1",
                scope_id: "s1",
                offset: 0,
                limit: 10,
                mem_types: Some(&["summary".to_string()]),
            })
            .await
            .unwrap();
        assert_eq!(
            summaries
                .iter()
                .map(|doc| doc.id.as_str())
                .collect::<Vec<_>>(),
            vec!["m3", "m1"]
        );

        // `offset`/`limit` slice (`:455`).
        let page = index
            .list_memories(MemoryIndexListRequest {
                user_id: "u1",
                scope_id: "s1",
                offset: 1,
                limit: 1,
                mem_types: None,
            })
            .await
            .unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, "m2");
    }

    #[tokio::test]
    async fn memory_index_round_trips_through_the_injected_codec() {
        // Divergence 4 — `set_storage_codec` (`:276`) encodes on write, reads
        // decode (`:341`).
        let index = index_with_embedding();
        index.set_storage_codec(Arc::new(TagCodec));
        index
            .add_memories("u1", "s1", &[memory_doc("m1", "summary", "plain", 10)])
            .await
            .unwrap();

        assert_eq!(
            index
                .get_by_id("u1", "s1", "m1")
                .await
                .unwrap()
                .unwrap()
                .text,
            "plain"
        );
    }

    #[tokio::test]
    async fn memory_index_updates_and_deletes() {
        let index = index_with_embedding();
        index
            .add_memories(
                "u1",
                "s1",
                &[
                    memory_doc("m1", "summary", "before", 10),
                    memory_doc("m2", "summary", "other", 20),
                ],
            )
            .await
            .unwrap();

        // `update_memories` deletes then adds (`:351-357`).
        index
            .update_memories("u1", "s1", &[memory_doc("m1", "summary", "after", 30)])
            .await
            .unwrap();
        assert_eq!(
            index
                .get_by_id("u1", "s1", "m1")
                .await
                .unwrap()
                .unwrap()
                .text,
            "after"
        );
        assert_eq!(index.len(), 2);

        index
            .delete_memories("u1", "s1", &["m1".to_string()])
            .await
            .unwrap();
        assert_eq!(index.len(), 1);

        index.delete_by_user_and_scope("u1", "s1").await.unwrap();
        assert!(index.is_empty());
    }

    #[tokio::test]
    async fn reranker_scores_every_document_by_query_overlap() {
        let reranker = StaticReranker::new();
        let documents = vec!["the memory subsystem".to_string(), "unrelated".to_string()];
        let scores = reranker
            .rerank(RerankRequest {
                query: "memory subsystem",
                documents: &documents,
                instruction: Default::default(),
                language: Some("en"),
            })
            .await
            .unwrap();
        assert_eq!(scores.len(), 2);
        assert_eq!(scores["the memory subsystem"], 1.0);
        // A document with no overlap is still present, scored zero
        // (divergence 2 — `milvus_support.py:98` indexes every candidate).
        assert_eq!(scores["unrelated"], 0.0);
    }
}
