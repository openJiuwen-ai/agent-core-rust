//! `SqlDbStore` — the port of
//! `openjiuwen/core/memory/manage/mem_model/sql_db_store.py`.
//!
//! The table-oriented CRUD the three SQL-backed stores sit on:
//! [`MemoryMetaManager`](super::memory_meta_manager::MemoryMetaManager),
//! [`ScopeUserMappingManager`](super::scope_user_mapping_manager) and
//! [`SqlMessageStore`](super::sql_message_store::SqlMessageStore). Upstream
//! builds SQLAlchemy statements against a reflected `Table`; the port renders
//! the same statements as text for the injected
//! [`BaseDbStore`](crate::store::db::BaseDbStore) handle
//! (face 5).
//!
//! # Divergences (documented)
//!
//! 1. **`get_table` is not mirrored.** Upstream reflects a `Table` from the
//!    live database (`:216-226`) and every statement is built against it; the
//!    port reads the static declarations in [`super::db_model`] (face 5
//!    divergence 2, [`db_model::table_def`]). A table name outside the engine's
//!    three is an error, where upstream could reflect anything — no caller in
//!    the ported range uses a fourth.
//! 2. **The statements are rendered here, as text with `?` placeholders.**
//!    Upstream hands SQLAlchemy objects to the session; there is no Rust
//!    statement builder, so [`SqlDbStore`] renders `INSERT` / `SELECT` /
//!    `UPDATE` / `DELETE` against the known column set.
//! 3. **`get`, `batch_get`, `delete_table` and `invalidate_table_cache` are not
//!    mirrored.** None has a caller left in the ported range: the first two
//!    never had one, and the last two are driven by `migration/`, which this
//!    batch cuts (D11). Upstream `delete_table`'s only caller reaches a *vector*
//!    store's method of the same name, not this one.
//! 4. **`conditions` are [`DbCondition`].** Upstream accepts a scalar or a list
//!    at the same key and picks `==` or `in_` at runtime (`:160-161`,
//!    `:179-180`); the port makes the two arms explicit.
//! 5. **Upstream's `try/except → log + default` keeps its shape.** `write` and
//!    `get_with_sort` answer `bool` / `Vec<DbRow>`, not `Result`;
//!    `condition_get` answers `Option`, where `None` is the failure path
//!    (`:156`) — the same reading its two callers take ("`results if results
//!    else None`"). Only `exist` (`:104-111`), upstream's one method with no
//!    handler at all, propagates.
//! 6. **Values are [`DbValue`]** (face 5 divergence 3) and rows are
//!    [`DbRow`](crate::store::db::DbRow), not dicts.
//! 7. **An unknown column in `data`/`conditions` fails the call** where
//!    upstream raises `KeyError` from `t.c[col]` and the surrounding handler
//!    swallows it (`:34-41`, `:59-66`, `:95-101`, `:163-175`) — the same
//!    observable outcome, checked before the statement is built. An unknown
//!    *filter* column in `get_with_sort` is silently dropped, as upstream's
//!    `if col in t.c` does (`:80`).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use super::db_model::{TableDef, table_def};
use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::store::db::{BaseDbStore, DbRow, DbValue};

/// One `conditions` value (`sql_db_store.py:160`, `:179`) — a scalar equality,
/// or a list which becomes `IN (…)` (divergence 4).
#[derive(Clone, Debug, PartialEq)]
pub enum DbCondition {
    /// `t.c[col] == val`.
    Scalar(DbValue),
    /// `t.c[col].in_(vals)`.
    In(Vec<DbValue>),
}

/// One `build_error(MEMORY_GET_MEMORY_EXECUTION_ERROR, memory_type=…,
/// error_msg=…)` (`:73-78`, `:135-140`) — the pair the memory band's execution
/// template renders.
fn execution_error(memory_type: &str, error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(StatusCode::MemoryGetMemoryExecutionError)
        .with("memory_type", Value::from(memory_type))
        .with("error_msg", Value::from(error_msg.clone()))
        .build(format!("memory manager operation failed: {error_msg}"))
}

/// `?, ?, …` for a statement with `count` bound values.
fn placeholders(count: usize) -> String {
    vec!["?"; count].join(", ")
}

