//! Unit tests for `duplex_turns`.

use super::*;
use async_trait::async_trait;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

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

/// Counts events without retaining them; used by the soak so the observer
/// does not dominate the RSS sample.
struct CountingSink {
    count: AtomicUsize,
}

impl CountingSink {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            count: AtomicUsize::new(0),
        })
    }

    fn count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }
}

#[async_trait]
impl DuplexTurnEventSink for CountingSink {
    async fn emit(&self, _event: Value) {
        self.count.fetch_add(1, Ordering::Relaxed);
    }
}

async fn wait_event_count(sink: &CountingSink, at_least: usize) {
    for _ in 0..10_000 {
        if sink.count() >= at_least {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("expected {at_least} events, got {}", sink.count());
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

struct GatedExecutor {
    started: Mutex<HashMap<String, Arc<Semaphore>>>,
    release: Mutex<HashMap<String, Arc<Semaphore>>>,
    inputs: Mutex<Vec<(String, Value)>>,
    cancels: Mutex<Vec<String>>,
    failures: Mutex<HashSet<String>>,
}

impl GatedExecutor {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            started: Mutex::new(HashMap::new()),
            release: Mutex::new(HashMap::new()),
            inputs: Mutex::new(Vec::new()),
            cancels: Mutex::new(Vec::new()),
            failures: Mutex::new(HashSet::new()),
        })
    }

    fn gate(&self, turn_id: &str) -> (Arc<Semaphore>, Arc<Semaphore>) {
        let mut started = self
            .started
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let started = Arc::clone(
            started
                .entry(turn_id.to_string())
                .or_insert_with(|| Arc::new(Semaphore::new(0))),
        );
        let mut release = self
            .release
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let release = Arc::clone(
            release
                .entry(turn_id.to_string())
                .or_insert_with(|| Arc::new(Semaphore::new(0))),
        );
        (started, release)
    }

    fn release(&self, turn_id: &str) {
        self.gate(turn_id).1.add_permits(1);
    }

    fn fail(&self, turn_id: &str) {
        self.failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(turn_id.to_string());
    }
}

#[async_trait]
impl DuplexTurnExecutor for GatedExecutor {
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        let (started, release) = self.gate(&context.turn_id);
        started.add_permits(1);
        let permit = release
            .acquire()
            .await
            .map_err(|error| build_error(StatusCode::Error, error.to_string()))?;
        permit.forget();
        if self
            .failures
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(&context.turn_id)
        {
            return Err(build_error(
                StatusCode::Error,
                format!("boom-{}", context.turn_id),
            ));
        }
        Ok(json!({"echo": context.turn_id}))
    }

    async fn send_input(
        &self,
        context: &DuplexTurnContext,
        message: Value,
    ) -> Result<(), BaseError> {
        self.inputs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((context.turn_id.clone(), message));
        Ok(())
    }

    async fn cancel_turn(&self, context: &DuplexTurnContext) {
        self.cancels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(context.turn_id.clone());
    }
}

fn registry_with_sink(config: DuplexTurnConfig) -> (Arc<DuplexTurnRegistry>, Arc<RecordingSink>) {
    let registry = DuplexTurnRegistry::new(config);
    let sink = RecordingSink::new();
    registry.set_event_sink(Some(sink.clone()));
    (registry, sink)
}

