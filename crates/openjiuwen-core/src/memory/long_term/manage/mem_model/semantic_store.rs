//! `SemanticStore` — the port of
//! `openjiuwen/core/memory/manage/mem_model/semantic_store.py`.
//!
//! The vector half of the *old* memory architecture: it embeds each document's
//! text ([`EmbeddingBackend`], face 4), keeps the vectors in a collection named
//! after the scope ([`MemoryVectorStore`], face 2) and searches them by cosine
//! similarity. Its counterpart [`UserMemStore`](super::user_mem_store::UserMemStore)
//! is what holds the text; the two are written together
//! (`test_simple_memory_index.py:216-217`).
//!
//! Nothing in `memory/` still builds one — the ported engine's live path is
//! [`MemoryIndex`](crate::memory::storage::memory_index::MemoryIndex) — but the
//! type is the compatibility counterpart of that index and the reference the
//! alignment test writes through, so the port keeps it.
//!
//! # Divergences (documented)
//!
//! 1. **Both dependencies are injected** (faces 2 and 4). `embedding_model` is
//!    an `Option<Arc<dyn EmbeddingBackend>>` because upstream's constructor
//!    takes it as optional and
//!    [`initialize_embedding_model`](SemanticStore::initialize_embedding_model)
//!    can fill it in later (`:29-50`).
//! 2. **`vector_registry` becomes the constant `0`.** Upstream reads
//!    `vector_registry.get_current_version(f"vector_{mem_type}")` and writes it
//!    into the collection metadata (`:16`, `:93-98`); the registry lives in the
//!    `migration/` package this batch cuts (D11), and its version is `0` for an
//!    entity the deleted framework never registered — so the port writes the
//!    literal `0` (§7.8). The metadata key is kept, because a store that has one
//!    is the shape the field documents.
//! 3. **Upstream's `try/except → log + falsy default` keeps its shape**, which
//!    is why `add_docs` answers `bool` and `search` answers a `Vec` rather than
//!    a `Result`: a failure is logged and becomes `false` / `[]` (`:161-169`,
//!    `:256-264`). The exceptions of the *non-guarded* calls — the codec's, the
//!    embedding model's — are not swallowed by upstream either, and the port's
//!    `?` propagates those. `delete_docs` and `delete_table` are `""` upstream
//!    (they fall off the end of the `except`), so they answer `()`.
//! 4. **`_created_collections` is behind a `Mutex`.** Upstream's `set` is
//!    touched without a lock; the port's methods take `&self`, so the cache
//!    needs interior mutability.
//! 5. **`add_docs` takes `&[(String, String)]`.** Upstream's
//!    `List[Tuple[str, str]]` is `zip`ped apart (`:131-133`); the port keeps
//!    the pairs and splits them by reference, so an empty list is not the
//!    `zip(*[])` error upstream raises — it is an add of nothing.
//! 6. **`delete_table` does not answer the vector store's result.** Upstream
//!    returns whatever `delete_collection` returned (its `None`, the trait's
//!    `()`); the port mirrors the trait's `()`.
//! 7. **`info`/`debug` tracing is dropped.** Every `memory_logger.error` in the
//!    file is kept as `log::error!("[memory] …")`; the three `debug` calls
//!    (`:101`, `:183`) are dropped per the batch convention.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::long_term::common::memory_naming::parse_memtype_from_idx_name;
use crate::memory::storage::embedding::EmbeddingBackend;
use crate::memory::storage::vector_store::{
    CollectionSchema, FieldSchema, MemoryVectorStore, VectorDataType, VectorSearchRequest,
};

/// The schema version written into a new collection's metadata — the constant
/// `vector_registry` always answered (divergence 2, §7.8).
pub const COLLECTION_SCHEMA_VERSION: i64 = 0;
/// `"Semantic memory collection"` (`:72`).
pub const COLLECTION_DESCRIPTION: &str = "Semantic memory collection";
/// The primary-key field's name (`:77`).
pub const ID_FIELD: &str = "id";
/// The vector field's name (`:85`) — also the `vector_field` `search` asks for
/// (`:250`).
pub const EMBEDDING_FIELD: &str = "embedding";
/// `MEMORY_STORE_VALIDATION_INVALID`'s `store_type` (`:141`).
const STORE_TYPE: &str = "semantic store";