/// Python `SqlDbStore` (`sql_db_store.py:17`).
pub struct SqlDbStore {
    /// `self.db_store` (`:19`) — the injected handle (face 5).
    db_store: Arc<dyn BaseDbStore>,
}

impl SqlDbStore {
    /// `SqlDbStore(db_store)` (`:18-24`) — the session factory is not mirrored;
    /// [`BaseDbStore`] already owns the connection.
    pub fn new(db_store: Arc<dyn BaseDbStore>) -> Self {
        Self { db_store }
    }

    /// `await self.get_table(table)` (`:216`) as the port can answer it
    /// (divergence 1).
    fn table(&self, table: &str) -> Result<&'static TableDef, BaseError> {
        table_def(table).ok_or_else(|| {
            execution_error(
                "message",
                format!("db store table '{table}' does not exist"),
            )
        })
    }

    /// The column check upstream gets from `t.c[col]` (divergence 7).
    fn check_columns<'a>(
        table: &TableDef,
        columns: impl Iterator<Item = &'a str>,
    ) -> Result<(), BaseError> {
        for column in columns {
            if !table.has_column(column) {
                return Err(execution_error(
                    "message",
                    format!(
                        "column '{column}' does not exist in db store table '{}'",
                        table.name
                    ),
                ));
            }
        }
        Ok(())
    }

    /// `write` (`:26-41`) — one `INSERT`, `false` when it fails.
    pub async fn write(&self, table: &str, data: &BTreeMap<String, DbValue>) -> bool {
        match self.try_write(table, data).await {
            Ok(()) => true,
            Err(error) => {
                log::error!("[memory] Write failed, table={table}, exception={error}");
                false
            }
        }
    }

    async fn try_write(
        &self,
        table: &str,
        data: &BTreeMap<String, DbValue>,
    ) -> Result<(), BaseError> {
        let definition = self.table(table)?;
        // `insert(t).values()` with no values is a statement SQLAlchemy
        // rejects, which the handler above turns into `false`.
        if data.is_empty() {
            return Err(execution_error(
                "message",
                format!("no values given for table '{table}'"),
            ));
        }
        Self::check_columns(definition, data.keys().map(String::as_str))?;

        let columns: Vec<&str> = data.keys().map(String::as_str).collect();
        let sql = format!(
            "INSERT INTO {table} ({}) VALUES ({})",
            columns.join(", "),
            placeholders(columns.len())
        );
        let params: Vec<DbValue> = data.values().cloned().collect();
        self.db_store.execute(&sql, &params).await.map(|_| ())
    }

    /// `get_with_sort` (`:68-102`) — the filtered, ordered, limited read.
    ///
    /// A `sort_by` that is not a column is an error upstream (`:72-78`) that the
    /// surrounding handler swallows into `[]` — the same outcome here.
    pub async fn get_with_sort(
        &self,
        table: &str,
        filters: &BTreeMap<String, DbValue>,
        sort_by: &str,
        order: &str,
        limit: i64,
    ) -> Vec<DbRow> {
        match self
            .try_get_with_sort(table, filters, sort_by, order, limit)
            .await
        {
            Ok(rows) => rows,
            Err(error) => {
                log::error!(
                    "[memory] Failed to fetch filtered and sorted data, table={table}, exception={error}"
                );
                Vec::new()
            }
        }
    }

    async fn try_get_with_sort(
        &self,
        table: &str,
        filters: &BTreeMap<String, DbValue>,
        sort_by: &str,
        order: &str,
        limit: i64,
    ) -> Result<Vec<DbRow>, BaseError> {
        let definition = self.table(table)?;
        if !definition.has_column(sort_by) {
            return Err(execution_error(
                "message",
                format!("sort column '{sort_by}' does not exist in db store table '{table}'"),
            ));
        }

        // `[t.c[col] == val for col, val in filters.items() if col in t.c]`
        // (`:79-81`) — an unknown filter column is dropped, not an error.
        let mut clauses = Vec::new();
        let mut params = Vec::new();
        for (column, value) in filters {
            if definition.has_column(column) {
                clauses.push(format!("{column} = ?"));
                params.push(value.clone());
            }
        }

        let direction = if order.to_uppercase() == "DESC" {
            "DESC"
        } else {
            "ASC"
        };
        let mut sql = format!("SELECT * FROM {table}");
        if !clauses.is_empty() {
            sql.push_str(&format!(" WHERE {}", clauses.join(" AND ")));
        }
        sql.push_str(&format!(" ORDER BY {sort_by} {direction} LIMIT {limit}"));

        self.db_store.query(&sql, &params).await
    }

    /// `exist` (`:104-111`) — upstream's one unhandled call, so the failure
    /// propagates (divergence 5).
    pub async fn exist(
        &self,
        table: &str,
        conditions: &BTreeMap<String, DbValue>,
    ) -> Result<bool, BaseError> {
        let definition = self.table(table)?;
        Self::check_columns(definition, conditions.keys().map(String::as_str))?;

        let mut sql = format!("SELECT 1 FROM {table}");
        let mut params = Vec::new();
        if !conditions.is_empty() {
            let clauses: Vec<String> = conditions
                .keys()
                .map(|column| format!("{column} = ?"))
                .collect();
            params = conditions.values().cloned().collect();
            sql.push_str(&format!(" WHERE {}", clauses.join(" AND ")));
        }

        Ok(!self.db_store.query(&sql, &params).await?.is_empty())
    }

    /// `condition_get` (`:122-156`) — `IN` over each column's value list,
    /// `None` when the call fails.
    pub async fn condition_get(
        &self,
        table: &str,
        conditions: &BTreeMap<String, Vec<DbValue>>,
        columns: Option<&[String]>,
    ) -> Option<Vec<DbRow>> {
        match self.try_condition_get(table, conditions, columns).await {
            Ok(rows) => Some(rows),
            Err(error) => {
                log::error!(
                    "[memory] Failed to get data via condition_get, table={table}, exception={error}"
                );
                None
            }
        }
    }

    async fn try_condition_get(
        &self,
        table: &str,
        conditions: &BTreeMap<String, Vec<DbValue>>,
        columns: Option<&[String]>,
    ) -> Result<Vec<DbRow>, BaseError> {
        let definition = self.table(table)?;

        let projection = match columns {
            Some(columns) if !columns.is_empty() => {
                Self::check_columns(definition, columns.iter().map(String::as_str))?;
                columns.join(", ")
            }
            _ => "*".to_string(),
        };

        let mut clauses = Vec::new();
        let mut params = Vec::new();
        for (column, values) in conditions {
            Self::check_columns(definition, std::iter::once(column.as_str()))?;
            clauses.push(format!("{column} IN ({})", placeholders(values.len())));
            params.extend(values.iter().cloned());
        }

        let mut sql = format!("SELECT {projection} FROM {table}");
        if !clauses.is_empty() {
            sql.push_str(&format!(" WHERE {}", clauses.join(" AND ")));
        }

        self.db_store.query(&sql, &params).await
    }

    /// `update` (`:158-175`) — `false` when the statement fails.
    pub async fn update(
        &self,
        table: &str,
        conditions: &BTreeMap<String, DbCondition>,
        data: &BTreeMap<String, DbValue>,
    ) -> bool {
        match self.try_update(table, conditions, data).await {
            Ok(()) => true,
            Err(error) => {
                log::error!("[memory] Update failed, table={table}, exception={error}");
                false
            }
        }
    }

    async fn try_update(
        &self,
        table: &str,
        conditions: &BTreeMap<String, DbCondition>,
        data: &BTreeMap<String, DbValue>,
    ) -> Result<(), BaseError> {
        let definition = self.table(table)?;
        if data.is_empty() {
            return Err(execution_error(
                "message",
                format!("no values given for table '{table}'"),
            ));
        }
        Self::check_columns(definition, data.keys().map(String::as_str))?;
        Self::check_columns(definition, conditions.keys().map(String::as_str))?;

        let assignments: Vec<String> = data.keys().map(|column| format!("{column} = ?")).collect();
        let mut params: Vec<DbValue> = data.values().cloned().collect();
        let (where_clause, where_params) = condition_clauses(conditions);
        params.extend(where_params);

        let sql = format!(
            "UPDATE {table} SET {}{where_clause}",
            assignments.join(", ")
        );
        self.db_store.execute(&sql, &params).await.map(|_| ())
    }

    /// `delete` (`:177-194`) — `false` when the statement fails.
    pub async fn delete(&self, table: &str, conditions: &BTreeMap<String, DbCondition>) -> bool {
        match self.try_delete(table, conditions).await {
            Ok(()) => true,
            Err(error) => {
                log::error!("[memory] Delete failed, table={table}, exception={error}");
                false
            }
        }
    }

    async fn try_delete(
        &self,
        table: &str,
        conditions: &BTreeMap<String, DbCondition>,
    ) -> Result<(), BaseError> {
        let definition = self.table(table)?;
        Self::check_columns(definition, conditions.keys().map(String::as_str))?;

        let (where_clause, params) = condition_clauses(conditions);
        let sql = format!("DELETE FROM {table}{where_clause}");
        self.db_store.execute(&sql, &params).await.map(|_| ())
    }
}

