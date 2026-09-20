use super::*;
use openjiuwen_harness::runtime::lease::{LeaseClock, WorkerLease};
use std::{
    sync::atomic::{AtomicBool, AtomicU64},
    time::Duration,
};

struct Clock(AtomicU64);
impl Clock {
    fn new() -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(1000)))
    }
    fn set(&self, now: u64) {
        self.0.store(now, Ordering::SeqCst);
    }
}
impl LeaseClock for Clock {
    fn now_ms(&self) -> Result<u64> {
        Ok(self.0.load(Ordering::SeqCst))
    }
}
fn leased(
    store: Arc<dyn SessionStore>,
    count: &Arc<AtomicUsize>,
    clock: Arc<Clock>,
    worker: &str,
) -> DurableToolExecutor {
    executor(store, count)
        .with_worker_lease(worker, Duration::from_millis(300), clock)
        .unwrap()
}

#[test]
fn lease_store_contract_memory_and_sqlite() {
    let temp = Temp::new();
    let stores: Vec<Arc<dyn SessionStore>> = vec![
        Arc::new(InMemorySessionStore::default()),
        Arc::new(SqliteSessionStore::open(temp.0.join("contract.db")).unwrap()),
    ];
    for store in stores {
        assert!(store.acquire_lease("s", "a", 100, 0).is_err());
        assert!(store.acquire_lease("s", "a", u64::MAX, 100).is_err());
        assert!(store.acquire_lease("", "a", 100, 100).is_err());
        let first = store.acquire_lease("s", "a", 100, 100).unwrap();
        assert_eq!(first.generation, 1);
        assert!(store.acquire_lease("s", "a", 101, 100).is_err()); // Not reentrant.
        assert!(store.acquire_lease("s", "b", 199, 100).is_err());
        let other = store.acquire_lease("other", "b", 101, 100).unwrap();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        snapshot.revision = 1;
        assert!(store.commit(&snapshot, 0).is_err());
        assert!(store.commit_with_lease(&snapshot, 0, &other, 101).is_err());
        store.commit_with_lease(&snapshot, 0, &first, 101).unwrap();
        assert!(store.commit_with_lease(&snapshot, 0, &first, 102).is_err()); // Still CAS.
        let renewed = store.renew_lease(&first, 150, 100).unwrap();
        assert_eq!(renewed.expires_at_ms, 250);
        assert!(store.acquire_lease("s", "b", 200, 100).is_err());
        assert!(store.renew_lease(&first, 250, 100).is_err()); // Expiry cannot resurrect.
        snapshot.revision = 2;
        assert!(store.commit_with_lease(&snapshot, 1, &first, 250).is_err());
        let second = store.acquire_lease("s", "b", 250, 100).unwrap();
        assert_eq!(second.generation, first.generation + 1);
        assert!(store.release_lease(&first).is_err());
        assert!(store.renew_lease(&first, 251, 100).is_err());
        assert!(store.commit_with_lease(&snapshot, 1, &first, 251).is_err());
        store.commit_with_lease(&snapshot, 1, &second, 251).unwrap();
        store.release_lease(&second).unwrap();
        snapshot.revision = 3;
        assert!(store.commit(&snapshot, 2).is_err()); // No downgrade after release.
        assert!(store.commit_with_lease(&snapshot, 2, &second, 252).is_err());
        let third = store.acquire_lease("s", "b", 252, 100).unwrap();
        assert_eq!(third.generation, second.generation + 1);
        assert!(store.release_lease(&second).is_err()); // ABA with identical worker ID.
        assert_eq!(store.load("s").unwrap().unwrap().revision, 2);
    }
}

