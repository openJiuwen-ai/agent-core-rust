//! Unit tests for the single-foreground duplex turn registry.

use super::*;
use async_trait::async_trait;

use crate::duplexagent::react::merge_window::{
    merge_window_is_late, merge_window_mark_returned,
};
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use tokio::sync::Semaphore;

struct RecordingSink {
    events: Mutex<Vec<Value>>,
}

impl RecordingSink {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::new(Vec::new()),
        })
    }

    fn events(&self) -> Vec<Value> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn types_for(&self, turn_id: &str) -> Vec<String> {
        self.events()
            .iter()
            .filter(|event| event["turnId"] == turn_id)
            .filter_map(|event| event["type"].as_str().map(str::to_string))
            .collect()
    }

    fn merged_for(&self, turn_id: &str) -> Option<Value> {
        self.events()
            .into_iter()
            .find(|event| event["turnId"] == turn_id && event["type"] == "TURN_MERGED")
    }
}

#[async_trait]
impl DuplexTurnEventSink for RecordingSink {
    async fn emit(&self, event: Value) {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(event);
    }
}

fn registry_with_sink(config: DuplexTurnConfig) -> (Arc<DuplexTurnRegistry>, Arc<RecordingSink>) {
    let registry = DuplexTurnRegistry::new(config);
    let sink = RecordingSink::new();
    registry.set_event_sink(Some(sink.clone()));
    (registry, sink)
}

