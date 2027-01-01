use super::*;
use ReportKind::*;

fn message() -> RemoteMessage {
    RemoteMessage::new("nav", "https://example.invalid", "go").unwrap()
}
fn response(status: &str, text: &str, revision: u64) -> Value {
    json!({"id":"t","status":{"state":status,"message":{"parts":[{"text":text}],"metadata":{"revision":revision}}}})
}
fn call(id: &str) -> RemoteCall {
    RemoteCall::from(&execution(id))
}

#[tokio::test]
async fn ordinary_and_duplex_calls_share_versions_but_only_inside_one_scope() {
    let wire = Script::new([
        frame(response("COMPLETED", "done", 8)),
        frame(response("INPUT_REQUIRED", "where?", 11)),
        frame(response("COMPLETED", "ok", 6)),
        frame(response("COMPLETED", "ok", 1)),
        frame(response("COMPLETED", "ok", 2)),
    ]);
    let remote = RemoteAgent::new(wire.clone());
    let tool =
        A2aCallAdapter::with_remote_agent(HashMap::new(), |_| Ok(message().route), remote.clone());
    let mut msg = message();
    msg.min_revision = 3;
    msg.route
        .headers
        .insert("IDEMPOTENCY-KEY".into(), "spoof".into());
    msg.route
        .headers
        .insert("X-Jiuwen-A2a-Affinity-Key".into(), "spoof".into());
    msg.route.session = json!({"messageId":"original-ASR"});
    let result = remote.invoke(call("first"), msg).await.unwrap();
    assert_eq!(result.kind(), Completed);
    assert_eq!(result.text(), "done");
    let (facts, sink) = sink();
    done(tool.execute(execution("second"), sink)).await;
    assert_eq!(last(&facts).kind, NeedsInput);
    let mut other = call("other");
    other.scope.device_id = "other-device".into();
    remote.invoke(other, message()).await.unwrap();
    remote.invoke(call("third"), message()).await.unwrap();
    tool.release(&execution("third").scope);
    remote.invoke(call("next"), message()).await.unwrap();
    assert_eq!(
        wire.methods(),
        [
            "SendMessage",
            "SendStreamingMessage",
            "SendMessage",
            "SendMessage",
            "SendMessage"
        ]
    );
    let seen = wire.requests.lock().unwrap();
    let first = &seen[0];
    assert_eq!(first.address.path(), "/a2a/jsonrpc");
    assert_eq!(
        first.params["message"]["metadata"]["session"]["messageId"],
        "original-ASR"
    );
    assert_eq!(first.headers["Idempotency-Key"], "op-first");
    assert!(!first.headers.values().any(|h| h == "spoof"));
    for (request, rev) in seen.iter().zip([3, 8, 0, 11, 0]) {
        assert_eq!(request.params["message"]["metadata"]["minRevision"], rev);
    }
}

#[tokio::test]
async fn stream_yields_all_business_progress_tool_yields_one_and_keeps_control() {
    let mut tick = response("WORKING", "heartbeat", 0);
    tick["status"]["message"]["metadata"]["reason"] = json!("CONTROL");
    let frames = vec![
        tick,
        response("WORKING", "one", 1),
        response("WORKING", "two", 2),
        response("COMPLETED", "done", 3),
        response("FAILED", "ignored", 4),
    ];
    let wire = Script::new([Ok(frames.clone()), Ok(frames)]);
    let remote = RemoteAgent::new(wire.clone());
    let results = Arc::new(Mutex::new(Vec::new()));
    let target = results.clone();
    done(remote.stream(call("u1"), message(), move |item| {
        target.lock().unwrap().push((item.kind(), item.text()))
    }))
    .await;
    assert_eq!(
        *results.lock().unwrap(),
        [
            (Working, "one".into()),
            (Working, "two".into()),
            (Completed, "done".into())
        ]
    );
    let tool = A2aCallAdapter::with_remote_agent(HashMap::new(), |_| Ok(message().route), remote);
    let (facts, sink) = sink();
    done(tool.execute(execution("t1"), sink)).await;
    assert_eq!(kinds(&facts), [Started, Control, Working, Completed]);
    assert_eq!(wire.methods(), ["SendStreamingMessage"; 2]);
}

#[tokio::test]
async fn missing_terminal_is_read_once_and_invalid_metadata_is_never_sent() {
    let wire = Script::new([
        frame(json!({"task":{"id":"t","status":{"state":"SUBMITTED"}}})),
        frame(response("COMPLETED", "recovered", 2)),
        frame(
            json!({"id":"t","status":{"state":"COMPLETED"},"artifacts":[{"artifactId":"a","parts":[{"text":"a"},{"text":"b"}]}]}),
        ),
        frame(response("INPUT_REQUIRED", "follow up", 4)),
        lost(),
    ]);
    let remote = RemoteAgent::new(wire.clone());
    assert_eq!(
        remote
            .invoke(call("recover"), message())
            .await
            .unwrap()
            .text(),
        "recovered"
    );
    assert_eq!(
        remote
            .invoke(call("artifact"), message())
            .await
            .unwrap()
            .text(),
        "ab"
    );
    let question = remote.invoke(call("question"), message()).await.unwrap();
    assert_eq!(question.kind(), NeedsInput);
    assert_eq!(question.text(), "follow up");
    let failed = remote.invoke(call("fail"), message()).await.unwrap();
    assert_eq!(failed.kind(), AttemptFailed);
    let mut msg = message();
    msg.route.metadata = json!({"remainingMs": 1});
    let invalid = remote.invoke(call("invalid"), msg).await.unwrap();
    assert_eq!(invalid.kind(), AttemptFailed);
    assert_eq!(invalid.report.evidence, SendEvidence::NotSent);
    assert_eq!(
        wire.methods(),
        [
            "SendMessage",
            "GetTask",
            "SendMessage",
            "SendMessage",
            "SendMessage"
        ]
    );
}

#[tokio::test]
async fn malformed_artifact_without_identity_is_not_a_silent_success() {
    let wire = Script::new([frame(
        json!({"id":"t","status":{"state":"COMPLETED"},"artifacts":[{"parts":[{"text":"unchecked"}]}]}),
    )]);
    let result = RemoteAgent::new(wire.clone())
        .invoke(call("invalid"), message())
        .await
        .unwrap();
    assert_eq!(result.kind(), AttemptFailed);
    assert_eq!(result.report.payload_json, r#"{"error":"PROTOCOL_ERROR"}"#);
    assert!(!result.report.retryable);
    assert_eq!(wire.methods(), ["SendMessage"]);
}

#[tokio::test]
async fn a_stream_queued_before_release_keeps_its_original_client() {
    let wire = Script::new([
        frame(response("COMPLETED", "seed", 7)),
        frame(response("COMPLETED", "old", 11)),
        frame(response("COMPLETED", "fresh", 1)),
    ]);
    let agent = RemoteAgent::new(wire.clone());
    agent.invoke(call("seed"), message()).await.unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = agent.stream_with_async_route(
        call("queued"),
        async move {
            rx.await.unwrap();
            Ok(message())
        },
        |_| {},
    );
    agent.release(&call("queued").scope);
    tx.send(()).unwrap();
    done(handle).await;
    agent.invoke(call("fresh"), message()).await.unwrap();
    let seen = wire.requests.lock().unwrap();
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[1].params["message"]["metadata"]["minRevision"], 7);
    assert_eq!(seen[2].params["message"]["metadata"]["minRevision"], 0);
}
