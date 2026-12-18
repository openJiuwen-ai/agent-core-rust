//! `SqliteKVStore` — file-backed `BaseKVStore` over a single SQLite database.
//!
//! Rust-native persistence backend for the persistence checkpointer
//! (`session/checkpointer/persistence.rs`). Mirrors the Java `SqliteKVStore`
//! (a `BaseKVStore` impl backed by sqlite-jdbc) without shuffling values
//! through a host adapter — the rust core owns the sqlite connection directly.
//!
//! ## Why a single connection + `Mutex`
//! The checkpointer writes at session boundaries (save/recover/clear per
//! `Session::new`), not on a hot path. A single `Connection` behind a `Mutex`
//! serializes all access, which is fine for this load profile and keeps the
//! implementation small (no pool, no `r2d2`). A future high-throughput user
//! would switch to a connection pool, but the trait surface wouldn't change.
//!
//! ## Value encoding
//! `RedisValue` is the SPI's boundary type. The checkpointer only ever stores
//! `RedisValue::String` (a JSON-serialized `SessionSnapshot`/`WorkflowSnapshot`)
//! and reads it back the same way, so the sqlite backend stores every value as
//! a `BLOB` and reconstructs `RedisValue::String` from the bytes on `get`/`mget`/
//! `get_by_prefix`. Other variants (`Int`/`Bool`/`Bytes`/...) are stringified
//! on the way in for parity — the checkpointer never emits them, but the trait
//! contract must round-trip arbitrary inputs without panicking.
//!
//! ## Prefix matching
//! `InProcessRedisClient` uses plain `String::starts_with` (no wildcard
//! semantics). A naive SQLite `LIKE prefix || '%'` would mis-match on keys
//! containing `%` or `_`. To match the in-memory backend's literal-prefix
//! semantics, prefix scans use `substr(key, 1, len(prefix)) = prefix` — a pure
//! byte-prefix match with no wildcard expansion. Checkpointer prefixes are
//! `session_id:` (no wildcards), so this is both correct and future-proof.

use std::collections::BTreeMap;
use std::sync::Mutex;

use rusqlite::{params, params_from_iter, Connection};

use super::base::{BaseKVStore, KVStoreProvider, StoreError};
use super::pipeline::{KvOp, KvPipelineExecutor, KvStorePipeline};
use super::value::RedisValue;

/// How long a writer waits for another process's lock before reporting
/// `database is locked`. Matches `SqliteDbStore::open`; the long-term-memory
/// engine opens both stores against the same file, so a slow writer in one
/// connection must not fail an unrelated write immediately (D9 second line of
/// defense).
const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// SQLite-backed `BaseKVStore`. Owns one connection guarded by a `Mutex`.
///
/// Schema: `kv(key TEXT PRIMARY KEY, value BLOB)`. `CREATE TABLE IF NOT EXISTS`
/// runs on `open`, so a fresh `db_path` is safe; an existing file from a prior
/// run is reused as-is (mirrors Java `SqliteKVStore` reopening the db file).
pub struct SqliteKVStore {
    conn: Mutex<Connection>,
}

impl SqliteKVStore {
    /// Open (or create) the sqlite file at `db_path` and ensure the schema.
    /// `db_path` may be `:memory:` for an in-process database (tests).
    pub fn new(db_path: &str) -> Result<Self, StoreError> {
        let conn = Connection::open(db_path)
            .map_err(|e| StoreError::operation("open", format!("sqlite open {db_path}: {e}")))?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(|e| {
            StoreError::operation(
                "busy_timeout",
                format!("sqlite busy_timeout {db_path}: {e}"),
            )
        })?;
        // WAL lets readers proceed while a writer holds the lock. `:memory:`
        // and read-only files refuse it — keep the connection either way, as
        // `SqliteDbStore::open` does.
        match conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get::<_, String>(0)) {
            Ok(mode) if mode.eq_ignore_ascii_case("wal") => {}
            Ok(mode) => log::debug!(
                "SqliteKVStore: {db_path} kept journal_mode={mode}, not wal; \
                 concurrent readers and the single writer will serialize"
            ),
            Err(error) => log::warn!(
                "SqliteKVStore: could not set journal_mode=WAL on {db_path}: {error}; \
                 continuing with the default journal"
            ),
        }
        conn.execute(
            "CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value BLOB)",
            [],
        )
        .map_err(|e| StoreError::operation("create_table", format!("sqlite create table: {e}")))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Encode a `RedisValue` into the bytes stored in the `value` column.
    /// `String`/`Bytes` pass through; everything else is stringified so the
    /// trait round-trips arbitrary inputs without panicking (the checkpointer
    /// only ever emits `String`).
    fn encode(value: &RedisValue) -> Vec<u8> {
        match value {
            RedisValue::String(s) => s.as_bytes().to_vec(),
            RedisValue::Bytes(b) => b.clone(),
            RedisValue::Null => Vec::new(),
            other => format!("{other:?}").into_bytes(),
        }
    }