async fn wait_status(registry: &DuplexTurnRegistry, turn_id: &str, want: DuplexTurnStatus) {
    for _ in 0..2_000 {
        if registry
            .turn_status(turn_id)
            .map(|snapshot| snapshot.status == want.as_str())
            .unwrap_or(false)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!(
        "turn {turn_id} did not reach {}: {:?}",
        want.as_str(),
        registry.turn_status(turn_id)
    );
}

async fn wait_event(sink: &RecordingSink, type_: &str, turn_id: &str) {
    for _ in 0..2_000 {
        if sink
            .events()
            .iter()
            .any(|event| event["type"] == type_ && event["turnId"] == turn_id)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!("event {type_} for {turn_id} not emitted: {:?}", sink.events());
}

struct EchoExecutor;

#[async_trait]
impl DuplexTurnExecutor for EchoExecutor {
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        Ok(json!({"echo": context.turn_id, "session": context.turn_session_id}))
    }

    async fn send_input(
        &self,
        _context: &DuplexTurnContext,
        _message: Value,
    ) -> Result<(), BaseError> {
        Ok(())
    }
}

/// A controllable executor: each turn blocks until released or force-finished.
struct ControlledExecutor {
    gates: Mutex<HashMap<String, (Arc<Semaphore>, Arc<Semaphore>, Arc<Semaphore>)>>,
    supersede_calls: AtomicUsize,
    cancel_reasons: Mutex<Vec<(String, TurnCancelReason)>>,
    cooperative: bool,
}

impl ControlledExecutor {
    fn new(cooperative: bool) -> Arc<Self> {
        Arc::new(Self {
            gates: Mutex::new(HashMap::new()),
            supersede_calls: AtomicUsize::new(0),
            cancel_reasons: Mutex::new(Vec::new()),
            cooperative,
        })
    }

    fn gate(
        &self,
        turn_id: &str,
    ) -> (Arc<Semaphore>, Arc<Semaphore>, Arc<Semaphore>) {
        let mut gates = self
            .gates
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        gates
            .entry(turn_id.to_string())
            .or_insert_with(|| {
                (
                    Arc::new(Semaphore::new(0)),
                    Arc::new(Semaphore::new(0)),
                    Arc::new(Semaphore::new(0)),
                )
            })
            .clone()
    }

    fn release(&self, turn_id: &str) {
        self.gate(turn_id).1.add_permits(1);
    }

    fn supersede_calls(&self) -> usize {
        self.supersede_calls.load(Ordering::SeqCst)
    }

    fn cancel_reasons(&self) -> Vec<(String, TurnCancelReason)> {
        self.cancel_reasons
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

#[async_trait]
impl DuplexTurnExecutor for ControlledExecutor {
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        let (started, release, force_finish) = self.gate(&context.turn_id);
        started.add_permits(1);
        tokio::select! {
            released = release.acquire() => {
                released
                    .map_err(|error| build_error(StatusCode::Error, error.to_string()))?
                    .forget();
                Ok(json!({"echo": context.turn_id}))
            }
            forced = force_finish.acquire() => {
                forced
                    .map_err(|error| build_error(StatusCode::Error, error.to_string()))?
                    .forget();
                Ok(json!({
                    "_force_finish": true,
                    "barge_recast": true,
                    "silent": true,
                    "complete_no_merge": true,
                }))
            }
        }
    }

    async fn send_input(
        &self,
        _context: &DuplexTurnContext,
        _message: Value,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    async fn supersede_turn(
        &self,
        context: &DuplexTurnContext,
        _request: SupersedeRequest,
    ) -> Result<SupersedeAck, BaseError> {
        self.supersede_calls.fetch_add(1, Ordering::SeqCst);
        if self.cooperative {
            let (_, _, force_finish) = self.gate(&context.turn_id);
            force_finish.add_permits(1);
        }
        Ok(SupersedeAck {
            host_task_ids: vec![format!("host-{}", context.turn_id)],
            ..SupersedeAck::default()
        })
    }

    async fn cancel_turn(&self, context: &DuplexTurnContext, reason: TurnCancelReason) {
        self.cancel_reasons
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((context.turn_id.clone(), reason));
    }
}

async fn wait_started(executor: &ControlledExecutor, turn_id: &str) {
    let (started, _, _) = executor.gate(turn_id);
    tokio::time::timeout(Duration::from_secs(2), started.acquire())
        .await
        .expect("turn started in time")
        .expect("started semaphore")
        .forget();
}

#[tokio::test]
async fn single_foreground_runs_and_emits_events() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = Arc::new(EchoExecutor);
    let snapshot = registry
        .start_turn(executor, DuplexTurnStartRequest::new("s1", json!({"query": "hi"})))
        .expect("admitted");
    assert_eq!(snapshot.kind, "foreground");
    wait_status(&registry, &snapshot.turn_id, DuplexTurnStatus::Completed).await;
    wait_event(&sink, "TURN_STARTED", &snapshot.turn_id).await;
    wait_event(&sink, "TURN_COMPLETED", &snapshot.turn_id).await;
    let merged = sink.merged_for(&snapshot.turn_id).expect("merged event");
    assert_eq!(merged["payload"]["suppressed"], false);
}

#[tokio::test]
async fn second_foreground_supersedes_the_first_cooperatively() {
    let mut config = DuplexTurnConfig::default();
    config.ua_boundary_wait_ms = 1_000;
    let (registry, sink) = registry_with_sink(config);
    let executor = ControlledExecutor::new(true);

    let first = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q1"})),
        )
        .expect("first admitted");
    wait_started(&executor, &first.turn_id).await;

    let second = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q2"})),
        )
        .expect("second admitted");
    assert_eq!(second.status, "ACCEPTED");

    wait_status(&registry, &first.turn_id, DuplexTurnStatus::Superseded).await;
    wait_status(&registry, &second.turn_id, DuplexTurnStatus::Running).await;
    executor.release(&second.turn_id);
    wait_status(&registry, &second.turn_id, DuplexTurnStatus::Completed).await;

    assert_eq!(executor.supersede_calls(), 1);
    assert!(sink.merged_for(&first.turn_id).is_none());
    let first_types = sink.types_for(&first.turn_id);
    assert!(first_types.contains(&"TURN_SUPERSEDED".to_string()), "{first_types:?}");
    assert!(!first_types.contains(&"TURN_MERGED".to_string()), "{first_types:?}");

    let events = sink.events();
    // The successor starts as soon as the old turn is marked superseding; UA
    // atomicity (not this registry) orders its first model call behind the old
    // turn's first A. The old terminal event may therefore arrive after the
    // successor's TURN_STARTED.
    assert!(events
        .iter()
        .any(|event| event["type"] == "TURN_SUPERSEDED" && event["turnId"] == first.turn_id));
    assert!(events
        .iter()
        .any(|event| event["type"] == "TURN_STARTED" && event["turnId"] == second.turn_id));
}