/// `and_(*clauses)` (`:162`) as a ` WHERE …` fragment — empty when there are no
/// conditions, which is upstream's `and_()` on an empty list.
fn condition_clauses(conditions: &BTreeMap<String, DbCondition>) -> (String, Vec<DbValue>) {
    let mut clauses = Vec::new();
    let mut params = Vec::new();
    for (column, condition) in conditions {
        match condition {
            DbCondition::Scalar(value) => {
                clauses.push(format!("{column} = ?"));
                params.push(value.clone());
            }
            DbCondition::In(values) => {
                clauses.push(format!("{column} IN ({})", placeholders(values.len())));
                params.extend(values.iter().cloned());
            }
        }
    }
    if clauses.is_empty() {
        (String::new(), params)
    } else {
        (format!(" WHERE {}", clauses.join(" AND ")), params)
    }
}

// 本模块用例直接构造 sqlite 后端（`SqliteKVStore` / `SqliteDbStore`）⇒ 随
// `store-sqlite` 刀出图（§4.4）：关刀时该后端类型不存在，本模块无编译单元。
#[cfg(all(test, feature = "store-sqlite"))]
mod tests {
    use super::*;
    use crate::memory::long_term::manage::mem_model::db_model::create_tables;
    use crate::store::testing::SqliteDbStore;

