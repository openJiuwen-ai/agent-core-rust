//! `UserMemStore` — the port of
//! `openjiuwen/core/memory/manage/mem_model/user_mem_store.py`.
//!
//! The KV half of the *old* memory architecture: every memory document is one
//! JSON blob under `UMD/{user_id}/{scope_id}/{mem_id}`, plus three per-scope
//! index strings that concatenate the ids of everything written — one per
//! `mem_type`, one for the user-profile topic, and one for the scope as a
//! whole. The index strings are the point: they are what lets
//! `get_all` / `get_in_range` / `get_by_topic` page a scope without a scan.
//!
//! Nothing in `memory/` still builds one — the ported engine's live path is
//! [`BaseMemoryIndex`](crate::store::index::BaseMemoryIndex) — but the
//! type is the compatibility counterpart of that index, and
//! `tests/unit_tests/core/foundation/store/test_simple_memory_index.py` writes
//! its fixtures through `UserMemStore` to check the new index can still read
//! them. The port keeps it for that role.
//!
//! # Layout (unchanged from upstream, `:174-181`)
//!
//! ```text
//! UMD/{user_id}/{scope_id}/{mem_id}          one memory document, JSON
//! UMD/{user_id}/{scope_id}/ids               every id in the scope
//! UMD/{user_id}/{scope_id}/{mem_type}/ids    the ids of one mem_type
//! UMD/{user_id}/{scope_id}/UPT/ids           the fragment-type ids
//! UMD/{user_id}/{scope_id}/UPT/{topic}/ids   the ids of one profile topic
//! ```
//!
//! The index values are not JSON lists: they are the 24-character ids
//! concatenated head to tail ([`UserMemStore::write_id`]), which is why every
//! reader below slices the string in [`BYTE_NUM_PER_ID`] pieces.
//!
//! # Divergences (documented)
//!
//! 1. **`kv_store` is required, so `MEMORY_STORE_INIT_FAILED` is unreachable.**
//!    Upstream raises it for `kv_store_instance is None` (`:26-31`); Rust
//!    cannot construct the type without an `Arc`, so the guard and its error
//!    code have no port counterpart — the same reasoning as
//!    [`VariableManager`](super::super::index::variable_manager::VariableManager)
//!    divergence 2.
//! 2. **The prefix registry is injected** (D6), not the module-level singleton
//!    `kv_prefix_registry` (`:33`): [`UserMemStore::new`] registers `UMD` with
//!    the caller's [`KvPrefixRegistry`]. `LEGACY_PREFIXES` is empty upstream
//!    (`:19`), so there is no legacy loop to mirror.
//! 3. **KV failures go through `kv_store_error`.** Python's `await kv_store…`
//!    raises the store's own exception; the port bridges [`StoreError`] into
//!    [`BaseError`] the way the other KV-backed modules do.
//! 4. **`data` is a `BTreeMap<String, Value>`.** Upstream's `Dict[str, Any]`
//!    becomes a JSON object the port serializes with `serde_json` (compact,
//!    where `json.dumps` puts a space after `:` and `,`). Only this store reads
//!    the blobs back, so the wire form is internal. A `mem_type` that is not a
//!    string is treated as absent, where upstream's f-string would key off its
//!    `str()` — the field is a wire string at every call site.
//! 5. **The id slicing is by character.** `len(data_list) // BYTE_NUM_PER_ID`
//!    counts Python characters, so the port counts `char`s rather than bytes —
//!    identical for the ASCII ids [`DataIdManager`](super::data_id_manager::DataIdManager)
//!    mints, and correct for anything else too.
//! 6. **`get_all`, `get_in_range` and `get_by_topic` answer `Option`**,
//!    mirroring upstream's three `| None` returns; `batch_get` answers a plain
//!    `Vec` because upstream never actually answers `None` there (`:122-124`
//!    returns `[]` for an empty result).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::errors::kv_store_error;
use crate::memory::long_term::common::kv_prefix_registry::KvPrefixRegistry;
use crate::store::kv::BaseKVStore;
use crate::store::kv::value::RedisValue;