    /// Decode the stored bytes back into a `RedisValue::String` (the form the
    /// checkpointer stored and expects back). A missing row → `Null`.
    fn decode(bytes: Option<Vec<u8>>) -> RedisValue {
        match bytes {
            None => RedisValue::Null,
            Some(b) => match String::from_utf8(b) {
                Ok(s) => RedisValue::String(s),
                // Non-UTF-8 payload (shouldn't happen for checkpointer data,
                // but keep the bytes rather than panic).
                Err(e) => {
                    log::warn!("SqliteKVStore: non-utf8 value decoded as Bytes ({e})");
                    RedisValue::Bytes(e.into_bytes())
                }
            },
        }
    }
}

impl BaseKVStore for SqliteKVStore {
    fn set(&self, key: &str, value: &RedisValue) -> Result<(), StoreError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| StoreError::operation("set", format!("conn lock poisoned: {e}")))?;
        conn.execute(
            "INSERT OR REPLACE INTO kv (key, value) VALUES (?1, ?2)",
            params![key, Self::encode(value)],
        )
        .map_err(|e| StoreError::operation("set", format!("sqlite set: {e}")))?;
        Ok(())
    }

    fn exclusive_set(
        &self,
        key: &str,
        value: &RedisValue,
        _expiry_secs: Option<u64>,
    ) -> Result<bool, StoreError> {
        // INSERT OR IGNORE leaves the row alone if the key exists; the
        // resulting change count tells us whether we won the race (1 = set,
        // 0 = key already present).
        let conn = self.conn.lock().map_err(|e| {
            StoreError::operation("exclusive_set", format!("conn lock poisoned: {e}"))
        })?;
        conn.execute(
            "INSERT OR IGNORE INTO kv (key, value) VALUES (?1, ?2)",
            params![key, Self::encode(value)],
        )
        .map_err(|e| StoreError::operation("exclusive_set", format!("sqlite setnx: {e}")))?;
        let changed = conn.changes();
        Ok(changed > 0)
    }

    fn get(&self, key: &str) -> Result<RedisValue, StoreError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| StoreError::operation("get", format!("conn lock poisoned: {e}")))?;
        let bytes: Option<Vec<u8>> = conn
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |row| {
                row.get(0)
            })
            .ok()
            .map(|b: Vec<u8>| b);
        Ok(Self::decode(bytes))
    }

    fn is_exists(&self, key: &str) -> Result<bool, StoreError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| StoreError::operation("is_exists", format!("conn lock poisoned: {e}")))?;
        let exists: i64 = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM kv WHERE key = ?1)",
                params![key],
                |row| row.get(0),
            )
            .map_err(|e| StoreError::operation("is_exists", format!("sqlite exists: {e}")))?;
        Ok(exists != 0)
    }

    fn delete(&self, key: &str) -> Result<(), StoreError> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| StoreError::operation("delete", format!("conn lock poisoned: {e}")))?;
        conn.execute("DELETE FROM kv WHERE key = ?1", params![key])
            .map_err(|e| StoreError::operation("delete", format!("sqlite delete: {e}")))?;
        Ok(())
    }

    fn get_by_prefix(&self, prefix: &str) -> Result<BTreeMap<String, RedisValue>, StoreError> {
        // Literal prefix match via substr — no LIKE wildcard expansion. Mirrors
        // InProcessRedisClient's `String::starts_with` semantics exactly.
        let conn = self.conn.lock().map_err(|e| {
            StoreError::operation("get_by_prefix", format!("conn lock poisoned: {e}"))
        })?;
        // SQLite 对 TEXT 的 substr 按字符计数，不能传 UTF-8 字节长度。
        let plen = prefix.chars().count() as i64;
        let mut stmt = conn
            .prepare("SELECT key, value FROM kv WHERE substr(key, 1, ?1) = ?2")
            .map_err(|e| StoreError::operation("get_by_prefix", format!("sqlite prepare: {e}")))?;
        let rows = stmt
            .query_map(params![plen, prefix], |row| {
                let key: String = row.get(0)?;
                let value: Vec<u8> = row.get(1)?;
                Ok((key, value))
            })
            .map_err(|e| StoreError::operation("get_by_prefix", format!("sqlite query: {e}")))?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (k, v) = row
                .map_err(|e| StoreError::operation("get_by_prefix", format!("sqlite row: {e}")))?;
            out.insert(k, Self::decode(Some(v)));
        }
        Ok(out)
    }

    fn visit_key_batches(
        &self,
        prefix: &str,
        visit: &mut dyn FnMut(&[String]) -> Result<bool, StoreError>,
    ) -> Result<(), StoreError> {
        // 主键索引按字节排序，按页查询时无需读取 value 或对整列执行 substr。
        super::base::visit_ordered_keys(prefix, visit, |start, limit| {
            let error =
                |e: rusqlite::Error| StoreError::operation("visit_key_batches", e.to_string());
            let conn = self
                .conn
                .lock()
                .map_err(|e| StoreError::operation("visit_key_batches", e.to_string()))?;
            let mut stmt = conn
                .prepare("SELECT key FROM kv WHERE key >= ?1 ORDER BY key LIMIT ?2")
                .map_err(error)?;
            let rows = stmt
                .query_map(params![start, limit as i64], |row| row.get(0))
                .map_err(error)?;
            rows.collect::<Result<Vec<String>, _>>().map_err(error)
        })
    }

    fn delete_by_prefix(&self, prefix: &str, _batch_size: Option<u32>) -> Result<(), StoreError> {
        let conn = self.conn.lock().map_err(|e| {
            StoreError::operation("delete_by_prefix", format!("conn lock poisoned: {e}"))
        })?;
        let plen = prefix.chars().count() as i64;
        conn.execute(
            "DELETE FROM kv WHERE substr(key, 1, ?1) = ?2",
            params![plen, prefix],
        )
        .map_err(|e| StoreError::operation("delete_by_prefix", format!("sqlite delete: {e}")))?;
        Ok(())
    }

    fn mget(&self, keys: &[&str]) -> Result<Vec<RedisValue>, StoreError> {
        // SQLite parameter limit is large enough for the small batch sizes the
        // checkpointer uses (mget is only called for the few snapshot keys of
        // one session). Build a parameterized IN-list so the bound values are
        // passed, not string-interpolated. `params_from_iter` accepts an
        // iterator of any `ToSql` items — `keys.iter()` yields `&&str`, and
        // `&str: ToSql` (via rusqlite's blanket `impl<T: ToSql> ToSql for &T`,
        // since `str: ToSql`), so the keys bind directly with no manual
        // trait-object vec.
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self
            .conn
            .lock()
            .map_err(|e| StoreError::operation("mget", format!("conn lock poisoned: {e}")))?;
        let placeholders = (0..keys.len()).map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!("SELECT key, value FROM kv WHERE key IN ({placeholders})");
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| StoreError::operation("mget", format!("sqlite prepare: {e}")))?;
        let rows = stmt
            .query_map(params_from_iter(keys.iter()), |row| {
                let key: String = row.get(0)?;
                let value: Vec<u8> = row.get(1)?;
                Ok((key, value))
            })
            .map_err(|e| StoreError::operation("mget", format!("sqlite query: {e}")))?;
        // SQLite IN returns present rows only; preserve input order + Null for
        // missing keys (mirrors InProcessRedisClient::mget).
        let mut present: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for row in rows {
            let (k, v) =
                row.map_err(|e| StoreError::operation("mget", format!("sqlite row: {e}")))?;
            present.insert(k, v);
        }
        Ok(keys
            .iter()
            .map(|k| match present.get(*k) {
                Some(v) => Self::decode(Some(v.clone())),
                None => RedisValue::Null,
            })
            .collect())
    }

    fn batch_delete(&self, keys: &[&str], _batch_size: Option<u32>) -> Result<i32, StoreError> {
        if keys.is_empty() {
            return Ok(0);
        }
        let conn = self.conn.lock().map_err(|e| {
            StoreError::operation("batch_delete", format!("conn lock poisoned: {e}"))
        })?;
        let placeholders = (0..keys.len()).map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!("DELETE FROM kv WHERE key IN ({placeholders})");
        conn.execute(&sql, params_from_iter(keys.iter()))
            .map_err(|e| StoreError::operation("batch_delete", format!("sqlite delete: {e}")))?;
        Ok(conn.changes() as i32)
    }

    fn pipeline(&self) -> Result<KvStorePipeline, StoreError> {
        // Route queued Set/Get/Exists back through this store's own methods —
        // mirrors InProcessRedisClient's pipeline executor (Java's
        // `KVStorePipeline(operations -> { ... })` executor lambda). The
        // executor borrows this store via a raw pointer: the store outlives the
        // pipeline by construction (the caller holds `&self` for as long as it
        // drives the pipeline), same shape as the in-process client's executor.
        Ok(KvStorePipeline::new(Box::new(SqlitePipelineExecutor {
            store_ptr: self as *const Self,
        })))
    }
}

