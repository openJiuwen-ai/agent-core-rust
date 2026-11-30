//! `SimpleMemoryIndex` — the KV + vector memory index the long-term memory
//! managers drive.
//!
//! [`BaseMemoryIndex`] had no production implementation: the only one was the
//! double in `store/testing.rs` (`InMemoryMemoryIndex`), which scores by word
//! overlap and keeps everything in one `Vec`. Z03 ports upstream's concrete
//! index — the class behind the ABC — so the semantic half of long-term memory
//! runs over two real backends (Z01's `SqliteDbStore` is unrelated; the pair
//! this index needs is a [`BaseKVStore`] and a [`BaseVectorStore`], and Z02
//! supplies the latter).
//!
//! ## The legacy data layout (upstream `:11-17`)
//!
//! - KV `UMD/{user_id}/{scope_id}/{mem_id}` → a JSON object holding `id`,
//!   `user_id`, `scope_id`, `mem`, `mem_type`, `timestamp` plus whatever extra
//!   fields the document carried.
//! - KV `UMD/{user_id}/{scope_id}/ids` and `UMD/{user_id}/{scope_id}/{mem_type}/ids`
//!   → the id lists, each a flat concatenation of 24-character ids (that is
//!   what [`BYTE_NUM_PER_ID`] is for; the constant's name is upstream's).
//! - Vector: one collection per (scope, `mem_type`), named
//!   `uid_{user_id}_gid_{scope_id}_mtype_{mem_type}`, schema `id` (VARCHAR) +
//!   `embedding` (FLOAT_VECTOR).
//!
//! Upstream marks the class deprecated — it serves data written by the old
//! `SemanticStore` + `UserMemStore` architecture, which `migration/` supersedes.
//! That module is outside this port's range (D11), so here the class is not a
//! compatibility shim but the long-term-memory index itself, and the
//! deprecation note does not carry over.
//!
//! # Divergences (documented)
//!
//! 1. **The `mem_type` set comes from the index's own KV bookkeeping, not from
//!    the vector store.** Upstream's `_collections_for` (`:232`) asks the
//!    vector store for every collection name and filters by the
//!    `uid_{user}_gid_{scope}_mtype_` prefix; this port's [`BaseVectorStore`]
//!    does not mirror `list_collection_names` — upstream's only caller is
//!    `migration/`, which is cut (D11, `store/vector/mod.rs`). So
//!    [`SimpleMemoryIndex::mem_types`] scans the scope's `ids` keys instead.
//!    The two agree for everything the index itself wrote, since
//!    `_add_id_to_tracking` (`:118`) registers every memory under both its
//!    scope-wide and its per-type list. They part only for a *stale* collection
//!    whose KV bookkeeping is already gone: upstream would enumerate it and
//!    find no payload behind its hits, this port does not enumerate it at all
//!    (same answer on the read path — upstream skips those hits at `:341`) but
//!    also, unlike upstream, does not delete it from
//!    `delete_by_user_and_scope`.
//! 2. **`delete_memories` / `delete_by_user_and_scope` enumerate before they
//!    wipe.** Upstream reads the collection names from the vector store
//!    (`:376`, `:415`), which the KV wipe does not touch; deriving the set from
//!    KV (divergence 1) forces the reads to happen first. Net effect unchanged.
//! 3. **Both delete paths guard with `collection_exists`.** Upstream's vector
//!    backends answer a delete on a missing collection with a no-op; this
//!    port's `InMemoryVectorStore` reports it as a validation error, so the
//!    guard keeps a type that has KV bookkeeping but no collection (possible
//!    when `add_memories` skipped `_ensure_collection`) from failing the delete.
//! 4. **`MemoryDoc::timestamp` is never absent**, so the write side has no
//!    `else: now()` arm — `_memory_doc_to_kv_data` (`:194`) needs one only
//!    because Python's field is nullable. Reads keep upstream's four-way parse
//!    (`:163-182`): the `"%Y-%m-%d %H-%M-%S"` wire format, then
//!    `"%Y-%m-%d %H:%M:%S"`, then ISO 8601, then "now".
//! 5. **`list_user_scopes` answers in a fixed order.** Upstream returns
//!    `list(set)` (`:488`); this port collects into a `BTreeSet`, so the walk
//!    `long_term_memory.py:247` makes is reproducible.
//! 6. **KV failures bridge to `MEMORY_CONNECT_STORE_EXECUTION_ERROR` (158007)
//!    from here.** `crate::memory::errors::kv_store_error` does the same
//!    bridge, but it lives in layer 2 and `store` is layer 1 — naming it from
//!    here would be an upward edge, so the four lines are repeated (same code,
//!    same parameters) rather than shared.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use serde_json::{Map, Value};

use super::{
    BaseMemoryIndex, MemoryDoc, MemoryIndexListRequest, MemoryIndexSearchRequest, StorageCodec,
};
use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::store::embedding::Embedding;
use crate::store::kv::{BaseKVStore, RedisValue};
use crate::store::vector::{
    BaseVectorStore, CollectionSchema, FieldSchema, VectorDataType, VectorSearchRequest,
};

// ---- class constants (`:48-52`) ----

/// `_KV_PREFIX`.
const KV_PREFIX: &str = "UMD";
/// `_KV_SEP`.
const KV_SEP: &str = "/";
/// `_IDS_SUFFIX` — the last segment of an id-list key.
const IDS_SUFFIX: &str = "ids";
/// `_BYTE_NUM_PER_ID` — the width an id occupies in an id list. Ids are
/// concatenated without separators, so this is the only way back out.
const BYTE_NUM_PER_ID: usize = 24;
/// The timestamp spelling a KV payload carries (`:194`) — note the dashes in
/// the time part, upstream's format string.
const KV_TIMESTAMP_FORMAT: &str = "%Y-%m-%d %H-%M-%S";

// ---- error helpers ----

/// Bridge a KV-store failure (or a payload it handed back that will not parse)
/// into the crate's [`BaseError`], under the memory band's store code.
///
/// Same code and parameters as `crate::memory::errors::kv_store_error`, built
/// here because of the layer direction (divergence 6).
fn kv_error(op: &str, reason: impl std::fmt::Display) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryConnectStoreExecutionError)
        .with("store_type", Value::from("kv store"))
        .with("error_msg", Value::from(format!("{op}: {reason}")))
        .build(format!("kv store operation failed: {op}: {reason}"))
}

/// `:263-267` — the error `add_memories` reports when no embedding model was
/// injected. (`search` merely logs and answers nothing, `:296-302`.)
fn no_embedding_model() -> BaseError {
    const REASON: &str = "vector store failed: embedding model not initialized";
    StatusCodeTemplate::new(StatusCode::MemoryAddMemoryExecutionError)
        .with("memory_type", Value::from("vector store"))
        .with("error_msg", Value::from(REASON))
        .build(REASON)
}

// ---- KV payload helpers (`:74-82`) ----

/// `_read_kv_value` (`:74`) — the payload as text, or `None` when the key is
/// absent.
///
/// Upstream accepts `bytes` (decoded as UTF-8) or `str`; those two plus `Null`
/// are the only shapes a [`BaseKVStore::get`] returns (`store/kv/value.rs`).
/// A `Bytes` payload that is not UTF-8 decodes lossily rather than raising;
/// only [`write_kv_value`] ever writes here, so it cannot happen.
fn read_kv_value(raw: &RedisValue) -> Option<String> {
    match raw {
        RedisValue::Null => None,
        RedisValue::String(text) => Some(text.clone()),
        RedisValue::Bytes(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    }
}

/// `_write_kv_value` (`:81`) — the payload is written as bytes, as upstream
/// writes it.
fn write_kv_value(text: &str) -> RedisValue {
    RedisValue::Bytes(text.as_bytes().to_vec())
}

/// `json.loads` at the four payload read sites, with the store's code on
/// failure.
fn parse_kv_data(text: &str) -> Result<Map<String, Value>, BaseError> {
    serde_json::from_str::<Map<String, Value>>(text).map_err(|error| {
        kv_error(
            "get",
            format!("stored payload is not a JSON object: {error}"),
        )
    })
}

/// The timestamp arm of `_kv_data_to_memory_doc` (`:163-182`).
///
/// Four-way, as upstream: a datetime serialized by this index (the wire
/// format), a `"%Y-%m-%d %H:%M:%S"` string, an ISO 8601 string, a UNIX
/// timestamp as a number — and "now" for anything else, including a missing or
/// empty field.
fn parse_kv_timestamp(value: Option<&Value>) -> DateTime<Utc> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => {
            for format in [KV_TIMESTAMP_FORMAT, "%Y-%m-%d %H:%M:%S"] {
                if let Ok(naive) = NaiveDateTime::parse_from_str(text, format) {
                    return naive.and_utc();
                }
            }
            if let Ok(parsed) = DateTime::parse_from_rfc3339(text) {
                return parsed.with_timezone(&Utc);
            }
            Utc::now()
        }
        // `datetime.fromtimestamp(ts, tz=utc)` — seconds, as upstream reads it.
        Some(Value::Number(number)) => {
            DateTime::from_timestamp(number.as_i64().unwrap_or(0), 0).unwrap_or_else(Utc::now)
        }
        _ => Utc::now(),
    }
}

