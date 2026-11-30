//! L5 concurrency/stress coverage for the team execution ledger (T-300–305)
//! plus the bounded soak (P6.2).
//!
//! Everything here uses immediate/in-memory runners — no model, no network.

use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};

use super::events::{TeamEventSink, TeamExecutionEvent, TeamExecutionEventType};
use super::service::{TeamExecutionService, TeamRunner, MAX_TEAM_TASKS};
use super::task::{TeamCancelReason, TeamExecutionStatus, TeamStartRequest};

#[derive(Default)]
struct RecordingSink {
    events: Mutex<Vec<TeamExecutionEvent>>,
}

impl RecordingSink {
    fn count(&self, event_type: TeamExecutionEventType) -> usize {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .filter(|event| event.event_type == event_type)
            .count()
    }

    fn types_for(&self, task_id: &str) -> Vec<TeamExecutionEventType> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .filter(|event| event.task_id.as_deref() == Some(task_id))
            .map(|event| event.event_type)
            .collect()
    }
}

impl TeamEventSink for RecordingSink {
    fn publish(&self, event: TeamExecutionEvent) {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(event);
    }
}

/// A sink that queries the ledger while publishing (lock-order guard).
struct ReentrantSink {
    service: Mutex<Option<Weak<TeamExecutionService>>>,
}

impl ReentrantSink {
    fn attach(&self, service: &Arc<TeamExecutionService>) {
        *self
            .service
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::downgrade(service));
    }
}

impl TeamEventSink for ReentrantSink {
    fn publish(&self, event: TeamExecutionEvent) {
        let service = self
            .service
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .and_then(Weak::upgrade);
        if let Some(service) = service {
            let _ = service.list_open(&event.session_id);
            if let Some(task_id) = event.task_id.as_deref() {
                let _ = service.status(task_id);
            }
        }
    }
}

struct ImmediateRunner;

#[async_trait]
impl TeamRunner for ImmediateRunner {
    async fn run(&self, _session_id: &str, _message: Value) -> Result<Value, BaseError> {
        Ok(json!({"output": "ok"}))
    }
}

/// Sink that parks inside `publish` until the test releases it, proving the
/// ledger lock is not held across event delivery (P6.3 slow listener).
struct BlockingSink {
    entered: std::sync::mpsc::Sender<()>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl TeamEventSink for BlockingSink {
    fn publish(&self, _event: TeamExecutionEvent) {
        let _ = self.entered.send(());
        let _ = self
            .release
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .recv();
    }
}

struct FailingRunner;

#[async_trait]
impl TeamRunner for FailingRunner {
    async fn run(&self, _session_id: &str, _message: Value) -> Result<Value, BaseError> {
        Err(build_error(StatusCode::Error, "soak failure"))
    }
}

fn immediate() -> Arc<dyn TeamRunner> {
    Arc::new(ImmediateRunner)
}

fn failing() -> Arc<dyn TeamRunner> {
    Arc::new(FailingRunner)
}

fn request(session: &str) -> TeamStartRequest {
    TeamStartRequest::new("team", session, "sup", json!({"query": "soak"}))
}

fn service() -> (Arc<TeamExecutionService>, Arc<RecordingSink>) {
    let svc = Arc::new(TeamExecutionService::new());
    let sink = Arc::new(RecordingSink::default());
    let sink_ref: Arc<dyn TeamEventSink> = sink.clone();
    svc.set_event_sink(Some(sink_ref));
    (svc, sink)
}

/// T-300: cancel racing completion leaves exactly one terminal transition and
/// never more than one merge broadcast.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn team_t_300_cancel_vs_complete_never_double_terminates() {
    for index in 0..1_000 {
        let (svc, sink) = service();
        let session = format!("s-{index}");
        let handle = svc.start(immediate(), request(&session)).expect("start");
        let run_svc = Arc::clone(&svc);
        let task_id = handle.task_id.clone();
        let joined = tokio::spawn(async move {
            run_svc.run_task(&task_id).await;
        });
        if index % 2 == 1 {
            tokio::task::yield_now().await;
        }
        let _ = svc.cancel(&handle.task_id, TeamCancelReason::Explicit);
        joined.await.expect("run join");

        let status = svc.status(&handle.task_id).expect("status");
        assert!(matches!(
            status,
            TeamExecutionStatus::Completed | TeamExecutionStatus::Cancelled
        ));
        let merged = sink.count(TeamExecutionEventType::TeamMerged);
        let completed = sink.count(TeamExecutionEventType::TeamCompleted);
        let cancelled = sink.count(TeamExecutionEventType::TeamCancelled);
        let late = sink.count(TeamExecutionEventType::TeamLate);
        assert!(merged <= 1, "duplicate merged at iteration {index}");
        assert_eq!(
            completed + cancelled,
            1,
            "exactly one terminal event at iteration {index}: status={status:?}"
        );
        match status {
            TeamExecutionStatus::Completed => {
                assert_eq!(merged, 1);
                assert_eq!(cancelled, 0);
            }
            TeamExecutionStatus::Cancelled => {
                assert_eq!(merged, 0);
                assert_eq!(completed, 0);
                assert!(late <= 1);
            }
            _ => unreachable!(),
        }
    }
}

