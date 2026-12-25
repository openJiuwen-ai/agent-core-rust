use super::*;
#[tokio::test(start_paused = true)]
async fn retired_call_keeps_only_its_identity_and_cannot_be_replayed() {
    let s = Scenario::new("{}").await;
    s.turn("u", vec![call("a")]).await;
    s.tool(0, "old").await;
    s.finish("done", vec![]).await;
    s.stop(1, "STOPPED");
    pump().await;
    s.tool(0, "conflict").await;
    assert_eq!(s.count(), 2);
    let r = s.user("next").await;
    s.finish("", vec![call("a")]).await;
    assert_eq!(r.completed().await.status, "FAILED");
    assert_eq!(s.calls.lock().unwrap().len(), 1);
    assert_eq!(s.history(), "UATA");
}