/// `BYTE_NUM_PER_ID` (`:15`) — the width of one id in an index string (and,
/// per divergence 5, the character width).
pub const BYTE_NUM_PER_ID: usize = 24;
/// `IDS_STR` (`:16`).
pub const IDS_STR: &str = "ids";
/// `USER_PROFILE_TOPIC_STR` (`:17`).
pub const USER_PROFILE_TOPIC_STR: &str = "UPT";
/// `KEY_PREFIX_STR` (`:18`).
pub const KEY_PREFIX_STR: &str = "UMD";
/// `MEM_TYPE_FIELD_KEY` (`:20`) — the document key that selects the index a
/// write appends to.
pub const MEM_TYPE_FIELD_KEY: &str = "mem_type";
/// `SEPARATOR` (`:23`).
pub const SEPARATOR: &str = "/";
/// `FRAGMENT_MEMORY_TYPE` (`:21-22`) — the three types that also get a
/// user-profile-topic index.
pub const FRAGMENT_MEMORY_TYPE: [&str; 3] = ["user_profile", "semantic_memory", "episodic_memory"];

/// `MEMORY_STORE_INIT_FAILED`'s `store_type` (`:29`) — kept for the doc link
/// even though the error is unreachable (divergence 1).
pub const STORE_TYPE: &str = "user mem store";

/// A document that will not serialize or parse, as the store's own error.
///
/// Upstream's `json` exceptions (`:98`, `:197`, `:230`) are none of the calls'
/// handlers, so they escape the method; `MEMORY_STORE_VALIDATION_INVALID`
/// (158008) is the crate's store-content error.
fn json_error(error: serde_json::Error) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryStoreValidationInvalid)
        .with("store_type", Value::from(STORE_TYPE))
        .with("error_msg", Value::from(error.to_string()))
        .build(format!("{STORE_TYPE} document is not valid JSON: {error}"))
}

/// Python `UserMemStore` (`user_mem_store.py:14`).
pub struct UserMemStore {
    /// `self.kv_store` (`:32`).
    kv_store: Arc<dyn BaseKVStore>,
}

impl UserMemStore {
    /// `UserMemStore(kv_store_instance)` (`:25-35`) — registering `UMD` with
    /// the caller's registry rather than upstream's singleton (divergence 2).
    pub fn new(kv_store: Arc<dyn BaseKVStore>, registry: &KvPrefixRegistry) -> Self {
        if let Err(error) = registry.register_current(KEY_PREFIX_STR) {
            log::error!("[memory] Failed to register prefix {KEY_PREFIX_STR}: {error}");
        }
        Self { kv_store }
    }

    /// `write` (`:37-80`) — store one document and index its id.
    ///
    /// `false` for empty data or an id already present, both of which upstream
    /// logs and refuses (`:39-57`).
    pub async fn write(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
        data: &BTreeMap<String, Value>,
    ) -> Result<bool, BaseError> {
        if data.is_empty() {
            log::error!("[memory] Write failed, because data is empty");
            return Ok(false);
        }

        let user_mem_key = user_mem_key(user_id, scope_id, mem_id);
        if self.exists(&user_mem_key).await? {
            log::error!("[memory] Write failed, user memory already exists");
            return Ok(false);
        }

        // `await self.kv_store.set(user_mem_key, json.dumps(data))` (`:60`).
        self.set(
            &user_mem_key,
            &serde_json::to_string(data).map_err(json_error)?,
        )
        .await?;

        // `if MEM_TYPE_FIELD_KEY in data.keys()` (`:62-74`).
        if let Some(mem_type) = data.get(MEM_TYPE_FIELD_KEY).and_then(Value::as_str) {
            let ids_key = user_ids_key(user_id, scope_id, Some(mem_type));
            let ids_value = self.get_text(&ids_key).await?;
            self.set(&ids_key, &Self::write_id(&ids_value, mem_id))
                .await?;

            // `if data[MEM_TYPE_FIELD_KEY] in FRAGMENT_MEMORY_TYPE` (`:69-74`).
            if FRAGMENT_MEMORY_TYPE.contains(&mem_type) {
                let topic_key =
                    concatenation_key(&[user_id, scope_id, USER_PROFILE_TOPIC_STR, IDS_STR]);
                let topic_value = self.get_text(&topic_key).await?;
                self.set(&topic_key, &Self::write_id(&topic_value, mem_id))
                    .await?;
            }
        }

        // `user_ids_key` — the whole scope (`:76-79`).
        let ids_key = user_ids_key(user_id, scope_id, None);
        let ids_value = self.get_text(&ids_key).await?;
        self.set(&ids_key, &Self::write_id(&ids_value, mem_id))
            .await?;
        Ok(true)
    }

