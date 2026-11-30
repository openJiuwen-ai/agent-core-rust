//! Session worker ownership. Fencing protects commits, not external OS effects.
use super::{store::SessionStore, *};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkerLease {
    pub session_id: String,
    pub worker_id: String,
    pub generation: u64,
    pub expires_at_ms: u64,
}

/// All workers sharing a store must use the same trusted epoch time source.
/// Tests can inject a clock without sleeping for lease expiry.
pub trait LeaseClock: Send + Sync {
    fn now_ms(&self) -> Result<u64>;
}
pub struct SystemLeaseClock;
impl LeaseClock for SystemLeaseClock {
    fn now_ms(&self) -> Result<u64> {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| u64::try_from(d.as_millis()).ok())
            .ok_or_else(|| RuntimeError::new(ErrorKind::Storage, "lease clock unavailable"))
    }
}

pub(crate) fn expiration(now: u64, ttl_ms: u64) -> Result<u64> {
    now.checked_add(ttl_ms)
        .filter(|end| ttl_ms > 0 && *end <= i64::MAX as u64)
        .ok_or_else(|| RuntimeError::new(ErrorKind::InvalidInput, "invalid lease duration/time"))
}
pub(crate) fn lease_conflict() -> RuntimeError {
    RuntimeError::new(ErrorKind::Conflict, "worker lease unavailable or lost")
}
pub(crate) fn matches(current: &WorkerLease, token: &WorkerLease) -> bool {
    current.session_id == token.session_id
        && current.worker_id == token.worker_id
        && current.generation == token.generation
}
pub(crate) fn next_lease(
    previous: Option<&WorkerLease>,
    session: &str,
    worker: &str,
    now: u64,
    ttl_ms: u64,
) -> Result<WorkerLease> {
    if session.trim().is_empty() || worker.trim().is_empty() {
        return Err(RuntimeError::new(
            ErrorKind::InvalidInput,
            "lease identity is empty",
        ));
    }
    let expires_at_ms = expiration(now, ttl_ms)?;
    if previous.is_some_and(|p| p.expires_at_ms > now) {
        return Err(lease_conflict());
    }
    let generation = previous
        .map_or(0, |p| p.generation)
        .checked_add(1)
        .filter(|g| *g <= i64::MAX as u64)
        .ok_or_else(lease_conflict)?;
    Ok(WorkerLease {
        session_id: session.into(),
        worker_id: worker.into(),
        generation,
        expires_at_ms,
    })
}

#[derive(Clone)]
pub(crate) struct LeaseConfig {
    pub worker_id: String,
    pub ttl_ms: u64,
    pub clock: Arc<dyn LeaseClock>,
}
impl LeaseConfig {
    pub fn new(worker_id: String, ttl: Duration, clock: Arc<dyn LeaseClock>) -> Result<Self> {
        let ttl_ms = u64::try_from(ttl.as_millis())
            .map_err(|_| RuntimeError::new(ErrorKind::InvalidInput, "invalid lease duration"))?;
        expiration(0, ttl_ms)?;
        if worker_id.trim().is_empty() || ttl_ms < 3 {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "worker ID and lease of at least 3ms required",
            ));
        }
        Ok(Self {
            worker_id,
            ttl_ms,
            clock,
        })
    }
}

/// Operation-scoped adapter; every save is fenced in the store transaction.
pub(crate) struct LeaseGuard {
    pub store: Arc<dyn SessionStore>,
    pub token: WorkerLease,
    pub config: LeaseConfig,
    pub cancel: Cancellation,
}
impl SessionStore for LeaseGuard {
    fn load_run(&self, identity: &RunIdentity) -> Result<Option<ExecutionSnapshot>> {
        self.store.load_run(identity)
    }
    fn load(&self, session: &str) -> Result<Option<ExecutionSnapshot>> {
        self.store.load(session)
    }
    fn commit(&self, snapshot: &ExecutionSnapshot, expected: u64) -> Result<()> {
        let result = self.config.clock.now_ms().and_then(|now| {
            self.store
                .commit_with_lease(snapshot, expected, &self.token, now)
        });
        if result.is_err() {
            // Stop local work even if this save fails before the next heartbeat.
            self.cancel.cancel();
        }
        result
    }
}
impl Drop for LeaseGuard {
    fn drop(&mut self) {
        // Best effort on return, error, or dropped future. On storage failure,
        // ownership remains bounded by expiry; never erase the fencing counter.
        let _ = self.store.release_lease(&self.token);
    }
}
impl LeaseGuard {
    pub async fn drive<T>(
        &self,
        ctx: &ToolExecutionContext,
        operation: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        let mut cancellation = CancelOnDrop {
            token: ctx.cancel.clone(),
            finished: false,
        };
        tokio::pin!(operation);
        let mut heartbeat = tokio::time::interval(Duration::from_millis(self.config.ttl_ms / 3));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                _ = heartbeat.tick() => {
                    let renewed = self.config.clock.now_ms().and_then(|now| {
                        self.store.renew_lease(&self.token, now, self.config.ttl_ms)
                    });
                    if let Err(error) = renewed {
                        ctx.cancel.cancel();
                        return Err(error);
                    }
                }
                result = &mut operation => {
                    cancellation.finished = true;
                    return result;
                }
            }
        }
    }
}

/// Aborting/dropping the worker future must also notify independently running
/// process adapters. Normal suspension/completion leaves the run token reusable.
struct CancelOnDrop {
    token: Cancellation,
    finished: bool,
}
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if !self.finished {
            self.token.cancel();
        }
    }
}