async fn wait_status(registry: &DuplexTurnRegistry, turn_id: &str, want: DuplexTurnStatus) {
    for _ in 0..1_000 {
        if registry
            .turn_status(turn_id)
            .map(|snapshot| snapshot.status == want.as_str())
            .unwrap_or(false)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!(
        "turn {turn_id} did not reach {}: {:?}",
        want.as_str(),
        registry.turn_status(turn_id)
    );
}

async fn wait_started(executor: &GatedExecutor, turn_id: &str) {
    let (started, _) = executor.gate(turn_id);
    let permit = tokio::time::timeout(Duration::from_secs(5), started.acquire())
        .await
        .expect("turn started in time")
        .expect("started semaphore");
    permit.forget();
}

async fn wait_event(sink: &RecordingSink, type_: &str, turn_id: &str) {
    for _ in 0..1_000 {
        if sink
            .events()
            .iter()
            .any(|event| event["type"] == type_ && event["turnId"] == turn_id)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("event {type_} for {turn_id} not emitted");
}

#[tokio::test]
async fn start_turn_runs_and_emits_started_merged_completed() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let snapshot = registry
        .start_turn(
            Arc::new(EchoExecutor),
            DuplexTurnStartRequest::new("conv-1", json!({"query": "hi"})),
        )
        .expect("start turn");
    let turn_id = snapshot.turn_id.clone();
    assert_eq!(snapshot.status, DuplexTurnStatus::Accepted.as_str());
    assert!(snapshot.turn_session_id.starts_with("conv-1#turn_"));

    wait_status(&registry, &turn_id, DuplexTurnStatus::Completed).await;
    wait_event(&sink, "TURN_COMPLETED", &turn_id).await;

    assert_eq!(
        sink.types_for(&turn_id),
        vec!["TURN_STARTED", "TURN_MERGED", "TURN_COMPLETED"]
    );
    let merged = sink.merged_for(&turn_id).expect("merged event");
    assert_eq!(merged["payload"]["output"]["echo"], turn_id);
    assert_eq!(merged["payload"]["suppressed"], false);

    let snapshot = registry.turn_status(&turn_id).expect("snapshot");
    assert_eq!(snapshot.status, DuplexTurnStatus::Completed.as_str());
    assert_eq!(snapshot.output.expect("output")["echo"], turn_id);
}

/// P4.2/P4.3/P4.4: two turns run concurrently; a later completion waits
/// for the earlier turn in `queue` mode; neither turn cancels the other.
#[tokio::test]
async fn concurrent_turns_keep_their_outputs_and_queue_order() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = GatedExecutor::new();
    let first = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-2", json!({"query": "a"})),
        )
        .expect("first turn");
    wait_started(&executor, &first.turn_id).await;
    let second = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-2", json!({"query": "b"})),
        )
        .expect("second turn");
    wait_started(&executor, &second.turn_id).await;

    assert_eq!(registry.list_turns(Some("conv-2")).len(), 2);
    executor.release(&second.turn_id);
    wait_status(&registry, &second.turn_id, DuplexTurnStatus::Completed).await;
    // Queue: the later turn completed, but its events wait for turn 1.
    assert!(sink.merged_for(&second.turn_id).is_none());
    assert_eq!(
        registry
            .turn_status(&first.turn_id)
            .expect("first snapshot")
            .status,
        DuplexTurnStatus::Running.as_str(),
        "a new input must not cancel the older turn"
    );

    executor.release(&first.turn_id);
    wait_event(&sink, "TURN_COMPLETED", &first.turn_id).await;
    wait_event(&sink, "TURN_COMPLETED", &second.turn_id).await;
    let merged: Vec<String> = sink
        .events()
        .iter()
        .filter(|event| event["type"] == "TURN_MERGED")
        .map(|event| event["turnId"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(merged, vec![first.turn_id.clone(), second.turn_id.clone()]);
    assert_eq!(
        sink.merged_for(&first.turn_id).expect("first merged")["payload"]["output"]["echo"],
        first.turn_id
    );
    assert_eq!(
        sink.merged_for(&second.turn_id).expect("second merged")["payload"]["output"]["echo"],
        second.turn_id
    );
}

#[tokio::test]
async fn capacity_is_per_session() {
    let (registry, _sink) = registry_with_sink(DuplexTurnConfig::new(1, DuplexOutputPolicy::Queue));
    let executor = GatedExecutor::new();
    let first = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-cap-1", json!({"query": "a"})),
        )
        .expect("first turn");
    wait_started(&executor, &first.turn_id).await;

    let error = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-cap-1", json!({"query": "b"})),
        )
        .expect_err("same session over capacity");
    assert!(
        error.message().contains("TURN_CAPACITY_EXCEEDED"),
        "{error}"
    );

    let other = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-cap-2", json!({"query": "c"})),
        )
        .expect("other session has its own capacity");
    wait_started(&executor, &other.turn_id).await;

    executor.release(&first.turn_id);
    executor.release(&other.turn_id);
    wait_status(&registry, &first.turn_id, DuplexTurnStatus::Completed).await;
    wait_status(&registry, &other.turn_id, DuplexTurnStatus::Completed).await;
}

