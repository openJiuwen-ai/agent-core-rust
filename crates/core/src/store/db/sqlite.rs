//! `SqliteDbStore` — the `rusqlite`-backed [`BaseDbStore`].
//!
//! The SQL handle face had no production implementation: the ported `SqlDbStore`
//! / `db_model` / `SqlMessageStore` were written against the injected trait and
//! every test supplied a double, so `MessageManager → SqlMessageStore →
//! SqlDbStore → BaseDbStore` ran in tests and stopped in production (plan §2).
//! This module closes that gap.
//!
//! It is a promotion, not a rewrite. The type was the `SqliteDbStore` double in
//! [`crate::store::testing`], which was already a real engine rather than a
//! recording stub — face 5 sits one level *below* the ported `SqlDbStore`, so
//! implementing it is not a second implementation of the thing under test. Z01
//! moved it here and added [`SqliteDbStore::open`]; `store/testing.rs` now
//! re-exports it, so the call sites that named the double keep working.
//!
//! ## One connection, behind a `Mutex` — no pool (D6)
//!
//! `rusqlite::Connection` is not `Sync`, so the store holds one connection
//! behind a `Mutex` and takes the lock per call. Upstream opens a SQLAlchemy
//! session (pool-backed) per operation; this port accepts single-connection
//! serial access, and [`SqliteDbStore::open`] turns on WAL so a reader does not
//! block on the writer. **Recorded as a divergence**: memory's main path is one
//! session's writes plus retrieval, which serial access covers. A pool enters
//! when a benchmark shows lock waits — the trait surface will not change.
//!
//! ## Same stack as `store/kv/sqlite.rs`, a different face
//!
//! [`crate::store::kv::sqlite::SqliteKVStore`] is the other SQLite backend in
//! this layer: it implements `BaseKVStore` over a `kv(key, value)` table, while
//! this one implements [`BaseDbStore`] and knows nothing about tables. Each
//! holds its own `Connection`. They are **not merged** — one is a key-value
//! store, the other a driver-agnostic statement runner, and only the second is
//! what the ported SQL modules fit. Worth stating because "two sqlite files in
//! `store/`" reads like duplication until you look at the traits (D1).
//!
//! ## No DDL
//!
//! Opening a database never creates tables. The ported `create_tables` renders
//! its DDL and runs it through [`BaseDbStore::execute`], so a schema lives with
//! the tables that declare it rather than with the handle.
//!
//! ## Error convention
//!
//! Every failure — open, execute, query, commit — is reported as
//! [`StatusCode::MemoryConnectStoreExecutionError`] (158007) with
//! `store_type="sqlite"` and `error_msg` carrying the driver's message. That is
//! the memory band's store-failure template, inherited from the double; the
//! ported SQL path expects it.

use std::collections::BTreeMap;
use std::sync::Mutex;

use async_trait::async_trait;
use rusqlite::{params_from_iter, Connection};
use serde_json::Value;

use super::{BaseDbStore, DbRow, DbStatement, DbValue};
use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};

/// A [`BaseDbStore`] over one SQLite connection.
///
/// [`SqliteDbStore::new`] is an empty in-memory database (tests);
/// [`SqliteDbStore::open`] is a file-backed one (production), in WAL mode.
pub struct SqliteDbStore {
    conn: Mutex<Connection>,
}

impl Default for SqliteDbStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SqliteDbStore {
    /// An empty in-memory database, with no tables.
    pub fn new() -> Self {
        Self {
            conn: Mutex::new(Connection::open_in_memory().expect("open in-memory sqlite")),
        }
    }

