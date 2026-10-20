use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::Semaphore;

use crate::common::exception::{build_error, BaseError, StatusCode};

use super::events::{TeamEventSink, TeamExecutionEvent, TeamExecutionEventType};
use super::service::{TeamExecutionService, TeamRunner, MAX_TEAM_TASKS};
use super::task::{LatePolicy, TeamCancelReason, TeamExecutionStatus, TeamStartRequest};

struct RecordingSink {
    events: Mutex<Vec<TeamExecutionEvent>>,
}

impl Default for RecordingSink {
    fn default() -> Self {
        Self {
            events: Mutex::new(Vec::new()),
        }
    }
}

impl RecordingSink {
    fn take(&self) -> Vec<TeamExecutionEvent> {
        std::mem::take(
            &mut *self
                .events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    fn types(&self) -> Vec<TeamExecutionEventType> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|event| event.event_type)
            .collect()
    }

    fn find(&self, event_type: TeamExecutionEventType) -> Option<TeamExecutionEvent> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .find(|event| event.event_type == event_type)
            .cloned()
    }

    fn last(&self, event_type: TeamExecutionEventType) -> Option<TeamExecutionEvent> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .rev()
            .find(|event| event.event_type == event_type)
            .cloned()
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

/// T-214: a sink that re-enters the ledger must not deadlock. The service is
/// attached after construction through a `Weak` to avoid a cycle.
struct ReentrantSink {
    service: Mutex<Option<Weak<TeamExecutionService>>>,
    events: Mutex<Vec<TeamExecutionEvent>>,
}

impl ReentrantSink {
    fn new() -> Self {
        Self {
            service: Mutex::new(None),
            events: Mutex::new(Vec::new()),
        }
    }

    fn attach(&self, service: &Arc<TeamExecutionService>) {
        *self
            .service
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::downgrade(service));
    }

    fn types(&self) -> Vec<TeamExecutionEventType> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|event| event.event_type)
            .collect()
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
            if let Some(task_id) = event.task_id.as_deref() {
                let _ = service.status(task_id);
                let _ = service.result(task_id);
            }
            let _ = service.list_open(&event.session_id);
        }
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(event);
    }
}

struct ImmediateRunner {
    result: Result<Value, String>,
}

#[async_trait]
impl TeamRunner for ImmediateRunner {
    async fn run(&self, _session_id: &str, _message: Value) -> Result<Value, BaseError> {
        match &self.result {
            Ok(value) => Ok(value.clone()),
            Err(message) => Err(build_error(StatusCode::Error, message.clone())),
        }
    }
}

struct BlockingRunner {
    started: Arc<Semaphore>,
    release: Arc<Semaphore>,
    result: Value,
}

#[async_trait]
impl TeamRunner for BlockingRunner {
    async fn run(&self, _session_id: &str, _message: Value) -> Result<Value, BaseError> {
        self.started.add_permits(1);
        let _permit = self
            .release
            .acquire()
            .await
            .map_err(|error| build_error(StatusCode::Error, format!("release: {error}")))?;
        Ok(self.result.clone())
    }
}

/// `run` holds `gate` until the future is dropped; `on_cancelled` takes the
/// same gate. Reaching `cleaned` therefore proves the service drops the run
/// future before invoking the host cleanup hook.
struct LockableRunner {
    started: Arc<Semaphore>,
    gate: Arc<tokio::sync::Mutex<()>>,
    cleaned: Arc<std::sync::atomic::AtomicBool>,
}

#[async_trait]
impl TeamRunner for LockableRunner {
    async fn run(&self, _session_id: &str, _message: Value) -> Result<Value, BaseError> {
        self.started.add_permits(1);
        let _guard = self.gate.lock().await;
        futures::future::pending::<()>().await;
        Ok(Value::Null)
    }

