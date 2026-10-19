//! The port of `openjiuwen/core/memory/dreaming/orchestrator.py` (98 lines) —
//! an idle-aware periodic background scheduler.
//!
//! `DreamingOrchestrator` owns one background task that wakes on a fixed
//! interval and runs a caller-supplied sweep. Before each sweep it asks an
//! optional "is the agent busy?" callback; when the agent is busy the cycle is
//! skipped and the loop simply waits again. `start`/`stop` are idempotent.
//!
//! # Divergences (documented)
//!
//! 1. `sweep_fn` / `busy_checker` are `Arc<dyn Fn…>` handles the caller owns
//!    and this struct shares (D6 去全局) — upstream's bare `Callable`s are not
//!    cloneable into the spawned task.
//! 2. Python has exceptions; Rust does not. Both callbacks therefore answer a
//!    `Result`: `sweep_fn -> Result<(), BaseError>` and
//!    `busy_checker -> Result<bool, BaseError>` (upstream: raises). An `Err`
//!    takes exactly the upstream `except Exception` path — logged, and the
//!    cycle proceeds (checker) or is abandoned (sweep).
//! 3. `asyncio.create_task` + `Task.cancel()` become `tokio::spawn` +
//!    [`CancellationToken`] (§5.3). `_running` is an [`AtomicBool`] because the
//!    loop reads it from a second task; upstream's single-threaded event loop
//!    needed no atomic.
//! 4. Cancellation has no `CancelledError`. The loop *returns* where upstream
//!    re-raises, and `_tick`'s `except CancelledError: raise` has no
//!    counterpart (cancellation is owned by the loop's `select!`). The "loop
//!    cancelled" error line is emitted once, from [`DreamingOrchestrator::stop`],
//!    where upstream emitted it twice (loop *and* stop).
//! 5. `initial_delay_seconds` is an instance field settable through
//!    [`DreamingOrchestrator::with_initial_delay`], replacing upstream's
//!    hard-coded `120.0` — the seam upstream's own tests reach by monkeypatching
//!    `asyncio.sleep`.
//! 6. `_loop`'s `except Exception` (which could only ever catch a failing
//!    `asyncio.sleep`) has no counterpart: `tokio::time::sleep` cannot fail, so
//!    the loop cannot die of an unexpected error.
//! 7. `health` answers a [`DreamingHealth`] struct, not a `dict`.
//! 8. `logger.exception` writes a traceback in Python; [`log::error!`] has no
//!    traceback channel, so only the message is kept.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::common::exception::BaseError;

/// Initial delay before the first tick (`orchestrator.py:65`), "wait for
/// process to settle".
pub const INITIAL_DELAY_SECONDS: f64 = 120.0;

/// The interval is clamped from below (`orchestrator.py:41`).
pub const MIN_INTERVAL_SECONDS: f64 = 60.0;

/// The default orchestrator name (`orchestrator.py:38`).
pub const DEFAULT_NAME: &str = "dreaming";

/// `sweep_fn: Callable[[], Awaitable[None]]` — the work of one dream cycle.
pub type SweepFn = Arc<dyn Fn() -> BoxFuture<'static, Result<(), BaseError>> + Send + Sync>;

/// `busy_checker: Callable[[], bool] | None` — "is the agent busy right now?".
pub type BusyChecker = Arc<dyn Fn() -> Result<bool, BaseError> + Send + Sync>;

/// `health` — a snapshot of the orchestrator's state (`orchestrator.py:49`).
#[derive(Clone, Debug, PartialEq)]
pub struct DreamingHealth {
    /// Whether the background loop is running.
    pub running: bool,
    /// The clamped sweep interval, in seconds.
    pub interval_seconds: f64,
}

/// Idle-aware periodic dreaming service (`orchestrator.py:15`).
///
/// Lifecycle: [`start`](Self::start) spawns the loop,
/// [`stop`](Self::stop) cancels it. Both are idempotent.
pub struct DreamingOrchestrator {
    sweep_fn: SweepFn,
    interval_seconds: f64,
    initial_delay_seconds: f64,
    busy_checker: Option<BusyChecker>,
    name: String,
    /// `self._running` — an atomic because the loop task reads it.
    running: AtomicBool,
    /// `self._task` — cleared by `stop`.
    task: Mutex<Option<JoinHandle<()>>>,
    /// The knob `stop` pulls to end the loop's current sleep.
    cancel: Mutex<Option<CancellationToken>>,
}

