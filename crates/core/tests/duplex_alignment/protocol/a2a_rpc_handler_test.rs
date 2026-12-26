use super::*;
const AFFINITY: &str = "x-jiuwen-a2a-affinity-key";

fn handler() -> A2aRpcHandler {
    A2aRpcHandler::new(A2aIngressAdapter::default())
}
fn envelope() -> Value {
    json!({"id":"send","method":"message/stream","params":{"message":{"contextId":"ctx","messageId":"m","parts":[{"text":"h"},{"text":"i"}],"metadata":{"remainingMs":300000,"minRevision":5}}}})
}
async fn lookup(handler: &A2aRpcHandler, headers: &Attributes) -> Value {
    handler
        .parse(
            &json!({"id":"read","method":"GetTask","params":{"id":"task"}}).to_string(),
            headers,
        )
        .await
        .control()
        .unwrap()
        .clone()
}

#[test]
fn reject_downgrade_credentials_and_untrusted_query() {
    let service = address();
    for bad in [
        "http://host",
        "https://user@host",
        "https://host?a=b",
        "https://host/#x",
    ] {
        assert!(A2aCallAdapter::instances(&[bad.into()], Some(&service)).is_err());
    }
    let urls = A2aCallAdapter::instances(
        &["https://pod/".into(), "https://pod/a2a/jsonrpc".into()],
        Some(&service),
    )
    .unwrap();
    assert_eq!(urls, [Url::parse("https://pod/a2a/jsonrpc").unwrap()]);
}

#[tokio::test]
async fn fast_final_prevents_regression_and_other_registrations_cannot_read() {
    let h = handler();
    let headers = Attributes::from([(AFFINITY.to_uppercase(), "group".into())]);
    let req = h.parse(&envelope().to_string(), &headers).await;
    let send = req.send().unwrap();
    assert_eq!(send.query, "hi");
    assert_eq!(send.minimum, 5);
    assert!(send.deadline <= tokio::time::Instant::now() + Duration::from_secs(120));
    let sent = Arc::new(Mutex::new(Vec::new()));
    let tx = sent.clone();
    let publisher = req.publisher(move |v| tx.lock().unwrap().push(v)).unwrap();
    let mut reply = Reply {
        target: "task".into(),
        receipt_id: "r1".into(),
        kind: "FINAL".into(),
        reason: "DONE".into(),
        payload_json: "{}".into(),
    };
    publisher.accept(&reply, "completed", json!({})).unwrap();
    publisher.announce("task");
    reply.kind = "PROGRESS".into();
    publisher.accept(&reply, "late", json!({})).unwrap();
    assert_eq!(sent.lock().unwrap().len(), 1);
    assert_eq!(
        sent.lock().unwrap()[0]["result"]["task"]["status"]["state"],
        "TASK_STATE_SUBMITTED"
    );
    let packet = publisher.completed("task", "overwrite");
    assert!(packet.to_string().contains("completed"));
    assert_eq!(packet, publisher.terminal().unwrap());
    let got = lookup(&h, &headers).await;
    assert_eq!(got["id"], "read");
    assert_eq!(got["result"], packet["result"]["task"]);
    assert_eq!(
        lookup(&h, &Attributes::new()).await["error"]["code"],
        -32001
    );
    assert_eq!(lookup(&handler(), &headers).await["error"]["code"], -32001);
    h.clear();
    assert_eq!(lookup(&h, &headers).await["error"]["code"], -32001);
}

#[tokio::test]
async fn malformed_control_and_budget_return_rpc_errors() {
    let handler = handler();
    for (method, code) in [
        ("tasks/get", -32602),
        ("CancelTask", -32602),
        ("unknown", -32601),
    ] {
        let packet = handler
            .parse(
                &json!({"id":9,"method":method}).to_string(),
                &Attributes::new(),
            )
            .await;
        assert_eq!(packet.control().unwrap()["error"]["code"], code);
        assert!(packet.send().is_none());
    }
    let mut body = envelope();
    body["params"]["message"]["metadata"]["remainingMs"] = json!(0);
    assert_eq!(
        handler
            .parse(&body.to_string(), &Attributes::new())
            .await
            .control()
            .unwrap()["error"]["code"],
        -32602
    );
}