/// T-301: cancel racing a worker end is first-wins; the losing side becomes a
/// late result and no merge is ever produced.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn team_t_301_cancel_vs_worker_finish_is_first_wins() {
    for index in 0..1_000 {
        let (svc, sink) = service();
        let session = format!("w-{index}");
        let handle = svc.start(immediate(), request(&session)).expect("start");
        assert!(svc.agent_started(&session, "car-agent").is_some());

        let cancel_svc = Arc::clone(&svc);
        let finish_svc = Arc::clone(&svc);
        let cancel_task = handle.task_id.clone();
        let finish_session = session.clone();
        let cancel = tokio::spawn(async move {
            cancel_svc
                .cancel(&cancel_task, TeamCancelReason::Explicit)
                .expect("cancel")
        });
        let finish = tokio::spawn(async move {
            finish_svc.agent_finished(
                &finish_session,
                "car-agent",
                &Ok(json!({"output": "worker"})),
            );
        });
        let (cancelled, finished) = tokio::join!(cancel, finish);
        cancelled.expect("cancel join");
        finished.expect("finish join");

        assert_eq!(
            sink.count(TeamExecutionEventType::AgentCompleted)
                + sink.count(TeamExecutionEventType::TeamLate),
            1,
            "worker end must be reported exactly once at iteration {index}"
        );
        assert_eq!(sink.count(TeamExecutionEventType::TeamMerged), 0);
        assert_eq!(
            svc.status(&handle.task_id),
            Some(TeamExecutionStatus::Cancelled)
        );
    }
}

/// T-302: 100 sessions stay isolated; each has independent busy semantics.
#[tokio::test]
async fn team_t_302_concurrent_sessions_are_isolated() {
    let (svc, sink) = service();
    let mut handles = Vec::with_capacity(100);
    for index in 0..100 {
        let session = format!("iso-{index}");
        let handle = svc.start(immediate(), request(&session)).expect("start");
        let busy = svc.start(immediate(), request(&session)).expect_err("busy");
        assert!(busy.to_dict()["message"]
            .as_str()
            .unwrap_or_default()
            .contains("TEAM_BUSY"));
        handles.push((session, handle));
    }

    let runs: Vec<_> = handles
        .iter()
        .map(|(_, handle)| {
            let svc = Arc::clone(&svc);
            let task_id = handle.task_id.clone();
            async move {
                svc.run_task(&task_id).await;
            }
        })
        .collect();
    futures::future::join_all(runs).await;

    for (session, handle) in &handles {
        assert_eq!(
            svc.status(&handle.task_id),
            Some(TeamExecutionStatus::Completed)
        );
        assert!(svc.list_open(session).is_empty());
        assert_eq!(
            sink.types_for(&handle.task_id),
            vec![
                TeamExecutionEventType::TeamStarted,
                TeamExecutionEventType::TeamMerged,
                TeamExecutionEventType::TeamCompleted,
            ],
            "per-task events must not cross sessions"
        );
    }
}