    /// `update` (`:82-102`) — merge `data` into the stored document.
    ///
    /// `false` when the id is not stored (`:85-93`).
    pub async fn update(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
        data: &BTreeMap<String, Value>,
    ) -> Result<bool, BaseError> {
        let user_mem_key = user_mem_key(user_id, scope_id, mem_id);
        if !self.exists(&user_mem_key).await? {
            log::error!("[memory] Update failed, user memory does not exists");
            return Ok(false);
        }

        let old_data = self.get_text(&user_mem_key).await?;
        if old_data.is_empty() {
            self.set(
                &user_mem_key,
                &serde_json::to_string(data).map_err(json_error)?,
            )
            .await?;
            return Ok(true);
        }

        // `dict_value = json.loads(old_data)` then `dict_value[k] = v`
        // (`:98-101`).
        let mut dict_value: Map<String, Value> =
            serde_json::from_str(&old_data).map_err(json_error)?;
        for (new_key, new_value) in data {
            dict_value.insert(new_key.clone(), new_value.clone());
        }
        self.set(
            &user_mem_key,
            &serde_json::to_string(&dict_value).map_err(json_error)?,
        )
        .await?;
        Ok(true)
    }

    /// `delete` (`:104-106`).
    pub async fn delete(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<(), BaseError> {
        self.inner_delete(user_id, scope_id, mem_id).await
    }

    /// `batch_delete` (`:108-111`) — one `inner_delete` per id, in order.
    pub async fn batch_delete(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_ids: &[String],
    ) -> Result<(), BaseError> {
        for mem_id in mem_ids {
            self.inner_delete(user_id, scope_id, mem_id).await?;
        }
        Ok(())
    }

    /// `get` (`:113-116`) — one document, `None` when it is not stored.
    pub async fn get(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<Option<Value>, BaseError> {
        let key = user_mem_key(user_id, scope_id, mem_id);
        self.get_from_key(&key).await
    }

    /// `batch_get` (`:118-124`) — the documents for the ids that exist.
    ///
    /// A missing key comes back as [`RedisValue::Null`] and is skipped, as
    /// upstream's `if key is not None` does.
    pub async fn batch_get(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_ids: &[String],
    ) -> Result<Vec<Value>, BaseError> {
        if mem_ids.is_empty() {
            return Ok(Vec::new());
        }
        let keys: Vec<String> = mem_ids
            .iter()
            .map(|mem_id| user_mem_key(user_id, scope_id, mem_id))
            .collect();
        let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        let values = self
            .kv_store
            .mget(&key_refs)
            .map_err(|err| kv_store_error(STORE_TYPE, err))?;

        let mut documents = Vec::new();
        for value in values.iter().filter(|value| !value.is_null()) {
            let Some(text) = value.as_str() else {
                continue;
            };
            documents.push(serde_json::from_str(text).map_err(json_error)?);
        }
        Ok(documents)
    }

    /// `get_all` (`:126-136`) — every document in the scope, or of one
    /// `mem_type`, in write order.
    pub async fn get_all(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_type: Option<&str>,
    ) -> Result<Option<Vec<Value>>, BaseError> {
        // `if not await exists(user_ids_key): return None` (`:129-133`).
        let Some(ids_value) = self.index_value(user_id, scope_id, mem_type).await? else {
            return Ok(None);
        };
        let mem_ids = self.all_ids(&ids_value);
        Ok(Some(self.batch_get(user_id, scope_id, &mem_ids).await?))
    }

    /// `get_by_topic` (`:138-149`) — the documents indexed under one
    /// user-profile topic.
    pub async fn get_by_topic(
        &self,
        user_id: &str,
        scope_id: &str,
        topic: &str,
    ) -> Result<Option<Vec<Value>>, BaseError> {
        let key = concatenation_key(&[user_id, scope_id, USER_PROFILE_TOPIC_STR, topic, IDS_STR]);
        if !self.exists(&key).await? {
            return Ok(None);
        }
        let ids_value = self.get_text(&key).await?;
        if ids_value.is_empty() {
            return Ok(None);
        }

        // `all_ids = self.__get_all_ids(...)` (`:147-149`).
        let mem_ids = self.all_ids(&ids_value);
        Ok(Some(self.batch_get(user_id, scope_id, &mem_ids).await?))
    }

    /// `get_in_range` (`:151-166`) — the `[start_idx, end_idx)` slice of the
    /// scope's index.
    pub async fn get_in_range(
        &self,
        user_id: &str,
        scope_id: &str,
        start_idx: i64,
        end_idx: i64,
        mem_type: Option<&str>,
    ) -> Result<Option<Vec<Value>>, BaseError> {
        let Some(ids_value) = self.index_value(user_id, scope_id, mem_type).await? else {
            return Ok(None);
        };
        let mem_ids = self.ids_in_range(&ids_value, start_idx, end_idx);
        Ok(Some(self.batch_get(user_id, scope_id, &mem_ids).await?))
    }

    // ---- the key/value helpers ----

    /// `__get_user_ids_key` (`:168-172`) — the index key for a scope, or for
    /// one `mem_type` inside it.
    fn get_user_ids_key(&self, user_id: &str, scope_id: &str, mem_type: Option<&str>) -> String {
        user_ids_key(user_id, scope_id, mem_type)
    }

    /// The `if not exists → None; if not value → None` pair `get_all` and
    /// `get_in_range` share (`:129-134`, `:160-164`).
    async fn index_value(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_type: Option<&str>,
    ) -> Result<Option<String>, BaseError> {
        let key = self.get_user_ids_key(user_id, scope_id, mem_type);
        if !self.exists(&key).await? {
            return Ok(None);
        }
        let value = self.get_text(&key).await?;
        if value.is_empty() {
            return Ok(None);
        }
        Ok(Some(value))
    }

    /// `__inner_delete` (`:183-215`) — drop the document and unindex it.
    async fn inner_delete(
        &self,
        user_id: &str,
        scope_id: &str,
        mem_id: &str,
    ) -> Result<(), BaseError> {
        let user_mem_key = user_mem_key(user_id, scope_id, mem_id);
        if !self.exists(&user_mem_key).await? {
            log::warn!("[memory] Delete failed, user memory does not exists");
            return Ok(());
        }

        let data = self.get_text(&user_mem_key).await?;
        if !data.is_empty() {
            // `dict_value = json.loads(data)` (`:197`).
            let dict_value: Map<String, Value> = serde_json::from_str(&data).map_err(json_error)?;
            if let Some(mem_type) = dict_value.get(MEM_TYPE_FIELD_KEY).and_then(Value::as_str) {
                let ids_key = user_ids_key(user_id, scope_id, Some(mem_type));
                self.delete_mem_id(&ids_key, mem_id).await?;

                if FRAGMENT_MEMORY_TYPE.contains(&mem_type) {
                    let topic_key =
                        concatenation_key(&[user_id, scope_id, USER_PROFILE_TOPIC_STR, IDS_STR]);
                    self.delete_mem_id(&topic_key, mem_id).await?;
                }
            }
        }

        // The scope index, then the document itself (`:210-215`).
        let ids_key = user_ids_key(user_id, scope_id, None);
        self.delete_mem_id(&ids_key, mem_id).await?;
        self.kv_store
            .delete(&user_mem_key)
            .map_err(|err| kv_store_error(STORE_TYPE, err))
    }

    /// `__delete_mem_id` (`:217-224`) — remove one id from an index string,
    /// deleting the key when the string empties.
    async fn delete_mem_id(&self, ids_key: &str, mem_id: &str) -> Result<(), BaseError> {
        if !self.exists(ids_key).await? {
            return Ok(());
        }
        let ids_value = self.get_text(ids_key).await?;
        let new_ids_value = self.delete_id_by_value(&ids_value, mem_id);
        if new_ids_value.is_empty() {
            self.kv_store
                .delete(ids_key)
                .map_err(|err| kv_store_error(STORE_TYPE, err))
        } else {
            self.set(ids_key, &new_ids_value).await
        }
    }

    /// `__get` (`:226-230`) — the stored value as JSON, `None` when absent.
    async fn get_from_key(&self, mem_key: &str) -> Result<Option<Value>, BaseError> {
        let text = self.get_text(mem_key).await?;
        if text.is_empty() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_str(&text).map_err(json_error)?))
    }