    async fn on_cancelled(&self, _session_id: &str) {
        let _guard = self.gate.lock().await;
        self.cleaned
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

fn service() -> (Arc<TeamExecutionService>, Arc<RecordingSink>) {
    let svc = Arc::new(TeamExecutionService::new());
    let sink = Arc::new(RecordingSink::default());
    let sink_ref: Arc<dyn TeamEventSink> = sink.clone();
    svc.set_event_sink(Some(sink_ref));
    (svc, sink)
}

fn request(session: &str) -> TeamStartRequest {
    TeamStartRequest::new("team", session, "sup", json!({"query": "hello"}))
}

fn immediate(value: Value) -> Arc<dyn TeamRunner> {
    Arc::new(ImmediateRunner { result: Ok(value) })
}

#[tokio::test]
async fn team_t_200_start_is_accepted_and_visible() {
    let (svc, _sink) = service();
    let handle = svc
        .start(immediate(json!({})), request("s1"))
        .expect("start");
    assert_eq!(handle.status, TeamExecutionStatus::Accepted);
    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Accepted)
    );

    let open = svc.list_open("s1");
    assert_eq!(open.len(), 1, "the accepted turn must be visible");
    assert_eq!(open[0].task_id, handle.task_id);
    assert_eq!(open[0].session_id, "s1");
    assert_eq!(open[0].team_id, "team");
    assert_eq!(open[0].status, TeamExecutionStatus::Accepted);
    assert!(svc.list_open("other-session").is_empty());
}

#[tokio::test]
async fn team_t_201_running_is_visible_before_completion() {
    let (svc, sink) = service();
    let started = Arc::new(Semaphore::new(0));
    let release = Arc::new(Semaphore::new(0));
    let handle = svc
        .start(
            Arc::new(BlockingRunner {
                started: Arc::clone(&started),
                release: Arc::clone(&release),
                result: json!({"output": "final answer"}),
            }),
            request("s1"),
        )
        .expect("start");

    let run_svc = Arc::clone(&svc);
    let task_id = handle.task_id.clone();
    let joined = tokio::spawn(async move {
        run_svc.run_task(&task_id).await;
    });
    started.acquire().await.expect("runner started").forget();

    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Running)
    );
    let open = svc.list_open("s1");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].status, TeamExecutionStatus::Running);

    release.add_permits(1);
    joined.await.expect("run join");
    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Completed)
    );
    assert_eq!(
        sink.types(),
        vec![
            TeamExecutionEventType::TeamStarted,
            TeamExecutionEventType::TeamMerged,
            TeamExecutionEventType::TeamCompleted,
        ]
    );
}

#[tokio::test]
async fn team_t_201_run_completes_and_emits_one_merged_event() {
    let (svc, sink) = service();
    let handle = svc
        .start(immediate(json!({"output": "final answer"})), request("s1"))
        .expect("start");
    svc.run_task(&handle.task_id).await;

    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Completed)
    );
    assert_eq!(
        sink.types(),
        vec![
            TeamExecutionEventType::TeamStarted,
            TeamExecutionEventType::TeamMerged,
            TeamExecutionEventType::TeamCompleted,
        ]
    );
    let merged = sink
        .find(TeamExecutionEventType::TeamMerged)
        .expect("merged");
    assert_eq!(merged.payload["output"]["output"], "final answer");
    assert_eq!(
        sink.types()
            .iter()
            .filter(|event| **event == TeamExecutionEventType::TeamMerged)
            .count(),
        1,
        "one team turn produces exactly one merged broadcast"
    );
    assert!(svc.list_open("s1").is_empty());
}

