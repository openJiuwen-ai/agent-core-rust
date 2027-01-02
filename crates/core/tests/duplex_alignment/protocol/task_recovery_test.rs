use super::*;
use ReportKind::*;

fn submitted() -> Value {
    json!({"task":{"id":"t","status":{"state":"TASK_STATE_SUBMITTED"}}})
}
fn state(s: &str) -> Value {
    json!({"statusUpdate":{"taskId":"t","status":{"state":s}}})
}
fn message(s: &str, text: &str) -> Value {
    json!({"id":"t","status":{"state":s,"message":{"parts":[{"text":text}]}}})
}
async fn run(first: Vec<Value>, snapshot: Option<Value>) -> (Arc<Script>, Reports) {
    let wire = Script::new([Ok(first), snapshot.map(frame).unwrap_or_else(lost)]);
    let client = A2aCallAdapter::new(
        HashMap::new(),
        |_| Ok(A2aRoute::new("nav", address(), json!({}), "go")),
        wire.clone(),
    );
    let (facts, channel) = sink();
    done(client.execute(execution("c"), channel)).await;
    assert_eq!(
        wire.methods()
            .iter()
            .filter(|m| *m == "SendStreamingMessage")
            .count(),
        1
    );
    assert_eq!(
        kinds(&facts)
            .iter()
            .filter(|k| !matches!(k, Started | Control | Working))
            .count(),
        1
    );
    if wire.methods().len() == 2 {
        let req = wire.requests.lock().unwrap();
        assert_eq!(req[1].method, "GetTask");
        assert_eq!(req[1].params, json!({"id":"t"}));
        assert_eq!(req[1].address, req[0].address);
        assert_eq!(
            req[1].headers["x-jiuwen-a2a-affinity-key"],
            req[0].headers["x-jiuwen-a2a-affinity-key"]
        );
        assert!(!req[1].headers.contains_key("Idempotency-Key"));
    }
    (wire, facts)
}
#[tokio::test]
async fn unbound_eof_or_explicit_failure_does_not_trigger_lookup() {
    let (wire, facts) = run(vec![], None).await;
    assert_eq!(wire.methods().len(), 1);
    assert_eq!(last(&facts).kind, AttemptFailed);
    let (wire, facts) = run(vec![state("FAILED")], None).await;
    assert_eq!(wire.methods().len(), 1);
    assert_eq!(last(&facts).kind, Failed);
}
#[tokio::test]
async fn no_terminal_from_another_task_or_ongoing_read() {
    let mut wrong = message("COMPLETED", "private");
    wrong["id"] = json!("other");
    for snapshot in [Some(wrong), Some(state("WORKING")), None] {
        let (wire, facts) = run(vec![submitted(), state("COMPLETED")], snapshot).await;
        assert_eq!(wire.methods().len(), 2);
        let r = last(&facts);
        assert_eq!(r.kind, AttemptFailed);
        assert!(!r.retryable);
        assert!(!r.payload_json.contains("private"));
    }
}

