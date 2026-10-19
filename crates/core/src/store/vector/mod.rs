//! Face 2 — `foundation.store.base_vector_store` as the memory subsystem needs
//! it (plan §3.2).
//!
//! The only consumer in the ported range is `SemanticStore`
//! (`memory/manage/mem_model/semantic_store.py`), which drives seven of the
//! ABC's twelve methods:
//!
//! | upstream | call site |
//! |---|---|
//! | `collection_exists` | `semantic_store.py:65,181,242` |
//! | `create_collection` | `semantic_store.py:91` |
//! | `update_collection_metadata` | `semantic_store.py:95` |
//! | `add_docs` | `semantic_store.py:159` |
//! | `delete_docs_by_ids` | `semantic_store.py:190` |
//! | `search` | `semantic_store.py:247` |
//! | `delete_collection` | `semantic_store.py:274` |
//!
//! The other five (`get_schema` / `list_collection_names` / `update_schema` /
//! `get_collection_metadata` / `delete_docs_by_filters`) have no caller outside
//! `migration/`, which this batch cuts (D11), so they are **not** mirrored.
//!
//! # Module map
//!
//! - this file — the face: [`BaseVectorStore`] plus [`CollectionSchema`] /
//!   [`FieldSchema`] / [`VectorSearchRequest`] / [`VectorSearchResult`];
//! - [`in_memory`] — [`InMemoryVectorStore`], the brute-force exact-cosine
//!   backend (Z02). External vector databases (`milvus` / `chroma` / …) stay
//!   injected through the trait.
//!
//! # Divergences (documented)
//!
//! 1. **The trait is injected; a default backend was added later.** Upstream
//!    reaches a concrete vector store (`milvus` / `chroma` / …) built from
//!    config; here the store is a `Arc<dyn BaseVectorStore>` the caller
//!    supplies. [`in_memory`] gives the port an out-of-the-box implementation
//!    (Z02, D3) so memory's semantic half runs without an external service; a
//!    caller can still inject its own. Recorded in
//!    `jiuwen-core-openjiuwen-core-structure-rules.md` §3.
//! 2. **`search`'s argument list is a request struct** ([`VectorSearchRequest`])
//!    — the same shape `workflow/components/resource/long_term_memory.rs`
//!    uses, so the signature stays stable as fields are added. Upstream's
//!    `filters` is optional and this port's only call site omits it, so it
//!    defaults to `None`.
//! 3. **`add_docs` takes JSON objects.** Upstream's parameter is
//!    `List[Dict[str, Any]]` and the one call site builds
//!    `{"id": …, "embedding": […]}`, so the mirror keeps the dynamic shape as
//!    [`serde_json::Value`] rather than inventing a struct upstream does not
//!    have.
//! 4. **`create_collection` takes `&CollectionSchema`.** Upstream also accepts
//!    a bare `dict`; the one call site always builds a `CollectionSchema`, so
//!    only that arm is mirrored.
//! 5. **`update_collection_metadata` takes a map.** Upstream's `metadata` is
//!    `Dict[str, Any]`; the one call site writes `{"schema_version": n}` (and
//!    the port writes the constant `0` — D11/§7.8).

pub mod in_memory;

pub use in_memory::InMemoryVectorStore;

use std::collections::BTreeMap;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::common::exception::BaseError;

// ---- VectorDataType (base_vector_store.py:16-29) ----

/// Python `VectorDataType` (base_vector_store.py:16) — the field types a
/// collection schema can declare.
///
/// The wire spellings are the `.value`s (upper snake case), which is what
/// `FieldSchema.to_dict()` emits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VectorDataType {
    #[serde(rename = "VARCHAR")]
    Varchar,
    #[serde(rename = "FLOAT_VECTOR")]
    FloatVector,
    #[serde(rename = "INT64")]
    Int64,
    #[serde(rename = "INT32")]
    Int32,
    #[serde(rename = "INT16")]
    Int16,
    #[serde(rename = "INT8")]
    Int8,
    #[serde(rename = "FLOAT")]
    Float,
    #[serde(rename = "DOUBLE")]
    Double,
    #[serde(rename = "BOOL")]
    Bool,
    #[serde(rename = "JSON")]
    Json,
    #[serde(rename = "ARRAY")]
    Array,
}