#[tokio::test]
async fn team_t_201_merged_event_collects_worker_results() {
    let (svc, sink) = service();
    let handle = svc
        .start(immediate(json!({"output": "final"})), request("s1"))
        .expect("start");

    assert!(svc.agent_started("s1", "sup").is_some());
    svc.agent_finished("s1", "sup", &Ok(json!({"output": "supervisor"})));
    assert!(svc.agent_started("s1", "car-agent").is_some());
    svc.agent_finished("s1", "car-agent", &Ok(json!({"output": "car ok"})));
    svc.run_task(&handle.task_id).await;

    let merged = sink
        .find(TeamExecutionEventType::TeamMerged)
        .expect("merged");
    let workers = merged.payload["workers"].as_array().expect("workers");
    assert_eq!(workers.len(), 1);
    assert_eq!(workers[0]["agentId"], "car-agent");
    assert_eq!(workers[0]["result"]["output"], "car ok");
    assert!(sink.find(TeamExecutionEventType::AgentStarted).is_some());
    assert!(sink.find(TeamExecutionEventType::AgentCompleted).is_some());
}

#[tokio::test]
async fn team_t_202_run_failure_emits_team_failed() {
    let (svc, sink) = service();
    let handle = svc
        .start(
            Arc::new(ImmediateRunner {
                result: Err("boom".to_string()),
            }),
            request("s1"),
        )
        .expect("start");
    svc.run_task(&handle.task_id).await;

    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Failed)
    );
    let failed = sink
        .find(TeamExecutionEventType::TeamFailed)
        .expect("failed");
    assert!(failed.payload["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .contains("boom"));
    assert!(sink.find(TeamExecutionEventType::TeamMerged).is_none());
}

#[tokio::test]
async fn team_t_203_cancel_running_task_stops_the_team_and_suppresses_merged() {
    let (svc, sink) = service();
    let started = Arc::new(Semaphore::new(0));
    let release = Arc::new(Semaphore::new(0));
    let runner = Arc::new(BlockingRunner {
        started: Arc::clone(&started),
        release: Arc::clone(&release),
        result: json!({"output": "too late"}),
    });
    let handle = svc.start(runner, request("s1")).expect("start");

    let run_svc = Arc::clone(&svc);
    let task_id = handle.task_id.clone();
    let joined = tokio::spawn(async move {
        run_svc.run_task(&task_id).await;
    });
    started.acquire().await.expect("runner started").forget();

    assert!(svc
        .cancel(&handle.task_id, TeamCancelReason::Explicit)
        .expect("cancel"));
    joined.await.expect("run join");

    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Cancelled)
    );
    assert!(sink.find(TeamExecutionEventType::TeamCancelled).is_some());
    assert!(sink.find(TeamExecutionEventType::TeamMerged).is_none());
    release.add_permits(1);
}

#[tokio::test]
async fn team_t_203_cancel_releases_runner_state_after_dropping_the_future() {
    let (svc, _sink) = service();
    let started = Arc::new(Semaphore::new(0));
    let gate = Arc::new(tokio::sync::Mutex::new(()));
    let cleaned = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let runner = Arc::new(LockableRunner {
        started: Arc::clone(&started),
        gate: Arc::clone(&gate),
        cleaned: Arc::clone(&cleaned),
    });
    let handle = svc.start(runner, request("s1")).expect("start");

    let run_svc = Arc::clone(&svc);
    let task_id = handle.task_id.clone();
    let joined = tokio::spawn(async move {
        run_svc.run_task(&task_id).await;
    });
    started.acquire().await.expect("runner started").forget();
    assert!(svc
        .cancel(&handle.task_id, TeamCancelReason::Explicit)
        .expect("cancel"));
    tokio::time::timeout(std::time::Duration::from_secs(5), joined)
        .await
        .expect("on_cancelled must not deadlock on the run future's lock")
        .expect("run join");
    assert!(
        cleaned.load(std::sync::atomic::Ordering::SeqCst),
        "host cleanup hook must run after cancel"
    );
}

#[tokio::test]
async fn team_t_204_cancel_before_run_skips_team_started() {
    let (svc, sink) = service();
    let handle = svc
        .start(immediate(json!({})), request("s1"))
        .expect("start");
    assert!(svc
        .cancel(&handle.task_id, TeamCancelReason::UserBargeIn)
        .expect("cancel"));
    svc.run_task(&handle.task_id).await;

    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Cancelled)
    );
    assert_eq!(sink.types(), vec![TeamExecutionEventType::TeamCancelled]);
}