#[tokio::test]
async fn foreign_task_after_submission_is_a_protocol_error_without_artifact_delivery() {
    let foreign = json!({
        "id": "foreign",
        "status": {"state": "TASK_STATE_COMPLETED"},
        "artifacts": [{"artifactId": "route", "parts": [{"text": "他人任务内容"}]}]
    });
    let (wire, facts) = run(vec![submitted()], Some(foreign)).await;
    assert_eq!(wire.methods(), ["SendStreamingMessage", "GetTask"]);
    let report = last(&facts);
    assert_eq!(report.kind, AttemptFailed);
    assert_eq!(report.evidence, SendEvidence::Unknown);
    assert_eq!(report.payload_json, r#"{"error":"PROTOCOL_ERROR"}"#);
    assert!(!report.retryable);
    assert!(facts
        .lock()
        .unwrap()
        .iter()
        .all(|r| !r.payload_json.contains("他人任务内容")));
}

#[tokio::test]
async fn thin_questions_and_answers_use_only_original_task() {
    for (state_name, kind) in [("INPUT_REQUIRED", NeedsInput), ("COMPLETED", Completed)] {
        let (wire, facts) = run(
            vec![state(state_name)],
            Some(message(state_name, "recovered")),
        )
        .await;
        assert_eq!(wire.methods().len(), 2);
        assert_eq!(last(&facts).kind, kind);
        assert!(last(&facts).payload_json.contains("recovered"));
    }
    let (_, facts) = run(vec![state("INPUT_REQUIRED")], None).await;
    assert_eq!(last(&facts).kind, NeedsInput);
}
#[tokio::test]
async fn unfinished_chunks_and_progress_cannot_replace_an_answer() {
    let fragment = json!({"artifactUpdate":{"taskId":"t","lastChunk":false,"artifact":{"artifactId":"a","parts":[{"text":"partial"}]}}});
    let (_, facts) = run(vec![submitted(), fragment, state("COMPLETED")], None).await;
    assert_eq!(last(&facts).kind, AttemptFailed);
    assert!(!last(&facts).payload_json.contains("partial"));
    let progress = json!({"artifactUpdate":{"taskId":"t","artifact":{"artifactId":"p","metadata":{"stage":"working"},"parts":[{"text":"progress"}]}}});
    let (_, facts) = run(
        vec![
            submitted(),
            progress.clone(),
            progress,
            message("COMPLETED", "answer"),
        ],
        None,
    )
    .await;
    assert_eq!(kinds(&facts).iter().filter(|k| **k == Working).count(), 1);
    assert!(last(&facts).payload_json.contains("answer"));
    assert!(!last(&facts).payload_json.contains("progress"));
}
#[tokio::test]
async fn deduplicate_append_and_keep_structured_metadata() {
    let first = json!({"artifactUpdate":{"taskId":"t","artifact":{"artifactId":"a","parts":[{"text":"one"}]}}});
    let next = json!({"artifactUpdate":{"taskId":"t","eventId":"chunk2","append":true,"lastChunk":true,
        "artifact":{"artifactId":"a","metadata":{"business_status":"failed","result_text":"denied"},
            "parts":[{"text":"two"},{"data":{"count":3}}]}}});
    let (wire, facts) = run(
        vec![submitted(), first, next.clone(), next, state("COMPLETED")],
        None,
    )
    .await;
    assert_eq!(wire.methods().len(), 1);
    assert_eq!(last(&facts).kind, Completed);
    let body: Value = serde_json::from_str(&last(&facts).payload_json).unwrap();
    assert_eq!(
        body["artifacts"][0]["parts"],
        json!([{"text":"one"},{"text":"two"},{"data":{"count":3}}])
    );
    assert_eq!(body["metadata"]["business_status"], "failed");
    assert_eq!(body["metadata"]["sourceCallId"], "c");
}
#[tokio::test]
async fn dropped_stream_allows_one_read_but_explicit_rejection_does_not() {
    for rejected in [false, true] {
        let reads = Arc::new(AtomicUsize::new(0));
        let counter = reads.clone();
        let transport = A2aHttp::bind(
            move |req| {
                assert!(req.body.contains("GetTask"));
                counter.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move {
                    Ok(RpcHttpResponse {
                        status: 200,
                        headers: Attributes::new(),
                        body: json!({"result":message("COMPLETED","recovered")})
                            .to_string()
                            .into_bytes(),
                    })
                })
            },
            move |req, cb| {
                assert!(req.group.is_some());
                cb.data(json!({"result":submitted()}).to_string());
                if rejected {
                    cb.data(
                        json!({"error":{"code":-32603,"message":"failure","data":"private"}})
                            .to_string(),
                    );
                } else {
                    cb.fail(RpcFailure::classified(
                        RpcFailureKind::TransportIo,
                        SendEvidence::Unknown,
                    ));
                }
                Ok(Box::new(|| {}))
            },
        );
        let adapter = A2aCallAdapter::new(
            HashMap::new(),
            |_| Ok(A2aRoute::new("nav", address(), json!({}), "go")),
            transport,
        );
        let (facts, sink) = sink();
        done(adapter.execute(execution("c"), sink)).await;
        let r = last(&facts);
        if rejected {
            assert_eq!(r.kind, AttemptFailed);
            assert!(!r.retryable);
            assert_eq!(
                serde_json::from_str::<Value>(&r.payload_json).unwrap(),
                json!({"code":-32603,"message":"failure"})
            );
            assert_eq!(reads.load(Ordering::SeqCst), 0);
        } else {
            assert_eq!(r.kind, Completed);
            assert!(r.payload_json.contains("recovered"));
            assert_eq!(reads.load(Ordering::SeqCst), 1);
        }
    }
}