#[tokio::test]
async fn send_input_targets_the_selected_turn() {
    let (registry, _sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = GatedExecutor::new();
    let turn = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-input", json!({"query": "a"})),
        )
        .expect("turn");
    wait_started(&executor, &turn.turn_id).await;

    registry
        .send_input(&turn.turn_id, json!({"query": "more"}))
        .await
        .expect("input accepted");
    assert_eq!(
        executor
            .inputs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_slice(),
        [(turn.turn_id.clone(), json!({"query": "more"}))]
    );
    assert_eq!(registry.list_turns(Some("conv-input")).len(), 1);

    assert!(registry
        .send_input("missing", json!({"query": "x"}))
        .await
        .expect_err("missing turn")
        .message()
        .contains("TURN_NOT_FOUND"));

    registry.cancel_turn(&turn.turn_id).await.expect("cancel");
    wait_status(&registry, &turn.turn_id, DuplexTurnStatus::Cancelled).await;
    assert!(registry
        .send_input(&turn.turn_id, json!({"query": "late"}))
        .await
        .expect_err("terminal turn")
        .message()
        .contains("TURN_ALREADY_TERMINAL"));
}

#[tokio::test]
async fn cancel_is_first_wins_and_targets_one_turn() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = GatedExecutor::new();
    let first = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-cancel", json!({"query": "a"})),
        )
        .expect("first");
    wait_started(&executor, &first.turn_id).await;
    let second = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-cancel", json!({"query": "b"})),
        )
        .expect("second");
    wait_started(&executor, &second.turn_id).await;

    assert!(registry.cancel_turn(&first.turn_id).await.expect("cancel"));
    wait_event(&sink, "TURN_CANCELLED", &first.turn_id).await;
    assert_eq!(
        executor
            .cancels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_slice(),
        [first.turn_id.clone()]
    );
    assert!(!registry
        .cancel_turn(&first.turn_id)
        .await
        .expect("second cancel is false"));
    assert_eq!(
        registry
            .turn_status(&second.turn_id)
            .expect("second snapshot")
            .status,
        DuplexTurnStatus::Running.as_str(),
        "cancelling one turn must not touch its sibling"
    );

    executor.release(&second.turn_id);
    wait_event(&sink, "TURN_COMPLETED", &second.turn_id).await;
    assert_eq!(
        sink.types_for(&first.turn_id),
        vec!["TURN_STARTED", "TURN_CANCELLED"]
    );
    assert!(sink.merged_for(&first.turn_id).is_none());
}

/// A failed turn emits `TURN_FAILED` and does not block later outputs.
#[tokio::test]
async fn failed_turn_emits_failed_and_releases_the_queue() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = GatedExecutor::new();
    let failing = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-fail", json!({"query": "bad"})),
        )
        .expect("failing turn");
    wait_started(&executor, &failing.turn_id).await;
    let later = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-fail", json!({"query": "good"})),
        )
        .expect("later turn");
    wait_started(&executor, &later.turn_id).await;

    executor.release(&later.turn_id);
    wait_status(&registry, &later.turn_id, DuplexTurnStatus::Completed).await;
    // Queue: the later completion waits for the failing turn's terminal.
    assert!(sink.merged_for(&later.turn_id).is_none());

    executor.fail(&failing.turn_id);
    executor.release(&failing.turn_id);
    wait_event(&sink, "TURN_FAILED", &failing.turn_id).await;
    wait_event(&sink, "TURN_COMPLETED", &later.turn_id).await;

    assert_eq!(
        sink.types_for(&failing.turn_id),
        vec!["TURN_STARTED", "TURN_FAILED"]
    );
    assert_eq!(
        registry
            .turn_status(&failing.turn_id)
            .expect("failed snapshot")
            .status,
        DuplexTurnStatus::Failed.as_str()
    );
    assert!(registry
        .turn_status(&failing.turn_id)
        .expect("failed snapshot")
        .error
        .is_some());
}

#[tokio::test]
async fn drop_policy_suppresses_output_while_an_older_turn_runs() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(4, DuplexOutputPolicy::Drop));
    let executor = GatedExecutor::new();
    let older = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-drop", json!({"query": "a"})),
        )
        .expect("older");
    wait_started(&executor, &older.turn_id).await;
    let newer = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-drop", json!({"query": "b"})),
        )
        .expect("newer");
    wait_started(&executor, &newer.turn_id).await;

    executor.release(&newer.turn_id);
    wait_event(&sink, "TURN_COMPLETED", &newer.turn_id).await;
    let suppressed = sink.merged_for(&newer.turn_id).expect("newer merged");
    assert_eq!(suppressed["payload"]["suppressed"], true);

    executor.release(&older.turn_id);
    wait_event(&sink, "TURN_COMPLETED", &older.turn_id).await;
    let delivered = sink.merged_for(&older.turn_id).expect("older merged");
    assert_eq!(delivered["payload"]["suppressed"], false);
    assert_eq!(delivered["payload"]["output"]["echo"], older.turn_id);
}