    /// Open (or create) the SQLite file at `path`, in WAL mode.
    ///
    /// The production constructor: a host with a database directory calls this
    /// instead of [`SqliteDbStore::new`]. WAL is what keeps the single writer
    /// from blocking readers under the no-pool model (D6).
    ///
    /// A database that refuses the journal mode — `:memory:`, a read-only file,
    /// a filesystem without shared-memory support — is **not** a failed open:
    /// the mode is logged and the connection still runs statements.
    pub fn open(path: &str) -> Result<Self, BaseError> {
        let conn = Connection::open(path).map_err(sql_error)?;
        // The long-term-memory engine opens this store and `SqliteKVStore`
        // against the same file, each with its own connection. Retry a locked
        // writer for a few seconds instead of failing the operation at once.
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(sql_error)?;
        // `PRAGMA journal_mode=WAL` returns the mode it settled on, so it is a
        // query rather than an `execute` (rusqlite rejects row-returning
        // statements in `execute`).
        match conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get::<_, String>(0)) {
            Ok(mode) if mode.eq_ignore_ascii_case("wal") => {}
            Ok(mode) => log::warn!(
                "SqliteDbStore: {path} kept journal_mode={mode}, not wal; \
                 concurrent readers and the single writer will serialize"
            ),
            Err(error) => log::warn!(
                "SqliteDbStore: could not set journal_mode=WAL on {path}: {error}; \
                 continuing with the default journal"
            ),
        }
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// One [`DbValue`] as the driver's scalar.
fn to_sql(value: &DbValue) -> rusqlite::types::Value {
    match value {
        DbValue::Null => rusqlite::types::Value::Null,
        DbValue::Integer(value) => rusqlite::types::Value::Integer(*value),
        DbValue::Real(value) => rusqlite::types::Value::Real(*value),
        DbValue::Text(text) => rusqlite::types::Value::Text(text.clone()),
        DbValue::Blob(bytes) => rusqlite::types::Value::Blob(bytes.clone()),
    }
}

/// One driver scalar as a [`DbValue`].
fn from_sql(value: rusqlite::types::ValueRef<'_>) -> DbValue {
    match value {
        rusqlite::types::ValueRef::Null => DbValue::Null,
        rusqlite::types::ValueRef::Integer(value) => DbValue::Integer(value),
        rusqlite::types::ValueRef::Real(value) => DbValue::Real(value),
        rusqlite::types::ValueRef::Text(bytes) => {
            DbValue::Text(String::from_utf8_lossy(bytes).into_owned())
        }
        rusqlite::types::ValueRef::Blob(bytes) => DbValue::Blob(bytes.to_vec()),
    }
}

/// A failed SQL call, as the memory band reports a store failure.
fn sql_error(error: rusqlite::Error) -> BaseError {
    StatusCodeTemplate::new(StatusCode::MemoryConnectStoreExecutionError)
        .with("store_type", Value::String("sqlite".to_string()))
        .with("error_msg", Value::String(error.to_string()))
        .build("sqlite handle rejected the statement")
}

#[async_trait]
impl BaseDbStore for SqliteDbStore {
    async fn execute(&self, sql: &str, params: &[DbValue]) -> Result<usize, BaseError> {
        let conn = self.lock();
        conn.execute(sql, params_from_iter(params.iter().map(to_sql)))
            .map_err(sql_error)
    }

    async fn query(&self, sql: &str, params: &[DbValue]) -> Result<Vec<DbRow>, BaseError> {
        let conn = self.lock();
        let mut statement = conn.prepare(sql).map_err(sql_error)?;
        let columns: Vec<String> = statement
            .column_names()
            .iter()
            .map(|name| name.to_string())
            .collect();

        let mut rows = statement
            .query(params_from_iter(params.iter().map(to_sql)))
            .map_err(sql_error)?;
        let mut result = Vec::new();
        while let Some(row) = rows.next().map_err(sql_error)? {
            let mut values = BTreeMap::new();
            for (index, name) in columns.iter().enumerate() {
                let value = row.get_ref(index).map_err(sql_error)?;
                values.insert(name.clone(), from_sql(value));
            }
            result.push(DbRow(values));
        }
        Ok(result)
    }

