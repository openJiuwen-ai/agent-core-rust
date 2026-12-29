use super::*;
use async_trait::async_trait;
use std::time::Duration;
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
    panic!(
        "event {type_} for {turn_id} not emitted: {:?}",
        sink.events()
    );
}

struct EchoExecutor;

#[async_trait]
impl DuplexTurnExecutor for EchoExecutor {
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        Ok(json!({"echo": context.turn_id, "session":context.session_id}))
    }
}
struct Delayed(tokio::sync::Semaphore);
#[async_trait]
impl DuplexTurnExecutor for Delayed {
    async fn run_turn(&self, context: DuplexTurnContext) -> Result<Value, BaseError> {
        self.0.acquire().await.unwrap().forget();
        Ok(context.message)
    }
}

fn setup() -> (Arc<DuplexTurnRegistry>, Arc<RecordingSink>) {
    let registry = Arc::new(DuplexTurnRegistry::default());
    let sink = RecordingSink::new();
    registry.set_event_sink(Some(sink.clone()));
    (registry, sink)
}

fn request(session: &str, id: &str) -> DuplexTurnStartRequest {
    let mut request = DuplexTurnStartRequest::new(session, json!({"query":"test"}));
    request.turn_id = Some(id.to_owned());
    request
}

#[tokio::test]
async fn completed_turn_is_delivered_once_and_released() {
    let (registry, sink) = setup();
    let id = registry
        .start_turn(Arc::new(EchoExecutor), request("s1", "one"))
        .unwrap();
    wait_event(&sink, "TURN_COMPLETED", &id).await;
    assert_eq!(
        sink.types_for(&id),
        ["TURN_STARTED", "TURN_MERGED", "TURN_COMPLETED"]
    );
    let merged = sink.merged_for(&id).unwrap();
    assert_eq!(merged["payload"]["suppressed"], false);
    assert_eq!(merged["payload"]["output"]["session"], "s1");
    assert!(!registry.cancel_turn(&id));
    assert!(registry.lock().sessions.is_empty());
}

#[tokio::test]
async fn explicit_cancel_is_a_hard_stop_and_does_not_interrupt_a_second_session() {
    let (registry, sink) = setup();
    let executor = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    let id = registry
        .start_turn(executor.clone(), request("s1", "one"))
        .unwrap();
    assert!(registry
        .start_turn(executor.clone(), request("s2", "one"))
        .is_err());
    let other = registry
        .start_turn(executor.clone(), request("s2", "two"))
        .unwrap();
    wait_event(&sink, "TURN_STARTED", &id).await;
    assert!(registry.cancel_turn(&id));
    assert!(!registry.cancel_turn(&id));
    executor.0.add_permits(2);
    wait_event(&sink, "TURN_COMPLETED", &other).await;
    assert_eq!(sink.types_for(&id), ["TURN_STARTED", "TURN_CANCELLED"]);
}

#[tokio::test]
async fn replacing_an_active_turn_suppresses_its_output() {
    let (registry, sink) = setup();
    let delayed = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    registry
        .start_turn(delayed.clone(), request("s1", "old"))
        .unwrap();
    registry
        .start_turn(Arc::new(EchoExecutor), request("s1", "new"))
        .unwrap();
    delayed.0.add_permits(1);
    wait_event(&sink, "TURN_COMPLETED", "new").await;
    assert_eq!(sink.types_for("old"), ["TURN_STARTED", "TURN_SUPERSEDED"]);
    assert_eq!(sink.events()[1]["payload"]["supersededBy"], "new");
}

#[tokio::test]
async fn rejected_candidate_releases_a_buffered_answer() {
    let registry = DuplexTurnRegistry::for_voice();
    let sink = RecordingSink::new();
    registry.set_event_sink(Some(sink.clone()));
    let delayed = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    registry
        .start_turn(Arc::new(EchoExecutor), request("s1", "old"))
        .unwrap();
    let mut candidate = request("s1", "candidate");
    candidate.message = json!({"outcome":"reject"});
    registry.start_turn(delayed.clone(), candidate).unwrap();
    wait_event(&sink, "TURN_STARTED", "candidate").await;
    assert!(sink.merged_for("old").is_none());
    delayed.0.add_permits(1);
    wait_event(&sink, "TURN_COMPLETED", "old").await;
    assert_eq!(
        sink.merged_for("candidate").unwrap()["payload"]["restoredTurnId"],
        "old"
    );
    assert_eq!(
        sink.types_for("old"),
        ["TURN_STARTED", "TURN_MERGED", "TURN_COMPLETED"]
    );
}
