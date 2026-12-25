use super::*;
use ReportKind::*;

#[tokio::test]
async fn queued_is_control_active_once_then_failure() {
    for active in [false, true] {
        let mut steps = vec![frame(
            json!({"task":{"taskId":"a","status":"working","statusMessage":"QUEUED","pollInterval":10}}),
        )];
        if active {
            for _ in 0..2 {
                steps.push(frame(json!({"taskId":"a","status":"working","statusMessage":"ACTIVE_RUNNING","pollInterval":10})));
            }
        }
        steps.push(frame(json!({"taskId":"a","status":"failed"})));
        steps.push(frame(json!({"isError":true})));
        let wire = Script::new(steps);
        let (facts, channel) = sink();
        done(mcp(wire).execute(execution("one"), channel)).await;
        if active {
            assert_eq!(kinds(&facts), [Started, Control, Working, Failed]);
            assert_eq!(
                facts.lock().unwrap()[2].prepared_text.as_deref(),
                Some("执行中")
            );
        } else {
            assert_eq!(kinds(&facts), [Started, Control, Failed]);
        }
    }
}

#[tokio::test]
async fn discover_with_session_token_and_verify_version_after_pagination() {
    for changed in [false, true] {
        let wire = Script::new([
            frame(json!({"tools_version":10})),
            frame(json!({"protocolVersion":"2025-11-25"})),
            Ok(vec![]),
            frame(json!({"tools":[{"name":"nav"}],"nextCursor":"two"})),
            frame(json!({"tools":[{"name":"stop"}]})),
            frame(json!({"tools_version":if changed{11}else{10}})),
        ]);
        let tenant = Attributes::from([("X-Mcp-Tenant-Key".into(), "t".into())]);
        let filters = Attributes::from([("model".into(), "a + b".into())]);
        let catalog = McpCatalog::new(
            Arc::new(mcp(wire.clone())),
            Url::parse("https://example.invalid/rpc/?key=excluded").unwrap(),
            tenant.clone(),
            filters,
            json!({"filter":"nav"}),
        );
        let version = catalog.probe().await.unwrap();
        let result = catalog.list(&version).await;
        assert_eq!(result.is_err(), changed);
        if let Ok(result) = result {
            assert!(result.stateless_version.is_empty());
            assert_eq!(
                result.tools.iter().map(|t| t.name()).collect::<Vec<_>>(),
                ["nav", "stop"]
            );
        }
        let req = wire.requests.lock().unwrap();
        assert_eq!(req[0].kind, RpcKind::Get);
        assert_eq!(
            req[0].address.as_str(),
            "https://example.invalid/rpc/tools/version?model=a+%2B+b"
        );
        assert!(req[0].body().is_none());
        assert_eq!(req[0].headers, tenant);
        for (i, r) in req[1..5].iter().enumerate() {
            let body: Value = serde_json::from_str(&r.body().unwrap()).unwrap();
            assert_eq!(body.get("id").is_none(), i == 1);
            if i > 0 {
                assert_eq!(r.headers["Mcp-Session-Id"], "server-1");
            }
        }
        assert_eq!(req[4].params["cursor"], "two");
    }
}

#[tokio::test]
async fn renewal_allows_one_confirmed_rejection_and_no_ambiguous_replay() {
    let wire = Script::new([
        Err(check_status(401).unwrap_err()),
        frame(json!({})),
        Ok(vec![]),
        lost(),
    ]);
    let auth = McpCallAdapter::authenticated(wire.clone(), address(), |_| {
        Attributes::from([
            ("Authorization".into(), "new".into()),
            ("Mcp-Session-Id".into(), "spoof".into()),
        ])
    });
    let client = mcp(auth);
    let (facts, channel) = sink();
    done(client.execute(execution("x"), channel.clone())).await;
    assert!(last(&facts).retryable);
    assert_eq!(last(&facts).evidence, SendEvidence::NotExecuted);
    assert_eq!(wire.methods(), ["tools/call"]);
    let mut second = execution("x");
    second.attempt = 2;
    done(client.execute(second, channel)).await;
    assert_eq!(last(&facts).evidence, SendEvidence::Unknown);
    assert!(!last(&facts).retryable);
    assert_eq!(
        wire.methods(),
        [
            "tools/call",
            "initialize",
            "notifications/initialized",
            "tools/call"
        ]
    );
    let req = wire.requests.lock().unwrap();
    assert_eq!(req[3].headers["Authorization"], "new");
    assert_eq!(req[3].headers["Mcp-Session-Id"], "server-1");
}

#[derive(Default)]
struct Device {
    polling: Notify,
    stop: Notify,
    release: Notify,
    commands: Mutex<Vec<RpcRequest>>,
}
#[async_trait]
impl RpcTransport for Device {
    async fn exchange(
        &self,
        req: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        frames.sent();
        match req.method.as_str() {
            "initialize" => return Ok(Some("ctrl".into())),
            "notifications/initialized" => {}
            "tools/call" if req.address == address() => {
                frames.accept(json!({"taskId":"q","status":"working"}))?;
            }
            "tools/call" => {
                self.commands.lock().unwrap().push(req);
                frames.accept(json!({"accepted":true}))?;
                self.stop.notify_one();
            }
            "tasks/get" => {
                self.polling.notify_one();
                self.release.notified().await;
                frames.accept(json!({"taskId":"q","status":"completed"}))?;
            }
            "tasks/result" => {
                frames.accept(json!({"message":"device stopped"}))?;
            }
            _ => panic!("unexpected method"),
        }
        Ok(None)
    }
}

#[tokio::test]
async fn stop_uses_its_own_endpoint_once_and_waits_for_business() {
    let wire = Arc::new(Device::default());
    let client = McpCallAdapter::new(
        HashMap::new(),
        |_| {
            let mut r = McpRoute::new(address(), "nav", json!({}));
            r.stop = Some(McpStop::new(
                address().join("/stop").unwrap(),
                Attributes::new(),
                "stop",
                json!({"target":"one"}),
            )?);
            r.stateless_version = "2025-11-25".into();
            Ok(r)
        },
        wire.clone(),
    );
    let (facts, channel) = sink();
    let handle = client.execute(execution("one"), channel);
    timeout(Duration::from_secs(1), wire.polling.notified())
        .await
        .unwrap();
    handle.cancel("stop");
    handle.cancel("again");
    timeout(Duration::from_secs(1), wire.stop.notified())
        .await
        .unwrap();
    let mut stopped = Box::pin(handle.stopped());
    assert!(timeout(Duration::from_millis(10), &mut stopped)
        .await
        .is_err());
    assert_eq!(kinds(&facts), [Started, Working]);
    wire.release.notify_one();
    assert_eq!(stopped.await.reason, "CANCEL_ACCEPTED");
    assert_eq!(last(&facts).kind, Completed);
    let commands = wire.commands.lock().unwrap();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].headers["Mcp-Session-Id"], "ctrl");
    assert_eq!(commands[0].headers["Idempotency-Key"], "op-one/stop");
    assert_eq!(commands[0].params["_meta"]["operationKey"], "op-one/stop");
}