// ---- FieldSchema (base_vector_store.py:32-105) ----

/// Python `FieldSchema` (base_vector_store.py:32) — one field of a collection
/// schema.
///
/// Every field but `name` and `dtype` has a pydantic default, so the port
/// defaults it too. `max_length` defaults to `Some(65535)`, matching
/// `Field(default=65535)` on an `Optional[int]` annotation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldSchema {
    /// `name` — required upstream.
    pub name: String,
    /// `dtype` — required upstream.
    pub dtype: VectorDataType,
    /// `is_primary`, default `False`.
    #[serde(default)]
    pub is_primary: bool,
    /// `auto_id`, default `False`.
    #[serde(default)]
    pub auto_id: bool,
    /// `max_length`, default `65535`.
    #[serde(default = "default_max_length")]
    pub max_length: Option<i64>,
    /// `dim`, default `None` — the vector width of a `FLOAT_VECTOR` field.
    #[serde(default)]
    pub dim: Option<i64>,
    /// `element_type`, default `None`.
    #[serde(default)]
    pub element_type: Option<VectorDataType>,
    /// `max_capacity`, default `None`.
    #[serde(default)]
    pub max_capacity: Option<i64>,
    /// `description`, default `None`.
    #[serde(default)]
    pub description: Option<String>,
    /// `default_value`, default `None`.
    #[serde(default)]
    pub default_value: Option<Value>,
}

fn default_max_length() -> Option<i64> {
    Some(65535)
}

// ---- CollectionSchema (base_vector_store.py:108-240) ----

/// Python `CollectionSchema` (base_vector_store.py:108) — the schema
/// `create_collection` takes.
///
/// Upstream validates "exactly one primary key" in `__init__`; a Rust
/// derive-only struct does not validate on construction, so the check is
/// [`CollectionSchema::validate`], available but — as upstream, where the one
/// caller always builds a valid schema — not re-run by the trait method.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct CollectionSchema {
    /// `fields`, default `[]`.
    #[serde(default)]
    pub fields: Vec<FieldSchema>,
    /// `description`, default `None`.
    #[serde(default)]
    pub description: Option<String>,
    /// `enable_dynamic_field`, default `False`.
    #[serde(default)]
    pub enable_dynamic_field: bool,
}

impl CollectionSchema {
    /// Append a field — Python `CollectionSchema.add_field` (line 135).
    pub fn add_field(&mut self, field: FieldSchema) -> &mut Self {
        self.fields.push(field);
        self
    }

    /// Python `_validate_primary_key` (line 125): a schema must declare
    /// exactly one `is_primary` field.
    pub fn validate(&self) -> Result<(), BaseError> {
        let primaries = self.fields.iter().filter(|f| f.is_primary).count();
        if primaries == 1 {
            Ok(())
        } else {
            Err(crate::common::exception::StatusCodeTemplate::new(
                crate::common::exception::StatusCode::MemoryStoreValidationInvalid,
            )
            .with(
                "error_msg",
                Value::String(format!(
                    "Collection schema must have exactly one primary key, got {primaries}"
                )),
            )
            .build("collection schema validation failed"))
        }
    }
}

// ---- VectorSearchResult (base_vector_store.py:242-255) ----

/// Python `VectorSearchResult` (base_vector_store.py:242) — one search hit.
///
/// `fields` is the whole matched document (the one call site reads
/// `fields["id"]` back out). A `BTreeMap` rather than a `serde_json::Map` so
/// iteration is deterministic.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VectorSearchResult {
    /// `score` — required upstream; `0.0` when absent, as the derive default.
    #[serde(default)]
    pub score: f64,
    /// `fields`, default `{}`.
    #[serde(default)]
    pub fields: BTreeMap<String, Value>,
}

// ---- the search call (base_vector_store.py:475-521) ----

