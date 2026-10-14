//! `SqliteSessionStore` — the sqlite-backed [`SessionStore`], split out of
//! `store.rs` so it can leave the graph with the `store-sqlite` knife (§4.4).
//!
//! `store.rs` keeps the trait, the shared commit/fence helpers, and the
//! `InMemorySessionStore` (the injected/default path). This file is the
//! *backend*: it holds one `rusqlite::Connection` and implements the same
//! contract on it. Nothing here is referenced by `store.rs` — the two types
//! stand beside each other, and `ruqlite` is the only thing tying this file to
//! the `store-sqlite` feature.
//!
//! The 205-line body is a byte-for-byte move (2026-10-13, P2): the only edits
//! are the shared helpers now being `pub(super)` in `store.rs` and the
//! `use` lines below.

use super::{
    lease::{self, WorkerLease},
    store::{check_fence, conflict, storage, validate, SessionStore},
    *,
};
use rusqlite::{params, OptionalExtension};
use std::sync::Mutex;

pub struct SqliteSessionStore(Mutex<rusqlite::Connection>);
impl SqliteSessionStore {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let conn = rusqlite::Connection::open(path).map_err(|_| storage())?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| storage())?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS coding_sessions(session_id TEXT PRIMARY KEY, revision INTEGER NOT NULL, snapshot TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS coding_run_history(identity TEXT PRIMARY KEY, snapshot TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS coding_worker_leases(session_id TEXT PRIMARY KEY, worker_id TEXT NOT NULL, generation INTEGER NOT NULL, expires_at_ms INTEGER NOT NULL);")
            .map_err(|_| storage())?;
        Ok(Self(Mutex::new(conn)))
    }
}
fn sqlite_lease(conn: &rusqlite::Connection, session: &str) -> Result<Option<WorkerLease>> {
    conn.query_row(
        "SELECT worker_id,generation,expires_at_ms FROM coding_worker_leases WHERE session_id=?1",
        [session],
        |r| {
            Ok(WorkerLease {
                session_id: session.into(),
                worker_id: r.get(0)?,
                generation: r.get(1)?,
                expires_at_ms: r.get(2)?,
            })
        },
    )
    .optional()
    .map_err(|_| storage())
}
fn sqlite_save_lease(conn: &rusqlite::Connection, token: &WorkerLease) -> Result<()> {
    conn.execute("INSERT INTO coding_worker_leases VALUES (?1,?2,?3,?4)
        ON CONFLICT(session_id) DO UPDATE SET worker_id=excluded.worker_id,generation=excluded.generation,expires_at_ms=excluded.expires_at_ms",
        params![token.session_id,token.worker_id,token.generation,token.expires_at_ms]).map_err(|_| storage())?;
    Ok(())
}
fn sqlite_commit(
    conn: &rusqlite::Connection,
    snapshot: &ExecutionSnapshot,
    expected: u64,
) -> Result<()> {
    validate(snapshot, expected)?;
    let json = serde_json::to_string(snapshot).map_err(|_| storage())?;
    let previous: Option<String> = conn
        .query_row(
            "SELECT snapshot FROM coding_sessions WHERE session_id=?1 AND revision=?2",
            params![snapshot.identity.session_id, expected],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| storage())?;
    if let Some(previous) = previous {
        let old: ExecutionSnapshot = serde_json::from_str(&previous).map_err(|_| storage())?;
        if old.identity != snapshot.identity {
            conn.execute(
                "INSERT OR IGNORE INTO coding_run_history VALUES (?1,?2)",
                params![serde_json::to_string(&old.identity).unwrap(), previous],
            )
            .map_err(|_| storage())?;
        }
    }
    let n = if expected == 0 {
        conn.execute("INSERT OR IGNORE INTO coding_sessions VALUES (?1,?2,?3)", params![snapshot.identity.session_id, snapshot.revision, json])
    } else {
        conn.execute("UPDATE coding_sessions SET revision=?2,snapshot=?3 WHERE session_id=?1 AND revision=?4", params![snapshot.identity.session_id, snapshot.revision, json, expected])
    }.map_err(|_| storage())?;
    if n != 1 {
        return Err(conflict());
    }
    Ok(())
}
impl SessionStore for SqliteSessionStore {
    fn load_run(&self, identity: &RunIdentity) -> Result<Option<ExecutionSnapshot>> {
        // Both current and archive are read under the same connection lock so
        // a concurrent start cannot move the run between these two reads.
        let conn = self.0.lock().map_err(|_| storage())?;
        let current: Option<String> = conn
            .query_row(
                "SELECT snapshot FROM coding_sessions WHERE session_id=?1",
                [&identity.session_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        if let Some(current) = current {
            let s: ExecutionSnapshot = serde_json::from_str(&current).map_err(|_| storage())?;
            let s = s.upgrade_schema()?;
            if s.identity == *identity {
                return Ok(Some(s));
            }
        }
        let archived: Option<String> = conn
            .query_row(
                "SELECT snapshot FROM coding_run_history WHERE identity=?1",
                [serde_json::to_string(identity).unwrap()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        archived
            .map(|s| {
                serde_json::from_str::<ExecutionSnapshot>(&s)
                    .map_err(|_| storage())?
                    .upgrade_schema()
            })
            .transpose()
    }
    fn load(&self, session: &str) -> Result<Option<ExecutionSnapshot>> {
        let conn = self.0.lock().map_err(|_| storage())?;
        let json: Option<String> = conn
            .query_row(
                "SELECT snapshot FROM coding_sessions WHERE session_id=?1",
                [session],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        let snapshot: Option<ExecutionSnapshot> = json
            .map(|s| serde_json::from_str(&s).map_err(|_| storage()))
            .transpose()?;
        snapshot.map(ExecutionSnapshot::upgrade_schema).transpose()
    }
    fn commit(&self, snapshot: &ExecutionSnapshot, expected: u64) -> Result<()> {
        let mut conn = self.0.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        if sqlite_lease(&tx, &snapshot.identity.session_id)?.is_some() {
            return Err(lease::lease_conflict());
        }
        sqlite_commit(&tx, snapshot, expected)?;
        tx.commit().map_err(|_| storage())
    }
    fn acquire_lease(
        &self,
        session: &str,
        worker: &str,
        now: u64,
        ttl: u64,
    ) -> Result<WorkerLease> {
        let mut conn = self.0.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        let next = lease::next_lease(
            sqlite_lease(&tx, session)?.as_ref(),
            session,
            worker,
            now,
            ttl,
        )?;
        sqlite_save_lease(&tx, &next)?;
        tx.commit().map_err(|_| storage())?;
        Ok(next)
    }
    fn renew_lease(&self, token: &WorkerLease, now: u64, ttl: u64) -> Result<WorkerLease> {
        let expires = lease::expiration(now, ttl)?;
        let mut conn = self.0.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        let current = sqlite_lease(&tx, &token.session_id)?;
        check_fence(current.as_ref(), token, &token.session_id, now)?;
        let mut renewed = current.unwrap();
        renewed.expires_at_ms = renewed.expires_at_ms.max(expires);
        sqlite_save_lease(&tx, &renewed)?;
        tx.commit().map_err(|_| storage())?;
        Ok(renewed)
    }
    fn release_lease(&self, token: &WorkerLease) -> Result<()> {
        let conn = self.0.lock().map_err(|_| storage())?;
        let n = conn.execute("UPDATE coding_worker_leases SET expires_at_ms=0 WHERE session_id=?1 AND worker_id=?2 AND generation=?3",
            params![token.session_id, token.worker_id, token.generation]).map_err(|_| storage())?;
        if n != 1 {
            return Err(lease::lease_conflict());
        }
        Ok(())
    }
    fn commit_with_lease(
        &self,
        snapshot: &ExecutionSnapshot,
        expected: u64,
        token: &WorkerLease,
        now: u64,
    ) -> Result<()> {
        let mut conn = self.0.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        check_fence(
            sqlite_lease(&tx, &token.session_id)?.as_ref(),
            token,
            &snapshot.identity.session_id,
            now,
        )?;
        sqlite_commit(&tx, snapshot, expected)?;
        tx.commit().map_err(|_| storage())
    }
}
