use super::*;
#[tokio::test(start_paused = true)]
async fn retry_owns_one_pair_of_receipts_and_cannot_extend_budget() {
    let s = Scenario::new(r#"{"retryMs":30}"#).await;
    let r = s.user("a").await;
    s.sink().fail("error", true);
    pump().await;
    advance(29).await;
    assert_eq!(s.count(), 1);
    advance(1).await;
    assert_eq!(s.count(), 2);
    assert_eq!(s.last().view.environment["attempt"], "1");
    s.sink().fail("again", true);
    pump().await;
    assert_eq!(s.count(), 2);
    assert_eq!(s.history(), "UA");
    assert_eq!(*s.said.lock().unwrap(), ["failed"]);
    assert_eq!(r.completed().await.status, "COMMITTED");
}
