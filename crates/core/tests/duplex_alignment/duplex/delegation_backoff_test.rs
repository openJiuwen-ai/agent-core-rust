use super::*;
#[tokio::test(start_paused = true)]
async fn duplicate_reply_target_does_not_cancel_the_original_retry() {
    let s = domain(r#"{"retryMs":40}"#).await;
    let r = s.user("one").await;
    s.sink().fail("offline", true);
    pump().await;
    let mut duplicate = delegated("two", 3000);
    duplicate.reply_to = Some("reply-one".into());
    assert_eq!(
        s.session.submit(duplicate).completed().await.status,
        "REJECTED"
    );
    advance(40).await;
    assert_eq!(s.count(), 2);
    s.finish("ok", vec![]).await;
    assert_eq!(r.completed().await.status, "REPLIED");
}