    async fn store() -> SqlDbStore {
        let db_store = SqliteDbStore::new();
        create_tables(&db_store).await.expect("create tables");
        SqlDbStore::new(Arc::new(db_store))
    }

    fn message_row(
        message_id: &str,
        user_id: &str,
        content: &str,
        timestamp: &str,
    ) -> BTreeMap<String, DbValue> {
        BTreeMap::from([
            ("message_id".to_string(), DbValue::from(message_id)),
            ("user_id".to_string(), DbValue::from(user_id)),
            ("scope_id".to_string(), DbValue::from("s1")),
            ("content".to_string(), DbValue::from(content)),
            ("session_id".to_string(), DbValue::from("sess1")),
            ("role".to_string(), DbValue::from("user")),
            ("timestamp".to_string(), DbValue::from(timestamp)),
        ])
    }

    async fn seed(store: &SqlDbStore) {
        // `test_sql_db_store.py:95-126` — three rows, two for `u1`.
        assert!(
            store
                .write(
                    "user_message",
                    &message_row("m1", "u1", "Hello", "2025-11-19 09:00:00")
                )
                .await
        );
        assert!(
            store
                .write(
                    "user_message",
                    &message_row("m2", "u1", "World", "2025-11-19 10:00:00")
                )
                .await
        );
        assert!(
            store
                .write(
                    "user_message",
                    &message_row("m3", "u2", "Hi there", "2025-11-19 11:00:00")
                )
                .await
        );
    }

