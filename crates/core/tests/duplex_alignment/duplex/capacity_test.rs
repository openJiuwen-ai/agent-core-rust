use super::*;
#[tokio::test(start_paused = true)]
async fn only_confirmed_physical_termination_returns_a_slot() {
    for status in [
        "UNKNOWN",
        "FAILED",
        "CANCELLED",
        "CLOSED",
        "STALE",
        "NOT_SENT",
        "STOPPED",
        "APPLIED",
        "NOT_STARTED",
    ] {
        let s = Scenario::new(
            r#"{"maxConcurrentModelCalls":1,"uaWaitMs":10,"capacityMs":50,"modelRetries":0}"#,
        )
        .await;
        s.user("old").await;
        let sink = s.sink();
        let fresh = s.user("new").await;
        advance(10).await;
        assert_eq!(s.cancels.lock().unwrap().len(), 1);
        assert_eq!(s.count(), 1);
        s.stop(0, status);
        pump().await;
        assert_eq!(sink.accept(frame(1, "ghost", vec![])).status, "CLOSED");
        if matches!(status, "STOPPED" | "APPLIED" | "NOT_STARTED") {
            assert_eq!(s.count(), 2);
            s.finish("fresh", vec![]).await;
            assert_eq!(fresh.completed().await.status, "COMMITTED");
        } else {
            advance(50).await;
            assert_eq!(s.count(), 1);
            assert_eq!(fresh.completed().await.reason, "CAPACITY_FAILED");
        }
    }
}
