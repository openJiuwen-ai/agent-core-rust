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

async fn send_auth(
    wire: &Arc<dyn RpcTransport>,
    method: &str,
    key: &str,
) -> RpcResult<Option<String>> {
    let headers = Attributes::from([
        ("Idempotency-Key".into(), key.into()),
        ("Mcp-Session-Id".into(), "session".into()),
        ("Authorization".into(), "old".into()),
    ]);
    let req = RpcRequest::new(
        address(),
        headers,
        method,
        json!({}),
        Duration::from_secs(3),
    );
    wire.exchange(req, &mut RpcFrames::new(&mut || {}, &mut |_| Ok(false)))
        .await
}

#[tokio::test]
async fn control_renewal_is_isolated_and_only_the_exact_stop_key_can_retry() {
    let rejected = || Err(check_status(401).unwrap_err());
    let wire = Script::new([
        rejected(),
        Ok(vec![]),
        rejected(),
        rejected(),
        Ok(vec![]),
        Ok(vec![]),
        rejected(),
    ]);
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let business = McpCallAdapter::authenticated(wire.clone(), address(), move |_| {
        let id = calls.fetch_add(1, Ordering::SeqCst) + 1;
        Attributes::from([
            ("Authorization".into(), format!("new-{id}")),
            ("Idempotency-Key".into(), "spoof".into()),
            ("mcp-session-id".into(), "spoof".into()),
        ])
    });
    send_auth(&business, "initialize", "").await.unwrap();
    let control = business
        .mcp_control(&address(), Some("bound"), None)
        .unwrap();
    assert!(send_auth(&control, "tools/call", "other/stop")
        .await
        .is_err());
    assert_eq!(count.load(Ordering::SeqCst), 1);
    send_auth(&control, "tools/call", "bound").await.unwrap();
    send_auth(&business, "tasks/get", "").await.unwrap();
    assert!(send_auth(&control, "initialize", "").await.is_err());
    assert_eq!(count.load(Ordering::SeqCst), 2);
    let requests = wire.requests.lock().unwrap();
    assert_eq!(requests[3].headers["Authorization"], "new-1");
    assert_eq!(requests[4].headers["Authorization"], "new-2");
    assert_eq!(requests[4].headers["Idempotency-Key"], "bound");
    assert_eq!(requests[4].headers["Mcp-Session-Id"], "session");
    assert_eq!(requests[5].headers["Authorization"], "new-1");
}

#[tokio::test]
async fn changing_unrelated_headers_cannot_retry_cancel_or_spend_business_budget() {
    let rejected = || Err(check_status(401).unwrap_err());
    let wire = Script::new([rejected(), rejected(), rejected()]);
    let auth = McpCallAdapter::authenticated(wire.clone(), address(), |_| {
        Attributes::from([
            ("authorization".into(), "old".into()),
            ("trace".into(), "updated".into()),
        ])
    });
    let cancel = auth.mcp_control(&address(), None, None).unwrap();
    assert!(send_auth(&cancel, "tools/call", "x/stop").await.is_err());
    assert!(send_auth(&cancel, "tasks/cancel", "").await.is_err());
    let failure = send_auth(&auth, "tools/call", "business/stop")
        .await
        .unwrap_err();
    assert!(failure.retryable && auth.renewed_rejection());
    assert_eq!(wire.methods(), ["tools/call", "tasks/cancel", "tools/call"]);
}

#[tokio::test]
async fn control_credentials_are_read_on_send_and_refreshed_independently() {
    let wire = Script::new([Err(check_status(401).unwrap_err()), Ok(vec![]), Ok(vec![])]);
    let business =
        McpCallAdapter::authenticated(wire.clone(), address(), |_| panic!("business renewal"));
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let credentials = McpControlAuth::new(
        move || {
            let n = count.fetch_add(1, Ordering::SeqCst);
            Some(Attributes::from([
                ("Authorization".into(), format!("control-{n}")),
                ("Idempotency-Key".into(), "other".into()),
                ("Mcp-Session-Id".into(), "other".into()),
            ]))
        },
        || Some(true),
    );
    let cancel = business
        .mcp_control(&address(), None, Some(&credentials))
        .unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    send_auth(&cancel, "tasks/cancel", "bound").await.unwrap();
    send_auth(&business, "tasks/get", "business").await.unwrap();
    let requests = wire.requests.lock().unwrap();
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    assert_eq!(requests[0].headers["Authorization"], "control-0");
    assert_eq!(requests[1].headers["Authorization"], "control-1");
    assert_eq!(requests[1].headers["Mcp-Session-Id"], "session");
    assert_eq!(requests[1].headers["Idempotency-Key"], "bound");
    assert_eq!(requests[2].headers["Authorization"], "old");
}

#[tokio::test]
async fn unavailable_control_host_never_sends_stale_credentials_or_replays_a_rejection() {
    let wire = Script::new([Err(check_status(401).unwrap_err())]);
    let business =
        McpCallAdapter::authenticated(wire.clone(), address(), |_| panic!("business renewal"));
    let unavailable = McpControlAuth::new(|| None, || panic!("unexpected invalidate"));
    let cancel = business
        .mcp_control(&address(), None, Some(&unavailable))
        .unwrap();
    assert!(send_auth(&cancel, "tasks/cancel", "").await.is_err());
    assert!(wire.methods().is_empty());
    let disconnected = McpControlAuth::new(|| Some(Attributes::new()), || None);
    let cancel = business
        .mcp_control(&address(), None, Some(&disconnected))
        .unwrap();
    assert_eq!(
        send_auth(&cancel, "tasks/cancel", "")
            .await
            .unwrap_err()
            .http_status,
        401
    );
    assert_eq!(wire.methods(), ["tasks/cancel"]);
}
