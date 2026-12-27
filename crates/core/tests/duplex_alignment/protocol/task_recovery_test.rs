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
                    cb.fail(RpcFailure::new("broken", SendEvidence::Unknown, true));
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
