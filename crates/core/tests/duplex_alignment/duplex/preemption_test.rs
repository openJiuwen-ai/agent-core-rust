use super::*;
#[tokio::test(start_paused = true)]
async fn prefix_survives_interruption_and_late_plan_cannot_run() {
    let s = Scenario::new(r#"{"streamingSayPolicy":"INTERRUPT"}"#).await;
    s.user("u1").await;
    s.chunk(1, "一", false).await;
    let old = s.sink();
    s.user("u2").await;
    assert_eq!(
        old.accept(frame(2, "一二", vec![call("stale")])).status,
        "CLOSED"
    );
    assert_eq!(s.last().view.history[1].content, "一[incomplete_say]");
    assert!(s.last().view.history[1].incomplete);
    s.finish("二", vec![]).await;
    assert_eq!(s.history(), "UAUA");
    assert_eq!(*s.said.lock().unwrap(), ["一", "二"]);
    assert!(s.calls.lock().unwrap().is_empty());
}
#[tokio::test(start_paused = true)]
async fn waiting_user_observes_original_protection_deadline() {
    let s = Scenario::new(r#"{"uaWaitMs":25}"#).await;
    s.user("1").await;
    s.user("2").await;
    advance(20).await;
    s.user("3").await;
    assert_eq!(s.count(), 1);
    advance(5).await;
    assert_eq!(s.last().view.origin_id, "2");
    assert!(s.history().is_empty());
}