/// A pipeline executor that routes queued ops back through the owning
/// `SqliteKVStore`'s own methods. Holds a raw pointer to the store, which
/// outlives the pipeline by construction (same pattern as the in-process
/// client's executor).
pub struct SqlitePipelineExecutor {
    store_ptr: *const SqliteKVStore,
}

// SAFETY: the executor is held inside a `KvStorePipeline` returned to the
// caller, who by construction keeps the owning `SqliteKVStore` alive for at
// least as long as the pipeline. The pointer is only dereferenced inside
// `execute`, which the caller calls while the store is still in scope.
unsafe impl Send for SqlitePipelineExecutor {}
unsafe impl Sync for SqlitePipelineExecutor {}

impl KvPipelineExecutor for SqlitePipelineExecutor {
    fn execute(&self, ops: &[KvOp]) -> Vec<RedisValue> {
        // SAFETY: store outlives the pipeline (see Send/Sync note).
        let store: &SqliteKVStore = unsafe { &*self.store_ptr };
        let mut out = Vec::with_capacity(ops.len());
        for op in ops {
            // Each op routes back through the store's own methods, matching the
            // in-process client's executor. Errors are logged and degraded to
            // Null/Bool(false) so a failed op doesn't crash the pipeline —
            // InProcessRedisClient cannot fail (pure map), but sqlite can.
            let result = match op {
                KvOp::Set { key, value, .. } => match store.set(key, value) {
                    Ok(()) => RedisValue::Bool(true),
                    Err(e) => {
                        log::warn!("SqlitePipelineExecutor set({key}): {e}");
                        RedisValue::Bool(false)
                    }
                },
                KvOp::Get { key } => match store.get(key) {
                    Ok(v) => v,
                    Err(e) => {
                        log::warn!("SqlitePipelineExecutor get({key}): {e}");
                        RedisValue::Null
                    }
                },
                KvOp::Exists { key } => match store.is_exists(key) {
                    Ok(b) => RedisValue::Bool(b),
                    Err(e) => {
                        log::warn!("SqlitePipelineExecutor exists({key}): {e}");
                        RedisValue::Bool(false)
                    }
                },
            };
            out.push(result);
        }
        out
    }
}

