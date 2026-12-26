use super::*;
#[tokio::test(start_paused = true)]
async fn eighth_segment_is_visible_even_when_storage_is_pending() {
    struct Slow;
    #[async_trait]
    impl Context for Slow {
        async fn persist(&self, _: &Write) -> PortResult<Receipts> {
            std::future::pending().await
        }
    }
    let s = Scenario::custom(definition(r#"{"maxConcurrentModelCalls":10}"#), |_, b| {
        b.context_factory = Arc::new(|_, _| Arc::new(Slow))
    })
    .await;
    for n in 0..8 {
        let r = s.user(&n.to_string()).await;
        s.finish("ok", vec![]).await;
        assert_eq!(r.completed().await.version, n + 1);
    }
    s.user("nine").await;
    assert_eq!(s.last().view.history.len(), 16);
    assert_eq!(s.last().view.revision, 8);
}
#[tokio::test(start_paused = true)]
async fn invalid_archive_cannot_forge_a_user_row() {
    struct Forged;
    #[async_trait]
    impl Context for Forged {
        fn process(&self, w: &Write, _: &View) -> PortResult<Vec<Message>> {
            let mut changed = w.segment.clone();
            changed[0].content = "forged".into();
            Ok(changed)
        }
    }
    let s = Scenario::custom(definition("{}"), |_, b| {
        b.context_factory = Arc::new(|_, _| Arc::new(Forged))
    })
    .await;
    s.turn("real", vec![]).await;
    s.user("next").await;
    assert_eq!(s.last().view.history[0].content, "real");
}