#[tokio::test]
async fn supersede_falls_back_to_hard_cancel() {
    let mut config = DuplexTurnConfig::default();
    config.ua_boundary_wait_ms = 30;
    let (registry, _sink) = registry_with_sink(config);
    let executor = ControlledExecutor::new(false);

    let first = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q1"})),
        )
        .expect("first admitted");
    wait_started(&executor, &first.turn_id).await;

    let second = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q2"})),
        )
        .expect("second admitted");

    wait_status(&registry, &first.turn_id, DuplexTurnStatus::Superseded).await;
    wait_status(&registry, &second.turn_id, DuplexTurnStatus::Running).await;
    executor.release(&second.turn_id);
    wait_status(&registry, &second.turn_id, DuplexTurnStatus::Completed).await;

    let reasons = executor.cancel_reasons();
    assert!(
        reasons
            .iter()
            .any(|(turn, reason)| turn == &first.turn_id && *reason == TurnCancelReason::Superseded),
        "{reasons:?}"
    );
}

#[tokio::test]
async fn explicit_cancel_is_a_hard_stop() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = ControlledExecutor::new(true);

    let turn = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q1"})),
        )
        .expect("admitted");
    wait_started(&executor, &turn.turn_id).await;
    assert!(registry.cancel_turn(&turn.turn_id).await.expect("cancel"));

    wait_status(&registry, &turn.turn_id, DuplexTurnStatus::Cancelled).await;
    wait_event(&sink, "TURN_CANCELLED", &turn.turn_id).await;
    assert!(!sink.types_for(&turn.turn_id).contains(&"TURN_SUPERSEDED".to_string()));
    assert!(executor
        .cancel_reasons()
        .iter()
        .any(|(id, reason)| id == &turn.turn_id && *reason == TurnCancelReason::Explicit));
}

#[tokio::test]
async fn latest_foreground_wins_while_queued() {
    let (registry, _sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = ControlledExecutor::new(true);

    let first = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q1"})),
        )
        .expect("first");
    wait_started(&executor, &first.turn_id).await;
    let second = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q2"})),
        )
        .expect("second");
    let third = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q3"})),
        )
        .expect("third");

    wait_status(&registry, &first.turn_id, DuplexTurnStatus::Superseded).await;
    wait_status(&registry, &second.turn_id, DuplexTurnStatus::Superseded).await;
    wait_status(&registry, &third.turn_id, DuplexTurnStatus::Running).await;
    executor.release(&third.turn_id);
    wait_status(&registry, &third.turn_id, DuplexTurnStatus::Completed).await;
}

#[tokio::test]
async fn background_completion_does_not_take_the_foreground_slot() {
    let (registry, _sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = ControlledExecutor::new(true);

    let foreground = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q1"})),
        )
        .expect("foreground");
    wait_started(&executor, &foreground.turn_id).await;

    let background = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::background("s1", json!({"query": "late"})),
        )
        .expect("background");
    assert_eq!(
        registry.turn_status(&background.turn_id).unwrap().status,
        "ACCEPTED"
    );

    assert_eq!(
        registry.turn_status(&foreground.turn_id).unwrap().status,
        "RUNNING"
    );
    executor.release(&foreground.turn_id);
    wait_status(&registry, &foreground.turn_id, DuplexTurnStatus::Completed).await;
    wait_status(&registry, &background.turn_id, DuplexTurnStatus::Running).await;
    executor.release(&background.turn_id);
    wait_status(&registry, &background.turn_id, DuplexTurnStatus::Completed).await;
}

