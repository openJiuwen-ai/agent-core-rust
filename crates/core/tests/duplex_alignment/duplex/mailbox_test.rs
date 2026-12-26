use super::*;
#[tokio::test(start_paused = true)]
async fn queued_frame_received_before_deadline_wins_after_clock_advances() {
    let s = Scenario::new(r#"{"modelMs":10,"stepBudget":1}"#).await;
    let r = s.user("u").await;
    assert_eq!(
        s.sink()
            .accept(Frame {
                seq: 1,
                text_delta: "seen".into(),
                ..Default::default()
            })
            .status,
        "ACCEPTED"
    );
    advance(20).await;
    assert_eq!(r.completed().await.status, "COMMITTED");
    assert_eq!(
        s.writes.lock().unwrap()[0].segment[1].content,
        "seen[incomplete_say]"
    );
}