    /// `await kv_store.exists(key)`, with the store's error bridged.
    async fn exists(&self, key: &str) -> Result<bool, BaseError> {
        self.kv_store
            .is_exists(key)
            .map_err(|err| kv_store_error(STORE_TYPE, err))
    }

    /// `await kv_store.get(key) or ""` — a missing key and an empty value both
    /// answer `""`.
    async fn get_text(&self, key: &str) -> Result<String, BaseError> {
        let value = self
            .kv_store
            .get(key)
            .map_err(|err| kv_store_error(STORE_TYPE, err))?;
        Ok(value.as_str().unwrap_or_default().to_string())
    }

    /// `await kv_store.set(key, value)`, with the store's error bridged.
    async fn set(&self, key: &str, value: &str) -> Result<(), BaseError> {
        self.kv_store
            .set(key, &RedisValue::from_string(value))
            .map_err(|err| kv_store_error(STORE_TYPE, err))
    }

    // ---- the id-string helpers (`:232-260`) ----

    /// `__write_id` (`:232-235`) — append an id to an index string.
    pub fn write_id(data_list: &str, mem_id: &str) -> String {
        format!("{data_list}{mem_id}")
    }

    /// `__delete_id_by_value` (`:237-244`) — remove the first chunk equal to
    /// `id_str`.
    pub fn delete_id_by_value(&self, data_list: &str, id_str: &str) -> String {
        let chunks: Vec<char> = data_list.chars().collect();
        let total = chunks.len() / BYTE_NUM_PER_ID;
        for index in 0..total {
            let start = index * BYTE_NUM_PER_ID;
            let chunk: String = chunks[start..start + BYTE_NUM_PER_ID].iter().collect();
            // `if chunk == id_str` — a comparison in characters, so a longer
            // `id_str` cannot match a chunk and the slice never overflows.
            if chunk == id_str {
                let mut remainder = chunks[..start].to_vec();
                remainder.extend_from_slice(&chunks[start + BYTE_NUM_PER_ID..]);
                return remainder.into_iter().collect();
            }
        }
        data_list.to_string()
    }

