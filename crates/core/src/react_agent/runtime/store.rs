use super::{
    lease::{self, WorkerLease},
    *,
};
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
    /// Revision of the session's current snapshot without deserializing it.
    /// Observers polling for changes use this to skip a full `load_run` when
    /// nothing has been committed. `None` means the store cannot answer
    /// cheaply and callers must fall back to reading the snapshot.
    fn load_revision(&self, _session: &str) -> Result<Option<u64>> {
        Ok(None)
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
// 以下三个共享件 + `storage`/`conflict` 由 `store_sqlite.rs`（随 `store-sqlite`
// 刀）复用，故对同父模块可见（§4.4 的拆文件）。
pub(super) fn validate(snapshot: &ExecutionSnapshot, expected: u64) -> Result<()> {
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
pub(super) fn check_fence(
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

pub(super) fn storage() -> RuntimeError {
    RuntimeError::new(ErrorKind::Storage, "session store operation failed")
}
pub(super) fn conflict() -> RuntimeError {
    RuntimeError::new(ErrorKind::Conflict, "session revision changed")
}