/// The `search` call (base_vector_store.py:476), as one struct (divergence 2).
pub struct VectorSearchRequest<'a> {
    /// `collection_name`.
    pub collection_name: &'a str,
    /// `query_vector` — the embedded query.
    pub query_vector: &'a [f64],
    /// `vector_field` — the one call site passes `"embedding"`.
    pub vector_field: &'a str,
    /// `top_k`.
    pub top_k: i64,
    /// `filters`, optional upstream, `None` at the one call site.
    pub filters: Option<&'a BTreeMap<String, Value>>,
}

// ---- the injected store ----

/// The upstream vector store as `memory` uses it.
///
/// Implemented by the caller (and by this port's tests); no `memory` module
/// reaches a concrete vector store.
#[async_trait]
pub trait BaseVectorStore: Send + Sync {
    /// Python `create_collection` (line 284).
    async fn create_collection(
        &self,
        collection_name: &str,
        schema: &CollectionSchema,
    ) -> Result<(), BaseError>;

    /// Python `delete_collection` (line 371).
    async fn delete_collection(&self, collection_name: &str) -> Result<(), BaseError>;

    /// Python `collection_exists` (line 389).
    async fn collection_exists(&self, collection_name: &str) -> Result<bool, BaseError>;

    /// Python `add_docs` (line 442) — `docs` are `{"id": …, "embedding": […]}`
    /// objects (divergence 3).
    async fn add_docs(&self, collection_name: &str, docs: &[Value]) -> Result<(), BaseError>;

    /// Python `search` (line 476).
    async fn search(
        &self,
        request: VectorSearchRequest<'_>,
    ) -> Result<Vec<VectorSearchResult>, BaseError>;

    /// Python `delete_docs_by_ids` (line 524).
    async fn delete_docs_by_ids(
        &self,
        ids: &[String],
        collection_name: &str,
    ) -> Result<(), BaseError>;

    /// Python `update_collection_metadata` (line 590).
    async fn update_collection_metadata(
        &self,
        collection_name: &str,
        metadata: &BTreeMap<String, Value>,
    ) -> Result<(), BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn field_schema_carries_the_pydantic_defaults() {
        // base_vector_store.py:39-48 — only `name`/`dtype` are required.
        let field: FieldSchema =
            serde_json::from_value(json!({"name": "id", "dtype": "VARCHAR"})).unwrap();
        assert_eq!(field.name, "id");
        assert_eq!(field.dtype, VectorDataType::Varchar);
        assert!(!field.is_primary);
        assert!(!field.auto_id);
        assert_eq!(field.max_length, Some(65535));
        assert_eq!(field.dim, None);
    }

    #[test]
    fn vector_data_type_spells_its_enum_values() {
        // The `.value` spellings of VectorDataType (line 16).
        assert_eq!(
            serde_json::to_value(VectorDataType::Varchar).unwrap(),
            json!("VARCHAR")
        );
        assert_eq!(
            serde_json::to_value(VectorDataType::FloatVector).unwrap(),
            json!("FLOAT_VECTOR")
        );
        assert_eq!(
            serde_json::to_value(VectorDataType::Json).unwrap(),
            json!("JSON")
        );
    }

    #[test]
    fn schema_validation_requires_exactly_one_primary_key() {
        // `_validate_primary_key` (line 125).
        let mut schema = CollectionSchema {
            description: Some("Semantic memory collection".to_string()),
            ..CollectionSchema::default()
        };
        assert!(schema.validate().is_err()); // no primary key yet
        schema.add_field(FieldSchema {
            name: "id".to_string(),
            dtype: VectorDataType::Varchar,
            max_length: Some(256),
            is_primary: true,
            auto_id: false,
            dim: None,
            element_type: None,
            max_capacity: None,
            description: None,
            default_value: None,
        });
        assert!(schema.validate().is_ok());
    }

    #[test]
    fn search_result_round_trips_its_fields() {
        // The one call site reads `result.fields["id"]` and `result.score`
        // (semantic_store.py:248).
        let result = VectorSearchResult {
            score: 0.75,
            fields: BTreeMap::from([("id".to_string(), json!("mem_1"))]),
        };
        let value = serde_json::to_value(&result).unwrap();
        assert_eq!(value["fields"]["id"], json!("mem_1"));
        assert_eq!(
            serde_json::from_value::<VectorSearchResult>(value).unwrap(),
            result
        );
    }
}