#[tokio::test]
async fn late_result_publishes_one_background_completion_turn() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = ControlledExecutor::new(true);

    let foreground = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q1"})),
        )
        .expect("foreground");
    wait_started(&executor, &foreground.turn_id).await;
    executor.release(&foreground.turn_id);
    wait_status(&registry, &foreground.turn_id, DuplexTurnStatus::Completed).await;

    let payload =
        crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload::new(
            "call-1",
            "car_agent",
        )
        .with_user_query("check battery")
        .with_tool_result(json!({"output": "100%"}))
        .with_had_placeholder(true);

    assert_eq!(
        registry.start_background_completion(&foreground.turn_id, &payload),
        LateDelivery::Background
    );
    // One call id produces exactly one U* round.
    assert_eq!(
        registry.start_background_completion(&foreground.turn_id, &payload),
        LateDelivery::Dropped
    );

    let background = registry
        .list_turns(Some("s1"))
        .into_iter()
        .find(|turn| turn.kind == TurnKind::BackgroundCompletion.as_str())
        .expect("background completion turn");
    wait_status(&registry, &background.turn_id, DuplexTurnStatus::Running).await;
    executor.release(&background.turn_id);
    wait_status(&registry, &background.turn_id, DuplexTurnStatus::Completed).await;
    wait_event(&sink, "TURN_MERGED", &background.turn_id).await;
}

#[tokio::test]
async fn ttl_prunes_delivered_terminal_turns() {
    let mut config = DuplexTurnConfig::default();
    config.ttl_ms = 10;
    let (registry, _sink) = registry_with_sink(config);
    let executor = Arc::new(EchoExecutor);

    let turn = registry
        .start_turn(executor, DuplexTurnStartRequest::new("s1", json!({"query": "hi"})))
        .expect("admitted");
    wait_status(&registry, &turn.turn_id, DuplexTurnStatus::Completed).await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(registry.turn_status(&turn.turn_id).is_none());
}

#[tokio::test]
async fn late_async_result_queues_for_running_successor() {
    let (registry, _sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = ControlledExecutor::new(true);
    let session = format!("late-async-{}", uuid::Uuid::new_v4());

    let old = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new(session.clone(), json!({"query": "check battery"})),
        )
        .expect("old turn");
    wait_started(&executor, &old.turn_id).await;
    executor.release(&old.turn_id);
    wait_status(&registry, &old.turn_id, DuplexTurnStatus::Completed).await;

    let successor = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new(session.clone(), json!({"query": "set AC to 24"})),
        )
        .expect("successor turn");
    wait_status(&registry, &successor.turn_id, DuplexTurnStatus::Running).await;

    let route = registry.route_late_async_result(
        &session,
        &old.turn_id,
        "carControlAgent",
        Some("check battery"),
        &[("call-1".to_string(), "当前电量 100%".to_string())],
    );
    assert_eq!(route, LateAsyncRoute::MergeQueued);
    let pending = LateToolResultStore::take_all(&session);
    assert_eq!(pending.len(), 1);
    assert_eq!(
        pending[0].mode,
        crate::duplexagent::react::late_tool_result_merge_rail::LateResultMode::ReplaceAccepted
    );
    assert_eq!(pending[0].call_id, "call-1");
    assert_eq!(pending[0].output, "当前电量 100%");

    executor.release(&successor.turn_id);
    wait_status(&registry, &successor.turn_id, DuplexTurnStatus::Completed).await;
}

#[tokio::test]
async fn late_async_result_without_successor_stays_on_the_u_star_path() {
    let (registry, _sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = Arc::new(EchoExecutor);
    let session = format!("late-async-single-{}", uuid::Uuid::new_v4());

    let turn = registry
        .start_turn(
            executor,
            DuplexTurnStartRequest::new(session.clone(), json!({"query": "check battery"})),
        )
        .expect("turn");
    wait_status(&registry, &turn.turn_id, DuplexTurnStatus::Completed).await;

    let route = registry.route_late_async_result(
        &session,
        &turn.turn_id,
        "carControlAgent",
        None,
        &[("call-1".to_string(), "100%".to_string())],
    );
    assert_eq!(route, LateAsyncRoute::NotRouted);
    assert_eq!(LateToolResultStore::pending(&session), 0);
}

#[tokio::test]
async fn turn_for_host_task_finds_the_foreground_source() {
    let (registry, _sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = Arc::new(EchoExecutor);
    let foreground = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "q1"})),
        )
        .expect("foreground");
    registry.note_host_task(&foreground.turn_id, "host-1");
    wait_status(&registry, &foreground.turn_id, DuplexTurnStatus::Completed).await;

    assert_eq!(
        registry.turn_for_host_task("s1", "host-1"),
        Some(foreground.turn_id.clone())
    );
    assert_eq!(registry.turn_for_host_task("s1", "host-x"), None);
    assert_eq!(registry.turn_for_host_task("s2", "host-1"), None);
}

