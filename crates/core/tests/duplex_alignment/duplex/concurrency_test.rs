use super::*;
#[tokio::test(start_paused = true)]
async fn late_or_duplicate_final_cannot_start_another_round() {
    let s = Scenario::new(r#"{"stepBudget":1}"#).await;
    s.user("a").await;
    let sink = s.sink();
    assert_eq!(sink.accept(frame(1, "ok", vec![])).status, "ACCEPTED");
    assert_eq!(
        sink.accept(frame(1, "late", vec![call("x")])).status,
        "CLOSED"
    );
    pump().await;
    assert_eq!(s.history(), "UA");
    assert!(s.calls.lock().unwrap().is_empty());
    assert_eq!(s.completions.lock().unwrap().len(), 1);
}
