//! The user ⇄ scope registry — the port of
//! `openjiuwen/core/memory/manage/mem_model/scope_user_mapping_manager.py`.
//!
//! Two implementations of the same three calls, and the engine picks one at
//! `register_store` time (`long_term_memory.py:305-309`): `ScopeUserMappingManager`
//! over the SQL handle when a database was configured, and
//! `KvScopeUserMappingManager` over the KV store when only a KV store was. The
//! port keeps both, as upstream does — the KV form is the one that serves the
//! engine's "no db_store" deployments, and `tests/unit_tests/core/memory/
//! test_db_store_optional.py:166-223` covers it directly.
//!
//! # Divergences (documented)
//!
//! 1. **The KV prefix registry is injected.** Upstream registers
//!    `scope_user_mapping` at *module import* (`:81`); the port has no module
//!    side effects (D6), so [`KvScopeUserMappingManager::new`] registers it with
//!    the caller's [`KvPrefixRegistry`] — the same treatment
//!    [`VariableManager`](super::super::index::variable_manager::VariableManager)
//!    gives its two prefixes.
//! 2. **Both `add`s answer `Result`.** Upstream returns `None`, but the SQL form
//!    calls the one `SqlDbStore` method that propagates ([`SqlDbStore::exist`])
//!    and the KV form drives the KV store, which is fallible.
//! 3. **`get_by_scope_id` keeps upstream's `results if results else None`**
//!    (`:44`, `:70-71`): an empty result and a failure are both `None`, which is
//!    what the engine's `delete_mem_by_scope` path reads.
//! 4. **The KV rows are JSON objects, not `RedisValue`s.** Upstream decodes
//!    either a `str` or `bytes` (`:73-77`); [`RedisValue::as_str`] and
//!    [`RedisValue::as_bytes`] cover the same two arms.
//! 5. **`**kwargs` is not mirrored** — neither `add` reads it.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use super::sql_db_store::{DbCondition, SqlDbStore};
use crate::common::exception::BaseError;
use crate::memory::long_term::common::kv_prefix_registry::KvPrefixRegistry;
use crate::store::db::{DbRow, DbValue};
use crate::store::kv::BaseKVStore;
use crate::store::kv::value::RedisValue;

/// `self.meta_table = "scope_user_mapping"` (`:14`).
pub const MAPPING_TABLE: &str = "scope_user_mapping";
/// `_SCOPE_USER_MAPPING_PREFIX = "scope_user_mapping"` (`:47`).
pub const SCOPE_USER_MAPPING_PREFIX: &str = "scope_user_mapping";

/// Python `ScopeUserMappingManager` (`:10`) — the SQL form.
pub struct ScopeUserMappingManager {
    /// `self.sql_db` (`:13`).
    sql_db: Arc<SqlDbStore>,
}

impl ScopeUserMappingManager {
    /// `ScopeUserMappingManager(sql_db_store)` (`:11-14`).
    pub fn new(sql_db: Arc<SqlDbStore>) -> Self {
        Self { sql_db }
    }

    /// `add` (`:16-30`) — register the pair once.
    pub async fn add(&self, user_id: &str, scope_id: &str) -> Result<(), BaseError> {
        // `data = {'user_id': user_id or '', 'scope_id': scope_id or ''}` (`:17-20`).
        let user_id = user_id.to_string();
        let scope_id = scope_id.to_string();
        let conditions = BTreeMap::from([
            ("user_id".to_string(), DbValue::from(user_id.clone())),
            ("scope_id".to_string(), DbValue::from(scope_id.clone())),
        ]);
        if self.sql_db.exist(MAPPING_TABLE, &conditions).await? {
            return Ok(());
        }
        self.sql_db.write(MAPPING_TABLE, &conditions).await;
        Ok(())
    }

    /// `delete_by_scope_id` (`:32-36`) — `false` when the delete fails.
    pub async fn delete_by_scope_id(&self, scope_id: &str) -> Result<bool, BaseError> {
        let conditions = BTreeMap::from([(
            "scope_id".to_string(),
            DbCondition::Scalar(DbValue::from(scope_id)),
        )]);
        Ok(self.sql_db.delete(MAPPING_TABLE, &conditions).await)
    }