impl DreamingOrchestrator {
    /// `__init__` (`orchestrator.py:31`) — the interval is clamped to
    /// [`MIN_INTERVAL_SECONDS`].
    pub fn new(
        sweep_fn: SweepFn,
        interval_seconds: f64,
        busy_checker: Option<BusyChecker>,
        name: impl Into<String>,
    ) -> Self {
        Self {
            sweep_fn,
            interval_seconds: interval_seconds.max(MIN_INTERVAL_SECONDS),
            initial_delay_seconds: INITIAL_DELAY_SECONDS,
            busy_checker,
            name: name.into(),
            running: AtomicBool::new(false),
            task: Mutex::new(None),
            cancel: Mutex::new(None),
        }
    }

    /// Override the initial delay (divergence 5) — the seam upstream's tests
    /// reach by patching `asyncio.sleep`.
    pub fn with_initial_delay(mut self, seconds: f64) -> Self {
        self.initial_delay_seconds = seconds;
        self
    }

    /// `health` (`orchestrator.py:49`).
    pub fn health(&self) -> DreamingHealth {
        DreamingHealth {
            running: self.is_running(),
            interval_seconds: self.interval_seconds,
        }
    }

    /// `self._name`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// `self._interval` — the clamped value.
    pub fn interval_seconds(&self) -> f64 {
        self.interval_seconds
    }

    /// `self._running`.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// `start` (`orchestrator.py:53`) — idempotent; the second call is a no-op.
    pub async fn start(self: &Arc<Self>) {
        // Python checked-then-set on a single-threaded loop; `swap` gives the
        // same "only the first caller proceeds" guarantee across tasks.
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let cancel = CancellationToken::new();
        *self.cancel.lock().expect("lock") = Some(cancel.clone());
        let me = Arc::clone(self);
        let handle = tokio::spawn(async move { me.run_loop(cancel).await });
        *self.task.lock().expect("lock") = Some(handle);
        log::info!(
            "[{}] Orchestrator started, interval {:.0}s",
            self.name,
            self.interval_seconds
        );
    }

    /// `stop` (`orchestrator.py:60`) — idempotent; a never-started orchestrator
    /// is a no-op.
    pub async fn stop(&self) {
        if !self.running.swap(false, Ordering::SeqCst) {
            return;
        }
        let handle = self.task.lock().expect("lock").take();
        let cancelled = self.cancel.lock().expect("lock").take();
        if let Some(token) = cancelled {
            token.cancel();
        }
        // Upstream swallowed the `CancelledError` here and logged it; the port
        // has no cancellation exception, so a clean join is the whole story.
        if let Some(handle) = handle {
            let _ = handle.await;
            log::error!("[{}] loop task cancelled during stop", self.name);
        }
        log::info!("[{}] Orchestrator stopped", self.name);
    }

    /// `_loop` (`orchestrator.py:74`).
    async fn run_loop(self: Arc<Self>, cancel: CancellationToken) {
        if cancelled_sleep(self.initial_delay_seconds, &cancel).await {
            return;
        }
        while self.running.load(Ordering::SeqCst) {
            self.tick().await;
            if cancelled_sleep(self.interval_seconds, &cancel).await {
                return;
            }
        }
    }

    /// `_tick` (`orchestrator.py:86`) — one cycle: busy backoff, then the sweep.
    ///
    /// Errors are logged and swallowed, exactly as upstream's `except Exception`
    /// clauses do; the loop keeps going.
    async fn tick(&self) {
        if let Some(checker) = &self.busy_checker {
            match checker() {
                Ok(true) => {
                    log::info!("[{}] agent busy, delay sweep", self.name);
                    return;
                }
                Ok(false) => {}
                Err(err) => {
                    log::warn!(
                        "[{}] busy_checker raised exception, skipping check: {err}",
                        self.name
                    );
                }
            }
        }

        log::info!("[{}] start sweep", self.name);
        match (self.sweep_fn)().await {
            Ok(()) => log::info!("[{}] sweep completed", self.name),
            Err(err) => log::error!("[{}] sweep exception: {err}", self.name),
        }
    }
}

