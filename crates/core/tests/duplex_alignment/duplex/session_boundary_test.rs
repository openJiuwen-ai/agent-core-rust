use super::*;
#[tokio::test(start_paused = true)]
async fn release_fences_old_input_call_and_callback() {
    let s = Scenario::new("{}").await;
    s.user("a").await;
    let old = s.sink();
    let (a, b) = tokio::join!(
        s.agent.open_session(scope(), Attributes::new()),
        s.agent.open_session(scope(), Attributes::new())
    );
    assert_eq!(a.unwrap().generation(), b.unwrap().generation());
    assert_eq!(s.loads.load(std::sync::atomic::Ordering::SeqCst), 1);
    s.session.release("next").await;
    let next = s
        .agent
        .open_session(scope(), Attributes::new())
        .await
        .unwrap();
    assert_ne!(s.session.generation(), next.generation());
    assert_eq!(
        old.accept(frame(1, "ghost", vec![call("ghost")])).status,
        "CLOSED"
    );
    assert_eq!(
        s.session.submit(input("late")).completed().await.status,
        "REJECTED"
    );
    let r = next.submit(input("a"));
    pump().await;
    s.finish("fresh", vec![]).await;
    assert_eq!(r.completed().await.status, "COMMITTED");
    assert_eq!(s.history(), "UA");
}
#[tokio::test(start_paused = true)]
async fn degraded_history_fails_the_minimum_and_retry_is_a_new_generation() {
    struct Degraded;
    #[async_trait]
    impl Context for Degraded {
        async fn load(&self, _: u64) -> PortResult<Snapshot> {
            Ok(Snapshot {
                degraded: true,
                revision: 4,
                ..Default::default()
            })
        }
    }
    let s = Scenario::custom(definition("{}"), |_, b| {
        b.context_factory = Arc::new(|_, _| Arc::new(Degraded))
    })
    .await;
    s.session.release("release").await;
    assert!(s
        .agent
        .open_session(
            scope(),
            Attributes::from([("minRevision".into(), "3".into())])
        )
        .await
        .is_err());
    let fresh = s
        .agent
        .open_session(scope(), Attributes::new())
        .await
        .unwrap();
    assert!(fresh.generation() > 2);
}

#[tokio::test(start_paused = true)]
async fn history_load_has_an_independent_timeout_and_a_new_generation_can_retry() {
    struct Waiting;
    #[async_trait]
    impl Context for Waiting {
        async fn load(&self, _: u64) -> PortResult<Snapshot> {
            std::future::pending().await
        }
    }
    let ports = Arc::new(RecordingPorts::default());
    for (config, ms) in [
        ("{}", 2000),
        (r#"{"historyLoadTimeoutMs":42,"prepareMs":1}"#, 42),
    ] {
        let mut b = ports.bindings();
        let next = ports.clone();
        b.context_factory = Arc::new(move |_, gen| {
            if gen == 1 {
                Arc::new(Waiting)
            } else {
                next.clone()
            }
        });
        let agent = SessionEngine::start(definition(config), b).unwrap();
        let start = tokio::time::Instant::now();
        let err = agent
            .open_session(scope(), Attributes::new())
            .await
            .err()
            .unwrap();
        assert!(err.to_string().contains("history load timeout"));
        assert_eq!(start.elapsed(), Duration::from_millis(ms));
        let next = agent
            .open_session(scope(), Attributes::new())
            .await
            .unwrap();
        assert!(next.generation() > 1);
    }
    for config in [
        r#"{"historyLoadTimeoutMs":0}"#,
        r#"{"historyLoadTimeoutMs":"5"}"#,
    ] {
        assert!(SessionEngine::start(definition(config), ports.bindings()).is_err());
    }
}

#[tokio::test(start_paused = true)]
async fn effective_input_binds_tool_followups_without_rewriting_the_session_snapshot() {
    struct Edit;
    #[async_trait]
    impl Hooks for Edit {
        async fn before_invoke(&self, _: &Scope, _: u64, mut value: Input) -> PortResult<Input> {
            if value.input_id == "first" {
                value.text = "edited".into();
                value.attributes.remove("locale");
                value
                    .attributes
                    .insert("rail.request.label".into(), "turn".into());
            }
            Ok(value)
        }
    }
    let s = Scenario::custom(definition("{}"), |_, b| b.hooks = Arc::new(Edit)).await;
    s.session.release("reload").await;
    let session = s
        .agent
        .open_session(scope(), [("locale".into(), "snapshot".into())].into())
        .await
        .unwrap();
    session.submit(Input {
        attributes: [
            ("locale".into(), "input".into()),
            ("query".into(), "stale".into()),
            ("sdkEndpoint".into(), "fixed".into()),
        ]
        .into(),
        ..input("first")
    });
    pump().await;
    assert_eq!(s.bodies(), ["edited"]);
    let check = |view: View| {
        assert_eq!(view.environment["locale"], "snapshot");
        assert_eq!(view.environment["query"], "edited");
        assert_eq!(view.environment["rail.request.label"], "turn");
        assert_eq!(view.environment["sdkEndpoint"], "fixed");
        assert_eq!(view.environment["inputId"], "first");
    };
    check(s.last().view);
    s.finish("", vec![call("tool")]).await;
    s.tool(0, "reply").await;
    assert_eq!(s.last().view.source, "T");
    check(s.last().view);
    s.finish("done", vec![]).await;
    session.submit(input("next"));
    pump().await;
    let last = s.last();
    assert_eq!(last.view.history[0].content, "edited");
    assert_eq!(last.view.environment["query"], "next");
    assert!(!last.view.environment.contains_key("rail.request.label"));
}