#[tokio::test]
async fn team_t_205_repeat_cancel_is_false_and_keeps_state() {
    let (svc, _sink) = service();
    let handle = svc
        .start(immediate(json!({})), request("s1"))
        .expect("start");
    assert!(svc
        .cancel(&handle.task_id, TeamCancelReason::Explicit)
        .expect("first cancel"));
    assert!(
        !svc.cancel(&handle.task_id, TeamCancelReason::Explicit)
            .expect("second cancel"),
        "a terminal turn must reject a repeated cancel"
    );
    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Cancelled)
    );

    let completed = svc
        .start(immediate(json!({})), request("s2"))
        .expect("start completed");
    svc.run_task(&completed.task_id).await;
    assert!(
        !svc.cancel(&completed.task_id, TeamCancelReason::Explicit)
            .expect("cancel completed"),
        "a completed turn must not be cancellable"
    );
    assert_eq!(
        svc.status(&completed.task_id),
        Some(TeamExecutionStatus::Completed)
    );
}

#[tokio::test]
async fn team_t_206_same_session_is_busy_but_other_sessions_are_not() {
    let (svc, _sink) = service();
    let handle = svc
        .start(immediate(json!({})), request("s1"))
        .expect("start");
    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Accepted)
    );

    let second = svc.start(immediate(json!({})), request("s1"));
    let error = second.expect_err("same session must be busy");
    assert!(error.to_dict()["message"]
        .as_str()
        .unwrap_or_default()
        .contains("TEAM_BUSY"));
    assert!(svc.start(immediate(json!({})), request("s2")).is_ok());
}

#[tokio::test]
async fn team_t_207_release_session_cancels_open_tasks_and_rejects_new_turns() {
    let (svc, sink) = service();
    let handle = svc
        .start(immediate(json!({})), request("s1"))
        .expect("start");
    svc.release_session("s1").expect("release");
    svc.release_session("s1").expect("release is idempotent");

    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Cancelled)
    );
    assert!(svc.list_open("s1").is_empty());
    let error = svc
        .start(immediate(json!({})), request("s1"))
        .expect_err("released session must reject new turns");
    assert!(error.to_dict()["message"]
        .as_str()
        .unwrap_or_default()
        .contains("LAT_SESSION_RELEASED"));
    assert!(sink.find(TeamExecutionEventType::TeamCancelled).is_some());
}

#[tokio::test]
async fn team_t_208_ttl_sweep_removes_terminal_but_keeps_open() {
    let (svc, _sink) = service();
    let completed = svc
        .start(immediate(json!({})), request("s1"))
        .expect("start");
    svc.run_task(&completed.task_id).await;

    let mut open_request = request("s2");
    open_request.deadline_ms = None;
    let open = svc
        .start(immediate(json!({})), open_request)
        .expect("start");

    svc.sweep(i64::MAX / 2);
    assert_eq!(svc.status(&completed.task_id), None);
    assert_eq!(
        svc.status(&open.task_id),
        Some(TeamExecutionStatus::Accepted),
        "TTL must not evict an open turn"
    );
    assert_eq!(svc.list_open("s2").len(), 1);
}

