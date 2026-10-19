//! Face 5 — a minimal SQL handle (plan §3.2).
//!
//! Upstream's face is `foundation.store.base_db_store.BaseDbStore`, whose
//! whole surface is one method, `get_async_engine() -> AsyncEngine`
//! (`base_db_store.py:20`). Everything above it — `SqlDbStore`'s
//! table-oriented CRUD (`sql_db_store.py`), the `db_model` table declarations
//! and `SqlMessageStore` — takes that engine directly, building SQLAlchemy
//! statements against a reflected `Table`.
//!
//! A Rust port has no `AsyncEngine` to hand over, so the face is drawn one
//! level lower: **a driver-agnostic SQL handle**, and the three modules above
//! it are ported onto that handle (§3.2 row 5). The ported backend is
//! `rusqlite` (§2.2).
//!
//! # Module map
//!
//! - this file — the face: [`BaseDbStore`] plus [`DbValue`] / [`DbRow`] /
//!   [`DbStatement`];
//! - [`sqlite`] — [`SqliteDbStore`], the `rusqlite` handle the ported SQL path
//!   runs on (Z01).
//!
//! `mod.rs` holds the face and nothing else; a backend lives in a sibling file
//! named after its type (W batch D2).
//!
//! # Divergences (documented)
//!
//! 1. **`get_async_engine` is not mirrored** — it returns a SQLAlchemy
//!    `AsyncEngine`, which has no Rust counterpart. What the callers actually
//!    need from the engine is the ability to run statements, so that is what
//!    this trait exposes.
//! 2. **Table reflection is not mirrored.** Upstream's `SqlDbStore.get_table`
//!    reflects a `Table` object (columns, types) from the live database and
//!    every operation is built against it. The port declares its tables
//!    statically in `db_model`, so `BaseDbStore` needs no reflection API —
//!    only [`BaseDbStore::execute`] / [`BaseDbStore::query`].
//! 3. **Values are [`DbValue`], not `serde_json::Value`.** Memory rows carry
//!    embeddings as BLOBs, which JSON cannot represent. `DbValue` is the
//!    four-arm scalar set the ported tables use.
//! 4. **`transaction` takes the whole batch.** Upstream opens a session per
//!    operation and wraps it in `session.begin()`; the port keeps that
//!    all-or-nothing shape but passes the statements in one call so the
//!    implementation can hold one connection.

#[cfg(feature = "store-sqlite")]
pub mod sqlite;

#[cfg(feature = "store-sqlite")]
pub use sqlite::SqliteDbStore;

use std::collections::BTreeMap;

use async_trait::async_trait;

use crate::common::exception::BaseError;

// ---- DbValue ----

/// One SQL scalar.
///
/// Mirrors the SQLite storage classes (`NULL` / `INTEGER` / `REAL` / `TEXT` /
/// `BLOB`) — the set the ported `db_model` columns use.
#[derive(Clone, Debug, PartialEq)]
pub enum DbValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl DbValue {
    /// The value as text, or `None` for the other arms.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            DbValue::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The value as an integer, or `None` for the other arms.
    pub fn as_integer(&self) -> Option<i64> {
        match self {
            DbValue::Integer(value) => Some(*value),
            _ => None,
        }
    }

    /// The value as a blob, or `None` for the other arms.
    pub fn as_blob(&self) -> Option<&[u8]> {
        match self {
            DbValue::Blob(bytes) => Some(bytes),
            _ => None,
        }
    }
}

impl From<&str> for DbValue {
    fn from(value: &str) -> Self {
        DbValue::Text(value.to_string())
    }
}

impl From<String> for DbValue {
    fn from(value: String) -> Self {
        DbValue::Text(value)
    }
}

impl From<i64> for DbValue {
    fn from(value: i64) -> Self {
        DbValue::Integer(value)
    }
}

impl From<Option<String>> for DbValue {
    /// A missing optional column is `NULL`; this keeps call sites from
    /// unwrapping every nullable field by hand.
    fn from(value: Option<String>) -> Self {
        match value {
            Some(text) => DbValue::Text(text),
            None => DbValue::Null,
        }
    }
}

// ---- DbRow ----

/// One result row: column name to value.
///
/// A `BTreeMap` so column iteration is deterministic.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DbRow(pub BTreeMap<String, DbValue>);

impl DbRow {
    /// The value stored under `column`, if the column is present.
    pub fn get(&self, column: &str) -> Option<&DbValue> {
        self.0.get(column)
    }

    /// The value stored under `column` as text.
    pub fn get_text(&self, column: &str) -> Option<&str> {
        self.get(column).and_then(DbValue::as_text)
    }
}

// ---- DbStatement ----

/// One parameterised statement, for [`BaseDbStore::transaction`].
#[derive(Clone, Debug, PartialEq)]
pub struct DbStatement {
    /// The SQL text, with `?` placeholders.
    pub sql: String,
    /// The values bound to the placeholders, in order.
    pub params: Vec<DbValue>,
}

impl DbStatement {
    /// A statement from its SQL text and its bound values.
    pub fn new(sql: impl Into<String>, params: Vec<DbValue>) -> Self {
        Self {
            sql: sql.into(),
            params,
        }
    }
}

// ---- the injected handle ----

/// A minimal SQL handle — the port's replacement for `BaseDbStore`.
///
/// Implemented by the caller (a `rusqlite` backend, a test double, …); the
/// ported `SqlDbStore` / `db_model` / `SqlMessageStore` build on it.
#[async_trait]
pub trait BaseDbStore: Send + Sync {
    /// Run a non-query statement, returning the number of affected rows.
    async fn execute(&self, sql: &str, params: &[DbValue]) -> Result<usize, BaseError>;

    /// Run a query, returning its rows.
    async fn query(&self, sql: &str, params: &[DbValue]) -> Result<Vec<DbRow>, BaseError>;

    /// Run several statements as one all-or-nothing unit.
    async fn transaction(&self, statements: &[DbStatement]) -> Result<usize, BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_row_reads_a_column_by_name() {
        let row = DbRow(BTreeMap::from([
            ("message_id".to_string(), DbValue::Text("m1".to_string())),
            ("seq".to_string(), DbValue::Integer(3)),
        ]));
        assert_eq!(row.get_text("message_id"), Some("m1"));
        assert_eq!(row.get("seq").and_then(DbValue::as_integer), Some(3));
        assert_eq!(row.get_text("absent"), None);
    }

    #[test]
    fn optional_text_maps_to_null() {
        // The nullable columns of `db_model.MessageMixin` (session_id / role /
        // timestamp) arrive as `Option<String>`.
        assert_eq!(DbValue::from(None::<String>), DbValue::Null);
        assert_eq!(
            DbValue::from(Some("s1".to_string())),
            DbValue::Text("s1".to_string())
        );
    }
}