#[tokio::test]
async fn readback_requires_one_complete_unambiguous_task_and_never_masks_protocol_errors() {
    let good = message("COMPLETED", "answer");
    for frames in [
        vec![],
        vec![good.clone(), good.clone()],
        vec![json!({"task":{"status":{"state":"COMPLETED"}}})],
        vec![json!({"id":"t","taskId":"other","status":{"state":"COMPLETED"}})],
        vec![json!({"id":"t","status":{"state":"TASK_STATE_TASK_STATE_COMPLETED"}})],
        vec![json!({"id":"t","status":{"state":"COMPLETED","message":"oops"}})],
        vec![json!({"statusUpdate":{"taskId":"t","status":{"state":"COMPLETED"}}})],
        vec![json!({"id":"t","status":{"state":42}})],
        vec![json!({"message":{"parts":[{"text":"unbound"}]}})],
    ] {
        let wire = Script::new([frame(state("INPUT_REQUIRED")), Ok(frames)]);
        let client = A2aCallAdapter::new(
            HashMap::new(),
            |_| Ok(A2aRoute::new("nav", address(), json!({}), "go")),
            wire.clone(),
        );
        let (facts, channel) = sink();
        done(client.execute(execution("x"), channel)).await;
        let report = last(&facts);
        assert_eq!(report.kind, AttemptFailed);
        assert_eq!(report.payload_json, r#"{"error":"PROTOCOL_ERROR"}"#);
        assert!(!report.retryable);
        assert_eq!(wire.methods(), ["SendStreamingMessage", "GetTask"]);
    }
    let (_, facts) = run(vec![submitted()], Some(json!({"task":good}))).await;
    assert_eq!(last(&facts).kind, Completed);
}

#[tokio::test]
async fn timeout_cancellation_and_local_failures_are_not_lost_streams() {
    for kind in [
        RpcFailureKind::Timeout,
        RpcFailureKind::Cancelled,
        RpcFailureKind::Interrupted,
        RpcFailureKind::Unknown,
        RpcFailureKind::ProtocolError,
        RpcFailureKind::DeliveryFailed,
    ] {
        let transport = A2aHttp::bind(
            |_| panic!("unexpected GetTask"),
            move |_, cb| {
                cb.data(json!({"result":submitted()}).to_string());
                cb.fail(RpcFailure::classified(kind, SendEvidence::Unknown));
                Ok(Box::new(|| {}))
            },
        );
        let client = A2aCallAdapter::new(
            HashMap::new(),
            |_| Ok(A2aRoute::new("nav", address(), json!({}), "go")),
            transport,
        );
        let (facts, channel) = sink();
        done(client.execute(execution("one"), channel)).await;
        let report = last(&facts);
        assert_eq!(report.kind, AttemptFailed);
        assert_eq!(
            serde_json::from_str::<Value>(&report.payload_json).unwrap(),
            RpcFailure::classified(kind, SendEvidence::Unknown)
                .payload
                .unwrap()
        );
        assert!(!report.retryable);
    }
}