    /// `__get_all_ids` (`:246-249`) — the index string's ids, in order.
    pub fn all_ids(&self, data_list: &str) -> Vec<String> {
        let chunks: Vec<char> = data_list.chars().collect();
        let total = chunks.len() / BYTE_NUM_PER_ID;
        (0..total)
            .map(|index| {
                let start = index * BYTE_NUM_PER_ID;
                chunks[start..start + BYTE_NUM_PER_ID].iter().collect()
            })
            .collect()
    }

    /// `__get_ids_in_range` (`:251-260`) — the clamped `[start_idx, end_idx)`
    /// slice of the index string's ids.
    pub fn ids_in_range(&self, data_list: &str, start_idx: i64, end_idx: i64) -> Vec<String> {
        let chunks: Vec<char> = data_list.chars().collect();
        let total = chunks.len() / BYTE_NUM_PER_ID;

        // `start_idx = max(start_idx, 0); end_idx = min(end_idx, total)`
        // (`:253-254`).
        let start_idx = start_idx.max(0) as usize;
        let end_idx = (end_idx.max(0) as usize).min(total);
        if start_idx >= end_idx {
            return Vec::new();
        }

        (start_idx..end_idx)
            .map(|index| {
                let start = index * BYTE_NUM_PER_ID;
                chunks[start..start + BYTE_NUM_PER_ID].iter().collect()
            })
            .collect()
    }
}

