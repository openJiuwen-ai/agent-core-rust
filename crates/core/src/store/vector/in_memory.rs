//! `InMemoryVectorStore` — the brute-force in-memory [`BaseVectorStore`].
//!
//! `BaseVectorStore` had no production implementation, so the semantic half of
//! long-term memory (`SemanticStore`) and graph memory were unusable outside a
//! test: the only implementation was the double in [`crate::store::testing`].
//! Z02 promotes it (D3) — a zero-dependency exact-cosine store is enough to
//! make "local self-bootstrap" true, and external vector databases stay
//! injected through the same trait.
//!
//! ## Why an in-memory store is the right default
//!
//! Upstream's own `lite` engine retrieves exactly this way: vectors are stored
//! as BLOBs and scored by exact cosine in memory (memory batch D12 — the
//! `sqlite_vec` path is avoided, and its vec0 query has no ANN index either, so
//! both recall paths agree). The cost is `O(N·dim)` per query, which suits
//! long-term memory's scale (one user's fragments and summaries per scope).
//! Past that, an injected external store takes over — this trait does not
//! change.
//!
//! ## Score convention: the vec0 formula
//!
//! `score = (1 + cos) / 2`, clamped at `0.0` — i.e. `max(0, 1 - distance/2)`
//! with `distance = vec_distance_cosine = 1 - cos`. That is the formula
//! `lite/manager.rs` uses (memory batch D12, plan §7.6), chosen over
//! upstream's fallback `max(0, cos)` so both recall paths in this port answer on
//! the same scale. The two differ by at most 0.5; the divergence is registered
//! in the alignment table.
//!
//! A **degenerate** pair — mismatched lengths, or a zero vector on either side
//! — scores `0.0` rather than the `0.5` a zero cosine would map to: it belongs
//! at the bottom of the ranking, not in the middle. `lite` skips such rows
//! instead of scoring them; a store cannot drop a document the caller asked it
//! to rank, so it ranks it last.
//!
//! ## Kept from the double
//!
//! The strictness is unchanged: creating an existing collection fails, and so
//! does deleting, describing or writing to an absent one. Upstream's callers
//! guard with `collection_exists` (`semantic_store.py:65,181,242`), so the
//! strictness only surfaces a double-use bug. `add_docs` appends without
//! upserting, exactly as the double did — upstream's backends upsert on the
//! primary key, and `SemanticStore` deletes before it re-adds
//! (`semantic_store.py:190`), so no caller depends on upsert here.

use std::collections::BTreeMap;
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::Value;

use super::{BaseVectorStore, CollectionSchema, VectorSearchRequest, VectorSearchResult};
use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};

/// The `store_type` the validation errors carry.
const STORE_TYPE: &str = "in-memory vector store";

/// A validation failure — `MEMORY_STORE_VALIDATION_INVALID` (158008).
fn invalid(reason: impl Into<String>) -> BaseError {
    let reason = reason.into();
    StatusCodeTemplate::new(StatusCode::MemoryStoreValidationInvalid)
        .with("store_type", Value::from(STORE_TYPE))
        .with("error_msg", Value::from(reason.clone()))
        .build(reason)
}

/// One collection's contents.
#[derive(Clone, Debug, Default)]
struct Collection {
    schema: CollectionSchema,
    metadata: BTreeMap<String, Value>,
    /// The documents as they were added (`{"id": …, "embedding": […]}`, D11's
    /// shape). Kept as JSON so `add_docs`'s dynamic contract is exercised.
    docs: Vec<Value>,
}

/// A [`BaseVectorStore`] that keeps every collection in memory.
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

/// Cosine similarity, `0.0` when either side is zero or the lengths differ —
/// the degenerate cases `lite/internal.rs::cosine_similarity` also returns
/// `0.0` for.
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

/// The similarity a search reports: the vec0 convention `max(0, (1+cos)/2)`,
/// with a degenerate pair pinned to `0.0` instead of the `0.5` a zero cosine
/// would give (module doc).
fn vector_score(left: &[f64], right: &[f64]) -> f64 {
    if left.len() != right.len()
        || left.iter().all(|value| *value == 0.0)
        || right.iter().all(|value| *value == 0.0)
    {
        return 0.0;
    }
    ((1.0 + cosine(left, right)) / 2.0).max(0.0)
}