#[tokio::test]
async fn team_t_209_capacity_evicts_oldest_terminal_but_rejects_all_running() {
    let (svc, _sink) = service();
    let mut handles = Vec::with_capacity(MAX_TEAM_TASKS);
    for index in 0..MAX_TEAM_TASKS {
        handles.push(
            svc.start(immediate(json!({})), request(&format!("s-{index}")))
                .expect("start"),
        );
    }
    let error = svc
        .start(immediate(json!({})), request("overflow"))
        .expect_err("all-running ledger must reject");
    assert!(error.to_dict()["message"]
        .as_str()
        .unwrap_or_default()
        .contains("TEAM_CAPACITY_EXCEEDED"));

    svc.cancel(&handles[0].task_id, TeamCancelReason::Explicit)
        .expect("cancel oldest");
    svc.cancel(&handles[1].task_id, TeamCancelReason::Explicit)
        .expect("cancel second");
    let replacement = svc
        .start(immediate(json!({})), request("overflow-after-cancel"))
        .expect("a terminal record must be evicted");
    assert_eq!(
        svc.status(&handles[0].task_id),
        None,
        "the oldest terminal record is evicted first"
    );
    assert_eq!(
        svc.status(&handles[1].task_id),
        Some(TeamExecutionStatus::Cancelled)
    );
    assert_eq!(
        svc.status(&replacement.task_id),
        Some(TeamExecutionStatus::Accepted)
    );
}

#[tokio::test]
async fn team_t_210_list_open_excludes_terminal_turns() {
    let (svc, _sink) = service();
    let first = svc
        .start(immediate(json!({})), request("s1"))
        .expect("start");
    assert_eq!(svc.list_open("s1").len(), 1);

    svc.run_task(&first.task_id).await;
    assert!(
        svc.list_open("s1").is_empty(),
        "a completed turn is no longer open"
    );

    let second = svc
        .start(immediate(json!({})), request("s1"))
        .expect("start again");
    let open = svc.list_open("s1");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].task_id, second.task_id);
    assert_eq!(open[0].status, TeamExecutionStatus::Accepted);
    assert_eq!(svc.list_open("other-session").len(), 0);
}

#[tokio::test]
async fn team_t_211_late_worker_result_is_dropped_under_the_default_policy() {
    let (svc, sink) = service();
    let started = Arc::new(Semaphore::new(0));
    let release = Arc::new(Semaphore::new(0));
    let handle = svc
        .start(
            Arc::new(BlockingRunner {
                started: Arc::clone(&started),
                release: Arc::clone(&release),
                result: json!({"output": "too late"}),
            }),
            request("s1"),
        )
        .expect("start");
    let run_svc = Arc::clone(&svc);
    let task_id = handle.task_id.clone();
    let joined = tokio::spawn(async move {
        run_svc.run_task(&task_id).await;
    });
    started.acquire().await.expect("runner started").forget();

    assert!(svc.agent_started("s1", "car-agent").is_some());
    svc.cancel(&handle.task_id, TeamCancelReason::Explicit)
        .expect("cancel");
    joined.await.expect("run join");

    svc.agent_finished("s1", "car-agent", &Ok(json!({"output": "late"})));
    let late = sink.find(TeamExecutionEventType::TeamLate).expect("late");
    assert_eq!(late.payload["delivery"], "drop");
    assert_eq!(late.payload["agentId"], "car-agent");
    assert!(sink.find(TeamExecutionEventType::TeamMerged).is_none());
    release.add_permits(1);
}

#[tokio::test]
async fn team_t_212_late_worker_result_uses_background_policy_when_configured() {
    let (svc, sink) = service();
    let started = Arc::new(Semaphore::new(0));
    let release = Arc::new(Semaphore::new(0));
    let handle = svc
        .start(
            Arc::new(BlockingRunner {
                started: Arc::clone(&started),
                release: Arc::clone(&release),
                result: json!({"output": "too late"}),
            }),
            request("s1"),
        )
        .expect("start");
    let run_svc = Arc::clone(&svc);
    let task_id = handle.task_id.clone();
    let joined = tokio::spawn(async move {
        run_svc.run_task(&task_id).await;
    });
    started.acquire().await.expect("runner started").forget();

    assert!(svc.agent_started("s1", "car-agent").is_some());
    svc.cancel(&handle.task_id, TeamCancelReason::Explicit)
        .expect("cancel");
    joined.await.expect("run join");

    svc.set_late_policy(LatePolicy::Background);
    svc.agent_finished("s1", "car-agent", &Ok(json!({"output": "late again"})));
    let late = sink.last(TeamExecutionEventType::TeamLate).expect("late");
    assert_eq!(late.payload["delivery"], "background");
    assert!(sink.find(TeamExecutionEventType::TeamMerged).is_none());
    release.add_permits(1);
}