#[tokio::test]
async fn interleave_policy_delivers_as_completed() {
    let (registry, sink) =
        registry_with_sink(DuplexTurnConfig::new(4, DuplexOutputPolicy::Interleave));
    let executor = GatedExecutor::new();
    let older = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-interleave", json!({"query": "a"})),
        )
        .expect("older");
    wait_started(&executor, &older.turn_id).await;
    let newer = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-interleave", json!({"query": "b"})),
        )
        .expect("newer");
    wait_started(&executor, &newer.turn_id).await;

    executor.release(&newer.turn_id);
    wait_event(&sink, "TURN_COMPLETED", &newer.turn_id).await;
    executor.release(&older.turn_id);
    wait_event(&sink, "TURN_COMPLETED", &older.turn_id).await;

    let completed: Vec<String> = sink
        .events()
        .iter()
        .filter(|event| event["type"] == "TURN_COMPLETED")
        .map(|event| event["turnId"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        completed,
        vec![newer.turn_id.clone(), older.turn_id.clone()]
    );
}

#[tokio::test]
async fn worker_task_ids_are_attached_to_their_turn() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::default());
    let executor = GatedExecutor::new();
    let first = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-workers", json!({"query": "a"})),
        )
        .expect("first");
    wait_started(&executor, &first.turn_id).await;
    let second = registry
        .start_turn(
            Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
            DuplexTurnStartRequest::new("conv-workers", json!({"query": "b"})),
        )
        .expect("second");
    wait_started(&executor, &second.turn_id).await;

    registry.note_worker_task(&first.turn_id, "w-1");
    registry.note_worker_task(&first.turn_id, "w-2");
    registry.note_worker_task(&second.turn_id, "w-3");
    assert_eq!(
        registry
            .turn_status(&first.turn_id)
            .expect("first snapshot")
            .worker_task_ids,
        vec!["w-1", "w-2"]
    );

    executor.release(&first.turn_id);
    executor.release(&second.turn_id);
    wait_event(&sink, "TURN_COMPLETED", &first.turn_id).await;
    wait_event(&sink, "TURN_COMPLETED", &second.turn_id).await;
    assert_eq!(
        sink.merged_for(&first.turn_id).expect("first merged")["payload"]["workers"],
        json!(["w-1", "w-2"])
    );
    assert_eq!(
        sink.merged_for(&second.turn_id).expect("second merged")["payload"]["workers"],
        json!(["w-3"])
    );
}

#[tokio::test]
async fn ttl_prunes_delivered_terminal_turns() {
    let mut config = DuplexTurnConfig::default();
    config.ttl_ms = 20;
    let (registry, sink) = registry_with_sink(config);
    let turn = registry
        .start_turn(
            Arc::new(EchoExecutor),
            DuplexTurnStartRequest::new("conv-ttl", json!({"query": "a"})),
        )
        .expect("turn");
    wait_event(&sink, "TURN_COMPLETED", &turn.turn_id).await;
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(
        registry.list_turns(Some("conv-ttl")).is_empty(),
        "terminal delivered turns are pruned after the TTL"
    );
}

/// P4.6 L5-style: ten concurrent turns complete, one merged event each, in
/// start order, with the per-turn output intact.
#[tokio::test]
async fn ten_concurrent_turns_complete_with_one_merged_each() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(10, DuplexOutputPolicy::Queue));
    let executor = GatedExecutor::new();
    let mut turns = Vec::new();
    for index in 0..10 {
        let turn = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-l5", json!({"query": format!("q{index}")})),
            )
            .expect("start turn");
        wait_started(&executor, &turn.turn_id).await;
        turns.push(turn);
    }

    for turn in turns.iter().rev() {
        executor.release(&turn.turn_id);
    }
    for turn in &turns {
        wait_event(&sink, "TURN_COMPLETED", &turn.turn_id).await;
    }

    let merged: Vec<Value> = sink
        .events()
        .into_iter()
        .filter(|event| event["type"] == "TURN_MERGED")
        .collect();
    assert_eq!(merged.len(), turns.len(), "exactly one merged per turn");
    let merged_ids: Vec<String> = merged
        .iter()
        .map(|event| event["turnId"].as_str().unwrap_or_default().to_string())
        .collect();
    let expected: Vec<String> = turns.iter().map(|turn| turn.turn_id.clone()).collect();
    assert_eq!(merged_ids, expected);
    for (event, turn) in merged.iter().zip(turns.iter()) {
        assert_eq!(event["payload"]["output"]["echo"], turn.turn_id);
        assert_eq!(event["payload"]["suppressed"], false);
    }
}