/// The vector stored under `embedding` in a document.
fn doc_vector(doc: &Value) -> Vec<f64> {
    doc.get("embedding")
        .and_then(Value::as_array)
        .map(|values| values.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

#[async_trait]
impl BaseVectorStore for InMemoryVectorStore {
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
                let score = vector_score(&doc_vector(doc), request.query_vector);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::vector::{FieldSchema, VectorDataType};
    use serde_json::json;

    /// The schema `SemanticStore` builds: a primary `id` plus the vector field.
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

    /// One document in `add_docs`'s shape.
    fn doc(id: &str, embedding: Vec<f64>) -> Value {
        json!({ "id": id, "embedding": embedding })
    }

    fn request<'a>(collection: &'a str, vector: &'a [f64], top_k: i64) -> VectorSearchRequest<'a> {
        VectorSearchRequest {
            collection_name: collection,
            query_vector: vector,
            vector_field: "embedding",
            top_k,
            filters: None,
        }
    }

    #[tokio::test]
    async fn collection_lifecycle_round_trips_its_schema_and_metadata() {
        let store = InMemoryVectorStore::new();
        store.create_collection("mem", &schema()).await.unwrap();
        assert!(store.collection_exists("mem").await.unwrap());
        assert_eq!(store.collection_schema("mem"), Some(schema()));
        assert_eq!(store.collection_schema("absent"), None);
        // Creating it twice is an error.
        assert!(store.create_collection("mem", &schema()).await.is_err());

        let metadata = BTreeMap::from([("schema_version".to_string(), json!(0))]);
        store
            .update_collection_metadata("mem", &metadata)
            .await
            .unwrap();
        assert_eq!(store.collection_metadata("mem"), Some(metadata));
        assert!(store
            .update_collection_metadata("absent", &BTreeMap::new())
            .await
            .is_err());

        store.delete_collection("mem").await.unwrap();
        assert!(!store.collection_exists("mem").await.unwrap());
        assert!(store.delete_collection("mem").await.is_err());
    }

    #[tokio::test]
    async fn a_schema_without_a_primary_key_is_rejected() {
        let store = InMemoryVectorStore::new();
        assert!(store
            .create_collection("bad", &CollectionSchema::default())
            .await
            .is_err());
        assert!(!store.collection_exists("bad").await.unwrap());
    }

    #[tokio::test]
    async fn search_ranks_by_similarity_and_honors_top_k() {
        let store = InMemoryVectorStore::new();
        store.create_collection("mem", &schema()).await.unwrap();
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
            .search(request("mem", &[1.0, 0.0, 0.0], 1))
            .await
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].fields["id"], Value::String("aligned".into()));
        assert!((results[0].score - 1.0).abs() < 1e-9);

        // `fields` carries the document minus the vector.
        assert!(!results[0].fields.contains_key("embedding"));

        // top_k sees the whole ranking: the orthogonal document is second.
        let both = store
            .search(request("mem", &[1.0, 0.0, 0.0], 5))
            .await
            .unwrap();
        assert_eq!(both.len(), 2);
        assert_eq!(both[1].fields["id"], Value::String("orthogonal".into()));
        assert!((both[1].score - 0.5).abs() < 1e-9);
    }

    #[tokio::test]
    async fn scores_follow_the_vec0_convention() {
        let store = InMemoryVectorStore::new();
        store.create_collection("mem", &schema()).await.unwrap();
        store
            .add_docs(
                "mem",
                &[
                    doc("same", vec![1.0, 0.0, 0.0]),
                    doc("orthogonal", vec![0.0, 1.0, 0.0]),
                    doc("opposite", vec![-1.0, 0.0, 0.0]),
                ],
            )
            .await
            .unwrap();

        let results = store
            .search(request("mem", &[1.0, 0.0, 0.0], 3))
            .await
            .unwrap();
        let scored: BTreeMap<&str, f64> = results
            .iter()
            .map(|result| (result.fields["id"].as_str().unwrap(), result.score))
            .collect();
        // cos 1 → 1.0, cos 0 → 0.5, cos -1 → 0.0 (memory batch D12).
        assert!((scored["same"] - 1.0).abs() < 1e-9);
        assert!((scored["orthogonal"] - 0.5).abs() < 1e-9);
        assert!(scored["opposite"].abs() < 1e-9);
    }

    #[tokio::test]
    async fn a_degenerate_pair_ranks_below_a_real_match() {
        let store = InMemoryVectorStore::new();
        store.create_collection("mem", &schema()).await.unwrap();
        store
            .add_docs(
                "mem",
                &[
                    doc("aligned", vec![1.0, 0.0, 0.0]),
                    doc("wrong_width", vec![1.0, 0.0]),
                    doc("zero", vec![0.0, 0.0, 0.0]),
                ],
            )
            .await
            .unwrap();

        let results = store
            .search(request("mem", &[1.0, 0.0, 0.0], 3))
            .await
            .unwrap();
        assert_eq!(results[0].fields["id"], Value::String("aligned".into()));
        assert!((results[0].score - 1.0).abs() < 1e-9);
        // A mismatched width and a zero vector score 0.0 rather than the 0.5 an
        // undefined cosine would map to — the bottom, not the middle.
        // Insertion order breaks their tie.
        assert_eq!(results[1].fields["id"], Value::String("wrong_width".into()));
        assert_eq!(results[2].fields["id"], Value::String("zero".into()));
        assert!(results[1].score.abs() < 1e-9);
        assert!(results[2].score.abs() < 1e-9);
    }

    #[tokio::test]
    async fn delete_docs_by_ids_removes_only_the_named_documents() {
        let store = InMemoryVectorStore::new();
        store.create_collection("mem", &schema()).await.unwrap();
        store
            .add_docs(
                "mem",
                &[
                    doc("keep", vec![1.0, 0.0, 0.0]),
                    doc("drop", vec![0.0, 1.0, 0.0]),
                ],
            )
            .await
            .unwrap();

        store
            .delete_docs_by_ids(&["drop".to_string()], "mem")
            .await
            .unwrap();
        assert_eq!(store.doc_count("mem"), Some(1));
        let results = store
            .search(request("mem", &[0.0, 1.0, 0.0], 5))
            .await
            .unwrap();
        assert_eq!(results[0].fields["id"], Value::String("keep".into()));

        // An unknown collection is a validation error, not a silent no-op.
        assert!(store
            .delete_docs_by_ids(&["keep".to_string()], "absent")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn an_absent_collection_is_never_answered() {
        let store = InMemoryVectorStore::new();
        assert!(store.add_docs("absent", &[]).await.is_err());
        assert!(store.search(request("absent", &[1.0], 1)).await.is_err());
        assert!(!store.collection_exists("absent").await.unwrap());
    }
}