/// `__get_user_ids_key` (`:168-172`) — `UMD/{user}/{scope}/ids`, or
/// `UMD/{user}/{scope}/{mem_type}/ids`.
fn user_ids_key(user_id: &str, scope_id: &str, mem_type: Option<&str>) -> String {
    match mem_type {
        None => concatenation_key(&[user_id, scope_id, IDS_STR]),
        Some(mem_type) => concatenation_key(&[user_id, scope_id, mem_type, IDS_STR]),
    }
}

/// `__get_user_mem_key` (`:174-175`).
fn user_mem_key(user_id: &str, scope_id: &str, mem_id: &str) -> String {
    concatenation_key(&[user_id, scope_id, mem_id])
}

/// `__get_concatenation_key` (`:177-181`) — `UMD` then each field, `/`-joined.
fn concatenation_key(fields: &[&str]) -> String {
    let mut key_str = KEY_PREFIX_STR.to_string();
    for field in fields {
        key_str.push_str(&format!("{SEPARATOR}{field}"));
    }
    key_str
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use super::*;
    use crate::store::kv::SqliteKVStore;
    use serde_json::json;

    /// `_make_id` in `test_simple_memory_index.py:47-49` — a 24-character id.
    fn make_id(n: u64) -> String {
        format!("{n:024}")
    }

    fn store() -> UserMemStore {
        let kv_store: Arc<dyn BaseKVStore> =
            Arc::new(SqliteKVStore::new(":memory:").expect("in-memory sqlite"));
        UserMemStore::new(kv_store, &KvPrefixRegistry::new())
    }

    /// The document `test_simple_memory_index.py:207-217` writes.
    fn document(mem_id: &str, mem_type: &str) -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("id".to_string(), json!(mem_id)),
            ("user_id".to_string(), json!("test_user")),
            ("scope_id".to_string(), json!("test_scope")),
            ("mem".to_string(), json!("Alice likes Python")),
            ("source_id".to_string(), json!("")),
            ("mem_type".to_string(), json!(mem_type)),
            ("timestamp".to_string(), json!("2026-10-05 12:00:00")),
        ])
    }

    async fn write(store: &UserMemStore, mem_id: &str, mem_type: &str) -> bool {
        store
            .write(
                "test_user",
                "test_scope",
                mem_id,
                &document(mem_id, mem_type),
            )
            .await
            .expect("write")
    }

    #[test]
    fn the_keys_are_umd_prefixed_and_slash_joined() {
        // `:174-181`.
        assert_eq!(user_mem_key("u1", "s1", "abc"), "UMD/u1/s1/abc".to_string());
        assert_eq!(user_ids_key("u1", "s1", None), "UMD/u1/s1/ids");
        assert_eq!(
            user_ids_key("u1", "s1", Some("summary")),
            "UMD/u1/s1/summary/ids"
        );
    }

    #[tokio::test]
    async fn write_then_get_round_trips_the_document() {
        // `test_simple_memory_index.py:203-217`.
        let store = store();
        assert!(write(&store, &make_id(1), "semantic_memory").await);

        let document = store
            .get("test_user", "test_scope", &make_id(1))
            .await
            .expect("get")
            .expect("some");
        assert_eq!(document["mem"], json!("Alice likes Python"));
        assert_eq!(document["mem_type"], json!("semantic_memory"));

        // An unknown id has no document.
        assert_eq!(
            store
                .get("test_user", "test_scope", &make_id(99))
                .await
                .expect("get"),
            None
        );
    }

    #[tokio::test]
    async fn write_indexes_the_id_three_ways() {
        // `:61-79` — the mem_type index, the UPT index (fragment types only)
        // and the scope index.
        let store = store();
        write(&store, &make_id(1), "semantic_memory").await;
        write(&store, &make_id(2), "user_profile").await;
        write(&store, &make_id(3), "summary").await;

        // Every id lands in the scope index.
        let scope = store
            .get_all("test_user", "test_scope", None)
            .await
            .expect("get_all")
            .expect("some");
        assert_eq!(scope.len(), 3);

        // Only the semantic_memory id is in its own index.
        let semantic = store
            .get_all("test_user", "test_scope", Some("semantic_memory"))
            .await
            .expect("get_all")
            .expect("some");
        assert_eq!(semantic.len(), 1);
        assert_eq!(semantic[0]["id"], json!(make_id(1)));

        // The UPT index takes the two fragment types, not the summary.
        let topic = store
            .get_by_topic("test_user", "test_scope", "profile")
            .await
            .expect("get_by_topic");
        // No `UPT/{topic}/ids` key was ever written, so the topic read is None
        // (`:142-143`) — the fragment ids went to the plain `UPT/ids` key.
        assert_eq!(topic, None);

        let upt = store
            .get_text(&concatenation_key(&[
                "test_user",
                "test_scope",
                USER_PROFILE_TOPIC_STR,
                IDS_STR,
            ]))
            .await
            .expect("upt");
        assert_eq!(upt, format!("{}{}", make_id(1), make_id(2)));
    }

    #[tokio::test]
    async fn write_refuses_empty_data_and_a_taken_id() {
        // `:39-47` and `:49-57`.
        let store = store();
        assert!(
            !store
                .write("test_user", "test_scope", &make_id(1), &BTreeMap::new())
                .await
                .expect("empty")
        );

        assert!(write(&store, &make_id(1), "summary").await);
        assert!(
            !write(&store, &make_id(1), "summary").await,
            "already there"
        );
    }

    #[tokio::test]
    async fn write_without_a_mem_type_skips_the_type_index() {
        // `:62` — `if MEM_TYPE_FIELD_KEY in data.keys()`.
        let store = store();
        let mut data = document(&make_id(1), "summary");
        data.remove(MEM_TYPE_FIELD_KEY);
        assert!(
            store
                .write("test_user", "test_scope", &make_id(1), &data)
                .await
                .expect("write")
        );

        // The scope index still has it; the summary index does not exist.
        assert_eq!(
            store
                .get_all("test_user", "test_scope", None)
                .await
                .expect("get_all")
                .expect("some")
                .len(),
            1
        );
        assert_eq!(
            store
                .get_all("test_user", "test_scope", Some("summary"))
                .await
                .expect("get_all"),
            None
        );
    }

    #[tokio::test]
    async fn update_merges_the_new_keys_over_the_old() {
        // `:82-102`.
        let store = store();
        write(&store, &make_id(1), "summary").await;

        let mut patch = BTreeMap::new();
        patch.insert("mem".to_string(), json!("Alice likes Rust"));
        assert!(
            store
                .update("test_user", "test_scope", &make_id(1), &patch)
                .await
                .expect("update")
        );

        let document = store
            .get("test_user", "test_scope", &make_id(1))
            .await
            .expect("get")
            .expect("some");
        assert_eq!(document["mem"], json!("Alice likes Rust"));
        assert_eq!(
            document["mem_type"],
            json!("summary"),
            "the untouched keys survive"
        );

        // An update of an id that was never written answers false (`:85-93`).
        assert!(
            !store
                .update("test_user", "test_scope", &make_id(9), &patch)
                .await
                .expect("update")
        );
    }

    #[tokio::test]
    async fn delete_unindexes_the_id_everywhere() {
        // `:183-224`.
        let store = store();
        write(&store, &make_id(1), "semantic_memory").await;
        write(&store, &make_id(2), "semantic_memory").await;

        store
            .delete("test_user", "test_scope", &make_id(1))
            .await
            .expect("delete");

        assert_eq!(
            store
                .get("test_user", "test_scope", &make_id(1))
                .await
                .expect("get"),
            None
        );

        // Both the type index and the UPT index lost it...
        let semantic = store
            .get_all("test_user", "test_scope", Some("semantic_memory"))
            .await
            .expect("get_all")
            .expect("some");
        assert_eq!(semantic.len(), 1);
        assert_eq!(semantic[0]["id"], json!(make_id(2)));

        // ... and the scope index still holds the survivor.
        assert_eq!(
            store
                .get_all("test_user", "test_scope", None)
                .await
                .expect("get_all")
                .expect("some")
                .len(),
            1
        );

        // Deleting the last id leaves the scope index empty, so its key goes
        // away (`:221-224`) and the read answers None.
        store
            .delete("test_user", "test_scope", &make_id(2))
            .await
            .expect("delete");
        assert_eq!(
            store
                .get_all("test_user", "test_scope", None)
                .await
                .expect("get_all"),
            None
        );

        // Deleting an id that is not stored is a no-op (`:185-193`).
        store
            .delete("test_user", "test_scope", &make_id(3))
            .await
            .expect("delete again");
    }

    #[tokio::test]
    async fn batch_delete_removes_every_id() {
        // `:108-111`.
        let store = store();
        write(&store, &make_id(1), "summary").await;
        write(&store, &make_id(2), "summary").await;

        store
            .batch_delete("test_user", "test_scope", &[make_id(1), make_id(2)])
            .await
            .expect("batch_delete");

        assert_eq!(
            store
                .get_all("test_user", "test_scope", None)
                .await
                .expect("get_all"),
            None
        );
    }

    #[tokio::test]
    async fn batch_get_skips_ids_that_are_not_stored() {
        // `:118-124` — `if key is not None`.
        let store = store();
        write(&store, &make_id(1), "summary").await;
        write(&store, &make_id(3), "summary").await;

        let documents = store
            .batch_get(
                "test_user",
                "test_scope",
                &[make_id(1), make_id(2), make_id(3)],
            )
            .await
            .expect("batch_get");
        assert_eq!(documents.len(), 2, "the missing middle id is skipped");

        // An empty id list answers an empty list, not None (`:122-123`).
        assert!(
            store
                .batch_get("test_user", "test_scope", &[])
                .await
                .expect("batch_get")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn get_in_range_slices_the_scope_index() {
        // `:151-166` + `:251-260`.
        let store = store();
        for index in 1..=4 {
            write(&store, &make_id(index), "summary").await;
        }

        let page = store
            .get_in_range("test_user", "test_scope", 1, 3, None)
            .await
            .expect("get_in_range")
            .expect("some");
        let ids: Vec<Value> = page.iter().map(|document| document["id"].clone()).collect();
        assert_eq!(ids, vec![json!(make_id(2)), json!(make_id(3))]);

        // The bounds clamp (`:253-254`) and an empty range answers `[]`.
        assert_eq!(
            store
                .get_in_range("test_user", "test_scope", -5, 100, None)
                .await
                .expect("get_in_range")
                .expect("some")
                .len(),
            4
        );
        assert!(
            store
                .get_in_range("test_user", "test_scope", 3, 3, None)
                .await
                .expect("get_in_range")
                .expect("some")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn the_id_string_helpers_match_upstreams_slicing() {
        // `:232-260`, including the case upstream's `str` slicing allows:
        // trailing characters shorter than one id are ignored.
        let store = store();
        let two = format!("{}{}", make_id(1), make_id(2));
        assert_eq!(
            UserMemStore::write_id(&two, &make_id(3)),
            format!("{two}{}", make_id(3))
        );
        assert_eq!(store.all_ids(&two), vec![make_id(1), make_id(2)]);
        assert_eq!(
            store.all_ids(&format!("{two}x")),
            vec![make_id(1), make_id(2)]
        );
        assert_eq!(store.delete_id_by_value(&two, &make_id(1)), make_id(2));
        assert_eq!(
            store.delete_id_by_value(&two, "not-an-indexed-id"),
            two,
            "an id that is not in the string leaves it alone"
        );
        assert!(store.delete_id_by_value(&two, &make_id(2)).len() == BYTE_NUM_PER_ID);
    }

    #[tokio::test]
    async fn the_store_registers_its_prefix() {
        // Divergence 2 — upstream registers at import (`:33`).
        let registry = KvPrefixRegistry::new();
        let kv_store: Arc<dyn BaseKVStore> =
            Arc::new(SqliteKVStore::new(":memory:").expect("in-memory sqlite"));
        let _store = UserMemStore::new(kv_store, &registry);
        assert!(registry.get_all_prefixes().contains(KEY_PREFIX_STR));
    }
}