/// T-303: 1000 turns (50 concurrently) preserve per-task event order and lose
/// nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn team_t_303_event_order_is_stable_across_many_turns() {
    let (svc, sink) = service();
    let mut turns = Vec::with_capacity(1_000);
    for index in 0..1_000 {
        let session = format!("order-{index}");
        let handle = svc.start(immediate(), request(&session)).expect("start");
        turns.push((session, handle.task_id));
    }

    for batch in turns.chunks(50) {
        let runs: Vec<_> = batch
            .iter()
            .map(|(_, task_id)| {
                let svc = Arc::clone(&svc);
                let task_id = task_id.clone();
                async move {
                    svc.run_task(&task_id).await;
                }
            })
            .collect();
        futures::future::join_all(runs).await;
    }

    for (session, task_id) in &turns {
        assert_eq!(
            sink.types_for(task_id),
            vec![
                TeamExecutionEventType::TeamStarted,
                TeamExecutionEventType::TeamMerged,
                TeamExecutionEventType::TeamCompleted,
            ],
            "event order/loss for {session}"
        );
    }
}

/// P6.3: a slow listener parks inside `publish`; ledger queries must still
/// return immediately (events are delivered outside the ledger lock).
#[test]
fn team_t_303_slow_sink_does_not_hold_the_ledger_lock() {
    let svc = Arc::new(TeamExecutionService::new());
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let sink = Arc::new(BlockingSink {
        entered: entered_tx,
        release: Mutex::new(release_rx),
    });
    svc.set_event_sink(Some(sink));

    let handle = svc.start(immediate(), request("slow")).expect("start");
    let run_svc = Arc::clone(&svc);
    let task_id = handle.task_id.clone();
    let run = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(run_svc.run_task(&task_id));
    });
    entered_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("sink must be entered");

    let (status_tx, status_rx) = std::sync::mpsc::channel();
    let query_svc = Arc::clone(&svc);
    let query_task = handle.task_id.clone();
    std::thread::spawn(move || {
        let _ = status_tx.send(query_svc.status(&query_task));
    });
    let status = status_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("status must not block while the sink is parked");
    assert_eq!(status, Some(TeamExecutionStatus::Running));

    for _ in 0..3 {
        release_tx.send(()).expect("release sink");
    }
    run.join().expect("run join");
    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Completed)
    );
}

/// T-304: a 10k-event storm does not starve completion.
#[tokio::test]
async fn team_t_304_event_storm_does_not_starve_completion() {
    let (svc, sink) = service();
    let handle = svc.start(immediate(), request("storm")).expect("start");
    for _ in 0..5_000 {
        assert!(svc.agent_started("storm", "car-agent").is_some());
        svc.agent_finished("storm", "car-agent", &Ok(json!({"output": "tick"})));
    }
    svc.run_task(&handle.task_id).await;

    assert_eq!(sink.count(TeamExecutionEventType::AgentStarted), 5_000);
    assert_eq!(sink.count(TeamExecutionEventType::AgentCompleted), 5_000);
    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Completed)
    );
}