    /// `get_by_scope_id` (`:38-44`) — every mapping for one scope, or `None`.
    pub async fn get_by_scope_id(&self, scope_id: &str) -> Result<Option<Vec<DbRow>>, BaseError> {
        let conditions = BTreeMap::from([("scope_id".to_string(), vec![DbValue::from(scope_id)])]);
        Ok(self
            .sql_db
            .condition_get(MAPPING_TABLE, &conditions, None)
            .await
            .filter(|rows| !rows.is_empty()))
    }
}

/// Python `KvScopeUserMappingManager` (`:50`) — the KV form.
pub struct KvScopeUserMappingManager {
    /// `self._kv_store` (`:53`).
    kv_store: Arc<dyn BaseKVStore>,
}

impl KvScopeUserMappingManager {
    /// `KvScopeUserMappingManager(kv_store)` (`:51-53`) — registering the prefix
    /// with the caller's registry rather than by import side effect
    /// (divergence 1).
    pub fn new(kv_store: Arc<dyn BaseKVStore>, registry: &KvPrefixRegistry) -> Self {
        if let Err(error) = registry.register_current(SCOPE_USER_MAPPING_PREFIX) {
            log::error!("[memory] Failed to register prefix {SCOPE_USER_MAPPING_PREFIX}: {error}");
        }
        Self { kv_store }
    }

    /// `add` (`:54-60`) — register the pair once, under
    /// `scope_user_mapping/{scope_id}/{user_id}`.
    pub async fn add(&self, user_id: &str, scope_id: &str) -> Result<(), BaseError> {
        let key = mapping_key(scope_id, user_id);
        if self
            .kv_store
            .is_exists(&key)
            .map_err(|err| crate::memory::errors::kv_store_error("scope_user_mapping", err))?
        {
            return Ok(());
        }

        let value = serde_json::json!({
            "user_id": user_id,
            "scope_id": scope_id,
        });
        self.kv_store
            .set(&key, &RedisValue::from_string(value.to_string()))
            .map_err(|err| crate::memory::errors::kv_store_error("scope_user_mapping", err))
    }

    /// `delete_by_scope_id` (`:62-65`) — drop the scope's whole prefix, always
    /// `true`.
    pub async fn delete_by_scope_id(&self, scope_id: &str) -> Result<bool, BaseError> {
        let prefix = scope_prefix(scope_id);
        self.kv_store
            .delete_by_prefix(&prefix, None)
            .map_err(|err| crate::memory::errors::kv_store_error("scope_user_mapping", err))?;
        Ok(true)
    }

    /// `get_by_scope_id` (`:67-78`) — the scope's mappings, or `None` when there
    /// are none.
    pub async fn get_by_scope_id(&self, scope_id: &str) -> Result<Option<Vec<Value>>, BaseError> {
        let prefix = scope_prefix(scope_id);
        let result = self
            .kv_store
            .get_by_prefix(&prefix)
            .map_err(|err| crate::memory::errors::kv_store_error("scope_user_mapping", err))?;
        if result.is_empty() {
            return Ok(None);
        }

        let mut output = Vec::new();
        for value in result.values() {
            // `json.loads(value)` over a `str`, or over a decoded `bytes`
            // (divergence 4).
            let text = match value.as_str() {
                Some(text) => text.to_string(),
                None => match value.as_bytes() {
                    Some(bytes) => String::from_utf8_lossy(&bytes).to_string(),
                    None => continue,
                },
            };
            if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
                output.push(parsed);
            }
        }
        Ok(Some(output))
    }
}

/// `f"{_SCOPE_USER_MAPPING_PREFIX}/{scope_id}/{user_id}"` (`:55`).
fn mapping_key(scope_id: &str, user_id: &str) -> String {
    format!("{SCOPE_USER_MAPPING_PREFIX}/{scope_id}/{user_id}")
}