// ---- the index ----

/// Upstream's `SimpleMemoryIndex` (`:38`) — one JSON document per memory in a
/// KV store, its embedding in a per-`mem_type` vector collection, and a
/// fixed-width id list per scope and per type tying the two together.
///
/// The embedding model and the storage codec arrive by injection (they are
/// constructor arguments upstream, but `long_term_memory.py:300,1405` sets them
/// after construction), so they sit behind [`Mutex`] — mutated through `&self`,
/// as [`BaseMemoryIndex`] declares them.
pub struct SimpleMemoryIndex {
    kv: Arc<dyn BaseKVStore>,
    vector: Arc<dyn BaseVectorStore>,
    embedding: Mutex<Option<Arc<dyn Embedding>>>,
    codec: Mutex<Option<Arc<dyn StorageCodec>>>,
    /// `_created_collections` (`:63`) — a negative cache for
    /// `_ensure_collection`, exactly as upstream keeps it (it is *not* the set
    /// of collections the scope owns; `mem_types` derives that from KV).
    created_collections: Mutex<HashSet<String>>,
}

impl SimpleMemoryIndex {
    /// An index over the two backends, with no embedding model and no codec
    /// yet.
    pub fn new(kv: Arc<dyn BaseKVStore>, vector: Arc<dyn BaseVectorStore>) -> Self {
        Self {
            kv,
            vector,
            embedding: Mutex::new(None),
            codec: Mutex::new(None),
            created_collections: Mutex::new(HashSet::new()),
        }
    }

    /// Rebuild the process-local vector collections from durable KV payloads.
    ///
    /// The default vector backend is intentionally in memory, while SQLite
    /// persists the document payloads and id tracking. A newly-created agent
    /// therefore calls this once after its embedding model and codec are set.
    /// The normal codec-aware list/add paths preserve user, scope and memory
    /// type isolation and leave the durable payload unchanged.
    pub async fn rehydrate_from_kv(&self) -> Result<usize, BaseError> {
        let Some(embedding) = self.embedding_model() else {
            // Variable/message-only memory intentionally has no embedding
            // provider.  Its durable KV payloads remain available through the
            // variable/message managers; there is simply no vector index to
            // rebuild and, consequently, no network request to make.
            return Ok(0);
        };
        let scopes = <Self as BaseMemoryIndex>::list_user_scopes(self).await?;
        let mut rebuilt = 0usize;
        for (user_id, scope_id) in scopes {
            let mut offset = 0i64;
            const BATCH_SIZE: i64 = 100;
            loop {
                let documents = <Self as BaseMemoryIndex>::list_memories(
                    self,
                    MemoryIndexListRequest {
                        user_id: &user_id,
                        scope_id: &scope_id,
                        offset,
                        limit: BATCH_SIZE,
                        mem_types: None,
                    },
                )
                .await?;
                if documents.is_empty() {
                    break;
                }
                rebuilt += documents.len();
                // Rehydration only rebuilds the process-local vector half.  The
                // payloads and id lists already exist in KV; routing through
                // `add_memories` would append the same ids again on every
                // reopen and make a second reopen observable in SQLite.
                let mut by_type: Vec<(String, Vec<&MemoryDoc>)> = Vec::new();
                for document in &documents {
                    match by_type
                        .iter_mut()
                        .find(|(mem_type, _)| *mem_type == document.type_)
                    {
                        Some((_, grouped)) => grouped.push(document),
                        None => by_type.push((document.type_.clone(), vec![document])),
                    }
                }
                for (mem_type, grouped) in by_type {
                    let texts: Vec<String> = grouped
                        .iter()
                        .map(|document| document.text.clone())
                        .collect();
                    let vectors = embedding.embed_documents(&texts, None).await?;
                    let Some(first) = vectors.first() else {
                        continue;
                    };
                    let collection = Self::collection_name(&user_id, &scope_id, &mem_type);
                    self.ensure_collection(&collection, first.len() as i64)
                        .await?;
                    let ids: Vec<String> =
                        grouped.iter().map(|document| document.id.clone()).collect();
                    // Make the operation idempotent for callers that invoke
                    // rehydration more than once on the same engine.
                    self.vector.delete_docs_by_ids(&ids, &collection).await?;
                    let vector_docs: Vec<Value> = grouped
                        .iter()
                        .zip(vectors.iter())
                        .map(|(document, vector)| {
                            serde_json::json!({ "id": document.id, "embedding": vector })
                        })
                        .collect();
                    self.vector.add_docs(&collection, &vector_docs).await?;
                }
                offset += BATCH_SIZE;
                if documents.len() < BATCH_SIZE as usize {
                    break;
                }
            }
        }
        Ok(rebuilt)
    }

    /// The injected embedding model, cloned out so no lock is held across an
    /// `await`.
    fn embedding_model(&self) -> Option<Arc<dyn Embedding>> {
        self.embedding.lock().expect("lock").clone()
    }

    /// The injected codec, cloned out for the same reason.
    fn storage_codec(&self) -> Option<Arc<dyn StorageCodec>> {
        self.codec.lock().expect("lock").clone()
    }

    // ---- KV keys (`:88-96`) ----

    /// `_kv_mem_key` (`:88`).
    fn kv_mem_key(&self, user_id: &str, scope_id: &str, mem_id: &str) -> String {
        format!("{KV_PREFIX}{KV_SEP}{user_id}{KV_SEP}{scope_id}{KV_SEP}{mem_id}")
    }

    /// `_kv_ids_key` (`:91`) — the scope-wide list when `mem_type` is `None`,
    /// the title's list otherwise.
    fn kv_ids_key(&self, user_id: &str, scope_id: &str, mem_type: Option<&str>) -> String {
        let base = format!("{KV_PREFIX}{KV_SEP}{user_id}{KV_SEP}{scope_id}{KV_SEP}");
        match mem_type {
            None => format!("{base}{IDS_SUFFIX}"),
            Some(mem_type) => format!("{base}{mem_type}{KV_SEP}{IDS_SUFFIX}"),
        }
    }

    // ---- the id lists (`:98-116`) ----

    /// `_parse_all_ids` (`:99`) — the list read back in [`BYTE_NUM_PER_ID`]
    /// slots.
    ///
    /// Upstream computes `len(raw) // 24` slots and slices by code point;
    /// `chunks_exact` gives the same set of full slots, and slicing `char`s
    /// rather than bytes keeps a stray multi-byte character from splitting a
    /// character boundary. Ids are 24-character ASCII in practice, where the
    /// two readings agree.
    fn parse_all_ids(raw: &str) -> Vec<String> {
        let chars: Vec<char> = raw.chars().collect();
        chars
            .chunks_exact(BYTE_NUM_PER_ID)
            .map(|slot| slot.iter().collect())
            .collect()
    }

    /// `_append_id` (`:105`).
    fn append_id(raw: &str, mem_id: &str) -> String {
        format!("{raw}{mem_id}")
    }

