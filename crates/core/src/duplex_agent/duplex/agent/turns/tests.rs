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
async fn overlapping_user_tasks_do_not_change_the_submitted_query() {
    let (registry, sink) = setup();
    let delayed = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    registry
        .start_turn(delayed.clone(), request("s1", "first"))
        .unwrap();
    let next = Arc::new(Delayed(tokio::sync::Semaphore::new(1)));
    registry.start_turn(next, request("s1", "next")).unwrap();
    wait_event(&sink, "TURN_COMPLETED", "next").await;
    assert_eq!(
        sink.merged_for("next").unwrap()["payload"]["output"]["query"],
        "test"
    );
    delayed.0.add_permits(1);
}

#[tokio::test]
async fn submission_follows_arrival_even_when_voice_decisions_finish_out_of_order() {
    let registry = DuplexTurnRegistry::for_voice();
    let sink = RecordingSink::new();
    registry.set_event_sink(Some(sink.clone()));
    let pending = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    let start = |id: &str| {
        registry
            .start_turn(pending.clone(), request("s", id))
            .unwrap();
        TurnObserver {
            registry: Arc::downgrade(&registry),
            task: registry.lock().sessions["s"]
                .tasks
                .last()
                .unwrap()
                .abort
                .id(),
        }
    };
    let running = start("running");
    let ongoing = running.before_submit("s").unwrap();
    assert_eq!(running.submit_if_active("s", || 1), Some(1));
    let stale = start("stale");
    let cancelled = stale.before_submit("s").unwrap();
    let accepted = start("accepted");
    let newer = start("newer");
    assert_eq!(accepted.submit_if_active("s", || 2), Some(2));
    assert!(cancelled.is_cancelled());
    assert!(!ongoing.is_cancelled());
    assert!(stale
        .submit_if_active("s", || panic!("stale input"))
        .is_none());
    assert!(accepted
        .submit_if_active("s", || panic!("duplicate input"))
        .is_none());
    assert_eq!(newer.submit_if_active("s", || 3), Some(3));
    running.on_sealed("s", "running", "温度已调整");
    newer.on_sealed("s", "newer", "风量已调整");
    wait_event(&sink, "TURN_MERGED", "running").await;
    assert_eq!(
        sink.merged_for("running").unwrap()["payload"]["background"],
        true
    );
    assert_eq!(
        sink.merged_for("newer").unwrap()["payload"]["background"],
        false
    );
    assert_eq!(sink.types_for("stale"), ["TURN_STARTED", "TURN_SUPERSEDED"]);
    registry.stop_voice_session("s");
}

#[tokio::test]
async fn a_tool_sealed_during_voice_review_is_delivered_once_after_the_new_answer() {
    let registry = DuplexTurnRegistry::for_voice();
    let sink = RecordingSink::new();
    registry.set_event_sink(Some(sink.clone()));
    let old = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    let next = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    registry
        .start_turn(old.clone(), request("s", "old"))
        .unwrap();
    let observer = TurnObserver {
        registry: Arc::downgrade(&registry),
        task: registry.lock().sessions["s"].tasks[0].abort.id(),
    };
    registry
        .start_turn(next.clone(), request("s", "new"))
        .unwrap();
    observer.on_sealed("s", "old", "风速已调到二档");
    assert_eq!(registry.lock().sessions["s"].deferred.len(), 1);
    old.0.add_permits(1);
    next.0.add_permits(1);
    wait_event(&sink, "TURN_MERGED", "old").await;
    let replies = sink
        .events()
        .into_iter()
        .filter(|event| event["type"] == "TURN_MERGED")
        .collect::<Vec<_>>();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["turnId"], "new");
    assert_eq!(replies[1]["payload"]["output"]["text"], "风速已调到二档");
    assert_eq!(replies[1]["payload"]["background"], true);
}

#[tokio::test]
async fn stopping_a_voice_session_discards_buffered_and_later_tool_answers() {
    let registry = DuplexTurnRegistry::for_voice();
    let pending = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    registry
        .start_turn(pending.clone(), request("s", "old"))
        .unwrap();
    let observer = TurnObserver {
        registry: Arc::downgrade(&registry),
        task: registry.lock().sessions["s"].tasks[0].abort.id(),
    };
    registry.start_turn(pending, request("s", "new")).unwrap();
    observer.on_sealed("s", "old", "queued");
    registry.stop_voice_session("s");
    observer.on_sealed("s", "old", "stale");
    let state = registry.lock();
    assert!(state.events.is_empty() && state.sessions.is_empty());
}

#[tokio::test]
async fn old_result_waits_for_one_new_answer_even_when_other_tools_are_running() {
    let registry = DuplexTurnRegistry::for_voice();
    let sink = RecordingSink::new();
    registry.set_event_sink(Some(sink.clone()));
    let delayed = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    for id in ["first", "second"] {
        registry
            .start_turn(delayed.clone(), request("s", id))
            .unwrap();
    }
    let observer = |idx: usize| TurnObserver {
        registry: Arc::downgrade(&registry),
        task: registry.lock().sessions["s"].tasks[idx].abort.id(),
    };
    let old = observer(0);
    let new = observer(1);
    old.on_sealed("s", "first", "原先的车窗");
    new.on_sealed("s", "second", "现在的空调");
    old.on_sealed("s", "first", "原先的座椅");
    new.on_sealed("s", "second", "现在的风速");
    wait_event(&sink, "TURN_MERGED", "first").await;
    for _ in 0..100 {
        if sink.events().len() == 6 {
            break;
        }
        tokio::task::yield_now().await;
    }
    let replies: Vec<_> = sink
        .events()
        .into_iter()
        .filter(|e| e["type"] == "TURN_MERGED")
        .map(|e| {
            (
                e["payload"]["output"]["text"].as_str().unwrap().to_owned(),
                e["payload"]["background"] == true,
            )
        })
        .collect();
    assert_eq!(
        replies,
        [
            ("现在的空调".into(), false),
            ("原先的车窗".into(), true),
            ("原先的座椅".into(), true),
            ("现在的风速".into(), true)
        ]
    );
    registry.stop_voice_session("s");
}

#[tokio::test]
async fn cancelling_a_buffered_sender_only_discards_its_own_task() {
    let registry = DuplexTurnRegistry::for_voice();
    let sink = RecordingSink::new();
    registry.set_event_sink(Some(sink.clone()));
    let delayed = Arc::new(Delayed(tokio::sync::Semaphore::new(0)));
    registry
        .start_turn(delayed.clone(), request("s", "reuse"))
        .unwrap();
    let old = TurnObserver {
        registry: Arc::downgrade(&registry),
        task: registry.lock().sessions["s"].tasks[0].abort.id(),
    };
    registry.start_turn(delayed, request("s", "next")).unwrap();
    old.on_sealed("s", "reuse", "已撤销的答复");
    assert!(registry.cancel_turn("reuse"));
    registry
        .start_turn(Arc::new(EchoExecutor), request("s", "reuse"))
        .unwrap();
    old.on_sealed("s", "reuse", "迟到的旧答复");
    wait_event(&sink, "TURN_COMPLETED", "reuse").await;
    assert_eq!(
        sink.types_for("reuse")
            .iter()
            .filter(|t| *t == "TURN_MERGED")
            .count(),
        1
    );
    assert_eq!(
        sink.merged_for("reuse").unwrap()["payload"]["output"]["echo"],
        "reuse"
    );
    registry.stop_voice_session("s");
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
