//! Face 3 — `foundation.store.base_memory_index` (and the concrete
//! `SimpleMemoryIndex` it abstracts) as the memory subsystem needs it
//! (plan §3.2).
//!
//! Everything the ported range does with memory documents goes through this
//! face. The nine methods upstream calls:
//!
//! | upstream | call sites |
//! |---|---|
//! | `set_storage_codec` | `long_term_memory.py:300` |
//! | `set_embedding_model` | `long_term_memory.py:1405,1408` |
//! | `add_memories` | `fragment_memory_manager.py:158,189,448`, `summary_manager.py:81` |
//! | `update_memories` | `fragment_memory_manager.py:214,380`, `summary_manager.py:105` |
//! | `delete_memories` | `fragment_memory_manager.py:144,154,185,279`, `summary_manager.py:119` |
//! | `delete_by_user_and_scope` | `fragment_memory_manager.py:293`, `summary_manager.py:133` |
//! | `search` | `fragment_memory_manager.py:230`, `summary_manager.py:171` |
//! | `get_by_id` | `fragment_memory_manager.py:204,253,269`, `summary_manager.py:95,147`, `write_manager.py:73` |
//! | `list_memories` | `fragment_memory_manager.py:319,322`, `summary_manager.py:205`, `search_manager.py:108,110` |
//!
//! `delete_by_user` / `delete_by_scope` (the single-axis deletes),
//! `get_schema_version` / `update_schema_version` (read only by migration —
//! D11) and the three backup methods (migration only) are **not** mirrored.
//!
//! # Module map
//!
//! - this file — the face: [`BaseMemoryIndex`] plus [`MemoryDoc`] /
//!   [`StorageCodec`] / the two request structs;
//! - [`simple`] — [`SimpleMemoryIndex`], upstream's concrete index over a
//!   [`crate::store::kv::BaseKVStore`] and a
//!   [`crate::store::vector::BaseVectorStore`] (Z03). The double in
//!   `store/testing.rs` stays for the tests that only need the shape.
//!
//! # Divergences (documented)
//!
//! 1. **The index is injected.** Upstream builds a `SimpleMemoryIndex` over the
//!    KV store and the vector store; here it is a `Arc<dyn BaseMemoryIndex>` the
//!    caller supplies. `memory` implements nothing — it consumes the trait —
//!    and the concrete index now lives on the `store` side, in [`simple`]
//!    (Z03).
//! 2. **`set_storage_codec` / `set_embedding_model` mutate through `&self`.**
//!    They set instance state upstream; an implementation here holds that state
//!    behind its own interior mutability. Both have to run before the first
//!    `add_memories`, and `set_storage_codec` before the first read — the
//!    ordering `long_term_memory.py:300` and `:1405` establish.
//! 3. **`set_embedding_model` mirrors `SimpleMemoryIndex`, not the ABC.** It is
//!    not declared on `BaseMemoryIndex` (the ABC has only
//!    `set_storage_codec`); `long_term_memory.py:1405` calls it on the concrete
//!    index. Since this port collapses "the index" into one trait, it is
//!    declared here and takes the face-4 trait object.
//! 4. **`search` / `list_memories` take request structs** — both have
//!    five/six positional arguments and two call styles, so the struct keeps
//!    the signature stable.
//! 5. **`search` answers `(MemoryDoc, score)` pairs**, exactly upstream's
//!    `list[tuple[MemoryDoc, float]]`; both consumers unpack it that way.
//! 6. **[`MemoryDoc::timestamp`] defaults to "now".** Upstream's
//!    `default_factory=lambda: datetime.now(timezone.utc).astimezone()`, so a
//!    decoded document with no timestamp gets the current time.

pub mod simple;

pub use simple::SimpleMemoryIndex;

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::embedding::Embedding;
use crate::common::exception::BaseError;

// ---- StorageCodec (base_memory_index.py:20-42) ----

/// Python `StorageCodec` (`base_memory_index.py:20`) — the protocol
/// `AesStorageCodec` satisfies (face 2's sibling under `codec/`).
///
/// Synchronous, as upstream (`encode` / `decode` are plain methods).
pub trait StorageCodec: Send + Sync {
    /// Python `encode` (line 38).
    fn encode(&self, text: &str) -> Result<String, BaseError>;
    /// Python `decode` (line 41).
    fn decode(&self, data: &str) -> Result<String, BaseError>;
}

// ---- MemoryDoc (base_memory_index.py:45-60) ----

/// Python `MemoryDoc` (base_memory_index.py:45) — one stored memory.
///
/// `type` is the wire key (upstream spells the field `type`); the Rust field
/// is `type_`, the port's convention for a keyword — as in `MemInfo`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemoryDoc {
    /// `id`, default `""`.
    #[serde(default)]
    pub id: String,
    /// `text`, default `""`.
    #[serde(default)]
    pub text: String,
    /// `type`, default `""`.
    #[serde(default, rename = "type")]
    pub type_: String,
    /// `timestamp`, default "now" (divergence 6). `skip_serializing_if` is
    /// deliberately absent: upstream always emits the field.
    #[serde(default = "utc_now")]
    pub timestamp: DateTime<Utc>,
    /// `fields`, default `{}`.
    #[serde(default)]
    pub fields: BTreeMap<String, Value>,
}