// ---------------------------------------------------------------------------
// KVStoreProvider
// ---------------------------------------------------------------------------

/// Provider that builds a `SqliteKVStore` from a config map. `conf["db_path"]`
/// selects the file (`:memory:` for tests); mirrors Java's
/// `SqliteKVStoreProvider` / the python `ShelveStore(db_path=...)` contract.
pub struct SqliteKVStoreProvider;

impl KVStoreProvider for SqliteKVStoreProvider {
    fn type_name(&self) -> &'static str {
        "sqlite"
    }

    fn create(
        &self,
        conf: &BTreeMap<String, RedisValue>,
    ) -> Result<Box<dyn BaseKVStore>, StoreError> {
        let db_path = conf
            .get("db_path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| StoreError::config("sqlite kv store requires 'db_path' in conf"))?;
        let store = SqliteKVStore::new(db_path)?;
        Ok(Box::new(store))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_store() -> SqliteKVStore {
        // :memory: — a fresh in-process db per test, no file on disk.
        SqliteKVStore::new(":memory:").unwrap()
    }

    #[test]
    fn set_get_roundtrip() {
        let s = fresh_store();
        s.set("k1", &RedisValue::String("v1".into())).unwrap();
        let got = s.get("k1").unwrap();
        assert_eq!(got, RedisValue::String("v1".into()));
    }

    #[test]
    fn get_missing_is_null() {
        let s = fresh_store();
        assert_eq!(s.get("nope").unwrap(), RedisValue::Null);
    }

    #[test]
    fn is_exists() {
        let s = fresh_store();
        s.set("k", &RedisValue::String("v".into())).unwrap();
        assert!(s.is_exists("k").unwrap());
        assert!(!s.is_exists("missing").unwrap());
    }

    #[test]
    fn delete() {
        let s = fresh_store();
        s.set("k", &RedisValue::String("v".into())).unwrap();
        assert!(s.is_exists("k").unwrap());
        s.delete("k").unwrap();
        assert!(!s.is_exists("k").unwrap());
    }

    #[test]
    fn exclusive_set_wins_then_loses() {
        let s = fresh_store();
        assert!(s
            .exclusive_set("k", &RedisValue::String("first".into()), None)
            .unwrap());
        // Second exclusive set must lose (key already present).
        assert!(!s
            .exclusive_set("k", &RedisValue::String("second".into()), None)
            .unwrap());
        // The original value survives.
        assert_eq!(s.get("k").unwrap(), RedisValue::String("first".into()));
    }

    #[test]
    fn set_replaces() {
        let s = fresh_store();
        s.set("k", &RedisValue::String("a".into())).unwrap();
        s.set("k", &RedisValue::String("b".into())).unwrap();
        assert_eq!(s.get("k").unwrap(), RedisValue::String("b".into()));
    }

    #[test]
    fn get_by_prefix() {
        let s = fresh_store();
        s.set("session1:agent:a", &RedisValue::String("va".into()))
            .unwrap();
        s.set("session1:workflow:w", &RedisValue::String("vw".into()))
            .unwrap();
        s.set("session2:agent:b", &RedisValue::String("vb".into()))
            .unwrap();
        let out = s.get_by_prefix("session1:").unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(
            out.get("session1:agent:a"),
            Some(&RedisValue::String("va".into()))
        );
        assert_eq!(
            out.get("session1:workflow:w"),
            Some(&RedisValue::String("vw".into()))
        );
    }

    #[test]
    fn get_by_prefix_with_percent_sign_no_wildcard_expansion() {
        // Keys containing '%' and '_' must NOT be matched as LIKE wildcards.
        let s = fresh_store();
        s.set("key%with", &RedisValue::String("v1".into())).unwrap();
        s.set("key_with", &RedisValue::String("v2".into())).unwrap();
        s.set("keyXwith", &RedisValue::String("v3".into())).unwrap();
        // prefix "key%with" should match only the literal "key%with", not
        // "key_with" or "keyXwith" (a LIKE would have matched all three).
        let out = s.get_by_prefix("key%with").unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out.get("key%with"), Some(&RedisValue::String("v1".into())));
    }

    #[test]
    fn unicode_prefix_matches_the_same_keys_for_read_and_delete() {
        let store = fresh_store();
        for key in ["会话🐟:a", "会话🐟:b", "会话🐠:a"] {
            store.set(key, &RedisValue::from_string(key)).unwrap();
        }
        let keys = store.get_by_prefix("会话🐟:").unwrap();
        assert_eq!(keys.len(), 2);
        store.delete_by_prefix("会话🐟:", None).unwrap();
        assert!(!store.is_exists("会话🐟:a").unwrap());
        assert!(!store.is_exists("会话🐟:b").unwrap());
        assert!(store.is_exists("会话🐠:a").unwrap());
    }

    #[test]
    fn visit_key_batches_pages_without_loading_values_or_skipping_on_delete() {
        let store = fresh_store();
        // TEXT 不能按本后端的 BLOB 规则解码，遍历键名不应读取这些值。
        store
            .conn
            .lock()
            .unwrap()
            .execute_batch(
                "WITH RECURSIVE seq(i) AS (SELECT 0 UNION ALL SELECT i+1 FROM seq WHERE i<1024)
             INSERT INTO kv SELECT '会话%_:' || i, 'text' FROM seq;",
            )
            .unwrap();
        store
            .set("会话x_:a", &RedisValue::from_string("other"))
            .unwrap();
        let mut sizes = Vec::new();
        store
            .visit_key_batches("会话%_:", &mut |batch| {
                sizes.push(batch.len());
                let keys: Vec<_> = batch.iter().map(String::as_str).collect();
                store.batch_delete(&keys, None)?;
                Ok(true)
            })
            .unwrap();
        assert_eq!(sizes, [512, 512, 1]);
        assert_eq!(store.get_by_prefix("").unwrap().len(), 1);
        assert!(store.is_exists("会话x_:a").unwrap());
    }

    #[test]
    fn delete_by_prefix() {
        let s = fresh_store();
        s.set("s1:a", &RedisValue::String("1".into())).unwrap();
        s.set("s1:b", &RedisValue::String("2".into())).unwrap();
        s.set("s2:a", &RedisValue::String("3".into())).unwrap();
        s.delete_by_prefix("s1:", None).unwrap();
        assert!(!s.is_exists("s1:a").unwrap());
        assert!(!s.is_exists("s1:b").unwrap());
        assert!(s.is_exists("s2:a").unwrap());
    }

    #[test]
    fn mget_preserves_order_with_null_for_missing() {
        let s = fresh_store();
        s.set("a", &RedisValue::String("1".into())).unwrap();
        s.set("c", &RedisValue::String("3".into())).unwrap();
        let out = s.mget(&["a", "b", "c"]).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], RedisValue::String("1".into()));
        assert_eq!(out[1], RedisValue::Null);
        assert_eq!(out[2], RedisValue::String("3".into()));
    }

    #[test]
    fn batch_delete_counts() {
        let s = fresh_store();
        s.set("a", &RedisValue::String("1".into())).unwrap();
        s.set("b", &RedisValue::String("2".into())).unwrap();
        s.set("c", &RedisValue::String("3".into())).unwrap();
        let removed = s.batch_delete(&["a", "b", "missing"], None).unwrap();
        assert_eq!(removed, 2);
        assert!(!s.is_exists("a").unwrap());
        assert!(!s.is_exists("b").unwrap());
        assert!(s.is_exists("c").unwrap());
    }

    #[test]
    fn provider_creates_sqlite_store() {
        let p = SqliteKVStoreProvider;
        let mut conf = BTreeMap::new();
        conf.insert("db_path".to_string(), RedisValue::String(":memory:".into()));
        let store = p.create(&conf).unwrap();
        store.set("k", &RedisValue::String("v".into())).unwrap();
        assert_eq!(store.get("k").unwrap(), RedisValue::String("v".into()));
    }

    #[test]
    fn provider_missing_db_path_is_config_error() {
        let p = SqliteKVStoreProvider;
        let conf = BTreeMap::new();
        // Match on the Err variant directly — the Ok variant holds a
        // `Box<dyn BaseKVStore>` which isn't Debug, so `unwrap_err` can't
        // format it if this assertion ever regresses.
        match p.create(&conf) {
            Err(StoreError::Config(_)) => {}
            Err(e) => panic!("expected Config error, got {e:?}"),
            Ok(_) => panic!("expected Config error, got Ok"),
        }
    }

    #[test]
    fn pipeline_routes_through_store_methods() {
        let s = fresh_store();
        let pipe = s.pipeline().unwrap();
        pipe.set("p:1", RedisValue::String("a".into()));
        pipe.get("p:1");
        pipe.exists("p:1");
        pipe.exists("missing");
        let r = pipe.execute();
        assert_eq!(r.len(), 4);
        // set → Bool(true) (mirrors in-process pipeline's set result).
        assert!(matches!(r[0], RedisValue::Bool(true)));
        // get → the value we just set.
        assert_eq!(r[1].as_str(), Some("a"));
        // exists(p:1) → true.
        assert!(matches!(r[2], RedisValue::Bool(true)));
        // exists(missing) → false.
        assert!(matches!(r[3], RedisValue::Bool(false)));
    }

    #[test]
    fn file_based_persists_across_handles() {
        // A real file must outlive a single store handle (the checkpointer
        // opens once at startup, but the contract must hold).
        let dir = std::env::temp_dir();
        let path = dir.join(format!("jiuwen_kv_test_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let s = SqliteKVStore::new(path.to_str().unwrap()).unwrap();
            s.set("k", &RedisValue::String("persisted".into())).unwrap();
        }
        // Reopen: the value survives.
        let s = SqliteKVStore::new(path.to_str().unwrap()).unwrap();
        assert_eq!(s.get("k").unwrap(), RedisValue::String("persisted".into()));
        let _ = std::fs::remove_file(&path);
    }

    /// A per-test database path plus a remover that also drops the WAL side
    /// files.
    fn temp_db(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "jiuwen_kv_{}_{}.db",
            std::process::id(),
            tag
        ))
    }

    fn cleanup(path: &std::path::Path) {
        for suffix in ["", "-wal", "-shm"] {
            let mut side = path.as_os_str().to_os_string();
            side.push(suffix);
            let _ = std::fs::remove_file(std::path::PathBuf::from(side));
        }
    }

    #[test]
    fn file_backed_store_uses_wal_and_busy_timeout() {
        let path = temp_db("wal_timeout");
        cleanup(&path);
        let store = SqliteKVStore::new(path.to_str().unwrap()).unwrap();
        let conn = store.conn.lock().unwrap();
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        let timeout: i64 = conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .unwrap();
        assert_eq!(timeout, BUSY_TIMEOUT.as_millis() as i64);
        drop(conn);
        drop(store);
        cleanup(&path);
    }

    #[test]
    fn a_locked_writer_waits_instead_of_failing() {
        let path = temp_db("busy_retry");
        cleanup(&path);
        let path_str = path.to_str().unwrap();
        let writer = SqliteKVStore::new(path_str).unwrap();
        let reader = SqliteKVStore::new(path_str).unwrap();

        // Hold the write lock briefly on another connection. Without
        // busy_timeout the second store's `set` fails immediately with
        // "database is locked"; with it, the write waits and succeeds.
        let handle = std::thread::spawn(move || {
            let conn = writer.conn.lock().unwrap();
            conn.execute_batch("BEGIN IMMEDIATE").expect("begin");
            std::thread::sleep(std::time::Duration::from_millis(150));
            conn.execute_batch("COMMIT").expect("commit");
        });
        std::thread::sleep(std::time::Duration::from_millis(20));

        reader
            .set("k", &RedisValue::String("v".into()))
            .expect("second writer waits for the lock instead of failing");
        handle.join().expect("writer thread");

        assert_eq!(reader.get("k").unwrap(), RedisValue::String("v".into()));
        cleanup(&path);
    }
}