    #[tokio::test]
    async fn write_then_condition_get_round_trips_a_row() {
        // `test_sql_db_store.py:128-137`.
        let store = store().await;
        seed(&store).await;

        let rows = store
            .condition_get(
                "user_message",
                &BTreeMap::from([("message_id".to_string(), vec![DbValue::from("m1")])]),
                None,
            )
            .await
            .expect("condition_get");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get_text("user_id"), Some("u1"));
        assert_eq!(rows[0].get_text("content"), Some("Hello"));
    }

    #[tokio::test]
    async fn condition_get_answers_an_empty_list_for_no_match() {
        // `test_sql_db_store.py:190-191` — `row == []`, not `None`.
        let store = store().await;
        seed(&store).await;

        let rows = store
            .condition_get(
                "user_message",
                &BTreeMap::from([("message_id".to_string(), vec![DbValue::from("absent")])]),
                None,
            )
            .await
            .expect("condition_get");
        assert!(rows.is_empty());
    }

    #[tokio::test]
    async fn condition_get_projects_the_named_columns_only() {
        // `:128-131` — `select(*[t.c[col] for col in columns])`.
        let store = store().await;
        seed(&store).await;

        let rows = store
            .condition_get(
                "user_message",
                &BTreeMap::from([("message_id".to_string(), vec![DbValue::from("m1")])]),
                Some(&["message_id".to_string(), "content".to_string()]),
            )
            .await
            .expect("condition_get");
        assert_eq!(rows[0].get_text("content"), Some("Hello"));
        assert_eq!(rows[0].get("role"), None);
    }

    #[tokio::test]
    async fn get_with_sort_orders_and_limits() {
        // `test_sql_db_store.py:139-165`.
        let store = store().await;
        seed(&store).await;

        let rows = store
            .get_with_sort(
                "user_message",
                &BTreeMap::from([("user_id".to_string(), DbValue::from("u1"))]),
                "timestamp",
                "ASC",
                10,
            )
            .await;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get_text("message_id"), Some("m1"));
        assert_eq!(rows[1].get_text("message_id"), Some("m2"));

        // `DESC` is the other arm (`:85-88`).
        let rows = store
            .get_with_sort(
                "user_message",
                &BTreeMap::from([("user_id".to_string(), DbValue::from("u1"))]),
                "timestamp",
                "desc",
                1,
            )
            .await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get_text("message_id"), Some("m2"));
    }

    #[tokio::test]
    async fn get_with_sort_drops_an_unknown_filter_column() {
        // `:79-81` — `if col in t.c`.
        let store = store().await;
        seed(&store).await;

        let rows = store
            .get_with_sort(
                "user_message",
                &BTreeMap::from([("not_a_column".to_string(), DbValue::from("x"))]),
                "timestamp",
                "ASC",
                10,
            )
            .await;
        assert_eq!(rows.len(), 3);
    }

    #[tokio::test]
    async fn get_with_sort_swallows_an_unknown_sort_column() {
        // `:72-78` — the raised error is caught by the handler at `:95`.
        let store = store().await;
        seed(&store).await;

        let rows = store
            .get_with_sort("user_message", &BTreeMap::new(), "not_a_column", "ASC", 10)
            .await;
        assert!(rows.is_empty());
    }

    #[tokio::test]
    async fn exist_answers_the_five_cases_of_the_alignment_test() {
        // `test_sql_db_store.py:167-176`.
        let store = store().await;
        seed(&store).await;

        assert!(
            store
                .exist(
                    "user_message",
                    &BTreeMap::from([("message_id".to_string(), DbValue::from("m1"))])
                )
                .await
                .expect("exist")
        );
        assert!(
            !store
                .exist(
                    "user_message",
                    &BTreeMap::from([("message_id".to_string(), DbValue::from("not_exist"))])
                )
                .await
                .expect("exist")
        );
        assert!(
            store
                .exist(
                    "user_message",
                    &BTreeMap::from([
                        ("user_id".to_string(), DbValue::from("u1")),
                        ("content".to_string(), DbValue::from("Hello")),
                    ])
                )
                .await
                .expect("exist")
        );
        assert!(
            !store
                .exist(
                    "user_message",
                    &BTreeMap::from([
                        ("user_id".to_string(), DbValue::from("uX")),
                        ("content".to_string(), DbValue::from("bar")),
                    ])
                )
                .await
                .expect("exist")
        );

        // With no conditions `and_()` is empty, so `SELECT 1 FROM t` answers a
        // row per stored row (`:106-111`).
        assert!(
            store
                .exist("user_message", &BTreeMap::new())
                .await
                .expect("exist")
        );
    }

    #[tokio::test]
    async fn update_takes_a_scalar_and_a_list_condition() {
        // `test_sql_db_store.py:178-186`.
        let store = store().await;
        seed(&store).await;

        assert!(
            store
                .update(
                    "user_message",
                    &BTreeMap::from([(
                        "message_id".to_string(),
                        DbCondition::Scalar(DbValue::from("m1"))
                    )]),
                    &BTreeMap::from([("content".to_string(), DbValue::from("hi"))]),
                )
                .await
        );
        let rows = store
            .condition_get(
                "user_message",
                &BTreeMap::from([("message_id".to_string(), vec![DbValue::from("m1")])]),
                None,
            )
            .await
            .expect("get");
        assert_eq!(rows[0].get_text("content"), Some("hi"));

        assert!(
            store
                .update(
                    "user_message",
                    &BTreeMap::from([(
                        "message_id".to_string(),
                        DbCondition::In(vec![DbValue::from("m2"), DbValue::from("m3")]),
                    )]),
                    &BTreeMap::from([("content".to_string(), DbValue::from("batch"))]),
                )
                .await
        );
        for id in ["m2", "m3"] {
            let rows = store
                .condition_get(
                    "user_message",
                    &BTreeMap::from([("message_id".to_string(), vec![DbValue::from(id)])]),
                    None,
                )
                .await
                .expect("get");
            assert_eq!(rows[0].get_text("content"), Some("batch"));
        }
    }

    #[tokio::test]
    async fn delete_removes_the_matching_row() {
        // `test_sql_db_store.py:188-191`.
        let store = store().await;
        seed(&store).await;

        assert!(
            store
                .delete(
                    "user_message",
                    &BTreeMap::from([(
                        "message_id".to_string(),
                        DbCondition::Scalar(DbValue::from("m1"))
                    )])
                )
                .await
        );
        let rows = store
            .condition_get(
                "user_message",
                &BTreeMap::from([("message_id".to_string(), vec![DbValue::from("m1")])]),
                None,
            )
            .await
            .expect("get");
        assert!(rows.is_empty());
    }

    #[tokio::test]
    async fn an_unknown_table_fails_every_statement() {
        // Divergence 1 — the port knows the engine's three tables and no more.
        let store = store().await;
        assert!(
            !store
                .write("no_such_table", &message_row("m1", "u1", "x", "t"))
                .await
        );
        assert!(
            store
                .exist("no_such_table", &BTreeMap::new())
                .await
                .is_err()
        );
        assert!(
            store
                .get_with_sort("no_such_table", &BTreeMap::new(), "timestamp", "ASC", 1)
                .await
                .is_empty()
        );
        assert!(
            store
                .condition_get("no_such_table", &BTreeMap::new(), None)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn an_unknown_column_fails_the_write() {
        // Divergence 7 — `insert(t).values(**data)` raises upstream.
        let store = store().await;
        let mut data = message_row("m1", "u1", "x", "t");
        data.insert("not_a_column".to_string(), DbValue::from("x"));
        assert!(!store.write("user_message", &data).await);
    }

    #[tokio::test]
    async fn the_mapping_table_round_trips_through_the_sql_layer() {
        // `scope_user_mapping` is the composite-key table (`db_model.py:40-41`).
        let store = store().await;
        assert!(
            store
                .write(
                    "scope_user_mapping",
                    &BTreeMap::from([
                        ("user_id".to_string(), DbValue::from("u1")),
                        ("scope_id".to_string(), DbValue::from("s1")),
                    ]),
                )
                .await
        );
        assert!(
            store
                .exist(
                    "scope_user_mapping",
                    &BTreeMap::from([
                        ("user_id".to_string(), DbValue::from("u1")),
                        ("scope_id".to_string(), DbValue::from("s1")),
                    ]),
                )
                .await
                .expect("exist")
        );
        let rows = store
            .condition_get(
                "scope_user_mapping",
                &BTreeMap::from([("scope_id".to_string(), vec![DbValue::from("s1")])]),
                None,
            )
            .await
            .expect("get");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get_text("user_id"), Some("u1"));
    }
}
