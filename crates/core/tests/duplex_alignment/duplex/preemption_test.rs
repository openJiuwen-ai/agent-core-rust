use super::*;

async fn queue_without_preempting(s: &Scenario) {
    let mut next = input("second");
    next.attributes
        .insert("duplex.preemptActiveRound".into(), "false".into());
    s.session.submit(next);
    pump().await;
}

#[tokio::test(start_paused = true)]
async fn queued_input_does_not_interrupt_the_active_tool_answer() {
    let s = Scenario::new(r#"{"streamingSayPolicy":"INTERRUPT"}"#).await;
    s.turn("first", vec![call("a")]).await;
    s.tool(0, "ready").await;
    assert_eq!(s.last().view.source, "T");
    queue_without_preempting(&s).await;
    advance(4000).await;
    assert_eq!(s.count(), 2);
    s.finish("tool reply", vec![]).await;
    assert_eq!(s.last().view.origin_id, "second");
    s.finish("next", vec![]).await;
    assert_eq!(s.history(), "UATAUA");
    assert_eq!(*s.said.lock().unwrap(), ["tool reply", "next"]);
}

#[tokio::test(start_paused = true)]
async fn queued_input_preserves_retries_before_and_during_backoff() {
    for before_failure in [true, false] {
        let s = Scenario::new(r#"{"retryMs":30}"#).await;
        let first = s.user("first").await;
        if before_failure {
            queue_without_preempting(&s).await;
        }
        s.sink().fail("failure", true);
        pump().await;
        if !before_failure {
            queue_without_preempting(&s).await;
        }
        advance(29).await;
        assert_eq!(s.count(), 1);
        advance(1).await;
        assert_eq!(s.last().view.origin_id, "first");
        assert_eq!(s.last().view.environment["attempt"], "1");
        s.finish("retried", vec![]).await;
        assert_eq!(first.completed().await.status, "COMMITTED");
        assert_eq!(s.last().view.origin_id, "second");
        s.finish("ok", vec![]).await;
        assert_eq!(s.history(), "UAUA");
    }
}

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
