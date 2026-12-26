use super::*;
#[tokio::test(start_paused = true)]
async fn progress_after_a_terminal_does_not_reopen_a_delivery() {
    let s = Scenario::new("{}").await;
    s.turn("u", vec![call("one")]).await;
    s.tool(0, "done").await;
    s.finish("ok", vec![]).await;
    s.report(0, fact(ReportKind::Working, "stale")).await;
    s.stop(1, "APPLIED");
    pump().await;
    s.tool(0, "conflict").await;
    assert_eq!(*s.accepted.lock().unwrap(), ["one"]);
    assert_eq!(s.count(), 2);
}

#[tokio::test(start_paused = true)]
async fn trace_preserves_plan_arguments_and_delivery_identity() {
    let ports = Arc::new(RecordingPorts::default());
    ports
        .policies
        .lock()
        .unwrap()
        .insert("local".into(), Policy::default());
    let traces = Arc::new(Mutex::new(Vec::new()));
    let observed = traces.clone();
    let agent = SessionEngine::start_with_diagnostics(
        definition("{}"),
        ports.bindings(),
        move |_, status, event| {
            if status == "TRACE" && matches!(event["action"].as_str(), Some("COMMIT" | "CONSUME")) {
                observed.lock().unwrap().push(event);
            }
        },
    )
    .unwrap();
    assert_eq!(
        agent.refresh_capabilities("tenant", "local").await.status,
        "APPLIED"
    );
    let session = agent
        .open_session(scope(), Attributes::new())
        .await
        .unwrap();
    let turn = session.submit(input("first"));
    pump().await;
    let args = r#"{"city":"深圳"}"#;
    let mut plan = call("lookup");
    plan.arguments_json = args.into();
    let sink = ports.sinks.lock().unwrap()[0].clone();
    assert_eq!(sink.accept(frame(1, "", vec![plan])).status, "ACCEPTED");
    pump().await;
    assert_eq!(turn.completed().await.status, "COMMITTED");
    assert_eq!(
        traces.lock().unwrap()[0]["facts"]["calls"],
        serde_json::json!([{"callId": "lookup", "name": "local", "arguments": args}])
    );
    assert_eq!(
        ports.writes.lock().unwrap()[0]
            .segment
            .last()
            .unwrap()
            .calls[0]
            .arguments_json,
        args
    );
    let s = Scenario {
        ports,
        agent,
        session,
        da: false,
    };
    s.tool(0, "result").await;
    s.finish("ok", vec![]).await;
    let consume = traces.lock().unwrap()[1].clone();
    let key = &consume["facts"]["deliveries"][0];
    assert_eq!(consume["action"], "CONSUME");
    assert_eq!(key["callId"], "lookup");
    assert_eq!(
        consume["detail"],
        format!(
            "[DeliveryKey[group={}, callId=lookup, attempt=1, deliveryId={}, version={}]]",
            key["group"].as_str().unwrap(),
            key["deliveryId"].as_str().unwrap(),
            key["version"]
        )
    );
    s.agent.stop("CANCEL").await;
}
