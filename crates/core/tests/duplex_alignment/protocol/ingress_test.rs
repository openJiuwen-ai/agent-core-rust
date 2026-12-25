use super::*;
struct Blocked;
impl Model for Blocked {
    fn generate(&self, _: RoundInput, _: FrameSink) -> Handle {
        Handle::spawn(|token| async move {
            token.cancelled().await;
        })
    }
}
#[async_trait]
impl Output for Blocked {
    async fn send(&self, view: &View, _: u64, _: String) -> PortResult<Receipt> {
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
}
fn delegated(id: &str) -> Input {
    Input {
        input_id: id.into(),
        text: "hi".into(),
        reply_to: Some(format!("t-{id}")),
        remaining: Duration::from_secs(4),
        attributes: Attributes::new(),
    }
}
#[tokio::test]
async fn repeated_submission_cannot_redirect_or_cancel_another_task() {
    let ingress = A2aIngressAdapter::default();
    let mut ports = Bindings::new(Arc::new(Blocked), Arc::new(Blocked));
    ports.replies = Some(Arc::new(ingress.clone()));
    let agent = SessionEngine::start(
        Definition {
            agent_id: "agent".into(),
            role: "DA".into(),
            config_json: "{}".into(),
            pre: vec![],
            race: vec![],
        },
        ports,
    )
    .unwrap();
    let session = agent
        .open_session(execution("x").scope, Attributes::new())
        .await
        .unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    let r = ingress
        .submit(&session, delegated("one"), "a", move |_| {
            count.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
    assert_eq!(r.admitted().await.status, "ADMITTED");
    ingress
        .submit(&session, delegated("one"), "a", |_| panic!("redirect"))
        .unwrap();
    assert!(ingress
        .submit(&session, delegated("one"), "other", |_| {})
        .is_err());
    let mut reply = Reply {
        target: "t-one".into(),
        receipt_id: "r1".into(),
        kind: "FINAL".into(),
        reason: "DONE".into(),
        payload_json: "{}".into(),
    };
    assert_eq!(
        ingress.reply(reply.clone()).await.unwrap().status,
        "APPLIED"
    );
    assert_eq!(
        ingress.reply(reply.clone()).await.unwrap().status,
        "DUPLICATE"
    );
    reply.receipt_id = "r2".into();
    assert_eq!(ingress.reply(reply).await.unwrap().status, "CLOSED");
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    assert_eq!(
        ingress.cancel("t-one", "late", "a").await.status,
        "REJECTED"
    );
    let r = ingress
        .submit(&session, delegated("two"), "b", |_| {})
        .unwrap();
    assert_eq!(r.admitted().await.status, "ADMITTED");
    assert_eq!(ingress.cancel("t-two", "bad", "a").await.status, "REJECTED");
    assert_eq!(ingress.cancel("t-two", "ok", "b").await.status, "APPLIED");
    session.release("done").await;
}
