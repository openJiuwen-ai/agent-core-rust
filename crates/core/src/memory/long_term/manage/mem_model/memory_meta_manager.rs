//! `MemoryMetaManager` — the port of
//! `openjiuwen/core/memory/migration/migrator/memory_meta_manager.py`.
//!
//! Thin CRUD over the `memory_meta` table: which schema version each table is
//! at. It is the one piece of `migration/` this batch keeps (D11, plan §7.8):
//! its only dependency is [`SqlDbStore`], it is driven by
//! [`SqlMessageStore`](super::sql_message_store::SqlMessageStore)'s
//! `get_schema_version` / `set_schema_version`, and it was moved here with its
//! consumer rather than stubbed out.
//!
//! Nothing *writes* a version row inside the ported range — the engine's own
//! `create_tables` used to, through a branch that could never run (§7.8) — so
//! in practice [`MemoryMetaManager::get_by_table_name`] answers `None` and the
//! store reports the version as unset.
//!
//! # Divergences (documented)
//!
//! 1. **The module lives in `mem_model/`.** Upstream keeps it under
//!    `migration/migrator/`; the port puts it beside the two other SQL-backed
//!    managers (plan §1.2, D11).
//! 2. **`sql_db_store` is an `Arc<SqlDbStore>`**, not a bare reference handed in
//!    per call — the same injection style as the other managers.
//! 3. **`add` and `delete_by_table_name` answer `Result`.** Upstream's `add`
//!    returns `None` and its `exist` is the one `SqlDbStore` method that
//!    propagates, so the port has somewhere to put the failure.
//! 4. **`get_by_table_name` keeps upstream's `results if results else None`**
//!    (`:38-42`): both the empty result and the failure branch answer `None`,
//!    which is why the port's return is an `Option` and not a `Vec`.
//! 5. **`**kwargs` is not mirrored.** Upstream accepts it and never reads it.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::sql_db_store::{DbCondition, SqlDbStore};
use crate::common::exception::BaseError;
use crate::store::db::{DbRow, DbValue};

/// `self.meta_table = "memory_meta"` (`memory_meta_manager.py:13`).
pub const META_TABLE: &str = "memory_meta";

/// Python `MemoryMetaManager` (`memory_meta_manager.py:7`).
pub struct MemoryMetaManager {
    /// `self.sql_db` (`:12`).
    sql_db: Arc<SqlDbStore>,
}

impl MemoryMetaManager {
    /// `MemoryMetaManager(sql_db_store)` (`:8-13`).
    pub fn new(sql_db: Arc<SqlDbStore>) -> Self {
        Self { sql_db }
    }

    /// `add` (`:15-30`) — record a table's schema version once.
    pub async fn add(&self, table_name: &str, schema_version: &str) -> Result<(), BaseError> {
        // `if not table_name or not schema_version: return` (`:16-17`).
        if table_name.is_empty() || schema_version.is_empty() {
            return Ok(());
        }

        let conditions = BTreeMap::from([
            ("table_name".to_string(), DbValue::from(table_name)),
            ("schema_version".to_string(), DbValue::from(schema_version)),
        ]);
        if self.sql_db.exist(META_TABLE, &conditions).await? {
            return Ok(());
        }

        let data = BTreeMap::from([
            ("table_name".to_string(), DbValue::from(table_name)),
            ("schema_version".to_string(), DbValue::from(schema_version)),
        ]);
        self.sql_db.write(META_TABLE, &data).await;
        Ok(())
    }

    /// `delete_by_table_name` (`:32-36`) — `false` when the delete fails.
    pub async fn delete_by_table_name(&self, table_name: &str) -> Result<bool, BaseError> {
        let conditions = BTreeMap::from([(
            "table_name".to_string(),
            DbCondition::Scalar(DbValue::from(table_name)),
        )]);
        Ok(self.sql_db.delete(META_TABLE, &conditions).await)
    }

    /// `get_by_table_name` (`:38-42`) — the rows for one table, or `None`
    /// (divergence 4).
    pub async fn get_by_table_name(
        &self,
        table_name: &str,
    ) -> Result<Option<Vec<DbRow>>, BaseError> {
        let conditions =
            BTreeMap::from([("table_name".to_string(), vec![DbValue::from(table_name)])]);
        Ok(self
            .sql_db
            .condition_get(META_TABLE, &conditions, None)
            .await
            .filter(|rows| !rows.is_empty()))
    }
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use super::*;
    use crate::memory::long_term::manage::mem_model::db_model::create_tables;
    use crate::store::testing::SqliteDbStore;

    async fn manager() -> MemoryMetaManager {
        let db_store = SqliteDbStore::new();
        create_tables(&db_store).await.expect("create tables");
        MemoryMetaManager::new(Arc::new(SqlDbStore::new(Arc::new(db_store))))
    }

    #[tokio::test]
    async fn add_then_get_round_trips_a_version() {
        // `:15-30` + `:38-42`.
        let manager = manager().await;
        manager.add("user_message", "3").await.expect("add");

        let rows = manager
            .get_by_table_name("user_message")
            .await
            .expect("get")
            .expect("some");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get_text("schema_version"), Some("3"));
    }

    #[tokio::test]
    async fn add_is_idempotent_per_table_and_version_pair() {
        // `:20-29` — the `exist` guard.
        let manager = manager().await;
        manager.add("user_message", "3").await.expect("add");
        manager.add("user_message", "3").await.expect("again");

        let rows = manager
            .get_by_table_name("user_message")
            .await
            .expect("get")
            .expect("some");
        assert_eq!(rows.len(), 1);
    }

    #[tokio::test]
    async fn an_empty_table_name_or_version_is_ignored() {
        // `:16-17`.
        let manager = manager().await;
        manager.add("", "3").await.expect("empty table");
        manager
            .add("user_message", "")
            .await
            .expect("empty version");
        assert_eq!(
            manager
                .get_by_table_name("user_message")
                .await
                .expect("get"),
            None
        );
    }

    #[tokio::test]
    async fn get_answers_none_for_an_unknown_table() {
        // `:41` — `results if results else None`.
        let manager = manager().await;
        assert_eq!(
            manager.get_by_table_name("unknown").await.expect("get"),
            None
        );
    }

    #[tokio::test]
    async fn delete_by_table_name_removes_every_row_for_that_table() {
        // `:32-36`.
        let manager = manager().await;
        manager.add("user_message", "3").await.expect("add");
        assert!(
            manager
                .delete_by_table_name("user_message")
                .await
                .expect("delete")
        );
        assert_eq!(
            manager
                .get_by_table_name("user_message")
                .await
                .expect("get"),
            None
        );
    }
}