/// P6.2: ten concurrent turns with two workers each; worker ids stay on
/// their turn and every turn gets exactly one merged event.
#[tokio::test]
async fn ten_turns_with_two_workers_keep_their_worker_ids() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(10, DuplexOutputPolicy::Queue));
    let executor = GatedExecutor::new();
    let mut turns = Vec::new();
    for index in 0..10 {
        let turn = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new(
                    "conv-p6-workers",
                    json!({"query": format!("q{index}")}),
                ),
            )
            .expect("start turn");
        wait_started(&executor, &turn.turn_id).await;
        registry.note_worker_task(&turn.turn_id, &format!("w{index}-1"));
        registry.note_worker_task(&turn.turn_id, &format!("w{index}-2"));
        turns.push(turn);
    }

    for turn in turns.iter().rev() {
        executor.release(&turn.turn_id);
    }
    for turn in &turns {
        wait_event(&sink, "TURN_COMPLETED", &turn.turn_id).await;
    }

    for (index, turn) in turns.iter().enumerate() {
        assert_eq!(
            sink.types_for(&turn.turn_id),
            vec!["TURN_STARTED", "TURN_MERGED", "TURN_COMPLETED"]
        );
        assert_eq!(
            sink.merged_for(&turn.turn_id).expect("merged")["payload"]["workers"],
            json!([format!("w{index}-1"), format!("w{index}-2")])
        );
    }
}

/// P6.2: cancel racing natural completion yields exactly one terminal
/// state, and a cancelled turn never emits `TURN_MERGED`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_and_completion_race_keeps_one_terminal_state() {
    let (registry, sink) =
        registry_with_sink(DuplexTurnConfig::new(0, DuplexOutputPolicy::Interleave));
    let executor = GatedExecutor::new();
    for index in 0..50 {
        let turn = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new(
                    format!("conv-p6-race-{index}"),
                    json!({"query": index}),
                ),
            )
            .expect("start turn");
        wait_started(&executor, &turn.turn_id).await;

        let cancel_registry = Arc::clone(&registry);
        let cancel_turn = turn.turn_id.clone();
        let cancel_task =
            tokio::spawn(async move { cancel_registry.cancel_turn(&cancel_turn).await });
        let release_executor = Arc::clone(&executor);
        let release_turn = turn.turn_id.clone();
        let release_task = tokio::spawn(async move {
            release_executor.release(&release_turn);
        });
        let (cancel_result, release_result) = tokio::join!(cancel_task, release_task);
        release_result.expect("release task");
        let cancel_won = cancel_result.expect("cancel task").expect("cancel call");

        let mut types = sink.types_for(&turn.turn_id);
        for _ in 0..200 {
            if types
                .iter()
                .any(|type_| type_ == "TURN_COMPLETED" || type_ == "TURN_CANCELLED")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
            types = sink.types_for(&turn.turn_id);
        }
        let completed = types.iter().any(|type_| type_ == "TURN_COMPLETED");
        let cancelled = types.iter().any(|type_| type_ == "TURN_CANCELLED");
        assert!(
            completed ^ cancelled,
            "turn {} must terminate exactly once: {types:?}",
            turn.turn_id
        );
        assert_eq!(
            sink.merged_for(&turn.turn_id).is_some(),
            completed,
            "merged only for completed turns: {types:?}"
        );
        if cancel_won {
            assert!(cancelled, "cancel won but no TURN_CANCELLED: {types:?}");
        } else {
            assert!(completed, "cancel lost but no TURN_COMPLETED: {types:?}");
        }
        let status = registry
            .turn_status(&turn.turn_id)
            .expect("snapshot after the race")
            .status;
        assert_eq!(
            status,
            if completed {
                DuplexTurnStatus::Completed.as_str()
            } else {
                DuplexTurnStatus::Cancelled.as_str()
            }
        );
    }
}

