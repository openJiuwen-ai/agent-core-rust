use super::*;
#[tokio::test(start_paused = true)]
async fn arrival_marker_is_frozen_once_for_model_and_history() {
    let s = Scenario::new(r#"{"interruptPrefix":"! "}"#).await;
    s.annotations
        .store(true, std::sync::atomic::Ordering::SeqCst);
    s.turn("first", vec![call("x")]).await;
    s.report(0, fact(ReportKind::Started, "")).await;
    let r = s.user("second").await;
    assert_eq!(r.admitted().await.answering_tools, Some(false));
    assert_eq!(s.bodies(), ["! second"]);
    s.finish("ok", vec![]).await;
    assert_eq!(s.writes.lock().unwrap()[1].segment[0].content, "! second");
    s.tool(0, "real").await;
    let next = s.user("! third").await;
    assert_eq!(next.admitted().await.answering_tools, Some(true));
    assert_eq!(s.bodies(), ["! third"]);
}
