use super::*;
#[tokio::test(start_paused = true)]
async fn explicit_cancellation_does_not_requeue_the_input() {
    let s = Scenario::new("{}").await;
    let r = s.user("once").await;
    assert_eq!(
        s.session
            .cancel(Target::Input("once".into()), "internal")
            .await
            .status,
        "APPLIED"
    );
    assert_eq!(r.completed().await.status, "CANCELLED");
    advance(100).await;
    assert_eq!(s.count(), 1);
    assert!(s.history().is_empty());
}