    async fn transaction(&self, statements: &[DbStatement]) -> Result<usize, BaseError> {
        let mut conn = self.lock();
        let transaction = conn.transaction().map_err(sql_error)?;
        let mut affected = 0;
        for statement in statements {
            affected += transaction
                .execute(
                    &statement.sql,
                    params_from_iter(statement.params.iter().map(to_sql)),
                )
                .map_err(sql_error)?;
        }
        transaction.commit().map_err(sql_error)?;
        Ok(affected)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    /// A database file under the system temp dir, named per process and case so
    /// parallel test binaries do not collide.
    fn temp_db(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("jiuwen_db_{}_{}.db", std::process::id(), tag))
    }

    /// Drop the database file plus the side files WAL keeps next to it.
    fn cleanup(path: &Path) {
        for suffix in ["", "-wal", "-shm"] {
            let mut side = path.as_os_str().to_os_string();
            side.push(suffix);
            let _ = std::fs::remove_file(PathBuf::from(side));
        }
    }

    /// The shape `memory`'s `create_tables` renders for the message model: a
    /// text key, a nullable text column, an integer, and an embedding BLOB.
    async fn create_table(store: &SqliteDbStore) {
        store
            .execute(
                "CREATE TABLE IF NOT EXISTS msg (\
                     message_id TEXT PRIMARY KEY, \
                     session_id TEXT, \
                     seq INTEGER NOT NULL, \
                     body BLOB)",
                &[],
            )
            .await
            .expect("create table");
    }

    async fn add(
        store: &SqliteDbStore,
        id: &str,
        session: Option<&str>,
        seq: i64,
        body: &[u8],
    ) -> usize {
        store
            .execute(
                "INSERT INTO msg (message_id, session_id, seq, body) VALUES (?, ?, ?, ?)",
                &[
                    DbValue::from(id),
                    DbValue::from(session.map(str::to_string)),
                    DbValue::from(seq),
                    DbValue::Blob(body.to_vec()),
                ],
            )
            .await
            .expect("insert")
    }

    #[tokio::test]
    async fn creates_tables_and_runs_crud() {
        let store = SqliteDbStore::new();
        create_table(&store).await;

        assert_eq!(add(&store, "m1", Some("s1"), 1, b"\x00\x01").await, 1);
        assert_eq!(add(&store, "m2", None, 2, &[]).await, 1);

        // Read: a filtered query returns the row with every column typed.
        let rows = store
            .query(
                "SELECT message_id, session_id, seq, body FROM msg WHERE seq < ? ORDER BY seq",
                &[DbValue::from(2_i64)],
            )
            .await
            .expect("query");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get_text("message_id"), Some("m1"));
        assert_eq!(rows[0].get_text("session_id"), Some("s1"));
        assert_eq!(rows[0].get("seq").and_then(DbValue::as_integer), Some(1));
        assert_eq!(
            rows[0].get("body").and_then(DbValue::as_blob),
            Some(&[0u8, 1u8][..])
        );

        // A NULL column comes back as NULL, not as an empty string.
        let null_rows = store
            .query(
                "SELECT session_id FROM msg WHERE message_id = ?",
                &[DbValue::from("m2")],
            )
            .await
            .expect("query");
        assert_eq!(null_rows[0].get("session_id"), Some(&DbValue::Null));

        // Update, then delete: both report the rows they touched.
        let updated = store
            .execute(
                "UPDATE msg SET session_id = ? WHERE message_id = ?",
                &[DbValue::from("s9"), DbValue::from("m2")],
            )
            .await
            .expect("update");
        assert_eq!(updated, 1);
        let deleted = store
            .execute(
                "DELETE FROM msg WHERE message_id = ?",
                &[DbValue::from("m1")],
            )
            .await
            .expect("delete");
        assert_eq!(deleted, 1);

