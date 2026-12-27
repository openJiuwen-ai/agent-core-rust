use super::*;
use ReportKind::*;
fn result(state: &str, revision: u64) -> Value {
    json!({"id":"r","status":{"state":state,"message":{"parts":[{"text":"visible"}],"metadata":{"revision":revision}}}})
}
#[tokio::test]
async fn preserve_device_message_and_confirm_only_answer_or_question_history() {
    let wire = Script::new([
        frame(result("COMPLETED", 2)),
        Ok(vec![result("WORKING", 8), result("FAILED", 9)]),
        frame(result("INPUT_REQUIRED", 7)),
        frame(result("COMPLETED", 5)),
        frame(result("COMPLETED", 10)),
    ]);
    let client = A2aCallAdapter::new(
        HashMap::new(),
        |_| {
            Ok(A2aRoute::new(
                "nav",
                address(),
                json!({"messageId":"original","deviceId":"spoof"}),
                "go",
            ))
        },
        wire.clone(),
    );
    let (_, sink) = sink();
    for id in ["a", "b", "c", "d", "e"] {
        done(client.execute(execution(id), sink.clone())).await;
    }
    for (req, rev) in wire.requests.lock().unwrap().iter().zip([0, 2, 2, 7, 7]) {
        let message = &req.params["message"];
        assert_eq!(message["metadata"]["minRevision"], rev);
        assert_eq!(message["metadata"]["session"]["messageId"], "original");
        assert_eq!(message["metadata"]["session"]["deviceId"], "device");
        assert_eq!(message["messageId"], req.headers["Idempotency-Key"]);
    }
}
#[tokio::test]
async fn explicit_silence_cannot_hide_a_result_or_question() {
    let silent = json!({"id":"s","status":{"state":"COMPLETED","message":{"parts":[],"metadata":{"reason":"SILENT","facts":[],"delivered":[]}}}});
    let mut answer = silent.clone();
    answer["status"]["message"]["parts"] = json!([{"text":"answer"}]);
    let mut question = silent.clone();
    question["status"]["state"] = json!("INPUT_REQUIRED");
    let mut artifact = silent.clone();
    artifact["artifacts"] = json!([{"artifactId":"a","parts":[{"text":"result"}]}]);
    let wire = Script::new([
        frame(silent),
        frame(answer),
        frame(question),
        frame(artifact),
    ]);
    let client = A2aCallAdapter::new(
        HashMap::new(),
        |_| Ok(A2aRoute::new("nav", address(), json!({}), "go")),
        wire,
    );
    for (kind, answerable) in [
        (Completed, false),
        (Completed, true),
        (NeedsInput, true),
        (Completed, true),
    ] {
        let (facts, sink) = sink();
        done(client.execute(execution("c"), sink)).await;
        assert_eq!(last(&facts).kind, kind);
        assert_eq!(last(&facts).answerable, answerable);
    }
}
#[tokio::test]
async fn control_heartbeat_and_repeated_working_do_not_mask_first_progress_or_terminal() {
    let mut control = result("WORKING", 0);
    control["status"]["message"]["metadata"]["reason"] = json!("CONTROL");
    let wire = Script::new([Ok(vec![
        control,
        result("WORKING", 0),
        result("WORKING", 0),
        result("COMPLETED", 1),
        result("FAILED", 0),
    ])]);
    let client = A2aCallAdapter::new(
        HashMap::new(),
        |_| Ok(A2aRoute::new("nav", address(), json!({}), "go")),
        wire,
    );
    let (facts, sink) = sink();
    done(client.execute(execution("x"), sink)).await;
    assert_eq!(kinds(&facts), [Started, Control, Working, Completed]);
}
#[tokio::test]
async fn stream_cut_after_progress_cannot_replay_a_bound_submission() {
    let wire = Script::new([frame(
        json!({"taskId":"id","status":{"state":"WORKING","message":{"parts":[{"text":"working"}]}}}),
    )]);
    let client = A2aCallAdapter::new(
        HashMap::new(),
        |_| Ok(A2aRoute::new("nav", address(), json!({}), "go")),
        wire.clone(),
    );
    let (facts, sink) = sink();
    done(client.execute(execution("x"), sink)).await;
    assert_eq!(wire.methods(), ["SendStreamingMessage"]);
    assert_eq!(kinds(&facts), [Started, Working, AttemptFailed]);
    assert!(!last(&facts).retryable);
    assert!(last(&facts)
        .payload_json
        .contains("STREAM_ENDED_WITHOUT_TERMINAL"));
}