    /// `_remove_id` (`:109`) — drop the first slot equal to `mem_id`; a no-op
    /// when the id is not tracked.
    fn remove_id(raw: &str, mem_id: &str) -> String {
        let chars: Vec<char> = raw.chars().collect();
        for (index, slot) in chars.chunks_exact(BYTE_NUM_PER_ID).enumerate() {
            if slot.iter().collect::<String>() == mem_id {
                let start = index * BYTE_NUM_PER_ID;
                let mut kept: String = chars[..start].iter().collect();
                kept.extend(&chars[start + BYTE_NUM_PER_ID..]);
                return kept;
            }
        }
        raw.to_string()
    }

    // ---- tracking (`:118-152`) ----

    /// `_add_id_to_tracking` (`:118`) — register `mem_id` under the scope-wide
    /// list and under `mem_type`'s, each at most once.
    ///
    /// Upstream spells the two blocks out; they differ only in the key, so the
    /// port loops. When `mem_type` is literally `"ids"` the two keys coincide
    /// and the second pass reads what the first wrote — the same no-op
    /// upstream's second block performs.
    async fn add_id_to_tracking(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
        mem_type: &str,
    ) -> Result<(), BaseError> {
        for key in [
            self.kv_ids_key(user_id, scope_id, None),
            self.kv_ids_key(user_id, scope_id, Some(mem_type)),
        ] {
            let value = read_kv_value(&self.kv.get(&key).map_err(|e| kv_error("get", e))?)
                .unwrap_or_default();
            if !Self::parse_all_ids(&value).iter().any(|id| id == mem_id) {
                let updated = Self::append_id(&value, mem_id);
                self.kv
                    .set(&key, &write_kv_value(&updated))
                    .map_err(|e| kv_error("set", e))?;
            }
        }
        Ok(())
    }

    /// `_remove_id_from_tracking` (`:132`) — drop `mem_id` from both lists,
    /// deleting a list once it empties. An unknown or empty `mem_type` skips
    /// the type list, as upstream's `if not mem_type: return` does.
    async fn remove_id_from_tracking(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
        mem_type: Option<&str>,
    ) -> Result<(), BaseError> {
        let mut keys = vec![self.kv_ids_key(user_id, scope_id, None)];
        if let Some(mem_type) = mem_type {
            if !mem_type.is_empty() {
                keys.push(self.kv_ids_key(user_id, scope_id, Some(mem_type)));
            }
        }
        for key in keys {
            let value = read_kv_value(&self.kv.get(&key).map_err(|e| kv_error("get", e))?)
                .unwrap_or_default();
            let updated = Self::remove_id(&value, mem_id);
            if updated.is_empty() {
                self.kv.delete(&key).map_err(|e| kv_error("delete", e))?;
            } else {
                self.kv
                    .set(&key, &write_kv_value(&updated))
                    .map_err(|e| kv_error("set", e))?;
            }
        }
        Ok(())
    }

    // ---- data conversion (`:158-204`) ----

    /// `_kv_data_to_memory_doc` (`:159`) — a KV payload as a [`MemoryDoc`].
    /// Everything outside the six named keys is an extra field.
    fn kv_data_to_memory_doc(data: &Map<String, Value>, mem_id: &str) -> MemoryDoc {
        const NAMED: [&str; 6] = ["id", "mem", "mem_type", "timestamp", "user_id", "scope_id"];
        let fields = data
            .iter()
            .filter(|(key, _)| !NAMED.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        MemoryDoc {
            id: mem_id.to_string(),
            text: data
                .get("mem")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            type_: data
                .get("mem_type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            timestamp: parse_kv_timestamp(data.get("timestamp")),
            fields,
        }
    }

    /// `_memory_doc_to_kv_data` (`:193`).
    ///
    /// The extras are written **last**, so an extra field named `mem` or
    /// `mem_type` overrides the document's own value — upstream's
    /// `{…, **doc.fields}` literal does the same, and the quirk is kept.
    fn memory_doc_to_kv_data(doc: &MemoryDoc, user_id: &str, scope_id: &str) -> Map<String, Value> {
        let mut data = Map::new();
        data.insert("id".to_string(), Value::from(doc.id.clone()));
        data.insert("user_id".to_string(), Value::from(user_id));
        data.insert("scope_id".to_string(), Value::from(scope_id));
        data.insert("mem".to_string(), Value::from(doc.text.clone()));
        data.insert("mem_type".to_string(), Value::from(doc.type_.clone()));
        data.insert(
            "timestamp".to_string(),
            Value::from(doc.timestamp.format(KV_TIMESTAMP_FORMAT).to_string()),
        );
        for (key, value) in &doc.fields {
            data.insert(key.clone(), value.clone());
        }
        data
    }

    // ---- vector helpers (`:210-235`) ----

    /// `_get_collection_name` (`:211`).
    fn collection_name(user_id: &str, scope_id: &str, mem_type: &str) -> String {
        format!("uid_{user_id}_gid_{scope_id}_mtype_{mem_type}")
    }

    /// `_ensure_collection` (`:220`) — create the collection the first time a
    /// `mem_type` is written in a scope.
    async fn ensure_collection(&self, name: &str, dim: i64) -> Result<(), BaseError> {
        if self
            .created_collections
            .lock()
            .expect("lock")
            .contains(name)
        {
            return Ok(());
        }
        if self.vector.collection_exists(name).await? {
            self.created_collections
                .lock()
                .expect("lock")
                .insert(name.to_string());
            return Ok(());
        }

        let mut schema = CollectionSchema {
            description: Some("Semantic memory collection".to_string()),
            ..CollectionSchema::default()
        };
        schema.add_field(FieldSchema {
            name: "id".to_string(),
            dtype: VectorDataType::Varchar,
            is_primary: true,
            auto_id: false,
            max_length: Some(256),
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
            max_length: Some(65535),
            dim: Some(dim),
            element_type: None,
            max_capacity: None,
            description: None,
            default_value: None,
        });
        self.vector.create_collection(name, &schema).await?;
        self.created_collections
            .lock()
            .expect("lock")
            .insert(name.to_string());
        Ok(())
    }

    /// The `mem_type`s the scope's KV bookkeeping knows about — the replacement
    /// for upstream's `_collections_for` (`:232`, divergence 1).
    ///
    /// A scope's per-type id list is the five-segment key
    /// `UMD/{user}/{scope}/{mem_type}/ids`; the scope-wide list is the
    /// four-segment `UMD/{user}/{scope}/ids`, and `UMD/{user}/{scope}/{mem_id}`
    /// is a document, so only five-segment keys ending in `ids` count. The
    /// explicit `parts[1]`/`parts[2]` check keeps a scope from matching one
    /// whose name it merely prefixes.
    ///
    /// Deterministic (a `BTreeSet`), where upstream's order is the vector
    /// store's listing order.
    fn mem_types(&self, user_id: &str, scope_id: &str) -> Result<Vec<String>, BaseError> {
        let prefix = format!("{KV_PREFIX}{KV_SEP}{user_id}{KV_SEP}{scope_id}{KV_SEP}");
        let entries = self
            .kv
            .get_by_prefix(&prefix)
            .map_err(|e| kv_error("get_by_prefix", e))?;
        let mut types = BTreeSet::new();
        for key in entries.keys() {
            let parts: Vec<&str> = key.split(KV_SEP).collect();
            if parts.len() == 5
                && parts[1] == user_id
                && parts[2] == scope_id
                && parts[4] == IDS_SUFFIX
            {
                types.insert(parts[3].to_string());
            }
        }
        Ok(types.into_iter().collect())
    }

    /// Decode a KV payload's `mem` through the codec, when one is injected —
    /// the read half of `:344-345`, `:425-426`, `:450-451`.
    ///
    /// A payload *without* a `mem` key is left alone, as upstream's
    /// `if "mem" in data` guard does.
    fn decode_payload(
        codec: Option<&Arc<dyn StorageCodec>>,
        data: &mut Map<String, Value>,
    ) -> Result<(), BaseError> {
        let Some(codec) = codec else {
            return Ok(());
        };
        let Some(encoded) = data.get("mem") else {
            return Ok(());
        };
        let text = codec.decode(encoded.as_str().unwrap_or_default())?;
        data.insert("mem".to_string(), Value::from(text));
        Ok(())
    }
}

#[async_trait]
impl BaseMemoryIndex for SimpleMemoryIndex {
    /// `set_storage_codec` (`:71`).
    fn set_storage_codec(&self, codec: Arc<dyn StorageCodec>) {
        *self.codec.lock().expect("lock") = Some(codec);
    }

    /// `set_embedding_model` (`:68`).
    fn set_embedding_model(&self, model: Arc<dyn Embedding>) {
        *self.embedding.lock().expect("lock") = Some(model);
    }

    /// `add_memories` (`:241`) — embed and write the documents, one vector
    /// collection per `mem_type`, KV payload per document, then the id lists.
    async fn add_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        memories: &[MemoryDoc],
    ) -> Result<(), BaseError> {
        // `if not memories: return` (`:243-244`).
        if memories.is_empty() {
            return Ok(());
        }

        // Grouped by `mem_type`, in first-appearance order (`:246-248`):
        // Python's dict keeps the order the types were first seen in, and the
        // order decides which collection is created first.
        let mut by_type: Vec<(String, Vec<&MemoryDoc>)> = Vec::new();
        for doc in memories {
            match by_type
                .iter_mut()
                .find(|(mem_type, _)| *mem_type == doc.type_)
            {
                Some((_, docs)) => docs.push(doc),
                None => by_type.push((doc.type_.clone(), vec![doc])),
            }
        }

        let embedding = self.embedding_model();
        let codec = self.storage_codec();

        for (mem_type, docs) in by_type {
            let collection = Self::collection_name(user_id, scope_id, &mem_type);
            let texts: Vec<String> = docs.iter().map(|doc| doc.text.clone()).collect();

            // `if self._embedding_model: … else: raise` (`:254-267`).
            let Some(embedding) = embedding.as_ref() else {
                log::error!(
                    "[memory] Simple memory index: embedding model not initialized, \
                     cannot add to collection {collection}"
                );
                return Err(no_embedding_model());
            };
            // Upstream calls `embed_documents(texts)` without a batch size.
            let embeddings = embedding.embed_documents(&texts, None).await?;

            // `if embeddings:` (`:269-270`) — a model that answers nothing
            // leaves the collection uncreated, and `add_docs` then reports it.
            if let Some(first) = embeddings.first() {
                self.ensure_collection(&collection, first.len() as i64)
                    .await?;
            }

            // `zip` stops at the shorter side, as upstream's does (`:273`).
            let vector_docs: Vec<Value> = docs
                .iter()
                .zip(embeddings.iter())
                .map(|(doc, vector)| serde_json::json!({ "id": doc.id, "embedding": vector }))
                .collect();
            self.vector.add_docs(&collection, &vector_docs).await?;

            for doc in docs {
                let key = self.kv_mem_key(user_id, scope_id, &doc.id);
                let mut data = Self::memory_doc_to_kv_data(doc, user_id, scope_id);
                // `:279-280` — the codec covers `mem` and nothing else, so the
                // id lists and the document ids stay readable.
                if let Some(codec) = codec.as_ref() {
                    let mem = data.get("mem").and_then(Value::as_str).unwrap_or_default();
                    let encoded = codec.encode(mem)?;
                    data.insert("mem".to_string(), Value::from(encoded));
                }
                let payload = serde_json::to_string(&data).map_err(|e| kv_error("set", e))?;
                self.kv
                    .set(&key, &write_kv_value(&payload))
                    .map_err(|e| kv_error("set", e))?;
                self.add_id_to_tracking(user_id, scope_id, &doc.id, &mem_type)
                    .await?;
            }
        }
        Ok(())
    }

    /// `update_memories` (`:351`) — delete, then add. Not an in-place write:
    /// the delete is what clears the vector collection's old embedding and the
    /// id lists' old slots.
    async fn update_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        memories: &[MemoryDoc],
    ) -> Result<(), BaseError> {
        if memories.is_empty() {
            return Ok(());
        }
        let ids: Vec<String> = memories.iter().map(|doc| doc.id.clone()).collect();
        self.delete_memories(user_id, scope_id, &ids).await?;
        self.add_memories(user_id, scope_id, memories).await
    }