        let left = store
            .query("SELECT message_id FROM msg", &[])
            .await
            .expect("query");
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].get_text("message_id"), Some("m2"));
    }

    #[tokio::test]
    async fn a_bad_statement_is_a_store_error() {
        let store = SqliteDbStore::new();
        let error = store
            .execute("SELECT * FROM absent_table", &[])
            .await
            .expect_err("no such table");
        assert_eq!(
            error.code(),
            StatusCode::MemoryConnectStoreExecutionError.code()
        );
    }

    #[tokio::test]
    async fn transaction_commits_every_statement() {
        let store = SqliteDbStore::new();
        create_table(&store).await;

        let affected = store
            .transaction(&[
                DbStatement::new(
                    "INSERT INTO msg (message_id, session_id, seq, body) VALUES (?, ?, ?, ?)",
                    vec![
                        DbValue::from("t1"),
                        DbValue::from("s1"),
                        DbValue::from(1_i64),
                        DbValue::Blob(vec![7]),
                    ],
                ),
                DbStatement::new(
                    "INSERT INTO msg (message_id, session_id, seq, body) VALUES (?, ?, ?, ?)",
                    vec![
                        DbValue::from("t2"),
                        DbValue::from("s1"),
                        DbValue::from(2_i64),
                        DbValue::Blob(vec![8]),
                    ],
                ),
            ])
            .await
            .expect("commit");
        assert_eq!(affected, 2);

        let rows = store
            .query("SELECT message_id FROM msg", &[])
            .await
            .expect("query");
        assert_eq!(rows.len(), 2);
    }

    #[tokio::test]
    async fn a_failed_transaction_leaves_nothing_behind() {
        let store = SqliteDbStore::new();
        create_table(&store).await;

        // The first statement is valid, the second is not: the batch is
        // all-or-nothing, so the first insert must not survive the rollback.
        let result = store
            .transaction(&[
                DbStatement::new(
                    "INSERT INTO msg (message_id, session_id, seq, body) VALUES (?, ?, ?, ?)",
                    vec![
                        DbValue::from("r1"),
                        DbValue::from("s1"),
                        DbValue::from(1_i64),
                        DbValue::Blob(vec![]),
                    ],
                ),
                DbStatement::new(
                    "INSERT INTO msg (no_such_column) VALUES (?)",
                    vec![DbValue::from("x")],
                ),
            ])
            .await;
        assert!(result.is_err(), "the batch must fail as a unit");

        let rows = store
            .query("SELECT message_id FROM msg", &[])
            .await
            .expect("query");
        assert!(
            rows.is_empty(),
            "the committed prefix must have rolled back"
        );
    }

    #[tokio::test]
    async fn a_reopened_file_keeps_its_rows() {
        let path = temp_db("reopen");
        cleanup(&path);
        let path_str = path.to_str().expect("utf-8 temp path");

        {
            let store = SqliteDbStore::open(path_str).expect("open");
            create_table(&store).await;
            add(&store, "kept", Some("s1"), 1, b"persisted").await;
        }

        // A second handle on the same file — a different process's view of it.
        let reopened = SqliteDbStore::open(path_str).expect("reopen");
        let rows = reopened
            .query(
                "SELECT body FROM msg WHERE message_id = ?",
                &[DbValue::from("kept")],
            )
            .await
            .expect("query");
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].get("body").and_then(DbValue::as_blob),
            Some(&b"persisted"[..])
        );

        cleanup(&path);
    }

    #[tokio::test]
    async fn a_file_backed_store_runs_in_wal_mode() {
        let path = temp_db("wal");
        cleanup(&path);
        let store = SqliteDbStore::open(path.to_str().expect("utf-8 temp path")).expect("open");

        let rows = store
            .query("PRAGMA journal_mode", &[])
            .await
            .expect("query");
        assert_eq!(rows[0].get_text("journal_mode"), Some("wal"));

        // A writer must retry for a few seconds before reporting a lock.
        let rows = store
            .query("PRAGMA busy_timeout", &[])
            .await
            .expect("query");
        assert_eq!(rows[0].get("timeout").and_then(DbValue::as_integer), Some(5000));

        cleanup(&path);
    }

    #[tokio::test]
    async fn opening_a_missing_directory_fails_with_the_store_error() {
        let error = SqliteDbStore::open("/nonexistent-dir-jiuwen/absent.db")
            .err()
            .expect("cannot create a database in a directory that does not exist");
        assert_eq!(
            error.code(),
            StatusCode::MemoryConnectStoreExecutionError.code()
        );
    }
}