#[test]
fn sqlite_lease_race_restart_and_generation_persistence() {
    let temp = Temp::new();
    let db = temp.0.join("race.db");
    let stores: Vec<_> = (0..2)
        .map(|_| SqliteSessionStore::open(&db).unwrap())
        .collect();
    let barrier = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let handles: Vec<_> = stores
            .into_iter()
            .enumerate()
            .map(|(i, store)| {
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    store.acquire_lease("s", &format!("worker-{i}"), 100, 100)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| r.as_ref().is_err_and(|e| e.kind == ErrorKind::Conflict))
            .count(),
        1
    );
    let first = results.into_iter().find_map(|r| r.ok()).unwrap();
    let reopened = SqliteSessionStore::open(&db).unwrap();
    assert!(reopened.acquire_lease("s", "restart", 199, 100).is_err());
    let second = reopened.acquire_lease("s", "restart", 200, 100).unwrap();
    assert!(reopened.release_lease(&first).is_err());
    reopened.release_lease(&second).unwrap();
    drop(reopened);
    let reopened = SqliteSessionStore::open(&db).unwrap();
    assert_eq!(
        reopened
            .acquire_lease("s", "restart", 200, 100)
            .unwrap()
            .generation,
        second.generation + 1
    );
}

#[tokio::test]
async fn leased_approval_releases_ownership_and_can_resume_on_another_worker() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let clock = Clock::new();
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(SqliteSessionStore::open(temp.0.join("approval.db")).unwrap());
    let first = leased(store.clone(), &count, clock.clone(), "one");
    let waiting = first
        .start(&ctx, vec![ToolCall::new("pause", "write", "{}")])
        .await
        .unwrap();
    assert_eq!(waiting.state, RunState::WaitingInput);
    let second = leased(store.clone(), &count, clock.clone(), "two");
    assert_eq!(
        second
            .resume(&ctx, "stale-interrupt", "bad-reply", true)
            .await
            .unwrap_err()
            .kind,
        ErrorKind::InvalidInput
    );
    assert!(!ctx.cancel.is_cancelled()); // Invalid input is not lost ownership.
    let done = second
        .resume(&ctx, &waiting.pending.unwrap().id, "reply", true)
        .await
        .unwrap();
    assert_eq!(done.state, RunState::Completed);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let mut next = ctx.clone();
    next.identity.run_id = "next-run".into();
    assert_eq!(
        executor(store.clone(), &count)
            .start(&next, vec![])
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert_eq!(
        second.start(&next, vec![]).await.unwrap().state,
        RunState::Completed
    );
}

struct BlockingTool {
    count: Arc<AtomicUsize>,
    started: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}
#[async_trait]
impl ContextualTool for BlockingTool {
    fn name(&self) -> &str {
        "write"
    }
    async fn invoke(&self, ctx: &ToolExecutionContext, args: Value) -> Result<Value> {
        let result = Writer(self.count.clone()).invoke(ctx, args).await?;
        self.started.notify_one();
        self.release.notified().await;
        Ok(result)
    }
}
fn blocked_executor(
    store: Arc<dyn SessionStore>,
    count: &Arc<AtomicUsize>,
    clock: Arc<Clock>,
    started: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
) -> DurableToolExecutor {
    DurableToolExecutor::new(
        store,
        Arc::new(Gate),
        vec![Arc::new(BlockingTool {
            count: count.clone(),
            started,
            release,
        })],
    )
    .unwrap()
    .with_worker_lease("blocked", Duration::from_millis(300), clock)
    .unwrap()
}
async fn notified(notify: &tokio::sync::Notify) {
    tokio::time::timeout(Duration::from_secs(3), notify.notified())
        .await
        .unwrap();
}

