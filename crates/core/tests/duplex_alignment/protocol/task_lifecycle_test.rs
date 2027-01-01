use super::*;
use ReportKind::*;

async fn run(steps: Vec<RpcResult<Vec<Value>>>) -> (Arc<Script>, Reports) {
    let wire = Script::new(steps);
    let (facts, channel) = sink();
    done(mcp(wire.clone()).execute(execution("one"), channel)).await;
    (wire, facts)
}
#[tokio::test]
async fn accepted_task_disallows_replay_even_if_read_failed_or_id_changed() {
    for response in [
        lost(),
        frame(json!({"taskId":"other","status":"completed"})),
    ] {
        let (wire, facts) = run(vec![
            frame(json!({"task":{"taskId":"a","status":"working"}})),
            response,
        ])
        .await;
        assert_eq!(wire.methods(), ["tools/call", "tasks/get"]);
        let r = last(&facts);
        assert_eq!(r.kind, AttemptFailed);
        assert_eq!(r.evidence, SendEvidence::Unknown);
        assert!(!r.retryable);
    }
    let (wire, facts) = run(vec![
        frame(json!({"taskId":"a","status":"completed"})),
        frame(json!({"taskId":"else","content":"private"})),
    ])
    .await;
    assert_eq!(wire.methods(), ["tools/call", "tasks/result"]);
    assert_eq!(last(&facts).kind, AttemptFailed);
    assert!(!last(&facts).payload_json.contains("private"));
}
#[tokio::test]
async fn top_level_creation_and_one_empty_envelope_wait_for_real_result() {
    let (wire, facts) = run(vec![
        frame(json!({"taskId":"a","status":"working","statusMessage":"QUEUED","pollInterval":10})),
        frame(json!({})),
        frame(json!({"taskId":"a","status":"completed"})),
        frame(json!({"content":[{"text":"done"}]})),
    ])
    .await;
    assert_eq!(
        wire.methods(),
        ["tools/call", "tasks/get", "tasks/get", "tasks/result"]
    );
    assert_eq!(kinds(&facts), [Started, Control, Completed]);
    assert!(last(&facts).payload_json.contains("done"));
}
#[tokio::test]
async fn known_failure_and_questions_survive_missing_results() {
    for (status, choice, kind) in [
        ("failed", false, Failed),
        ("input_required", false, NeedsInput),
        ("completed", true, NeedsInput),
    ] {
        let task = json!({"taskId":"q","status":status,"statusMessage":"prompt","pending_user_choice":choice,
            "inputRequests":{"q1":{"method":"elicitation/create"}}});
        let (_, facts) = run(vec![frame(task), lost()]).await;
        let r = last(&facts);
        assert_eq!(r.kind, kind);
        let payload: Value = serde_json::from_str(&r.payload_json).unwrap();
        assert_eq!(payload["statusMessage"], "prompt");
        assert_eq!(payload["taskId"], "q");
        assert_eq!(
            payload["inputRequests"]["q1"]["method"],
            "elicitation/create"
        );
        if choice {
            assert_eq!(payload["pending_user_choice"], true);
        }
    }
}

#[tokio::test]
async fn handshake_headers_custom_ttl_and_reserved_keys() {
    let wire = Script::new([
        frame(json!({"protocolVersion":"2025-11-25"})),
        Ok(vec![]),
        frame(json!({"task":{"taskId":"q","status":"working","pollInterval":40}})),
        frame(json!({"taskId":"q","status":"completed"})),
        frame(json!({"ok":true})),
    ]);
    let client = McpCallAdapter::new(
        HashMap::new(),
        |_| {
            let mut route = McpRoute::new(address(), "server-nav", json!({"sessionId":"s1"}));
            route.task = true;
            route.task_ttl_ms = 1234;
            route.metadata =
                json!({"Tool_call-id":"spoof","session":"spoof","tenant":"spoof","other":42});
            Ok(route)
        },
        wire.clone(),
    );
    let (facts, channel) = sink();
    let now = tokio::time::Instant::now();
    done(client.execute(execution("c"), channel)).await;
    assert!(now.elapsed() >= Duration::from_millis(40));
    assert_eq!(last(&facts).kind, Completed);
    let req = wire.requests.lock().unwrap();
    assert_eq!(req.len(), 5);
    for r in &req[1..] {
        assert_eq!(r.headers["Mcp-Session-Id"], "server-1");
        assert_eq!(r.headers["MCP-Protocol-Version"], "2025-11-25");
    }
    assert_eq!(
        req[2].params["_meta"],
        json!({"toolCallId":"c","operationKey":"op-c","session":{"sessionId":"s1"},"other":42})
    );
    assert_eq!(req[2].headers["Idempotency-Key"], "op-c");
    assert_eq!(req[2].params["task"]["ttl"], 1234);
    assert_eq!(req[2].params["name"], "server-nav");
    assert!(!req[3].headers.contains_key("Idempotency-Key"));
}

#[tokio::test]
async fn queue_tokens_are_local_and_preserve_raw_working_status() {
    assert!(McpTaskStatusMessagePolicy::new(" run ", "RUN", "resume").is_err());
    assert!(McpTaskStatusMessagePolicy::new("q", "running", " ").is_err());
    let custom = McpTaskStatusMessagePolicy::new("WAIT", "RUN", "RESUME")
        .unwrap()
        .with_token_extractor(|s| s.split_once(':').map(|(_, v)| v.to_owned()));
    assert!(!custom.is_queued(None));
    for (policy, message, kind) in [
        (custom.clone(), "state: wait ", Control),
        (custom, "QUEUED", Working),
        (
            McpTaskStatusMessagePolicy::default(),
            "state: wait ",
            Working,
        ),
        (McpTaskStatusMessagePolicy::default(), " Queued ", Control),
    ] {
        let task = json!({"taskId":"a","status":"working","statusMessage":message});
        let wire = Script::new([
            frame(task.clone()),
            frame(json!({"taskId":"a","status":"completed"})),
            frame(json!({"ok":true})),
        ]);
        let (facts, channel) = sink();
        done(
            mcp(wire)
                .with_status_messages(policy)
                .execute(execution("one"), channel),
        )
        .await;
        assert_eq!(kinds(&facts), [Started, kind, Completed]);
        let raw: Value = serde_json::from_str(&facts.lock().unwrap()[1].payload_json).unwrap();
        assert_eq!(raw, task);
    }
}