/// `f"{_SCOPE_USER_MAPPING_PREFIX}/{scope_id}/"` (`:63`, `:68`).
fn scope_prefix(scope_id: &str) -> String {
    format!("{SCOPE_USER_MAPPING_PREFIX}/{scope_id}/")
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use super::*;
    use crate::memory::long_term::manage::mem_model::db_model::create_tables;
    use crate::store::kv::SqliteKVStore;
    use crate::store::testing::SqliteDbStore;

    async fn sql_manager() -> ScopeUserMappingManager {
        let db_store = SqliteDbStore::new();
        create_tables(&db_store).await.expect("create tables");
        ScopeUserMappingManager::new(Arc::new(SqlDbStore::new(Arc::new(db_store))))
    }

    fn kv_manager() -> KvScopeUserMappingManager {
        let kv_store: Arc<dyn BaseKVStore> =
            Arc::new(SqliteKVStore::new(":memory:").expect("in-memory sqlite"));
        KvScopeUserMappingManager::new(kv_store, &KvPrefixRegistry::new())
    }

    #[tokio::test]
    async fn the_sql_form_registers_a_pair_once() {
        // `test_db_store_optional.py:177-194` in the SQL shape (`:16-30`).
        let manager = sql_manager().await;
        manager.add("user1", "scope1").await.expect("add");
        manager.add("user1", "scope1").await.expect("again");

        let rows = manager
            .get_by_scope_id("scope1")
            .await
            .expect("get")
            .expect("some");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get_text("user_id"), Some("user1"));
        assert_eq!(
            manager.get_by_scope_id("nonexistent").await.expect("get"),
            None
        );
    }

    #[tokio::test]
    async fn the_sql_form_deletes_a_scope() {
        // `:32-36`.
        let manager = sql_manager().await;
        manager.add("user1", "scope1").await.expect("add");
        manager.add("user3", "scope2").await.expect("add");

        assert!(manager.delete_by_scope_id("scope1").await.expect("delete"));
        assert_eq!(manager.get_by_scope_id("scope1").await.expect("get"), None);
        assert_eq!(
            manager
                .get_by_scope_id("scope2")
                .await
                .expect("get")
                .expect("some")
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn the_kv_form_adds_and_reads_back_by_scope() {
        // `test_db_store_optional.py:177-194`.
        let manager = kv_manager();
        manager.add("user1", "scope1").await.expect("add");
        manager.add("user2", "scope1").await.expect("add");
        manager.add("user3", "scope2").await.expect("add");

        let mut user_ids: Vec<String> = manager
            .get_by_scope_id("scope1")
            .await
            .expect("get")
            .expect("some")
            .iter()
            .map(|row| row["user_id"].as_str().unwrap_or_default().to_string())
            .collect();
        user_ids.sort();
        assert_eq!(user_ids, vec!["user1".to_string(), "user2".to_string()]);

        let scope2 = manager
            .get_by_scope_id("scope2")
            .await
            .expect("get")
            .expect("some");
        assert_eq!(scope2.len(), 1);
        assert_eq!(scope2[0]["user_id"], Value::from("user3"));

        assert_eq!(
            manager.get_by_scope_id("nonexistent").await.expect("get"),
            None
        );
    }

    #[tokio::test]
    async fn the_kv_form_is_idempotent() {
        // `test_db_store_optional.py:197-206`.
        let manager = kv_manager();
        manager.add("user1", "scope1").await.expect("add");
        manager.add("user1", "scope1").await.expect("again");

        assert_eq!(
            manager
                .get_by_scope_id("scope1")
                .await
                .expect("get")
                .expect("some")
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn the_kv_form_deletes_by_scope() {
        // `test_db_store_optional.py:209-222`.
        let manager = kv_manager();
        manager.add("user1", "scope1").await.expect("add");
        manager.add("user2", "scope1").await.expect("add");
        manager.add("user3", "scope2").await.expect("add");

        assert!(manager.delete_by_scope_id("scope1").await.expect("delete"));
        assert_eq!(manager.get_by_scope_id("scope1").await.expect("get"), None);
        assert_eq!(
            manager
                .get_by_scope_id("scope2")
                .await
                .expect("get")
                .expect("some")
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn the_kv_form_registers_its_prefix() {
        // Divergence 1 — upstream registers at import (`:81`).
        let registry = KvPrefixRegistry::new();
        let kv_store: Arc<dyn BaseKVStore> =
            Arc::new(SqliteKVStore::new(":memory:").expect("in-memory sqlite"));
        let _manager = KvScopeUserMappingManager::new(kv_store, &registry);
        assert!(
            registry
                .get_all_prefixes()
                .contains(SCOPE_USER_MAPPING_PREFIX)
        );
    }
}