#[tokio::test]
async fn live_worker_excludes_recovery_and_drop_preserves_uncertain_effect() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let clock = Clock::new();
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(SqliteSessionStore::open(temp.0.join("running.db")).unwrap());
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let ex = blocked_executor(
        store.clone(),
        &count,
        clock.clone(),
        started.clone(),
        release,
    );
    let worker_ctx = ctx.clone();
    let task = tokio::spawn(async move {
        ex.start(&worker_ctx, vec![ToolCall::new("one", "write", "{}")])
            .await
    });
    notified(&started).await;
    let observer = leased(store.clone(), &count, clock, "observer");
    assert_eq!(observer.snapshot(&ctx).unwrap().state, RunState::Running);
    assert_eq!(
        observer.recover(&ctx).unwrap_err().kind,
        ErrorKind::Conflict
    );
    assert_eq!(
        observer.continue_queued(&ctx).await.unwrap_err().kind,
        ErrorKind::Conflict
    );
    assert!(executor(store, &count).recover(&ctx).is_err()); // Legacy bypass blocked.
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled()); // Drop releases the lease.
    assert!(ctx.cancel.is_cancelled()); // Independent process adapters are notified.
    let mut ctx = ctx;
    ctx.cancel = Cancellation::default(); // A restarted worker has a new local token.
    let uncertain = observer.recover(&ctx).unwrap();
    assert_eq!(uncertain.state, RunState::RecoveryRequired);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    observer
        .resolve_recovery(
            &ctx,
            recovery_request(&uncertain, RecoveryResolution::VerifiedSuccess(Value::Null)),
        )
        .unwrap();
    assert_eq!(
        observer.continue_queued(&ctx).await.unwrap().state,
        RunState::Completed
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn takeover_fences_old_result_commit_and_requires_verification() {
    let temp = Temp::new();
    let mut ctx = context(&temp.0);
    let events = Arc::new(RecordedEvents::default());
    ctx.events = Some(events.clone());
    let clock = Clock::new();
    let count = Arc::new(AtomicUsize::new(0));
    let db = temp.0.join("takeover.db");
    let store = Arc::new(SqliteSessionStore::open(&db).unwrap());
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let ex = blocked_executor(
        store,
        &count,
        clock.clone(),
        started.clone(),
        release.clone(),
    );
    let worker_ctx = ctx.clone();
    let task = tokio::spawn(async move {
        ex.start(&worker_ctx, vec![ToolCall::new("one", "write", "{}")])
            .await
    });
    notified(&started).await;
    clock.set(1300); // Exact expiry, while old tool future is still alive.
    let next = leased(
        Arc::new(SqliteSessionStore::open(&db).unwrap()),
        &count,
        clock,
        "next",
    );
    let uncertain = next.recover(&ctx).unwrap();
    assert_eq!(uncertain.state, RunState::RecoveryRequired);
    assert!(next.continue_queued(&ctx).await.is_err());
    release.notify_one();
    assert_eq!(task.await.unwrap().unwrap_err().kind, ErrorKind::Conflict);
    assert!(!events
        .0
        .lock()
        .unwrap()
        .iter()
        .any(|e| e == "tool_finished" || e == "completed"));
    assert_eq!(next.snapshot(&ctx).unwrap().revision, uncertain.revision);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

struct MonitoredStore {
    base: Arc<dyn SessionStore>,
    fail: AtomicBool,
    renewed: tokio::sync::Notify,
}
impl SessionStore for MonitoredStore {
    fn load(&self, session: &str) -> Result<Option<ExecutionSnapshot>> {
        self.base.load(session)
    }
    fn commit(&self, s: &ExecutionSnapshot, expected: u64) -> Result<()> {
        self.base.commit(s, expected)
    }
    fn acquire_lease(
        &self,
        session: &str,
        worker: &str,
        now: u64,
        ttl: u64,
    ) -> Result<WorkerLease> {
        self.base.acquire_lease(session, worker, now, ttl)
    }
    fn renew_lease(&self, token: &WorkerLease, now: u64, ttl: u64) -> Result<WorkerLease> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(RuntimeError::new(ErrorKind::Storage, "heartbeat failure"));
        }
        let renewed = self.base.renew_lease(token, now, ttl)?;
        self.renewed.notify_one();
        Ok(renewed)
    }
    fn release_lease(&self, token: &WorkerLease) -> Result<()> {
        self.base.release_lease(token)
    }
    fn commit_with_lease(
        &self,
        s: &ExecutionSnapshot,
        expected: u64,
        token: &WorkerLease,
        now: u64,
    ) -> Result<()> {
        self.base.commit_with_lease(s, expected, token, now)
    }
}
#[tokio::test]
async fn heartbeat_renews_then_storage_failure_cancels_worker_without_success() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let clock = Clock::new();
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(MonitoredStore {
        base: Arc::new(InMemorySessionStore::default()),
        fail: AtomicBool::new(false),
        renewed: tokio::sync::Notify::new(),
    });
    let started = Arc::new(tokio::sync::Notify::new());
    let ex = blocked_executor(
        store.clone(),
        &count,
        clock.clone(),
        started.clone(),
        Arc::new(tokio::sync::Notify::new()),
    );
    let worker_ctx = ctx.clone();
    let task = tokio::spawn(async move {
        ex.start(&worker_ctx, vec![ToolCall::new("one", "write", "{}")])
            .await
    });
    notified(&started).await;
    notified(&store.renewed).await; // Consume initial renewal notification.
    clock.set(1200);
    notified(&store.renewed).await; // Heartbeat extends expiry from 1300 to 1500.
    assert_eq!(
        store
            .acquire_lease("s", "competitor", 1300, 300)
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    store.fail.store(true, Ordering::SeqCst);
    let result = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.unwrap_err().kind, ErrorKind::Storage);
    assert!(ctx.cancel.is_cancelled());
    let saved = store.load("s").unwrap().unwrap();
    assert_eq!(saved.in_flight.as_deref(), Some("one"));
    assert!(saved.completed.is_empty());
    assert_eq!(count.load(Ordering::SeqCst), 1);
    // Failed heartbeat releases ownership, but cannot prove/erase an external effect.
    let next = leased(store.base.clone(), &count, clock, "next");
    assert_eq!(
        next.recover(&ctx).unwrap().state,
        RunState::RecoveryRequired
    );
}