/// `MEMORY_STORE_VALIDATION_INVALID` (`:139-143`) — the ids/embeddings length
/// mismatch.
fn validation_error(error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(StatusCode::MemoryStoreValidationInvalid)
        .with("store_type", Value::from(STORE_TYPE))
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// Python `SemanticStore` (`semantic_store.py:20`).
pub struct SemanticStore {
    /// `self.vector_store` (`:39`).
    vector_store: Arc<dyn MemoryVectorStore>,
    /// `self.embedding_model` (`:38`).
    embedding_model: Option<Arc<dyn EmbeddingBackend>>,
    /// `self._created_collections` (`:41`) — behind a lock (divergence 4).
    created_collections: Mutex<BTreeSet<String>>,
}

impl SemanticStore {
    /// `SemanticStore(vector_store, embedding_model=None)` (`:29-41`).
    pub fn new(
        vector_store: Arc<dyn MemoryVectorStore>,
        embedding_model: Option<Arc<dyn EmbeddingBackend>>,
    ) -> Self {
        Self {
            vector_store,
            embedding_model,
            created_collections: Mutex::new(BTreeSet::new()),
        }
    }

    /// `initialize_embedding_model` (`:43-50`).
    pub fn initialize_embedding_model(&mut self, embedding_model: Arc<dyn EmbeddingBackend>) {
        self.embedding_model = Some(embedding_model);
    }

    /// The collections this store has already created or found — for
    /// assertions and mirroring `self._created_collections`.
    pub fn created_collections(&self) -> BTreeSet<String> {
        self.lock().clone()
    }

    /// `_create_collection_if_not_exists` (`:52-105`).
    async fn create_collection_if_not_exists(
        &self,
        collection_name: &str,
        embedding_dim: i64,
    ) -> Result<(), BaseError> {
        // `if collection_name in self._created_collections: return` (`:61-62`).
        if self.lock().contains(collection_name) {
            return Ok(());
        }

        // `exists = await self.vector_store.collection_exists(...)` (`:65-68`).
        if self.vector_store.collection_exists(collection_name).await? {
            self.lock().insert(collection_name.to_string());
            return Ok(());
        }

        // `schema = CollectionSchema(description=…, enable_dynamic_field=False)`
        // then the two fields (`:71-89`).
        let mut schema = CollectionSchema {
            description: Some(COLLECTION_DESCRIPTION.to_string()),
            enable_dynamic_field: false,
            ..CollectionSchema::default()
        };
        schema.add_field(FieldSchema {
            name: ID_FIELD.to_string(),
            dtype: VectorDataType::Varchar,
            is_primary: true,
            max_length: Some(256),
            ..default_field()
        });
        schema.add_field(FieldSchema {
            name: EMBEDDING_FIELD.to_string(),
            dtype: VectorDataType::FloatVector,
            dim: Some(embedding_dim),
            ..default_field()
        });

        self.vector_store
            .create_collection(collection_name, &schema)
            .await?;

        // `latest_schema_version = vector_registry…` → the constant `0`
        // (divergence 2).
        let _mem_type = parse_memtype_from_idx_name(collection_name);
        self.vector_store
            .update_collection_metadata(
                collection_name,
                &BTreeMap::from([(
                    "schema_version".to_string(),
                    json!(COLLECTION_SCHEMA_VERSION),
                )]),
            )
            .await?;

        self.lock().insert(collection_name.to_string());
        Ok(())
    }

    /// `add_docs` (`:107-169`) — embed the texts and put the vectors in the
    /// collection. `false` when there is no embedding model or the store
    /// rejects the call (divergence 3).
    pub async fn add_docs(
        &self,
        docs: &[(String, String)],
        table_name: &str,
        scope_id: Option<&str>,
    ) -> Result<bool, BaseError> {
        // `if not self.embedding_model: … return False` (`:121-128`).
        let Some(embedding_model) = self.embedding_model.as_ref() else {
            log::error!(
                "[memory] Embedding model not initialized, please call initialize_embedding_model first."
            );
            return Ok(false);
        };

        match self.try_add_docs(embedding_model, docs, table_name).await {
            Ok(()) => Ok(true),
            Err(error) => {
                log::error!(
                    "[memory] Failed to add documents to semantic store. collection_name={table_name}, scope_id={}, exception={error}",
                    scope_id.unwrap_or_default()
                );
                Ok(false)
            }
        }
    }

    async fn try_add_docs(
        &self,
        embedding_model: &Arc<dyn EmbeddingBackend>,
        docs: &[(String, String)],
        table_name: &str,
    ) -> Result<(), BaseError> {
        // `memory_ids, texts = zip(*docs)` (`:131-133`).
        let memory_ids: Vec<&str> = docs.iter().map(|(id, _)| id.as_str()).collect();
        let texts: Vec<String> = docs.iter().map(|(_, text)| text.clone()).collect();

        // `embeddings = await embedding_model.embed_documents(texts=texts)`
        // (`:136`).
        let embeddings = embedding_model.embed_documents(&texts, None).await?;

        // `if len(memory_ids) != len(embeddings): raise …` (`:138-143`).
        if memory_ids.len() != embeddings.len() {
            return Err(validation_error(
                "memory_ids and embeddings must have same length",
            ));
        }

        // `if embeddings:` — the dimension comes from the first vector
        // (`:145-148`).
        if let Some(first) = embeddings.first() {
            self.create_collection_if_not_exists(table_name, first.len() as i64)
                .await?;
        }

        // `data.append({"id": doc_id, "embedding": embedding})` (`:150-156`).
        let data: Vec<Value> = memory_ids
            .iter()
            .zip(embeddings.iter())
            .map(|(doc_id, embedding)| json!({ "id": doc_id, "embedding": embedding }))
            .collect();

        self.vector_store.add_docs(table_name, &data).await
    }

    /// `delete_docs` (`:171-198`) — an absent collection is a no-op.
    pub async fn delete_docs(&self, ids: &[String], table_name: &str) -> Result<(), BaseError> {
        match self.try_delete_docs(ids, table_name).await {
            Ok(()) => Ok(()),
            Err(error) => {
                log::error!(
                    "[memory] Failed to delete documents from semantic store. collection_name={table_name}, exception={error}"
                );
                Ok(())
            }
        }
    }

    async fn try_delete_docs(&self, ids: &[String], table_name: &str) -> Result<(), BaseError> {
        // `exists = await collection_exists(table_name)` (`:180-188`).
        if !self.vector_store.collection_exists(table_name).await? {
            return Ok(());
        }
        self.vector_store.delete_docs_by_ids(ids, table_name).await
    }

    /// `search` (`:200-264`) — the top hits as `(id, score)`, `[]` when there
    /// is no embedding model, no collection, or the call fails
    /// (divergence 3).
    pub async fn search(
        &self,
        query: &str,
        table_name: &str,
        scope_id: Option<&str>,
        top_k: i64,
    ) -> Result<Vec<(String, f64)>, BaseError> {
        // `if not self.embedding_model: … return []` (`:220-227`).
        let Some(embedding_model) = self.embedding_model.as_ref() else {
            log::error!(
                "[memory] Embedding model not initialized, please call initialize_embedding_model first. query={query}"
            );
            return Ok(Vec::new());
        };

        match self
            .try_search(embedding_model, query, table_name, top_k)
            .await
        {
            Ok(results) => Ok(results),
            Err(error) => {
                log::error!(
                    "[memory] Failed to embed query. collection_name={table_name}, query={query}, exception={error}, scope_id={}",
                    scope_id.unwrap_or_default()
                );
                Ok(Vec::new())
            }
        }
    }

    async fn try_search(
        &self,
        embedding_model: &Arc<dyn EmbeddingBackend>,
        query: &str,
        table_name: &str,
        top_k: i64,
    ) -> Result<Vec<(String, f64)>, BaseError> {
        // `query_embeddings = await embed_documents(texts=[query])` (`:231-240`).
        let query_embeddings = embedding_model
            .embed_documents(&[query.to_string()], None)
            .await?;
        let Some(query_embedding) = query_embeddings.first() else {
            log::error!("[memory] Failed to embed query. query={query}");
            return Ok(Vec::new());
        };

        // `if not exists: return []` (`:242-244`).
        if !self.vector_store.collection_exists(table_name).await? {
            return Ok(Vec::new());
        }

        let results = self
            .vector_store
            .search(VectorSearchRequest {
                collection_name: table_name,
                query_vector: query_embedding,
                vector_field: EMBEDDING_FIELD,
                top_k,
                filters: None,
            })
            .await?;

        // `[(result.fields.get("id", ""), result.score) for result in results]`
        // (`:255`).
        Ok(results
            .into_iter()
            .map(|result| {
                let id = result
                    .fields
                    .get(ID_FIELD)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                (id, result.score)
            })
            .collect())
    }

    /// `delete_table` (`:266-286`) — drop the collection and its cache entry.
    pub async fn delete_table(&self, table_name: &str) -> Result<(), BaseError> {
        match self.try_delete_table(table_name).await {
            Ok(()) => Ok(()),
            Err(error) => {
                log::error!(
                    "[memory] Failed to delete table from semantic store. collection_name={table_name}, exception={error}"
                );
                Ok(())
            }
        }
    }

    async fn try_delete_table(&self, table_name: &str) -> Result<(), BaseError> {
        self.vector_store.delete_collection(table_name).await?;
        // `if table_name in self._created_collections: remove` (`:276-277`).
        self.lock().remove(table_name);
        Ok(())
    }

    /// A poisoned lock is not a correctness problem — the guarded set has no
    /// invariant a panic could break — so the guard is taken through the
    /// poison.
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.created_collections
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// `FieldSchema`'s pydantic defaults, for the two fields the schema declares.
fn default_field() -> FieldSchema {
    FieldSchema {
        name: String::new(),
        dtype: VectorDataType::Varchar,
        is_primary: false,
        auto_id: false,
        max_length: Some(65535),
        dim: None,
        element_type: None,
        max_capacity: None,
        description: None,
        default_value: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::storage::testing::InMemoryVectorStore;
    use async_trait::async_trait;

    /// The `FakeEmbedding` of `test_simple_memory_index.py:62-82` — a
    /// deterministic per-text vector.
    struct FakeEmbedding {
        dim: usize,
    }

    impl FakeEmbedding {
        fn new(dim: usize) -> Self {
            Self { dim }
        }

        fn embed(&self, text: &str) -> Vec<f64> {
            let mut vector = vec![0.0; self.dim];
            for (index, character) in text.chars().enumerate() {
                vector[index % self.dim] += (character as u32 as f64) * 0.01;
            }
            let norm = vector.iter().map(|value| value * value).sum::<f64>().sqrt();
            if norm > 0.0 {
                vector.iter().map(|value| value / norm).collect()
            } else {
                vector
            }
        }
    }

    #[async_trait]
    impl EmbeddingBackend for FakeEmbedding {
        async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
            Ok(self.embed(text))
        }

        async fn embed_documents(
            &self,
            texts: &[String],
            _batch_size: Option<i64>,
        ) -> Result<Vec<Vec<f64>>, BaseError> {
            Ok(texts.iter().map(|text| self.embed(text)).collect())
        }

        fn dimension(&self) -> i64 {
            self.dim as i64
        }
    }

    /// An embedding model that always fails, for the swallowing tests.
    struct BrokenEmbedding;

    #[async_trait]
    impl EmbeddingBackend for BrokenEmbedding {
        async fn embed_query(&self, _text: &str) -> Result<Vec<f64>, BaseError> {
            Err(validation_error("embed_query is broken"))
        }

        async fn embed_documents(
            &self,
            _texts: &[String],
            _batch_size: Option<i64>,
        ) -> Result<Vec<Vec<f64>>, BaseError> {
            Err(validation_error("embed_documents is broken"))
        }

        fn dimension(&self) -> i64 {
            8
        }
    }

    /// An embedding model that answers the wrong number of vectors, for the
    /// length check (`:138-143`).
    struct ShortEmbedding;

    #[async_trait]
    impl EmbeddingBackend for ShortEmbedding {
        async fn embed_query(&self, _text: &str) -> Result<Vec<f64>, BaseError> {
            Ok(vec![1.0, 0.0])
        }

        async fn embed_documents(
            &self,
            _texts: &[String],
            _batch_size: Option<i64>,
        ) -> Result<Vec<Vec<f64>>, BaseError> {
            Ok(vec![vec![1.0, 0.0]])
        }

        fn dimension(&self) -> i64 {
            2
        }
    }

    /// The table name `test_simple_memory_index.py` uses.
    const TABLE: &str = "uid_test_user_gid_test_scope_mtype_semantic_memory";

    fn store_with(
        embedding: Arc<dyn EmbeddingBackend>,
    ) -> (SemanticStore, Arc<InMemoryVectorStore>) {
        let vector_store = Arc::new(InMemoryVectorStore::new());
        (
            SemanticStore::new(
                Arc::clone(&vector_store) as Arc<dyn MemoryVectorStore>,
                Some(embedding),
            ),
            vector_store,
        )
    }

    fn docs() -> Vec<(String, String)> {
        vec![
            (
                "000000000000000000000001".to_string(),
                "Alice likes Python".to_string(),
            ),
            (
                "000000000000000000000002".to_string(),
                "Bob prefers Go".to_string(),
            ),
            (
                "000000000000000000000003".to_string(),
                "Charlie works on AI".to_string(),
            ),
        ]
    }

    #[tokio::test]
    async fn add_docs_creates_the_collection_and_stores_the_vectors() {
        // `:107-159` + `:52-105`.
        let (store, vector_store) = store_with(Arc::new(FakeEmbedding::new(8)));
        assert!(store
            .add_docs(&docs(), TABLE, Some("test_scope"))
            .await
            .expect("add"));

        assert_eq!(vector_store.doc_count(TABLE), Some(3));

        // The schema upstream builds: a `VARCHAR(256)` primary key and a vector
        // field of the embedding's width (`:71-89`).
        let schema = vector_store.collection_schema(TABLE).expect("schema");
        assert_eq!(schema.description.as_deref(), Some(COLLECTION_DESCRIPTION));
        assert!(!schema.enable_dynamic_field);
        assert!(schema.validate().is_ok(), "exactly one primary key");
        let id_field = schema
            .fields
            .iter()
            .find(|f| f.name == ID_FIELD)
            .expect("id");
        assert_eq!(id_field.dtype, VectorDataType::Varchar);
        assert!(id_field.is_primary);
        assert_eq!(id_field.max_length, Some(256));
        let embedding_field = schema
            .fields
            .iter()
            .find(|f| f.name == EMBEDDING_FIELD)
            .expect("embedding");
        assert_eq!(embedding_field.dtype, VectorDataType::FloatVector);
        assert_eq!(embedding_field.dim, Some(8));
    }

    #[tokio::test]
    async fn the_collection_metadata_carries_the_constant_version() {
        // `:93-98` — `vector_registry` becomes the literal `0` (divergence 2).
        let (store, vector_store) = store_with(Arc::new(FakeEmbedding::new(8)));
        store.add_docs(&docs(), TABLE, None).await.expect("add");

        assert_eq!(
            vector_store
                .collection_metadata(TABLE)
                .expect("metadata")
                .get("schema_version"),
            Some(&json!(COLLECTION_SCHEMA_VERSION))
        );
        // `parse_memtype_from_idx_name` is still read (`:93`), and the whole
        // call sequence lands in the cache (`:100`). The parse is the lossy
        // last-field split of `common/base.py:12`, so a mem_type that itself
        // carries an `_` round-trips to its final field — hence `"memory"`
        // here rather than `"semantic_memory"` (documented on the helper).
        assert_eq!(parse_memtype_from_idx_name(TABLE), "memory".to_string());
        assert!(store.created_collections().contains(TABLE));
    }

    #[tokio::test]
    async fn add_docs_without_an_embedding_model_answers_false() {
        // `:121-128`.
        let vector_store = Arc::new(InMemoryVectorStore::new());
        let store = SemanticStore::new(
            Arc::clone(&vector_store) as Arc<dyn MemoryVectorStore>,
            None,
        );
        assert!(!store.add_docs(&docs(), TABLE, None).await.expect("add"));
        assert_eq!(vector_store.doc_count(TABLE), None);
    }

    #[tokio::test]
    async fn a_failing_embedding_swallows_into_false_and_an_empty_search() {
        // `:161-169` and `:256-264` (divergence 3).
        let (store, _) = store_with(Arc::new(BrokenEmbedding));
        assert!(!store.add_docs(&docs(), TABLE, None).await.expect("add"));
        assert!(store
            .search("Alice", TABLE, None, 3)
            .await
            .expect("search")
            .is_empty());
    }

    #[tokio::test]
    async fn a_length_mismatch_swallows_into_false() {
        // `:138-143` — the validation error is caught by `:161`.
        let (store, vector_store) = store_with(Arc::new(ShortEmbedding));
        assert!(!store
            .add_docs(&docs(), TABLE, Some("test_scope"))
            .await
            .expect("add"));
        assert_eq!(
            vector_store.doc_count(TABLE),
            None,
            "no collection was made"
        );
    }

    #[tokio::test]
    async fn search_answers_id_and_score_pairs() {
        // `:200-255` — the `(id, score)` shape `SimpleMemoryIndex` reads.
        let (store, _) = store_with(Arc::new(FakeEmbedding::new(8)));
        store.add_docs(&docs(), TABLE, None).await.expect("add");

        let results = store
            .search("Alice likes Python", TABLE, None, 3)
            .await
            .expect("search");
        assert!(!results.is_empty());
        assert_eq!(
            results[0].0, "000000000000000000000001",
            "the exact text wins"
        );
        assert!(results[0].1 > 0.0, "a real similarity score");
    }

    #[tokio::test]
    async fn search_on_a_missing_collection_answers_nothing() {
        // `:242-244`.
        let (store, _) = store_with(Arc::new(FakeEmbedding::new(8)));
        assert!(store
            .search("anything", TABLE, None, 3)
            .await
            .expect("search")
            .is_empty());
    }

    #[tokio::test]
    async fn delete_docs_removes_the_vectors_and_tolerates_a_missing_collection() {
        // `:171-198`.
        let (store, vector_store) = store_with(Arc::new(FakeEmbedding::new(8)));
        store.add_docs(&docs(), TABLE, None).await.expect("add");

        store
            .delete_docs(&["000000000000000000000002".to_string()], TABLE)
            .await
            .expect("delete");
        assert_eq!(vector_store.doc_count(TABLE), Some(2));

        // Deleting from a collection that is not there is a no-op (`:181-188`).
        store
            .delete_docs(&["x".to_string()], "no_such_collection")
            .await
            .expect("delete again");
    }

    #[tokio::test]
    async fn delete_table_drops_the_collection_and_the_cache_entry() {
        // `:266-286`.
        let (store, vector_store) = store_with(Arc::new(FakeEmbedding::new(8)));
        store.add_docs(&docs(), TABLE, None).await.expect("add");
        assert!(store.created_collections().contains(TABLE));

        store.delete_table(TABLE).await.expect("delete_table");
        assert_eq!(vector_store.doc_count(TABLE), None);
        assert!(!store.created_collections().contains(TABLE));

        // A collection the store never saw is a no-op (`:279-286`).
        store
            .delete_table("never_created")
            .await
            .expect("delete_table");
    }

    #[tokio::test]
    async fn the_cache_skips_the_existence_check_on_a_second_add() {
        // `:61-68` — the second `add_docs` never reaches `create_collection`.
        let (store, vector_store) = store_with(Arc::new(FakeEmbedding::new(8)));
        store.add_docs(&docs(), TABLE, None).await.expect("add");
        // The double fails on creating an existing collection, so a second
        // add that tried to create it would answer `false` (divergence 3 of
        // `InMemoryVectorStore`).
        assert!(store
            .add_docs(&docs(), TABLE, None)
            .await
            .expect("add again"));
        // The doc count is deliberately not asserted: the double appends
        // (divergence 3 of `InMemoryVectorStore`), where a live store upserts
        // by primary key. What the cache buys is that the second add reused
        // the collection the first one created.
        assert!(vector_store.collection_metadata(TABLE).is_some());
        assert_eq!(store.created_collections().len(), 1);
    }

    #[tokio::test]
    async fn a_second_store_finds_an_existing_collection() {
        // `:65-68` — `collection_exists` short-circuits the create.
        let (store, vector_store) = store_with(Arc::new(FakeEmbedding::new(8)));
        store.add_docs(&docs(), TABLE, None).await.expect("add");

        let fresh = SemanticStore::new(
            Arc::clone(&vector_store) as Arc<dyn MemoryVectorStore>,
            Some(Arc::new(FakeEmbedding::new(8))),
        );
        assert!(fresh.add_docs(&docs(), TABLE, None).await.expect("add"));
        assert!(fresh.created_collections().contains(TABLE));
    }

    #[tokio::test]
    async fn initialize_embedding_model_fills_an_absent_model() {
        // `:43-50`.
        let vector_store = Arc::new(InMemoryVectorStore::new());
        let mut store = SemanticStore::new(
            Arc::clone(&vector_store) as Arc<dyn MemoryVectorStore>,
            None,
        );
        assert!(!store
            .add_docs(&docs(), TABLE, None)
            .await
            .expect("no model"));

        store.initialize_embedding_model(Arc::new(FakeEmbedding::new(8)));
        assert!(store.add_docs(&docs(), TABLE, None).await.expect("model"));
        assert_eq!(vector_store.doc_count(TABLE), Some(3));
    }
}