#[tokio::test]
async fn team_t_213_deadline_sweep_fails_task_and_emits_timeout() {
    let (svc, sink) = service();
    let mut req = request("s1");
    req.deadline_ms = Some(1);
    let handle = svc.start(immediate(json!({})), req).expect("start");

    let changed = svc.sweep(super::service::now_ms() + 10);
    assert!(changed >= 1);
    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Failed)
    );
    let failed = sink
        .find(TeamExecutionEventType::TeamFailed)
        .expect("timeout event");
    assert_eq!(failed.payload["code"], "TEAM_TIMEOUT");
    assert!(svc.list_open("s1").is_empty());
}

#[test]
fn team_t_214_event_sink_can_query_ledger_without_deadlock() {
    let svc = Arc::new(TeamExecutionService::new());
    let sink = Arc::new(ReentrantSink::new());
    sink.attach(&svc);
    let sink_ref: Arc<dyn TeamEventSink> = sink.clone();
    svc.set_event_sink(Some(sink_ref));

    let handle = svc
        .start(immediate(json!({"output": "ok"})), request("s1"))
        .expect("start");
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let run_svc = Arc::clone(&svc);
    let task_id = handle.task_id.clone();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(run_svc.run_task(&task_id));
        done_tx.send(()).expect("send completion");
    });
    done_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("a sink that queries the ledger must not deadlock");
    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Completed)
    );
    assert_eq!(
        sink.types(),
        vec![
            TeamExecutionEventType::TeamStarted,
            TeamExecutionEventType::TeamMerged,
            TeamExecutionEventType::TeamCompleted,
        ]
    );

    // The cancel path publishes outside the ledger lock as well.
    let cancelled = svc
        .start(immediate(json!({})), request("s2"))
        .expect("start");
    let (cancel_tx, cancel_rx) = std::sync::mpsc::channel();
    let cancel_svc = Arc::clone(&svc);
    let cancel_task = cancelled.task_id.clone();
    std::thread::spawn(move || {
        cancel_svc
            .cancel(&cancel_task, TeamCancelReason::Explicit)
            .expect("cancel");
        cancel_tx.send(()).expect("send cancel");
    });
    cancel_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("cancel must not deadlock either");
    assert_eq!(
        svc.status(&cancelled.task_id),
        Some(TeamExecutionStatus::Cancelled)
    );
}

#[tokio::test]
async fn team_t_225_agent_end_without_a_matching_start_is_ignored() {
    let (svc, sink) = service();
    let handle = svc
        .start(immediate(json!({})), request("s1"))
        .expect("start");
    svc.run_task(&handle.task_id).await;
    sink.take();

    // The executor reports every agent end; a non-team agent reusing the
    // session id must not be mistaken for a late team result.
    svc.agent_finished("s1", "standalone-agent", &Ok(json!({"output": "hello"})));
    assert!(sink.types().is_empty());
    assert_eq!(
        svc.status(&handle.task_id),
        Some(TeamExecutionStatus::Completed)
    );
}

#[tokio::test]
async fn team_t_250_unknown_task_reports_not_found() {
    let (svc, _sink) = service();
    let error = svc
        .cancel("team_missing", TeamCancelReason::Explicit)
        .expect_err("unknown task must fail");
    assert!(error.to_dict()["message"]
        .as_str()
        .unwrap_or_default()
        .contains("LAT_TEAM_NOT_FOUND"));
    assert_eq!(svc.status("team_missing"), None);
}
