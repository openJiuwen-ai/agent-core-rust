use super::*;
#[tokio::test(start_paused = true)]
async fn takeover_requires_proof_and_does_not_silence_siblings() {
    let s = Scenario::new("{}").await;
    s.turn("u", vec![call("x"), call("y")]).await;
    let mut report = fact(ReportKind::HandledExternally, "external");
    s.report(0, report.clone()).await;
    s.tool(1, "business").await;
    assert_eq!(s.count(), 1);
    report.receipt_id = Some("receipt".into());
    s.report(0, report).await;
    assert_eq!(s.bodies(), ["business"]);
    s.finish("answer", vec![]).await;
    assert_eq!(s.history(), "UATA");
}
#[tokio::test(start_paused = true)]
async fn prewritten_text_needs_complete_group_coverage() {
    let s = Scenario::new("{}").await;
    s.turn("u", vec![call("a"), call("b")]).await;
    s.report(
        0,
        Report {
            prepared_text: Some("A".into()),
            ..fact(ReportKind::Completed, "a")
        },
    )
    .await;
    assert!(s.said.lock().unwrap().is_empty());
    s.report(
        1,
        Report {
            prepared_text: Some("B".into()),
            ..fact(ReportKind::Completed, "b")
        },
    )
    .await;
    assert_eq!(s.count(), 1);
    assert_eq!(*s.said.lock().unwrap(), ["AB"]);
}
