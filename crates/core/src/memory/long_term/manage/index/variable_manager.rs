//! `VariableManager` — the port of
//! `openjiuwen/core/memory/manage/index/variable_manager.py`.
//!
//! Variables do not go through the memory index: they are plain key/value pairs
//! in the KV store, under the `user_var/…` and `session_var/…` prefixes this
//! manager registers with the [`KvPrefixRegistry`] at construction. The value
//! is encrypted with the engine's `crypto_key` through [`AesStorageCodec`], the
//! codec the index also holds for document text.
//!
//! # Divergences (documented)
//!
//! 1. **The trait is [`MemoryManager`]** (base divergence 1); `mem_type`
//!    answers the `"variable"` wire string ([`VARIABLE_MEM_TYPE`]).
//! 2. **`kv_store` is required.** `Arc<dyn BaseKVStore>`, so upstream's
//!    `if self.kv_store is None` guards (`:53-61`, `:94-101`, `:129-136`,
//!    `:87-94`) have no port counterpart — the same reasoning as base
//!    divergence 3, and upstream's own engine never builds the manager without
//!    one.
//! 3. **The prefix registry is injected**, not the module-level singleton
//!    `kv_prefix_registry` (`:6`, D6): [`new`](VariableManager::new) registers
//!    the two prefixes with the caller's [`KvPrefixRegistry`]. A registration
//!    failure is logged and ignored — the two prefixes are non-empty literals,
//!    so the registry's only guard (empty/whitespace, its divergence 3) cannot
//!    fire.
//! 4. **`crypto_key` is not kept.** Upstream stores the bytes and builds
//!    `self._codec` from them (`:25-27`); the port keeps the codec, which is
//!    the only thing that reads the key.
//! 5. **`LEGACY_PREFIXES` is dropped.** It is empty upstream (`:22`) and its
//!    registration loop (`:32-33`) therefore has no effect; the port has no
//!    loop.
//! 6. **`_make_variable_pairs` returns `Result`.** The shared [`StorageCodec`]
//!    trait is fallible — the shipped [`AesStorageCodec`] merely happens never
//!    to err (its divergence 2) — and Rust has no exceptions, so the `?` goes
//!    here. The value half is `Option<String>` because the `for_deletion` form
//!    really does answer `None` (upstream's `None if for_deletion else …`,
//!    `:186`).
//! 7. **`query_variable` answers `BTreeMap<String, Option<String>>`.** The
//!    decoded value is `str` or `None` upstream (a missing key decodes its
//!    `None`), so the port's value type is optional. `_check_user_and_scope_id`
//!    only logs (`:195-215`) and is kept as a private method.
//! 8. **`info`/`debug` tracing is dropped.** The four "Not implemented method
//!    …" notices are kept, at upstream's own levels: `warning` for `update` /
//!    `get` / `search` (`:69`, `:145`, `:152`) and `error` for `delete`
//!    (`:112`).

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use super::base_memory_manager::{
    AddMemoriesRequest, ManagerSearchRequest, MemoryManager, validate_required_params,
};
use crate::common::exception::{BaseError, StatusCode};
use crate::memory::errors::kv_store_error;
use crate::memory::long_term::codec::aes_storage_codec::AesStorageCodec;
use crate::memory::long_term::common::kv_prefix_registry::KvPrefixRegistry;
use crate::memory::long_term::manage::mem_model::memory_unit::BaseMemoryUnit;
use crate::store::index::StorageCodec;
use crate::store::kv::BaseKVStore;
use crate::store::kv::value::RedisValue;

/// `MemoryType.VARIABLE.value` (`variable_manager.py:25`) — the wire string for
/// this manager's type.
pub const VARIABLE_MEM_TYPE: &str = "variable";
/// `SEPARATOR = "/"` (`:17`).
pub const SEPARATOR: &str = "/";
/// `USER_VAR_PREFIX = "user_var"` (`:18`).
pub const USER_VAR_PREFIX: &str = "user_var";
/// `SESSION_VAR_PREFIX = "session_var"` (`:19`).
pub const SESSION_VAR_PREFIX: &str = "session_var";

/// Python `VariableManager` (`variable_manager.py:15`).
pub struct VariableManager {
    /// `self.kv_store` (`:24`).
    kv_store: Arc<dyn BaseKVStore>,
    /// `self._codec = AesStorageCodec(crypto_key)` (`:27`).
    codec: AesStorageCodec,
}