fn utc_now() -> DateTime<Utc> {
    Utc::now()
}

impl Default for MemoryDoc {
    /// The pydantic field defaults, with the timestamp read at `Default::default()`.
    fn default() -> Self {
        Self {
            id: String::new(),
            text: String::new(),
            type_: String::new(),
            timestamp: utc_now(),
            fields: BTreeMap::new(),
        }
    }
}

// ---- search / list (base_memory_index.py:148,196) ----

/// The `search` call (base_memory_index.py:148).
pub struct MemoryIndexSearchRequest<'a> {
    /// `user_id`.
    pub user_id: &'a str,
    /// `scope_id`.
    pub scope_id: &'a str,
    /// `query`.
    pub query: &'a str,
    /// `mem_types`, optional upstream (`None` means "any").
    pub mem_types: Option<&'a [String]>,
    /// `top_k`.
    pub top_k: i64,
}

/// The `list_memories` call (base_memory_index.py:195).
pub struct MemoryIndexListRequest<'a> {
    /// `user_id`.
    pub user_id: &'a str,
    /// `scope_id`.
    pub scope_id: &'a str,
    /// `offset`.
    pub offset: i64,
    /// `limit`.
    pub limit: i64,
    /// `mem_types`, optional upstream.
    pub mem_types: Option<&'a [String]>,
}

// ---- the injected index ----

/// The upstream memory index as `memory` uses it.
#[async_trait]
pub trait BaseMemoryIndex: Send + Sync {
    /// Python `set_storage_codec` (line 76), on `SimpleMemoryIndex`
    /// `set_embedding_model` (line 113 of `simple_memory_index.py`) for the
    /// second method (divergence 3).
    fn set_storage_codec(&self, codec: Arc<dyn StorageCodec>);
    fn set_embedding_model(&self, model: Arc<dyn Embedding>);

    /// Python `add_memories` (line 81).
    async fn add_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        memories: &[MemoryDoc],
    ) -> Result<(), BaseError>;

    /// Python `update_memories` (line 93).
    async fn update_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        memories: &[MemoryDoc],
    ) -> Result<(), BaseError>;

    /// Python `delete_memories` (line 105).
    async fn delete_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        ids: &[String],
    ) -> Result<(), BaseError>;

    /// Python `delete_by_user_and_scope` (line 137).
    async fn delete_by_user_and_scope(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<(), BaseError>;

    /// Python `search` (line 148) — `(document, score)` pairs, best first.
    async fn search(
        &self,
        request: MemoryIndexSearchRequest<'_>,
    ) -> Result<Vec<(MemoryDoc, f64)>, BaseError>;

    /// Python `get_by_id` (line 179) — `None` when absent.
    async fn get_by_id(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<Option<MemoryDoc>, BaseError>;

    /// Python `list_memories` (line 195).
    async fn list_memories(
        &self,
        request: MemoryIndexListRequest<'_>,
    ) -> Result<Vec<MemoryDoc>, BaseError>;

    /// Python `list_user_scopes` (line 266) — the `(user_id, scope_id)`
    /// pairs the index holds; `long_term_memory.py:247` walks them.
    async fn list_user_scopes(&self) -> Result<Vec<(String, String)>, BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn memory_doc_defaults_match_the_pydantic_fields() {
        // base_memory_index.py:53-60 — every field has a default.
        let doc: MemoryDoc = serde_json::from_value(json!({"id": "m1", "text": "t"})).unwrap();
        assert_eq!(doc.id, "m1");
        assert_eq!(doc.text, "t");
        assert_eq!(doc.type_, "");
        assert!(doc.fields.is_empty());
    }

    #[test]
    fn memory_doc_keeps_the_wire_key_type() {
        // The field is spelled `type` on the wire, `type_` in Rust.
        let doc = MemoryDoc {
            type_: "user_profile".to_string(),
            ..MemoryDoc::default()
        };
        let value = serde_json::to_value(&doc).unwrap();
        assert_eq!(value["type"], json!("user_profile"));
        assert_eq!(
            serde_json::from_value::<MemoryDoc>(value).unwrap().type_,
            "user_profile"
        );
    }

    #[test]
    fn absent_timestamp_gets_the_current_time() {
        // divergence 6 — the pydantic `default_factory` reads the clock.
        let before = Utc::now();
        let doc: MemoryDoc = serde_json::from_value(json!({})).unwrap();
        assert!(doc.timestamp >= before - chrono::Duration::seconds(1));
    }
}