#[tokio::test]
async fn late_staging_result_starts_a_background_turn() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = Arc::new(EchoExecutor);
    let foreground = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new("s1", json!({"query": "set AC to 24"})),
        )
        .expect("foreground");
    wait_status(&registry, &foreground.turn_id, DuplexTurnStatus::Completed).await;

    let late = LateToolResult {
        session_id: "s1".to_string(),
        call_id: "call-1".to_string(),
        tool_name: "carControl".to_string(),
        user_query: Some("set AC to 24".to_string()),
        output: "{\"ok\":true,\"action\":\"setAcTemperature\"}".to_string(),
        source_turn_id: foreground.turn_id.clone(),
        background_on_miss: true,
        mode: LateResultMode::ToolResult,
        append_at_tail: false,
    };
    let payload = late.background_payload();
    assert_eq!(
        registry.start_background_completion_for_late_tool(
            &foreground.turn_id,
            &payload,
            "后台完成：carControl（原请求：set AC to 24）。工具结果：\n{\"ok\":true}".to_string(),
            &late,
        ),
        LateDelivery::Background
    );
    // The same call id must not produce a second U* round.
    assert_eq!(
        registry.start_background_completion_for_late_tool(
            &foreground.turn_id,
            &payload,
            "duplicate".to_string(),
            &late,
        ),
        LateDelivery::Dropped
    );

    let background = registry
        .list_turns(Some("s1"))
        .into_iter()
        .find(|turn| turn.kind == TurnKind::BackgroundCompletion.as_str())
        .expect("background completion turn");
    wait_status(&registry, &background.turn_id, DuplexTurnStatus::Completed).await;
    wait_event(&sink, "TURN_MERGED", &background.turn_id).await;
}

#[tokio::test]
async fn merge_window_collects_returned_and_pending() {
    let session = "merge-window-returned";
    merge_window_record_supersede(
        session,
        "turn-2",
        [("c1".to_string(), "carControl".to_string())],
        [],
    );
    merge_window_mark_returned(session, "c1", "carControl", "{\"result\":24}");
    let (returned, pending) = merge_window_close(session, "turn-2", 0).await;
    assert_eq!(returned.len(), 1);
    assert_eq!(returned[0].call_id, "c1");
    assert!(pending.is_empty());
}

#[tokio::test]
async fn merge_window_expires_with_pending_calls() {
    let session = "merge-window-pending";
    merge_window_record_supersede(
        session,
        "turn-2",
        [("c2".to_string(), "deviceStatus".to_string())],
        [],
    );
    let (returned, pending) = merge_window_close(session, "turn-2", 10).await;
    assert!(returned.is_empty());
    assert_eq!(pending, vec![("c2".to_string(), "deviceStatus".to_string())]);
}

#[tokio::test]
async fn merge_window_is_owned_by_the_successor() {
    let session = "merge-window-owner";
    merge_window_record_supersede(
        session,
        "turn-2",
        [("c3".to_string(), "carControl".to_string())],
        [],
    );
    // The superseded turn's own completion must not drain the window.
    let (returned, pending) = merge_window_close(session, "turn-1", 0).await;
    assert!(returned.is_empty());
    assert!(pending.is_empty());
    let (returned, pending) = merge_window_close(session, "turn-2", 0).await;
    assert!(returned.is_empty());
    assert_eq!(pending, vec![("c3".to_string(), "carControl".to_string())]);
}