impl VariableManager {
    /// `VariableManager(kv_store, crypto_key)` (`:23-33`) — registering the two
    /// prefixes with the caller's registry rather than upstream's singleton
    /// (divergence 3).
    pub fn new(
        kv_store: Arc<dyn BaseKVStore>,
        crypto_key: Vec<u8>,
        registry: &KvPrefixRegistry,
    ) -> Self {
        for prefix in [USER_VAR_PREFIX, SESSION_VAR_PREFIX] {
            if let Err(error) = registry.register_current(prefix) {
                log::error!("[memory] Failed to register variable prefix {prefix}: {error}");
            }
        }
        Self {
            kv_store,
            codec: AesStorageCodec::new(crypto_key),
        }
    }

    /// `update_user_variable` (`:85-98`) — overwrite a variable that exists.
    ///
    /// A variable that is not stored is left alone, as upstream's
    /// `_check_exist` guard does (`:92-93`).
    pub async fn update_user_variable(
        &self,
        user_id: &str,
        scope_id: &str,
        var_name: &str,
        var_mem: &str,
    ) -> Result<(), BaseError> {
        let existing = self
            .query_variable(user_id, scope_id, Some(var_name), None)
            .await?;
        if !Self::check_exist(&existing, var_name) {
            return Ok(());
        }
        let (key, value) = self.make_variable_pairs(
            user_id,
            false,
            scope_id,
            Some(var_name),
            None,
            Some(var_mem),
            None,
        )?;
        self.set(&key, value.as_deref()).await
    }

    /// `delete_user_variable` (`:129-136`) — delete one key.
    pub async fn delete_user_variable(
        &self,
        user_id: &str,
        scope_id: &str,
        var_name: &str,
    ) -> Result<(), BaseError> {
        let (key, _) =
            self.make_variable_pairs(user_id, false, scope_id, Some(var_name), None, None, None)?;
        self.kv_store
            .delete(&key)
            .map_err(|err| kv_store_error("variable", err))
    }