/// P6.2: forty concurrent turns with two workers each (event storm); the
/// queue policy still delivers exactly one merged event per turn, in start
/// order.
#[tokio::test]
async fn event_storm_keeps_one_merged_per_turn_in_order() {
    let (registry, sink) = registry_with_sink(DuplexTurnConfig::new(40, DuplexOutputPolicy::Queue));
    let executor = GatedExecutor::new();
    let mut turns = Vec::new();
    for index in 0..40 {
        let turn = registry
            .start_turn(
                Arc::clone(&executor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("conv-p6-storm", json!({"query": format!("q{index}")})),
            )
            .expect("start turn");
        wait_started(&executor, &turn.turn_id).await;
        registry.note_worker_task(&turn.turn_id, &format!("w{index}-1"));
        registry.note_worker_task(&turn.turn_id, &format!("w{index}-2"));
        turns.push(turn);
    }

    for turn in turns.iter().rev() {
        executor.release(&turn.turn_id);
    }
    for turn in &turns {
        wait_event(&sink, "TURN_COMPLETED", &turn.turn_id).await;
    }

    let events = sink.events();
    assert_eq!(
        events.len(),
        turns.len() * 3,
        "started + merged + completed"
    );
    let merged_ids: Vec<String> = events
        .iter()
        .filter(|event| event["type"] == "TURN_MERGED")
        .map(|event| event["turnId"].as_str().unwrap_or_default().to_string())
        .collect();
    let expected: Vec<String> = turns.iter().map(|turn| turn.turn_id.clone()).collect();
    assert_eq!(merged_ids, expected, "queue order is start order");
    for (index, turn) in turns.iter().enumerate() {
        assert_eq!(
            sink.merged_for(&turn.turn_id).expect("merged")["payload"]["workers"],
            json!([format!("w{index}-1"), format!("w{index}-2")])
        );
    }
}

/// P6.3 soak entry (ignored by default). Runs `DUPLEX_SOAK_TURNS` (default
/// 2000) completed turns through the real registry and samples
/// `/proc/self/status`.
///
/// ```text
/// cargo test -p openjiuwen-core --lib duplex_soak_keeps_threads_and_rss_bounded \
///     -- --ignored --nocapture
/// ```
#[tokio::test]
#[ignore = "soak: run explicitly with --ignored"]
async fn duplex_soak_keeps_threads_and_rss_bounded() {
    let turns: usize = std::env::var("DUPLEX_SOAK_TURNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value| *value > 0)
        .unwrap_or(2_000);
    let mut config = DuplexTurnConfig::new(0, DuplexOutputPolicy::Interleave);
    config.ttl_ms = 1;
    let registry = DuplexTurnRegistry::new(config);
    let sink = CountingSink::new();
    registry.set_event_sink(Some(sink.clone()));

    for index in 0..10 {
        registry
            .start_turn(
                Arc::new(EchoExecutor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("soak-warmup", json!({"i": index})),
            )
            .expect("warmup turn");
    }
    wait_event_count(&sink, 30).await;
    registry.sweep();

    let Some((rss_before, threads_before)) = proc_status() else {
        println!("[duplex-soak] /proc/self/status unavailable; sampling skipped");
        return;
    };
    let started = Instant::now();
    let mut expected_events = sink.count();
    for index in 0..turns {
        registry
            .start_turn(
                Arc::new(EchoExecutor) as Arc<dyn DuplexTurnExecutor>,
                DuplexTurnStartRequest::new("soak", json!({"i": index})),
            )
            .expect("soak turn");
        expected_events += 3;
        wait_event_count(&sink, expected_events).await;
        if index % 200 == 0 {
            registry.sweep();
        }
    }
    registry.sweep();
    tokio::time::sleep(Duration::from_millis(50)).await;

    let (rss_after, threads_after) = proc_status().expect("/proc/self/status after the soak");
    println!(
        "[duplex-soak] turns={turns} elapsedMs={} rssBefore={rss_before}KB \
         rssAfter={rss_after}KB threadsBefore={threads_before} \
         threadsAfter={threads_after}",
        started.elapsed().as_millis()
    );
    assert!(
        threads_after <= threads_before + 2,
        "thread growth: {threads_before} -> {threads_after}"
    );
    assert!(
        rss_after <= rss_before + 256 * 1024,
        "RSS growth: {rss_before}KB -> {rss_after}KB"
    );
}

/// `(VmRSS kB, Threads)` from `/proc/self/status`; `None` off Linux.
fn proc_status() -> Option<(u64, u64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let mut rss_kb = None;
    let mut threads = None;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            rss_kb = value.split_whitespace().next()?.parse().ok();
        } else if let Some(value) = line.strip_prefix("Threads:") {
            threads = value.split_whitespace().next()?.parse().ok();
        }
    }
    Some((rss_kb?, threads?))
}