/// `await asyncio.sleep(seconds)` raced against cancellation. `true` means the
/// sleep was cancelled (the caller should unwind).
async fn cancelled_sleep(seconds: f64, cancel: &CancellationToken) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs_f64(seconds)) => false,
        _ = cancel.cancelled() => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    use crate::common::exception::{StatusCode, StatusCodeTemplate};

    /// The port's stand-in for the exceptions upstream's mocks raise.
    fn failure(message: &str) -> BaseError {
        StatusCodeTemplate::new(StatusCode::MemoryGetMemoryExecutionError).build(message)
    }

    /// A sweep that counts its invocations — the port's stand-in for upstream's
    /// `AsyncMock` call assertions.
    fn counting_sweep() -> (SweepFn, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let inner = Arc::clone(&count);
        let sweep: SweepFn = Arc::new(move || {
            let inner = Arc::clone(&inner);
            Box::pin(async move {
                inner.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
        });
        (sweep, count)
    }

    fn no_busy_checker() -> Option<BusyChecker> {
        None
    }

    fn fixed_busy(answer: bool) -> Option<BusyChecker> {
        Some(Arc::new(move || Ok(answer)))
    }

    #[tokio::test]
    async fn the_constructor_defaults_match_upstreams() {
        let (sweep, _) = counting_sweep();
        let orch = DreamingOrchestrator::new(sweep, 3600.0, None, DEFAULT_NAME);
        assert_eq!(orch.name(), DEFAULT_NAME);
        assert!(!orch.is_running());
        assert!(orch.task.lock().expect("lock").is_none());
        assert!(orch.busy_checker.is_none());
        assert_eq!(orch.initial_delay_seconds, INITIAL_DELAY_SECONDS);
    }

    #[tokio::test]
    async fn the_interval_is_clamped_from_below() {
        let (sweep, _) = counting_sweep();
        let low = DreamingOrchestrator::new(Arc::clone(&sweep), 10.0, None, DEFAULT_NAME);
        assert_eq!(low.interval_seconds(), MIN_INTERVAL_SECONDS);

        let ok = DreamingOrchestrator::new(sweep, 120.0, None, DEFAULT_NAME);
        assert_eq!(ok.interval_seconds(), 120.0);
    }

    #[tokio::test]
    async fn the_health_reports_running_and_interval() {
        let (sweep, _) = counting_sweep();
        let orch = DreamingOrchestrator::new(sweep, 3600.0, None, DEFAULT_NAME);
        assert_eq!(
            orch.health(),
            DreamingHealth {
                running: false,
                interval_seconds: 3600.0
            }
        );
    }

    #[tokio::test]
    async fn start_marks_running_and_spawns_a_task() {
        let (sweep, _) = counting_sweep();
        let orch = Arc::new(DreamingOrchestrator::new(sweep, 60.0, None, DEFAULT_NAME));
        orch.start().await;
        assert!(orch.is_running());
        assert!(orch.task.lock().expect("lock").is_some());
        orch.stop().await;
    }

    #[tokio::test]
    async fn start_is_idempotent() {
        let (sweep, _) = counting_sweep();
        let orch = Arc::new(DreamingOrchestrator::new(sweep, 60.0, None, DEFAULT_NAME));
        orch.start().await;
        let first = orch.task.lock().expect("lock").as_ref().map(|h| h.id());
        orch.start().await;
        let second = orch.task.lock().expect("lock").as_ref().map(|h| h.id());
        assert_eq!(first, second, "the second start must not respawn the loop");
        orch.stop().await;
    }

    #[tokio::test]
    async fn stop_clears_running_and_the_task() {
        let (sweep, _) = counting_sweep();
        let orch = Arc::new(DreamingOrchestrator::new(sweep, 60.0, None, DEFAULT_NAME));
        orch.start().await;
        orch.stop().await;
        assert!(!orch.is_running());
        assert!(orch.task.lock().expect("lock").is_none());
    }

    #[tokio::test]
    async fn stop_is_idempotent_and_a_no_op_before_start() {
        let (sweep, _) = counting_sweep();
        let orch = Arc::new(DreamingOrchestrator::new(sweep, 60.0, None, DEFAULT_NAME));
        orch.stop().await;
        assert!(!orch.is_running());
        orch.start().await;
        orch.stop().await;
        orch.stop().await;
        assert!(!orch.is_running());
    }

    #[tokio::test]
    async fn stop_during_the_initial_delay_never_sweeps() {
        let (sweep, count) = counting_sweep();
        let orch = Arc::new(DreamingOrchestrator::new(sweep, 60.0, None, DEFAULT_NAME));
        orch.start().await;
        tokio::time::sleep(Duration::from_millis(10)).await;
        orch.stop().await;
        assert_eq!(count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn a_tick_runs_the_sweep_without_a_busy_checker() {
        let (sweep, count) = counting_sweep();
        let orch = DreamingOrchestrator::new(sweep, 60.0, no_busy_checker(), DEFAULT_NAME);
        orch.tick().await;
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_busy_agent_defers_the_sweep() {
        let (sweep, count) = counting_sweep();
        let orch = DreamingOrchestrator::new(sweep, 60.0, fixed_busy(true), DEFAULT_NAME);
        orch.tick().await;
        assert_eq!(count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn an_idle_agent_lets_the_sweep_run() {
        let (sweep, count) = counting_sweep();
        let orch = DreamingOrchestrator::new(sweep, 60.0, fixed_busy(false), DEFAULT_NAME);
        orch.tick().await;
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_failing_busy_checker_does_not_block_the_sweep() {
        let (sweep, count) = counting_sweep();
        let checker: BusyChecker = Arc::new(|| Err(failure("checker crash")));
        let orch = DreamingOrchestrator::new(sweep, 60.0, Some(checker), DEFAULT_NAME);
        orch.tick().await;
        assert_eq!(
            count.load(Ordering::SeqCst),
            1,
            "a broken checker is logged, not fatal (upstream: except Exception → warning)"
        );
    }

    #[tokio::test]
    async fn a_failing_sweep_does_not_escape_the_tick() {
        let sweep: SweepFn = Arc::new(|| Box::pin(async { Err(failure("sweep failure")) }));
        let orch = DreamingOrchestrator::new(sweep, 60.0, no_busy_checker(), DEFAULT_NAME);
        // The upstream test asserts the ERROR log line; there is no log sink in
        // this crate, so the observable contract pinned here is that the error
        // is swallowed rather than propagated out of the tick.
        orch.tick().await;
        orch.tick().await;
    }

    // `start_paused`: tokio's virtual clock. The loop's `tokio::time::sleep`
    // calls (and this test's own sleep) auto-advance the paused clock, so the
    // tick cadence is deterministic and the test is instant — no wall-clock
    // waiting that flakes under a loaded test runner.
    #[tokio::test(start_paused = true)]
    async fn the_loop_sweeps_once_the_initial_delay_elapses() {
        let (sweep, count) = counting_sweep();
        let orch = Arc::new(
            DreamingOrchestrator::new(sweep, 60.0, no_busy_checker(), DEFAULT_NAME)
                .with_initial_delay(0.005),
        );
        // Bypass the clamp the way upstream's own loop test does.
        let orch = {
            let mut inner = Arc::into_inner(orch).expect("sole owner");
            inner.interval_seconds = 0.005;
            Arc::new(inner)
        };
        orch.start().await;
        tokio::time::sleep(Duration::from_millis(40)).await;
        orch.stop().await;
        assert!(
            count.load(Ordering::SeqCst) >= 2,
            "the loop should tick repeatedly, saw {}",
            count.load(Ordering::SeqCst)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_loop_stops_ticking_once_stopped() {
        let (sweep, count) = counting_sweep();
        let orch = {
            let mut inner = DreamingOrchestrator::new(sweep, 60.0, no_busy_checker(), DEFAULT_NAME)
                .with_initial_delay(0.005);
            inner.interval_seconds = 0.005;
            Arc::new(inner)
        };
        orch.start().await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        orch.stop().await;
        let settled = count.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(count.load(Ordering::SeqCst), settled);
    }

    #[tokio::test]
    async fn a_custom_name_is_kept() {
        let (sweep, _) = counting_sweep();
        let orch = Arc::new(DreamingOrchestrator::new(
            sweep,
            60.0,
            no_busy_checker(),
            "code-dreaming",
        ));
        assert_eq!(orch.name(), "code-dreaming");
        orch.start().await;
        assert_eq!(orch.name(), "code-dreaming");
        orch.stop().await;
    }
}
