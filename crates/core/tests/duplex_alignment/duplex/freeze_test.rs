use super::*;
#[tokio::test(start_paused = true)]
async fn working_after_freeze_is_replaced_only_on_next_cut() {
    let s = Scenario::new("{}").await;
    s.turn("u", vec![call("a"), call("b")]).await;
    s.report(0, fact(ReportKind::Working, "progress")).await;
    s.tool(1, "sibling").await;
    assert_eq!(s.bodies(), ["progress", "sibling"]);
    s.tool(0, "complete").await;
    assert_eq!(s.count(), 2);
    s.finish("stage", vec![]).await;
    assert_eq!(s.bodies(), ["complete"]);
    s.finish("done", vec![]).await;
    assert_eq!(s.history(), "UATTATA");
}
#[tokio::test(start_paused = true)]
async fn silent_tool_round_is_restored_with_latest_version_after_user_preemption() {
    let s = Scenario::new("{}").await;
    s.turn("user", vec![call("x")]).await;
    s.report(0, fact(ReportKind::Working, "progress")).await;
    s.tool(0, "complete").await;
    s.user("interrupt").await;
    assert_eq!(s.bodies(), ["interrupt"]);
    s.finish("reply", vec![]).await;
    assert_eq!(s.bodies(), ["complete"]);
    s.finish("done", vec![]).await;
    assert_eq!(s.history(), "UAUATA");
}