    /// `delete_memories` (`:359`) — drop each document from KV and its id from
    /// the lists, then from every collection in the scope.
    async fn delete_memories(
        &self,
        user_id: &str,
        scope_id: &str,
        ids: &[String],
    ) -> Result<(), BaseError> {
        if ids.is_empty() {
            return Ok(());
        }
        // Before the loop: each delete rewrites the id lists that `mem_types`
        // reads (divergence 2).
        let mem_types = self.mem_types(user_id, scope_id)?;

        for mem_id in ids {
            let key = self.kv_mem_key(user_id, scope_id, mem_id);
            let raw = read_kv_value(&self.kv.get(&key).map_err(|e| kv_error("get", e))?);
            // `if raw:` (`:369`) — an absent *or empty* payload leaves the type
            // unknown, and then only the scope-wide list is touched (`:143`).
            let mem_type = match raw {
                Some(text) if !text.is_empty() => parse_kv_data(&text)?
                    .get("mem_type")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                _ => None,
            };
            self.kv.delete(&key).map_err(|e| kv_error("delete", e))?;
            self.remove_id_from_tracking(user_id, scope_id, mem_id, mem_type.as_deref())
                .await?;
        }

        for mem_type in mem_types {
            let collection = Self::collection_name(user_id, scope_id, &mem_type);
            if !self.vector.collection_exists(&collection).await? {
                continue;
            }
            self.vector.delete_docs_by_ids(ids, &collection).await?;
        }
        Ok(())
    }

