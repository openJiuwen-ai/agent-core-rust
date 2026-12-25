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