/// T-305: mixed start/status/list/cancel/sweep from 8 workers finishes well
/// inside a 10s guard; the sink re-enters the ledger on every event.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn team_t_305_mixed_operations_finish_without_deadlock() {
    let svc = Arc::new(TeamExecutionService::new());
    let sink = Arc::new(ReentrantSink {
        service: Mutex::new(None),
    });
    sink.attach(&svc);
    let sink_ref: Arc<dyn TeamEventSink> = sink;
    svc.set_event_sink(Some(sink_ref));

    let mut workers = Vec::new();
    for worker in 0..8 {
        let svc = Arc::clone(&svc);
        workers.push(tokio::spawn(async move {
            for index in 0..500 {
                let session = format!("mix-{worker}-{index}");
                let handle = svc.start(immediate(), request(&session)).expect("start");
                let _ = svc.list_open(&session);
                let _ = svc.status(&handle.task_id);
                if index % 2 == 0 {
                    let _ = svc.cancel(&handle.task_id, TeamCancelReason::Explicit);
                } else {
                    svc.run_task(&handle.task_id).await;
                }
                let _ = svc.sweep(0);
            }
        }));
    }
    let all = futures::future::join_all(workers);
    tokio::time::timeout(Duration::from_secs(10), all)
        .await
        .expect("mixed operations must not deadlock");
}

/// P6.2 (bounded): 5000 turns stay under the capacity bound and TTL sweeps the
/// ledger clean.
#[tokio::test]
async fn team_t_306_soak_ledger_stays_bounded() {
    let (svc, _sink) = service();
    let mut last = String::new();
    for index in 0..5_000 {
        let session = format!("soak-{index}");
        let handle = svc.start(immediate(), request(&session)).expect("start");
        svc.run_task(&handle.task_id).await;
        last = handle.task_id;
    }
    assert_eq!(svc.status(&last), Some(TeamExecutionStatus::Completed));

    let now = super::service::now_ms() + 600_001;
    let removed = svc.sweep(now);
    assert!(removed > 0);
    assert!(removed <= MAX_TEAM_TASKS);
    assert_eq!(svc.status(&last), None, "TTL must remove terminal records");
}

/// P6.2 (manual): 30-minute soak with RSS/thread sampling.
///
/// ```text
/// cargo test -p openjiuwen-core --lib team_soak_30min -- --ignored --nocapture
/// ```
#[tokio::test]
#[ignore = "manual 30-minute soak; run with --ignored --nocapture"]
async fn team_soak_30min() {
    // TEAM_SOAK_SECONDS shortens the run for a smoke check of this test itself.
    let seconds = std::env::var("TEAM_SOAK_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(30 * 60);
    // No recorder sink: the soak must measure the ledger, not the observer.
    let svc = Arc::new(TeamExecutionService::new());
    let started = Instant::now();
    let mut turns: u64 = 0;
    let mut last_report = Instant::now();
    while started.elapsed() < Duration::from_secs(seconds) {
        let session = format!("soak-{turns}");
        let runner = if turns % 10 == 0 {
            failing()
        } else {
            immediate()
        };
        let handle = svc.start(runner, request(&session)).expect("start");
        if turns % 3 == 0 {
            let _ = svc.cancel(&handle.task_id, TeamCancelReason::Explicit);
        } else {
            svc.run_task(&handle.task_id).await;
        }
        turns += 1;
        if turns % 1_000 == 0 {
            let _ = svc.sweep(super::service::now_ms());
            if last_report.elapsed() >= Duration::from_secs(60) {
                last_report = Instant::now();
                report_process_stats(turns);
            }
        }
        if turns % 100 == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    report_process_stats(turns);
}

#[cfg(target_os = "linux")]
fn report_process_stats(turns: u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rss = status
        .lines()
        .find(|line| line.starts_with("VmRSS:"))
        .unwrap_or("VmRSS: n/a");
    let threads = status
        .lines()
        .find(|line| line.starts_with("Threads:"))
        .unwrap_or("Threads: n/a");
    println!("[soak] turns={turns} {rss} {threads}");
}

#[cfg(not(target_os = "linux"))]
fn report_process_stats(turns: u64) {
    println!("[soak] turns={turns} (RSS/thread sampling is Linux-only)");
}