    /// `delete_by_user_and_scope` (`:410`) — everything in one scope, both
    /// halves.
    async fn delete_by_user_and_scope(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<(), BaseError> {
        // Before the wipe: upstream reads the collections off the vector store
        // (`:415`), this port off the KV bookkeeping the wipe removes
        // (divergence 2).
        let mem_types = self.mem_types(user_id, scope_id)?;
        let prefix = format!("{KV_PREFIX}{KV_SEP}{user_id}{KV_SEP}{scope_id}{KV_SEP}");
        self.kv
            .delete_by_prefix(&prefix, None)
            .map_err(|e| kv_error("delete_by_prefix", e))?;

        for mem_type in mem_types {
            let collection = Self::collection_name(user_id, scope_id, &mem_type);
            if !self.vector.collection_exists(&collection).await? {
                continue;
            }
            self.vector.delete_collection(&collection).await?;
            self.created_collections
                .lock()
                .expect("lock")
                .remove(&collection);
        }
        Ok(())
    }

    /// `search` (`:287`) — embed the query, search each `mem_type`'s collection
    /// for `top_k` hits, load their payloads from KV, then rank the lot.
    async fn search(
        &self,
        request: MemoryIndexSearchRequest<'_>,
    ) -> Result<Vec<(MemoryDoc, f64)>, BaseError> {
        let user_id = request.user_id;
        let scope_id = request.scope_id;

        // No model: log and answer nothing (`:296-302`) — unlike `add_memories`,
        // which raises.
        let Some(embedding) = self.embedding_model() else {
            log::error!(
                "[memory] Simple memory index: embedding model not initialized, \
                 search returns nothing (scope {scope_id})"
            );
            return Ok(Vec::new());
        };
        let query_vector = embedding.embed_query(request.query).await?;
        let codec = self.storage_codec();

        // `if mem_types: … else:` (`:306-310`) — an empty list is falsy in
        // Python, so it falls through to the derived set like `None` does.
        let types: Vec<String> = match request.mem_types.filter(|types| !types.is_empty()) {
            Some(mem_types) => mem_types.to_vec(),
            None => self.mem_types(user_id, scope_id)?,
        };

        let mut results: Vec<(MemoryDoc, f64)> = Vec::new();
        for mem_type in types {
            let collection = Self::collection_name(user_id, scope_id, &mem_type);
            if !self.vector.collection_exists(&collection).await? {
                continue;
            }

            let hits = self
                .vector
                .search(VectorSearchRequest {
                    collection_name: &collection,
                    query_vector: &query_vector,
                    vector_field: "embedding",
                    top_k: request.top_k,
                    filters: None,
                })
                .await?;

            // `:325-331` — a hit without an id is dropped, and the last score
            // for a repeated id wins.
            let mut hit_ids: Vec<String> = Vec::new();
            let mut scores: BTreeMap<String, f64> = BTreeMap::new();
            for hit in &hits {
                let Some(mem_id) = hit.fields.get("id").and_then(Value::as_str) else {
                    continue;
                };
                if mem_id.is_empty() {
                    continue;
                }
                hit_ids.push(mem_id.to_string());
                scores.insert(mem_id.to_string(), hit.score);
            }
            if hit_ids.is_empty() {
                continue;
            }

            let keys: Vec<String> = hit_ids
                .iter()
                .map(|mem_id| self.kv_mem_key(user_id, scope_id, mem_id))
                .collect();
            let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
            let values = self.kv.mget(&key_refs).map_err(|e| kv_error("mget", e))?;

            for (mem_id, raw) in hit_ids.iter().zip(values.iter()) {
                // `:341-342` — a hit whose payload is gone is skipped, which is
                // the same answer a stale collection's hits get upstream.
                let Some(decoded) = read_kv_value(raw) else {
                    continue;
                };
                let mut data = parse_kv_data(&decoded)?;
                Self::decode_payload(codec.as_ref(), &mut data)?;
                let score = scores.get(mem_id).copied().unwrap_or(0.0);
                results.push((Self::kv_data_to_memory_doc(&data, mem_id), score));
            }
        }

        // Best first, ties keeping the per-type order (`sort` is stable, `:348`).
        results.sort_by(|left, right| right.1.partial_cmp(&left.1).unwrap_or(Ordering::Equal));
        results.truncate(request.top_k.max(0) as usize);
        Ok(results)
    }

    /// `get_by_id` (`:419`) — `None` when the key is absent.
    async fn get_by_id(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<Option<MemoryDoc>, BaseError> {
        let key = self.kv_mem_key(user_id, scope_id, mem_id);
        let Some(raw) = read_kv_value(&self.kv.get(&key).map_err(|e| kv_error("get", e))?) else {
            return Ok(None);
        };
        let mut data = parse_kv_data(&raw)?;
        let codec = self.storage_codec();
        Self::decode_payload(codec.as_ref(), &mut data)?;
        Ok(Some(Self::kv_data_to_memory_doc(&data, mem_id)))
    }

    /// `list_memories` (`:429`) — the scope-wide id list, loaded from KV, then
    /// filtered, sorted and paged.
    async fn list_memories(
        &self,
        request: MemoryIndexListRequest<'_>,
    ) -> Result<Vec<MemoryDoc>, BaseError> {
        let user_id = request.user_id;
        let scope_id = request.scope_id;

        let ids_key = self.kv_ids_key(user_id, scope_id, None);
        let raw = read_kv_value(&self.kv.get(&ids_key).map_err(|e| kv_error("get", e))?)
            .unwrap_or_default();
        if raw.is_empty() {
            return Ok(Vec::new());
        }
        let all_ids = Self::parse_all_ids(&raw);
        if all_ids.is_empty() {
            return Ok(Vec::new());
        }

        let keys: Vec<String> = all_ids
            .iter()
            .map(|mem_id| self.kv_mem_key(user_id, scope_id, mem_id))
            .collect();
        let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        let values = self.kv.mget(&key_refs).map_err(|e| kv_error("mget", e))?;

        let codec = self.storage_codec();
        // `if not mem_types or doc.type in mem_types` (`:453`) — an empty list
        // filters nothing, as Python's truthiness makes it.
        let filter = request.mem_types.filter(|types| !types.is_empty());
        let mut docs: Vec<MemoryDoc> = Vec::new();
        for (mem_id, value) in all_ids.iter().zip(values.iter()) {
            let Some(decoded) = read_kv_value(value) else {
                continue;
            };
            let mut data = parse_kv_data(&decoded)?;
            Self::decode_payload(codec.as_ref(), &mut data)?;
            let doc = Self::kv_data_to_memory_doc(&data, mem_id);
            if filter.map_or(true, |types| types.iter().any(|t| *t == doc.type_)) {
                docs.push(doc);
            }
        }

        // `:455-457` — ordered only when a filter was given: by the caller's
        // type order, then newest first. Python's `sort` is stable and this
        // port's `sort_by` is too, so equal keys keep the id-list order.
        if let Some(mem_types) = filter {
            let order: BTreeMap<&str, usize> = mem_types
                .iter()
                .enumerate()
                .map(|(index, mem_type)| (mem_type.as_str(), index))
                .collect();
            docs.sort_by(|left, right| {
                let left_order = order
                    .get(left.type_.as_str())
                    .copied()
                    .unwrap_or(order.len());
                let right_order = order
                    .get(right.type_.as_str())
                    .copied()
                    .unwrap_or(order.len());
                left_order
                    .cmp(&right_order)
                    .then_with(|| right.timestamp.cmp(&left.timestamp))
            });
        }

        // `docs[offset:offset + limit]` (`:458`), with a negative offset or
        // limit clamped to `0` rather than Python's from-the-end reading.
        let offset = request.offset.max(0) as usize;
        let limit = request.limit.max(0) as usize;
        Ok(docs.into_iter().skip(offset).take(limit).collect())
    }

    /// `list_user_scopes` (`:479`) — every `(user_id, scope_id)` the KV store
    /// holds under the index's prefix.
    async fn list_user_scopes(&self) -> Result<Vec<(String, String)>, BaseError> {
        let prefix = format!("{KV_PREFIX}{KV_SEP}");
        let entries = self
            .kv
            .get_by_prefix(&prefix)
            .map_err(|e| kv_error("get_by_prefix", e))?;
        let mut scopes = BTreeSet::new();
        for key in entries.keys() {
            let parts: Vec<&str> = key.split(KV_SEP).collect();
            if parts.len() >= 3 {
                scopes.insert((parts[1].to_string(), parts[2].to_string()));
            }
        }
        // Sorted, where upstream returns a set (divergence 5).
        Ok(scopes.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::kv::{InProcessRedisClient, RedisStore};
    use crate::store::vector::InMemoryVectorStore;
    use serde_json::json;

    /// The in-process client under the real `RedisStore` — a map, but reached
    /// through the whole KV path, so the id-list bookkeeping is exercised end to
    /// end.
    fn kv() -> Arc<dyn BaseKVStore> {
        Arc::new(RedisStore::new(Box::new(InProcessRedisClient::new())))
    }

    /// A 24-character memory id — the width the id lists pack
    /// ([`BYTE_NUM_PER_ID`]; upstream's legacy ids are fixed width). A shorter
    /// id still round-trips through its KV payload but falls out of the lists,
    /// so every test uses this.
    fn mem_id(tag: &str) -> String {
        format!("{tag:0<24}")
    }

    /// One scope's key space — the layout `:88-96` spells, which most tests
    /// assert against and none should re-spell.
    struct Scope {
        user_id: String,
        scope_id: String,
    }

    impl Scope {
        fn new(user_id: &str, scope_id: &str) -> Self {
            Self {
                user_id: user_id.to_string(),
                scope_id: scope_id.to_string(),
            }
        }

        fn doc(&self, tag: &str, text: &str, type_: &str, seconds: i64) -> MemoryDoc {
            MemoryDoc {
                id: mem_id(tag),
                text: text.to_string(),
                type_: type_.to_string(),
                timestamp: at(seconds),
                fields: BTreeMap::new(),
            }
        }

        /// `UMD/{user}/{scope}/{mem_id}` (`:88`).
        fn mem_key(&self, tag: &str) -> String {
            format!("UMD/{}/{}/{}", self.user_id, self.scope_id, mem_id(tag))
        }

        /// `UMD/{user}/{scope}/ids` (`:91`).
        fn ids_key(&self) -> String {
            format!("UMD/{}/{}/ids", self.user_id, self.scope_id)
        }

        /// `UMD/{user}/{scope}/{mem_type}/ids` (`:91`).
        fn type_ids_key(&self, mem_type: &str) -> String {
            format!("UMD/{}/{}/{}/ids", self.user_id, self.scope_id, mem_type)
        }
    }

    /// An index plus the KV store behind it, so a test can look at the keys.
    fn index() -> (SimpleMemoryIndex, Arc<dyn BaseKVStore>) {
        let kv_store = kv();
        let index =
            SimpleMemoryIndex::new(Arc::clone(&kv_store), Arc::new(InMemoryVectorStore::new()));
        (index, kv_store)
    }

    /// A concrete vector store as the face object the index holds — so a test
    /// keeps its own handle to assert on.
    fn face(vector: &Arc<InMemoryVectorStore>) -> Arc<dyn BaseVectorStore> {
        let concrete: Arc<InMemoryVectorStore> = Arc::clone(vector);
        let store: Arc<dyn BaseVectorStore> = concrete;
        store
    }

    /// An embedding model whose vectors a test chooses: the named texts get the
    /// listed vectors, anything else the zero vector.
    struct FixedEmbedding {
        vectors: BTreeMap<String, Vec<f64>>,
        dimension: i64,
    }

    impl FixedEmbedding {
        fn new(pairs: &[(&str, Vec<f64>)]) -> Self {
            Self {
                vectors: pairs
                    .iter()
                    .map(|(text, vector)| ((*text).to_string(), vector.clone()))
                    .collect(),
                dimension: pairs
                    .first()
                    .map(|(_, vector)| vector.len() as i64)
                    .unwrap_or(0),
            }
        }

        fn vector(&self, text: &str) -> Vec<f64> {
            self.vectors
                .get(text)
                .cloned()
                .unwrap_or_else(|| vec![0.0; self.dimension as usize])
        }
    }

    #[async_trait]
    impl Embedding for FixedEmbedding {
        async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
            Ok(self.vector(text))
        }

        async fn embed_documents(
            &self,
            texts: &[String],
            _batch_size: Option<i64>,
        ) -> Result<Vec<Vec<f64>>, BaseError> {
            Ok(texts.iter().map(|text| self.vector(text)).collect())
        }

        fn dimension(&self) -> i64 {
            self.dimension
        }
    }

    /// A reversible codec — `enc:<reversed>` — so a test can see the ciphertext
    /// where it lands and the plaintext where it comes back.
    struct ReversingCodec;

    impl StorageCodec for ReversingCodec {
        fn encode(&self, text: &str) -> Result<String, BaseError> {
            Ok(format!("enc:{}", text.chars().rev().collect::<String>()))
        }

        fn decode(&self, data: &str) -> Result<String, BaseError> {
            match data.strip_prefix("enc:") {
                Some(rest) => Ok(rest.chars().rev().collect()),
                None => Err(kv_error("codec", "payload is not encoded")),
            }
        }
    }

    fn at(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).expect("every i64 second is representable")
    }

    /// The stored payload of one key, as JSON.
    fn payload(kv_store: &Arc<dyn BaseKVStore>, key: &str) -> Map<String, Value> {
        parse_kv_data(&read_kv_value(&kv_store.get(key).unwrap()).expect("key is set")).unwrap()
    }

    /// The id list under one key, as text — empty when the key is gone.
    fn ids_list(kv_store: &Arc<dyn BaseKVStore>, key: &str) -> String {
        read_kv_value(&kv_store.get(key).unwrap()).unwrap_or_default()
    }

    fn search_request<'a>(
        scope: &'a Scope,
        query: &'a str,
        mem_types: Option<&'a [String]>,
        top_k: i64,
    ) -> MemoryIndexSearchRequest<'a> {
        MemoryIndexSearchRequest {
            user_id: &scope.user_id,
            scope_id: &scope.scope_id,
            query,
            mem_types,
            top_k,
        }
    }