    /// `query_variable` (`:138-160`) — the variables under one scope, or the
    /// one named variable (optionally session-scoped).
    ///
    /// A blank `name` takes the prefix branch (`:144`), so a whitespace-only
    /// name answers every user variable rather than one.
    pub async fn query_variable(
        &self,
        user_id: &str,
        scope_id: &str,
        name: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<BTreeMap<String, Option<String>>, BaseError> {
        self.check_user_and_scope_id(user_id, scope_id, "Search");

        let name = name.filter(|name| !name.trim().is_empty());
        let Some(name) = name else {
            // `prefix_str = f"{USER_VAR_PREFIX}/…/{scope_id}/"` (`:145-147`).
            let prefix =
                format!("{USER_VAR_PREFIX}{SEPARATOR}{user_id}{SEPARATOR}{scope_id}{SEPARATOR}");
            let kv_ret = self
                .kv_store
                .get_by_prefix(&prefix)
                .map_err(|err| kv_store_error("variable", err))?;

            let mut result = BTreeMap::new();
            for (key, value) in kv_ret {
                // `result[k.split("/")[-1]] = self._codec.decode(v)` (`:149-151`).
                let key_name = key.rsplit(SEPARATOR).next().unwrap_or_default().to_string();
                result.insert(key_name, self.decode(&value)?);
            }
            return Ok(result);
        };

        // `:152-158` — the session key carries the session id, the user key
        // does not.
        let key = match session_id {
            Some(session_id) => format!(
                "{SESSION_VAR_PREFIX}{SEPARATOR}{user_id}{SEPARATOR}{scope_id}{SEPARATOR}\
                 {session_id}{SEPARATOR}{name}"
            ),
            None => format!(
                "{USER_VAR_PREFIX}{SEPARATOR}{user_id}{SEPARATOR}{scope_id}{SEPARATOR}{name}"
            ),
        };
        let raw = self
            .kv_store
            .get(&key)
            .map_err(|err| kv_store_error("variable", err))?;
        Ok(BTreeMap::from([(name.to_string(), self.decode(&raw)?)]))
    }

    /// `_make_variable_pairs` (`:162-193`) — the KV key and the value to write,
    /// `None` when `for_deletion` (divergence 6).
    ///
    /// The two named arguments upstream's three call sites never use —
    /// `session_var_value` and the session-key form — are part of the contract,
    /// so the port keeps them.
    #[allow(clippy::too_many_arguments)]
    pub fn make_variable_pairs(
        &self,
        usr_id: &str,
        for_deletion: bool,
        scope_id: &str,
        var_name: Option<&str>,
        session_id: Option<&str>,
        user_var_value: Option<&str>,
        session_var_value: Option<&str>,
    ) -> Result<(String, Option<String>), BaseError> {
        // `self._codec.encode(user_var_value)` (`:175-176`); `encode(None)` is
        // `None` upstream, so the port encodes through the option.
        let user_var_value = user_var_value
            .map(|text| self.codec.encode(text))
            .transpose()?;
        let session_var_value = session_var_value
            .map(|text| self.codec.encode(text))
            .transpose()?;

        let Some(var_name) = var_name else {
            // `if var_name is not None:` (`:177`) — nothing to build otherwise.
            return Ok((String::new(), None));
        };

        let (key, value) = match session_id {
            // `1) user_var` (`:179-186`).
            None => (
                format!(
                    "{USER_VAR_PREFIX}{SEPARATOR}{usr_id}{SEPARATOR}{scope_id}{SEPARATOR}{var_name}"
                ),
                user_var_value,
            ),
            // `2) session_var` (`:187-193`).
            Some(session_id) => (
                format!(
                    "{SESSION_VAR_PREFIX}{SEPARATOR}{usr_id}{SEPARATOR}{scope_id}{SEPARATOR}\
                     {session_id}{SEPARATOR}{var_name}"
                ),
                session_var_value,
            ),
        };
        Ok((key, if for_deletion { None } else { value }))
    }

    /// `_check_exist` (`:217-229`) — a stored, non-empty variable.
    pub fn check_exist(variables: &BTreeMap<String, Option<String>>, variable_name: &str) -> bool {
        match variables.get(variable_name) {
            Some(Some(value)) => !value.is_empty(),
            _ => false,
        }
    }

    /// `_check_user_and_scope_id` (`:195-215`) — upstream logs both failures and
    /// still proceeds, so the port does too (divergence 7).
    fn check_user_and_scope_id(&self, user_id: &str, scope_id: &str, context: &str) {
        if user_id.trim().is_empty() {
            log::error!(
                "[memory] Check user and scope id operation failed, user ID is empty (context={context})"
            );
        }
        if scope_id.trim().is_empty() {
            log::error!(
                "[memory] Check user and scope id operation failed, scope ID is empty (context={context})"
            );
        }
    }

    /// `await self.kv_store.set(key, value)` with the store's error bridged
    /// (`errors::kv_store_error`).
    async fn set(&self, key: &str, value: Option<&str>) -> Result<(), BaseError> {
        let Some(value) = value else {
            return Ok(());
        };
        self.kv_store
            .set(key, &RedisValue::from_string(value))
            .map_err(|err| kv_store_error("variable", err))
    }

    /// `self._codec.decode(v)` over a KV value — `None` for a value that is not
    /// text, which is what upstream's `decode(None)` answers (divergence 7).
    fn decode(&self, value: &RedisValue) -> Result<Option<String>, BaseError> {
        match value.as_str() {
            Some(text) => Ok(Some(self.codec.decode(text)?)),
            None => Ok(None),
        }
    }
}

#[async_trait]
impl MemoryManager for VariableManager {
    fn mem_type(&self) -> &str {
        VARIABLE_MEM_TYPE
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    /// `add_memories` (`:35-67`) — the KV writes, then the caller's own bucket.
    async fn add_memories(
        &self,
        request: AddMemoriesRequest<'_>,
    ) -> Result<Vec<BaseMemoryUnit>, BaseError> {
        for (mem_type, memory) in request.memories {
            if mem_type != VARIABLE_MEM_TYPE {
                continue;
            }
            for unit in memory {
                // `if not isinstance(unit, VariableUnit): warning; continue`
                // (`:41-49`).
                let Some(unit) = unit.as_variable() else {
                    log::warn!("[memory] mem_unit is not a VariableUnit");
                    continue;
                };
                let (key, value) = self.make_variable_pairs(
                    request.user_id,
                    false,
                    request.scope_id,
                    Some(&unit.variable_name),
                    None,
                    Some(&unit.variable_mem),
                    None,
                )?;
                self.set(&key, value.as_deref()).await?;
            }
        }
        // `return memories.get(self.mem_type, [])` (`:66`).
        Ok(request
            .memories
            .get(VARIABLE_MEM_TYPE)
            .cloned()
            .unwrap_or_default())
    }

    /// `update` (`:69-80`) — "Not implemented method update" (`:70`).
    async fn update(
        &self,
        _user_id: &str,
        _scope_id: &str,
        _mem_id: &str,
        _new_memory: &str,
    ) -> Result<Option<bool>, BaseError> {
        log::warn!("[memory] Not implemented method update");
        Ok(None)
    }

    /// `delete` (`:100-111`) — "Not implemented method delete", at `error`
    /// (`:101`).
    async fn delete(
        &self,
        _user_id: &str,
        _scope_id: &str,
        _mem_id: &str,
    ) -> Result<Option<bool>, BaseError> {
        log::error!("[memory] Not implemented method delete");
        Ok(None)
    }

    /// `delete_by_user_id` (`:113-127`) — both prefixes of the scope.
    async fn delete_by_user_id(
        &self,
        user_id: &str,
        scope_id: &str,
    ) -> Result<Option<bool>, BaseError> {
        for prefix in [USER_VAR_PREFIX, SESSION_VAR_PREFIX] {
            let prefix = format!("{prefix}{SEPARATOR}{user_id}{SEPARATOR}{scope_id}{SEPARATOR}");
            self.kv_store
                .delete_by_prefix(&prefix, None)
                .map_err(|err| kv_store_error("variable", err))?;
        }
        Ok(None)
    }

    /// `get` (`:138-146`) — "Not implemented method get" (`:140`).
    async fn get(
        &self,
        _user_id: &str,
        _scope_id: &str,
        _mem_id: &str,
    ) -> Result<Option<Value>, BaseError> {
        log::warn!("[memory] Not implemented method get");
        Ok(None)
    }

    /// `search` (`:148-158`) — "Not implemented method search" (`:150`).
    async fn search(
        &self,
        _request: ManagerSearchRequest<'_>,
    ) -> Result<Option<Vec<Value>>, BaseError> {
        log::warn!("[memory] Not implemented method search");
        Ok(None)
    }
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use super::*;
    use crate::memory::long_term::manage::mem_model::memory_unit::{
        FragmentMemoryUnit, MemoryType, VariableUnit,
    };
    use crate::store::kv::sqlite::SqliteKVStore;

    fn kv_store() -> Arc<dyn BaseKVStore> {
        Arc::new(SqliteKVStore::new(":memory:").expect("in-memory sqlite"))
    }

    fn manager(key: Vec<u8>) -> VariableManager {
        VariableManager::new(kv_store(), key, &KvPrefixRegistry::new())
    }

    fn unit(name: &str, value: &str) -> BaseMemoryUnit {
        BaseMemoryUnit::Variable(VariableUnit::new(name, value))
    }

    fn memories(units: Vec<BaseMemoryUnit>) -> BTreeMap<String, Vec<BaseMemoryUnit>> {
        BTreeMap::from([(VARIABLE_MEM_TYPE.to_string(), units)])
    }

    #[test]
    fn the_constructor_registers_both_prefixes() {
        // `:29-32` (divergence 3).
        let registry = KvPrefixRegistry::new();
        let _manager = VariableManager::new(kv_store(), Vec::new(), &registry);
        assert_eq!(
            registry.get_all_prefixes().into_iter().collect::<Vec<_>>(),
            vec!["session_var".to_string(), "user_var".to_string()]
        );
    }

    #[tokio::test]
    async fn add_memories_writes_each_variable_and_answers_the_bucket() {
        // `:36-66`.
        let manager = manager(Vec::new());
        let units = memories(vec![unit("city", "Berlin"), unit("drink", "tea")]);

        let added = manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");
        assert_eq!(added.len(), 2);

        let queried = manager
            .query_variable("u1", "s1", Some("city"), None)
            .await
            .expect("query");
        assert_eq!(queried["city"], Some("Berlin".to_string()));
    }

    #[tokio::test]
    async fn a_non_variable_unit_is_skipped_with_a_warning() {
        // `:41-49` — the fragment is not written, and the bucket is answered
        // unchanged.
        let manager = manager(Vec::new());
        let units = memories(vec![
            BaseMemoryUnit::Fragment(FragmentMemoryUnit {
                mem_type: MemoryType::SemanticMemory,
                mem_id: "f1".to_string(),
                content: "not a variable".to_string(),
                message_mem_id: None,
                timestamp: String::new(),
                operation_type: None,
            }),
            unit("city", "Berlin"),
        ]);

        let added = manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");
        assert_eq!(added.len(), 2);

        let all = manager
            .query_variable("u1", "s1", None, None)
            .await
            .expect("query");
        assert_eq!(all.len(), 1);
        assert!(all.contains_key("city"));
    }

    #[tokio::test]
    async fn only_the_variable_bucket_is_read() {
        // `:37-38` — another type's bucket is skipped entirely.
        let manager = manager(Vec::new());
        let units = BTreeMap::from([("summary".to_string(), vec![unit("city", "Berlin")])]);

        let added = manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");
        assert!(added.is_empty());
        assert!(
            manager
                .query_variable("u1", "s1", None, None)
                .await
                .expect("query")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn query_variable_answers_one_or_all() {
        // `:144-160` — a blank name takes the prefix branch.
        let manager = manager(Vec::new());
        let units = memories(vec![unit("city", "Berlin"), unit("drink", "tea")]);
        manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");

        let all = manager
            .query_variable("u1", "s1", None, None)
            .await
            .expect("query");
        assert_eq!(all.len(), 2);
        assert_eq!(all["drink"], Some("tea".to_string()));

        // A whitespace-only name is the same branch (`:144`).
        let blank = manager
            .query_variable("u1", "s1", Some("   "), None)
            .await
            .expect("query");
        assert_eq!(blank.len(), 2);

        // A missing variable answers `None`, not an absent key (`:158-160`).
        let missing = manager
            .query_variable("u1", "s1", Some("absent"), None)
            .await
            .expect("query");
        assert_eq!(missing["absent"], None);
    }

    #[tokio::test]
    async fn update_user_variable_only_touches_an_existing_variable() {
        // `:92-97` — the `_check_exist` guard.
        let manager = manager(Vec::new());
        let units = memories(vec![unit("city", "Berlin")]);
        manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");

        manager
            .update_user_variable("u1", "s1", "city", "Munich")
            .await
            .expect("update");
        assert_eq!(
            manager
                .query_variable("u1", "s1", Some("city"), None)
                .await
                .expect("query")["city"],
            Some("Munich".to_string())
        );

        // An absent variable is not created.
        manager
            .update_user_variable("u1", "s1", "absent", "x")
            .await
            .expect("update");
        assert_eq!(
            manager
                .query_variable("u1", "s1", Some("absent"), None)
                .await
                .expect("query")["absent"],
            None
        );
    }

    #[tokio::test]
    async fn delete_user_variable_removes_one_key() {
        // `:129-136`.
        let manager = manager(Vec::new());
        let units = memories(vec![unit("city", "Berlin"), unit("drink", "tea")]);
        manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");

        manager
            .delete_user_variable("u1", "s1", "city")
            .await
            .expect("delete");
        let all = manager
            .query_variable("u1", "s1", None, None)
            .await
            .expect("query");
        assert_eq!(all.len(), 1);
        assert!(all.contains_key("drink"));
    }

    #[tokio::test]
    async fn delete_by_user_id_clears_both_prefixes_of_the_scope() {
        // `:113-127`.
        let manager = manager(Vec::new());
        let units = memories(vec![unit("city", "Berlin")]);
        manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");
        // The same variable under another scope must survive.
        manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s2",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");

        assert_eq!(
            manager.delete_by_user_id("u1", "s1").await.expect("delete"),
            None
        );
        assert!(
            manager
                .query_variable("u1", "s1", None, None)
                .await
                .expect("query")
                .is_empty()
        );
        assert_eq!(
            manager
                .query_variable("u1", "s2", None, None)
                .await
                .expect("query")
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn the_unimplemented_methods_answer_none() {
        // `:69-158` — `update` / `delete` / `get` / `search`.
        let manager = manager(Vec::new());
        assert_eq!(
            manager.update("u1", "s1", "m1", "x").await.expect("update"),
            None
        );
        assert_eq!(
            manager.delete("u1", "s1", "m1").await.expect("delete"),
            None
        );
        assert_eq!(manager.get("u1", "s1", "m1").await.expect("get"), None);
        assert_eq!(
            manager
                .search(ManagerSearchRequest {
                    user_id: "u1",
                    scope_id: "s1",
                    query: "q",
                    top_k: 10,
                    mem_types: None,
                })
                .await
                .expect("search"),
            None
        );
    }

    #[test]
    fn make_variable_pairs_builds_both_key_forms() {
        // `:177-193`.
        let manager = manager(Vec::new());

        let (key, value) = manager
            .make_variable_pairs("u1", false, "s1", Some("city"), None, Some("Berlin"), None)
            .expect("pair");
        assert_eq!(key, "user_var/u1/s1/city");
        assert_eq!(value, Some("Berlin".to_string()));

        let (key, value) = manager
            .make_variable_pairs(
                "u1",
                false,
                "s1",
                Some("city"),
                Some("sess-9"),
                None,
                Some("Berlin"),
            )
            .expect("pair");
        assert_eq!(key, "session_var/u1/s1/sess-9/city");
        assert_eq!(value, Some("Berlin".to_string()));

        // `for_deletion` answers no value (`:186`).
        let (key, value) = manager
            .make_variable_pairs("u1", true, "s1", Some("city"), None, Some("Berlin"), None)
            .expect("pair");
        assert_eq!(key, "user_var/u1/s1/city");
        assert_eq!(value, None);

        // No name, no key (`:177`).
        let (key, value) = manager
            .make_variable_pairs("u1", false, "s1", None, None, None, None)
            .expect("pair");
        assert_eq!(key, "");
        assert_eq!(value, None);
    }

    #[test]
    fn check_exist_is_falsy_for_absent_and_empty_values() {
        // `:217-229`.
        let mut variables = BTreeMap::new();
        assert!(!VariableManager::check_exist(&variables, "city"));

        variables.insert("city".to_string(), None);
        assert!(!VariableManager::check_exist(&variables, "city"));

        variables.insert("city".to_string(), Some(String::new()));
        assert!(!VariableManager::check_exist(&variables, "city"));

        variables.insert("city".to_string(), Some("Berlin".to_string()));
        assert!(VariableManager::check_exist(&variables, "city"));
    }

    #[tokio::test]
    async fn a_crypto_key_round_trips_through_the_store() {
        // `:27` — the value is encoded on write and decoded on read; the store
        // sees only the ciphertext (Y05's codec).
        let store = kv_store();
        let manager =
            VariableManager::new(Arc::clone(&store), vec![7u8; 32], &KvPrefixRegistry::new());
        let units = memories(vec![unit("city", "Berlin")]);
        manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");

        let raw = store.get("user_var/u1/s1/city").expect("raw");
        assert_ne!(raw.as_str(), Some("Berlin"));
        assert_eq!(
            manager
                .query_variable("u1", "s1", Some("city"), None)
                .await
                .expect("query")["city"],
            Some("Berlin".to_string())
        );
    }

    #[tokio::test]
    async fn a_bad_crypto_key_length_passes_the_value_through() {
        // The codec's divergence 2: a crypt failure is logged and the text is
        // returned unchanged, so a short key stores the variable in the clear
        // rather than failing the write.
        let store = kv_store();
        let manager = VariableManager::new(
            Arc::clone(&store),
            vec![1u8, 2, 3],
            &KvPrefixRegistry::new(),
        );
        let units = memories(vec![unit("city", "Berlin")]);
        manager
            .add_memories(AddMemoriesRequest {
                user_id: "u1",
                scope_id: "s1",
                memories: &units,
                llm: None,
            })
            .await
            .expect("add");

        assert_eq!(
            store.get("user_var/u1/s1/city").expect("raw").as_str(),
            Some("Berlin")
        );
        assert_eq!(
            manager
                .query_variable("u1", "s1", Some("city"), None)
                .await
                .expect("query")["city"],
            Some("Berlin".to_string())
        );
    }
}