#[tokio::test]
async fn leased_executor_rejects_unsupported_store_before_side_effect() {
    let temp = Temp::new();
    let count = Arc::new(AtomicUsize::new(0));
    let ex = leased(
        Arc::new(FaultStore {
            base: InMemorySessionStore::default(),
            fail_at: 99,
        }),
        &count,
        Clock::new(),
        "worker",
    );
    assert_eq!(
        ex.start(&context(&temp.0), vec![ToolCall::new("one", "write", "{}")])
            .await
            .unwrap_err()
            .kind,
        ErrorKind::Unsupported
    );
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert!(!temp.0.join("result").exists());
}

struct BlockingGate(Arc<tokio::sync::Notify>);
#[async_trait]
impl ToolGate for BlockingGate {
    async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
        self.0.notify_one();
        std::future::pending().await
    }
}
#[tokio::test]
async fn expired_lease_during_gate_never_invokes_tool_and_safe_position_continues() {
    let temp = Temp::new();
    let ctx = context(&temp.0);
    let clock = Clock::new();
    let count = Arc::new(AtomicUsize::new(0));
    let store = Arc::new(InMemorySessionStore::default());
    let entered = Arc::new(tokio::sync::Notify::new());
    let ex = DurableToolExecutor::new(
        store.clone(),
        Arc::new(BlockingGate(entered.clone())),
        vec![Arc::new(Writer(count.clone()))],
    )
    .unwrap()
    .with_worker_lease("blocked-gate", Duration::from_millis(300), clock.clone())
    .unwrap();
    let worker_ctx = ctx.clone();
    let task = tokio::spawn(async move {
        ex.start(&worker_ctx, vec![ToolCall::new("one", "write", "{}")])
            .await
    });
    notified(&entered).await;
    clock.set(1300);
    let error = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Conflict);
    assert!(ctx.cancel.is_cancelled());
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert!(!temp.0.join("result").exists());
    let mut next_ctx = ctx.clone();
    next_ctx.cancel = Cancellation::default();
    let next = leased(store, &count, clock, "new-worker");
    let saved = next.recover(&next_ctx).unwrap();
    assert_eq!(saved.state, RunState::Queued);
    assert!(saved.in_flight.is_none());
    assert_eq!(
        next.continue_queued(&next_ctx).await.unwrap().state,
        RunState::Completed
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