    /// Every memory in a scope — `list_memories` with no filter and no paging.
    fn list_request(scope: &Scope) -> MemoryIndexListRequest<'_> {
        MemoryIndexListRequest {
            user_id: &scope.user_id,
            scope_id: &scope.scope_id,
            offset: 0,
            limit: 100,
            mem_types: None,
        }
    }

    fn ids(docs: &[MemoryDoc]) -> Vec<String> {
        docs.iter().map(|doc| doc.id.clone()).collect()
    }

    #[tokio::test]
    async fn a_document_round_trips_through_kv_and_the_id_lists() {
        let scope = Scope::new("u", "s");
        let (index, kv_store) = index();
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[(
            "note",
            vec![1.0, 0.0, 0.0],
        )])));
        let mut added = scope.doc("m1", "note", "fragment", 1_700_000_000);
        added.fields.insert("source".to_string(), json!("chat"));

        index
            .add_memories(&scope.user_id, &scope.scope_id, &[added])
            .await
            .expect("add");

        // The payload: the named keys, the extras, and nothing else.
        let stored = payload(&kv_store, &scope.mem_key("m1"));
        assert_eq!(stored["id"], json!(mem_id("m1")));
        assert_eq!(stored["user_id"], json!("u"));
        assert_eq!(stored["scope_id"], json!("s"));
        assert_eq!(stored["mem"], json!("note"));
        assert_eq!(stored["mem_type"], json!("fragment"));
        assert_eq!(stored["timestamp"], json!("2023-11-14 22-13-20"));
        assert_eq!(stored["source"], json!("chat"));

        // Both id lists carry the id.
        assert_eq!(ids_list(&kv_store, &scope.ids_key()), mem_id("m1"));
        assert_eq!(
            ids_list(&kv_store, &scope.type_ids_key("fragment")),
            mem_id("m1")
        );

        // And it comes back whole.
        let fetched = index
            .get_by_id("u", "s", &mem_id("m1"))
            .await
            .expect("get")
            .expect("present");
        assert_eq!(fetched.id, mem_id("m1"));
        assert_eq!(fetched.text, "note");
        assert_eq!(fetched.type_, "fragment");
        assert_eq!(fetched.timestamp, at(1_700_000_000));
        assert_eq!(fetched.fields["source"], json!("chat"));

        // The scope and the type are enumerable from the KV side.
        assert_eq!(index.mem_types("u", "s").expect("types"), vec!["fragment"]);
        assert_eq!(
            index.list_user_scopes().await.expect("scopes"),
            vec![("u".to_string(), "s".to_string())]
        );
    }

    #[tokio::test]
    async fn adding_without_an_embedding_model_is_the_add_memory_error() {
        let scope = Scope::new("u", "s");
        let (index, kv_store) = index();
        let error = index
            .add_memories(
                &scope.user_id,
                &scope.scope_id,
                &[scope.doc("m1", "note", "fragment", 1)],
            )
            .await
            .expect_err("no embedding model");
        // MEMORY_ADD_MEMORY_EXECUTION_ERROR (158002), as `:263-267` builds it.
        assert_eq!(error.code(), 158002);
        assert!(error
            .to_string()
            .contains("vector store failed: embedding model not initialized"));
        // Nothing was written, neither half.
        assert!(kv_store.get(&scope.mem_key("m1")).unwrap().is_null());
        assert!(kv_store.get(&scope.ids_key()).unwrap().is_null());
    }

    #[tokio::test]
    async fn documents_are_grouped_by_type_into_one_collection_each() {
        let scope = Scope::new("u", "s");
        let vector: Arc<InMemoryVectorStore> = Arc::new(InMemoryVectorStore::new());
        let index = SimpleMemoryIndex::new(kv(), face(&vector));
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[
            ("a", vec![1.0, 0.0]),
            ("b", vec![0.0, 1.0]),
        ])));

        index
            .add_memories(
                "u",
                "s",
                &[
                    scope.doc("m1", "a", "fragment", 1),
                    scope.doc("m2", "b", "summary", 2),
                    scope.doc("m3", "a", "fragment", 3),
                ],
            )
            .await
            .expect("add");

        // `uid_{user}_gid_{scope}_mtype_{type}` (`:211`), one per type.
        assert_eq!(vector.doc_count("uid_u_gid_s_mtype_fragment"), Some(2));
        assert_eq!(vector.doc_count("uid_u_gid_s_mtype_summary"), Some(1));
        // The schema upstream builds (`:226-228`): the description, a primary
        // `id` and the vector field at the model's width.
        let schema = vector
            .collection_schema("uid_u_gid_s_mtype_fragment")
            .expect("schema");
        assert_eq!(
            schema.description,
            Some("Semantic memory collection".to_string())
        );
        assert!(!schema.enable_dynamic_field);
        assert_eq!(schema.fields[0].name, "id");
        assert_eq!(schema.fields[0].dtype, VectorDataType::Varchar);
        assert!(schema.fields[0].is_primary);
        assert_eq!(schema.fields[0].max_length, Some(256));
        assert_eq!(schema.fields[1].name, "embedding");
        assert_eq!(schema.fields[1].dtype, VectorDataType::FloatVector);
        assert_eq!(schema.fields[1].dim, Some(2));

        // A second add into the same scope reuses the collection.
        index
            .add_memories("u", "s", &[scope.doc("m4", "a", "fragment", 4)])
            .await
            .expect("add again");
        assert_eq!(vector.doc_count("uid_u_gid_s_mtype_fragment"), Some(3));
    }

    #[tokio::test]
    async fn search_ranks_by_similarity_across_types_and_honors_top_k() {
        let scope = Scope::new("u", "s");
        let (index, _) = index();
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[
            ("close", vec![1.0, 0.0, 0.0]),
            ("far", vec![0.0, 1.0, 0.0]),
            ("query", vec![1.0, 0.0, 0.0]),
        ])));
        index
            .add_memories(
                "u",
                "s",
                &[
                    scope.doc("m1", "close", "fragment", 1),
                    scope.doc("m2", "far", "summary", 2),
                ],
            )
            .await
            .expect("add");

        // `mem_types: None` — the types come from the KV bookkeeping.
        let hits = index
            .search(search_request(&scope, "query", None, 10))
            .await
            .expect("search");
        assert_eq!(
            ids(&[hits[0].0.clone(), hits[1].0.clone()]),
            [mem_id("m1"), mem_id("m2")]
        );
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].0.text, "close");
        // The vec0 convention (Z02): cos 1 → 1.0, cos 0 → 0.5.
        assert!((hits[0].1 - 1.0).abs() < 1e-9);
        assert!((hits[1].1 - 0.5).abs() < 1e-9);

        // `top_k` cuts the tail.
        let top = index
            .search(search_request(&scope, "query", None, 1))
            .await
            .expect("search");
        assert_eq!(ids(&[top[0].0.clone()]), [mem_id("m1")]);

        // A given `mem_types` list is used as-is.
        let only_summaries = index
            .search(search_request(
                &scope,
                "query",
                Some(&["summary".to_string()]),
                10,
            ))
            .await
            .expect("search");
        assert_eq!(ids(&[only_summaries[0].0.clone()]), [mem_id("m2")]);
        assert_eq!(only_summaries.len(), 1);

        // An empty list filters nothing (Python's falsiness, `:306-310`).
        let all = index
            .search(search_request(&scope, "query", Some(&[]), 10))
            .await
            .expect("search");
        assert_eq!(all.len(), 2);

        // A scope with nothing in it answers nothing.
        let other = Scope::new("u", "other");
        assert!(index
            .search(search_request(&other, "query", None, 10))
            .await
            .expect("search")
            .is_empty());
    }

    #[tokio::test]
    async fn searching_without_an_embedding_model_answers_nothing() {
        let scope = Scope::new("u", "s");
        let (index, _) = index();
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[("note", vec![1.0])])));
        index
            .add_memories(
                &scope.user_id,
                &scope.scope_id,
                &[scope.doc("m1", "note", "fragment", 1)],
            )
            .await
            .expect("add");

        // `:296-302` — a log and an empty answer, where `add_memories` raises.
        let bare = SimpleMemoryIndex::new(kv(), Arc::new(InMemoryVectorStore::new()));
        assert!(bare
            .search(search_request(&scope, "note", None, 10))
            .await
            .expect("search")
            .is_empty());
    }

    #[tokio::test]
    async fn list_memories_pages_and_sorts_only_when_filtered() {
        let scope = Scope::new("u", "s");
        let (index, _) = index();
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[("x", vec![1.0])])));
        index
            .add_memories(
                "u",
                "s",
                &[
                    scope.doc("m1", "x", "fragment", 100),
                    scope.doc("m2", "x", "summary", 300),
                    scope.doc("m3", "x", "fragment", 200),
                ],
            )
            .await
            .expect("add");

        async fn list(
            index: &SimpleMemoryIndex,
            scope: &Scope,
            offset: i64,
            limit: i64,
            mem_types: Option<&[String]>,
        ) -> Vec<MemoryDoc> {
            index
                .list_memories(MemoryIndexListRequest {
                    user_id: &scope.user_id,
                    scope_id: &scope.scope_id,
                    offset,
                    limit,
                    mem_types,
                })
                .await
                .expect("list")
        }

        // Unfiltered: the id list's own order, whatever the timestamps say —
        // and that order is the *write* order, which `add_memories` groups by
        // type (`:246-250`), so the two fragments come before the summary.
        assert_eq!(
            ids(&list(&index, &scope, 0, 100, None).await),
            [mem_id("m1"), mem_id("m3"), mem_id("m2")]
        );
        // Pagination slices that order.
        let page = list(&index, &scope, 1, 1, None).await;
        assert_eq!(ids(&page), [mem_id("m3")]);

        // Filtered: by the caller's type order, then newest first (`:455-457`).
        let filtered = list(
            &index,
            &scope,
            0,
            100,
            Some(&["summary".to_string(), "fragment".to_string()]),
        )
        .await;
        assert_eq!(ids(&filtered), [mem_id("m2"), mem_id("m3"), mem_id("m1")]);
        // An empty filter is no filter.
        assert_eq!(list(&index, &scope, 0, 100, Some(&[])).await.len(), 3);

        // A scope with no id list is empty, not an error.
        let other = Scope::new("u", "other");
        assert!(index
            .list_memories(list_request(&other))
            .await
            .expect("list")
            .is_empty());
    }

    #[tokio::test]
    async fn update_replaces_the_document_in_both_halves() {
        let scope = Scope::new("u", "s");
        let vector: Arc<InMemoryVectorStore> = Arc::new(InMemoryVectorStore::new());
        let index = SimpleMemoryIndex::new(kv(), face(&vector));
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[
            ("old", vec![1.0, 0.0]),
            ("new", vec![0.0, 1.0]),
        ])));
        index
            .add_memories("u", "s", &[scope.doc("m1", "old", "fragment", 1)])
            .await
            .expect("add");

        // `update_memories` is delete-then-add (`:351-357`), so the old
        // embedding leaves the collection rather than sitting beside the new.
        index
            .update_memories("u", "s", &[scope.doc("m1", "new", "fragment", 2)])
            .await
            .expect("update");

        let fetched = index
            .get_by_id("u", "s", &mem_id("m1"))
            .await
            .expect("get")
            .expect("present");
        assert_eq!(fetched.text, "new");
        assert_eq!(fetched.timestamp, at(2));
        assert_eq!(vector.doc_count("uid_u_gid_s_mtype_fragment"), Some(1));
    }

    #[tokio::test]
    async fn rehydrate_rebuilds_vectors_without_duplicating_durable_ids() {
        let scope = Scope::new("u", "s");
        let vector = Arc::new(InMemoryVectorStore::new());
        let kv_store = kv();
        let index = SimpleMemoryIndex::new(Arc::clone(&kv_store), face(&vector));
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[("note", vec![1.0, 0.0])])));
        let document = scope.doc("m1", "note", "fragment", 1);
        index
            .add_memories(&scope.user_id, &scope.scope_id, &[document])
            .await
            .expect("write");

        assert_eq!(ids_list(&kv_store, &scope.ids_key()), mem_id("m1"));
        assert_eq!(index.rehydrate_from_kv().await.expect("rehydrate"), 1);
        assert_eq!(index.rehydrate_from_kv().await.expect("rehydrate again"), 1);
        assert_eq!(ids_list(&kv_store, &scope.ids_key()), mem_id("m1"));
        assert_eq!(
            ids_list(&kv_store, &scope.type_ids_key("fragment")),
            mem_id("m1")
        );
        assert_eq!(vector.doc_count("uid_u_gid_s_mtype_fragment"), Some(1));
    }

    #[tokio::test]
    async fn deleting_a_document_clears_the_kv_the_lists_and_the_collections() {
        let scope = Scope::new("u", "s");
        let vector: Arc<InMemoryVectorStore> = Arc::new(InMemoryVectorStore::new());
        let kv_store = kv();
        let index = SimpleMemoryIndex::new(Arc::clone(&kv_store), face(&vector));
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[
            ("a", vec![1.0, 0.0]),
            ("b", vec![0.0, 1.0]),
        ])));
        index
            .add_memories(
                "u",
                "s",
                &[
                    scope.doc("m1", "a", "fragment", 1),
                    scope.doc("m2", "b", "summary", 2),
                ],
            )
            .await
            .expect("add");

        index
            .delete_memories("u", "s", &[mem_id("m1")])
            .await
            .expect("delete");

        assert!(kv_store.get(&scope.mem_key("m1")).unwrap().is_null());
        // The scope-wide list keeps `m2`; the emptied type list is deleted
        // rather than left as an empty string (`:139-152`).
        assert_eq!(ids_list(&kv_store, &scope.ids_key()), mem_id("m2"));
        assert!(kv_store
            .get(&scope.type_ids_key("fragment"))
            .unwrap()
            .is_null());
        assert_eq!(index.mem_types("u", "s").expect("types"), vec!["summary"]);
        assert_eq!(
            ids(&index
                .list_memories(list_request(&scope))
                .await
                .expect("list")),
            [mem_id("m2")]
        );
        // The vector half: the fragment collection lost its document, the
        // summary collection kept the other type's id untouched.
        assert_eq!(vector.doc_count("uid_u_gid_s_mtype_fragment"), Some(0));
        assert_eq!(vector.doc_count("uid_u_gid_s_mtype_summary"), Some(1));

        // An id that is not there is a no-op, not an error.
        index
            .delete_memories("u", "s", &[mem_id("absent")])
            .await
            .expect("delete absent");
    }

    #[tokio::test]
    async fn deleting_a_scope_leaves_the_other_scopes_alone() {
        let first = Scope::new("u", "s1");
        let second = Scope::new("u", "s2");
        let vector: Arc<InMemoryVectorStore> = Arc::new(InMemoryVectorStore::new());
        let kv_store = kv();
        let index = SimpleMemoryIndex::new(Arc::clone(&kv_store), face(&vector));
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[("x", vec![1.0])])));
        index
            .add_memories(
                "u",
                "s1",
                &[
                    first.doc("m1", "x", "fragment", 1),
                    first.doc("m2", "x", "summary", 2),
                ],
            )
            .await
            .expect("add");
        index
            .add_memories("u", "s2", &[second.doc("m3", "x", "fragment", 3)])
            .await
            .expect("add");

        index
            .delete_by_user_and_scope("u", "s1")
            .await
            .expect("delete scope");

        // Both halves of s1 are gone: the documents, both id lists, and both
        // collections.
        assert!(kv_store.get(&first.mem_key("m1")).unwrap().is_null());
        assert!(kv_store.get(&first.ids_key()).unwrap().is_null());
        assert!(kv_store
            .get(&first.type_ids_key("fragment"))
            .unwrap()
            .is_null());
        assert!(!vector
            .collection_exists("uid_u_gid_s1_mtype_fragment")
            .await
            .expect("exists"));
        assert!(!vector
            .collection_exists("uid_u_gid_s1_mtype_summary")
            .await
            .expect("exists"));
        // s2 is untouched.
        assert_eq!(ids_list(&kv_store, &second.ids_key()), mem_id("m3"));
        assert!(vector
            .collection_exists("uid_u_gid_s2_mtype_fragment")
            .await
            .expect("exists"));
        assert_eq!(
            index.list_user_scopes().await.expect("scopes"),
            vec![("u".to_string(), "s2".to_string())]
        );
    }

    #[tokio::test]
    async fn the_codec_covers_the_stored_text_and_nothing_else() {
        let scope = Scope::new("u", "s");
        let (index, kv_store) = index();
        index.set_storage_codec(Arc::new(ReversingCodec));
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[
            ("note", vec![1.0, 0.0]),
            ("query", vec![1.0, 0.0]),
        ])));
        index
            .add_memories(
                &scope.user_id,
                &scope.scope_id,
                &[scope.doc("m1", "note", "fragment", 7)],
            )
            .await
            .expect("add");

        // The ciphertext is what sits in KV; the id and the type stay readable,
        // so the id lists still work.
        let stored = payload(&kv_store, &scope.mem_key("m1"));
        assert_eq!(stored["mem"], json!("enc:eton"));
        assert_eq!(stored["id"], json!(mem_id("m1")));
        assert_eq!(stored["mem_type"], json!("fragment"));
        assert_eq!(ids_list(&kv_store, &scope.ids_key()), mem_id("m1"));

        // Every read path decodes it again.
        assert_eq!(
            index
                .get_by_id("u", "s", &mem_id("m1"))
                .await
                .expect("get")
                .expect("present")
                .text,
            "note"
        );
        assert_eq!(
            index
                .list_memories(list_request(&scope))
                .await
                .expect("list")[0]
                .text,
            "note"
        );
        let hits = index
            .search(search_request(&scope, "query", None, 10))
            .await
            .expect("search");
        assert_eq!(hits[0].0.text, "note");
    }

    #[test]
    fn the_id_lists_are_fixed_width_slots() {
        // `_parse_all_ids` / `_append_id` / `_remove_id` (`:99-116`).
        let first = mem_id("a");
        let second = mem_id("b");
        let raw = format!("{first}{second}");
        assert_eq!(
            SimpleMemoryIndex::parse_all_ids(&raw),
            vec![first.clone(), second.clone()]
        );
        // A trailing partial slot is dropped, as `len(raw) // 24` drops it —
        // which is why a short id never survives the round trip.
        assert_eq!(
            SimpleMemoryIndex::parse_all_ids(&format!("{raw}xyz")).len(),
            2
        );
        assert!(SimpleMemoryIndex::parse_all_ids("m1").is_empty());
        assert_eq!(
            SimpleMemoryIndex::append_id(&first, &second),
            format!("{first}{second}")
        );
        assert_eq!(SimpleMemoryIndex::remove_id(&raw, &first), second);
        // An untracked id leaves the list alone.
        assert_eq!(SimpleMemoryIndex::remove_id(&raw, &mem_id("absent")), raw);
        assert!(SimpleMemoryIndex::parse_all_ids("").is_empty());
    }

    #[tokio::test]
    async fn a_type_whose_id_list_emptied_is_no_longer_enumerated() {
        // Divergence 1, made concrete: the type set comes from KV, so a type
        // whose last memory was deleted leaves its (now empty) collection
        // behind — reachable by nothing, but not deleted either.
        let scope = Scope::new("u", "s");
        let vector: Arc<InMemoryVectorStore> = Arc::new(InMemoryVectorStore::new());
        let index = SimpleMemoryIndex::new(kv(), face(&vector));
        index.set_embedding_model(Arc::new(FixedEmbedding::new(&[("x", vec![1.0])])));
        index
            .add_memories(
                &scope.user_id,
                &scope.scope_id,
                &[scope.doc("m1", "x", "fragment", 1)],
            )
            .await
            .expect("add");

        index
            .delete_memories(&scope.user_id, &scope.scope_id, &[mem_id("m1")])
            .await
            .expect("delete");

        assert!(index.mem_types("u", "s").expect("types").is_empty());
        assert_eq!(vector.doc_count("uid_u_gid_s_mtype_fragment"), Some(0));
        assert!(vector
            .collection_exists("uid_u_gid_s_mtype_fragment")
            .await
            .expect("exists"));
    }
}