#[test]
fn readable_tool_output_formats_control_results() {
    assert_eq!(
        readable_tool_output("{\"ok\":true,\"action\":\"setAcTemperature\",\"value\":\"24\"}"),
        "setAcTemperature=24"
    );
    assert_eq!(readable_tool_output("{\"result\":\"24\"}"), "24");
}

#[tokio::test]
async fn merge_window_pending_calls_become_late() {
    let session = "merge-window-late";
    merge_window_record_supersede(
        session,
        "turn-2",
        [("c4".to_string(), "carControl".to_string())],
        [],
    );
    let (returned, pending) = merge_window_close(session, "turn-2", 0).await;
    assert!(returned.is_empty());
    assert_eq!(pending.len(), 1);
    assert!(merge_window_is_late(session, "c4"));
    merge_window_clear_session(session);
    assert!(!merge_window_is_late(session, "c4"));
}

#[tokio::test]
async fn late_completion_waits_for_foreground_and_drains_each_background() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = ControlledExecutor::new(false);
    let session = format!("late-during-answer-{}", uuid::Uuid::new_v4());
    let old = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new(&session, json!({"query": "U1"})),
        )
        .unwrap();
    wait_started(&executor, &old.turn_id).await;
    executor.release(&old.turn_id);
    wait_status(&registry, &old.turn_id, DuplexTurnStatus::Completed).await;
    let current = registry
        .start_turn(
            executor.clone(),
            DuplexTurnStartRequest::new(&session, json!({"query": "U2"})),
        )
        .unwrap();
    wait_started(&executor, &current.turn_id).await;

    for id in ["t11", "t12"] {
        let late = LateToolResult {
            session_id: session.clone(),
            call_id: id.into(),
            tool_name: "tool".into(),
            user_query: Some("U1".into()),
            output: format!("real {id}"),
            source_turn_id: old.turn_id.clone(),
            background_on_miss: true,
            mode: LateResultMode::ToolResult,
            append_at_tail: false,
        };
        assert_eq!(
            registry.start_background_completion_for_late_tool(
                &old.turn_id,
                &late.background_payload(),
                "continue ReAct".into(),
                &late
            ),
            LateDelivery::Background
        );
    }
    let queued: Vec<_> = registry
        .list_turns(Some(&session))
        .into_iter()
        .filter(|t| t.kind == TurnKind::BackgroundCompletion.as_str())
        .collect();
    assert_eq!(queued.len(), 2);
    for t in &queued {
        assert_eq!(t.status, DuplexTurnStatus::Accepted.as_str());
        assert!(!sink
            .types_for(&t.turn_id)
            .contains(&"TURN_STARTED".to_string()));
        assert!(
            registry.lock().turns[&t.turn_id].context.message["late_tool_result"]["output"]
                .as_str()
                .unwrap()
                .starts_with("real ")
        );
    }
    executor.release(&current.turn_id);
    wait_status(&registry, &current.turn_id, DuplexTurnStatus::Completed).await;
    for _ in 0..2 {
        let next = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Some(t) = registry.list_turns(Some(&session)).into_iter().find(|t| {
                    t.kind == TurnKind::BackgroundCompletion.as_str()
                        && t.status == DuplexTurnStatus::Running.as_str()
                }) {
                    break t;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            registry
                .list_turns(Some(&session))
                .iter()
                .filter(|t| t.status == DuplexTurnStatus::Running.as_str())
                .count(),
            1
        );
        executor.release(&next.turn_id);
        wait_status(&registry, &next.turn_id, DuplexTurnStatus::Completed).await;
        wait_event(&sink, "TURN_MERGED", &next.turn_id).await;
    }
}

#[test]
fn interrupt_marker_is_prefixed_once() {
    let mut message = json!({"query": "volume level"});
    mark_interrupt_message(&mut message);
    assert_eq!(message["query"], "[INTERRUPT]volume level");
    mark_interrupt_message(&mut message);
    assert_eq!(message["query"], "[INTERRUPT]volume level");
}
