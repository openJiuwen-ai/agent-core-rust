use super::{
    lease::{self, WorkerLease},
    *,
};
use rusqlite::{params, OptionalExtension};
use std::{collections::HashMap, sync::Mutex};

/// CAS commits the complete snapshot and outbox atomically. Revision 0 creates.
/// Stores opting into leases must fence validation and commit in one transaction.
/// Unsupported defaults preserve existing adapters without pretending to fence.
pub trait SessionStore: Send + Sync {
    fn load(&self, session: &str) -> Result<Option<ExecutionSnapshot>>;
    /// Read a completed prior run after the same session advances to a new run.
    fn load_run(&self, identity: &RunIdentity) -> Result<Option<ExecutionSnapshot>> {
        Ok(self
            .load(&identity.session_id)?
            .filter(|s| s.identity == *identity))
    }
    fn commit(&self, snapshot: &ExecutionSnapshot, expected_revision: u64) -> Result<()>;
    fn acquire_lease(
        &self,
        _session: &str,
        _worker: &str,
        _now_ms: u64,
        _ttl_ms: u64,
    ) -> Result<WorkerLease> {
        Err(unsupported_lease())
    }
    fn renew_lease(&self, _token: &WorkerLease, _now_ms: u64, _ttl_ms: u64) -> Result<WorkerLease> {
        Err(unsupported_lease())
    }
    fn release_lease(&self, _token: &WorkerLease) -> Result<()> {
        Err(unsupported_lease())
    }
    fn commit_with_lease(
        &self,
        _snapshot: &ExecutionSnapshot,
        _expected_revision: u64,
        _token: &WorkerLease,
        _now_ms: u64,
    ) -> Result<()> {
        Err(unsupported_lease())
    }
}
fn unsupported_lease() -> RuntimeError {
    RuntimeError::new(
        ErrorKind::Unsupported,
        "store does not support worker leases",
    )
}
fn validate(snapshot: &ExecutionSnapshot, expected: u64) -> Result<()> {
    if snapshot.schema_version != ExecutionSnapshot::VERSION
        || expected.checked_add(1) != Some(snapshot.revision)
        || snapshot.revision > i64::MAX as u64
    {
        return Err(RuntimeError::new(
            ErrorKind::InvalidInput,
            "snapshot version/revision mismatch",
        ));
    }
    Ok(())
}
fn check_fence(
    current: Option<&WorkerLease>,
    token: &WorkerLease,
    session: &str,
    now: u64,
) -> Result<()> {
    if token.session_id != session
        || !current.is_some_and(|c| lease::matches(c, token) && c.expires_at_ms > now)
    {
        return Err(lease::lease_conflict());
    }
    Ok(())
}
#[derive(Default)]
struct MemoryData {
    snapshots: HashMap<String, ExecutionSnapshot>,
    leases: HashMap<String, WorkerLease>,
    history: HashMap<String, ExecutionSnapshot>,
}
#[derive(Default)]
pub struct InMemorySessionStore(Mutex<MemoryData>);
impl SessionStore for InMemorySessionStore {
    fn load_run(&self, identity: &RunIdentity) -> Result<Option<ExecutionSnapshot>> {
        let data = self.0.lock().map_err(|_| storage())?;
        Ok(data
            .snapshots
            .get(&identity.session_id)
            .filter(|s| s.identity == *identity)
            .or_else(|| data.history.get(&serde_json::to_string(identity).unwrap()))
            .cloned())
    }
    fn load(&self, session: &str) -> Result<Option<ExecutionSnapshot>> {
        Ok(self
            .0
            .lock()
            .map_err(|_| storage())?
            .snapshots
            .get(session)
            .cloned())
    }
    fn commit(&self, snapshot: &ExecutionSnapshot, expected: u64) -> Result<()> {
        let mut data = self.0.lock().map_err(|_| storage())?;
        // Once a session uses fencing, no unleased writer may bypass it, even
        // between operations or after expiry. Keep the generation tombstone.
        if data.leases.contains_key(&snapshot.identity.session_id) {
            return Err(lease::lease_conflict());
        }
        memory_commit(&mut data, snapshot, expected)
    }
    fn acquire_lease(
        &self,
        session: &str,
        worker: &str,
        now: u64,
        ttl: u64,
    ) -> Result<WorkerLease> {
        let mut data = self.0.lock().map_err(|_| storage())?;
        let next = lease::next_lease(data.leases.get(session), session, worker, now, ttl)?;
        data.leases.insert(session.into(), next.clone());
        Ok(next)
    }
    fn renew_lease(&self, token: &WorkerLease, now: u64, ttl: u64) -> Result<WorkerLease> {
        let expires = lease::expiration(now, ttl)?;
        let mut data = self.0.lock().map_err(|_| storage())?;
        check_fence(
            data.leases.get(&token.session_id),
            token,
            &token.session_id,
            now,
        )?;
        let current = data.leases.get_mut(&token.session_id).unwrap();
        current.expires_at_ms = current.expires_at_ms.max(expires);
        Ok(current.clone())
    }
    fn release_lease(&self, token: &WorkerLease) -> Result<()> {
        let mut data = self.0.lock().map_err(|_| storage())?;
        let current = data
            .leases
            .get_mut(&token.session_id)
            .filter(|c| lease::matches(c, token))
            .ok_or_else(lease::lease_conflict)?;
        current.expires_at_ms = 0;
        Ok(())
    }
    fn commit_with_lease(
        &self,
        snapshot: &ExecutionSnapshot,
        expected: u64,
        token: &WorkerLease,
        now: u64,
    ) -> Result<()> {
        let mut data = self.0.lock().map_err(|_| storage())?;
        check_fence(
            data.leases.get(&token.session_id),
            token,
            &snapshot.identity.session_id,
            now,
        )?;
        memory_commit(&mut data, snapshot, expected)
    }
}
fn memory_commit(data: &mut MemoryData, snapshot: &ExecutionSnapshot, expected: u64) -> Result<()> {
    validate(snapshot, expected)?;
    if data
        .snapshots
        .get(&snapshot.identity.session_id)
        .map(|s| s.revision)
        .unwrap_or(0)
        != expected
    {
        return Err(conflict());
    }
    if let Some(previous) = data
        .snapshots
        .get(&snapshot.identity.session_id)
        .filter(|s| s.identity != snapshot.identity)
    {
        data.history.insert(
            serde_json::to_string(&previous.identity).unwrap(),
            previous.clone(),
        );
    }
    data.snapshots
        .insert(snapshot.identity.session_id.clone(), snapshot.clone());
    Ok(())
}

pub struct SqliteSessionStore(Mutex<rusqlite::Connection>);
fn storage() -> RuntimeError {
    RuntimeError::new(ErrorKind::Storage, "session store operation failed")
}
fn conflict() -> RuntimeError {
    RuntimeError::new(ErrorKind::Conflict, "session revision changed")
}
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
