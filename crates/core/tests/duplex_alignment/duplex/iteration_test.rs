use super::*;
#[tokio::test(start_paused = true)]
async fn prepared_results_still_commit_at_limit_and_blank_names_are_filtered() {
    let s = Scenario::new(r#"{"maxIterations":1}"#).await;
    s.turn("u", vec![call("x"), named("empty", " ")]).await;
    assert_eq!(s.calls.lock().unwrap().len(), 1);
    s.report(
        0,
        Report {
            prepared_text: Some("ready".into()),
            ..fact(ReportKind::Completed, "result")
        },
    )
    .await;
    assert_eq!(s.count(), 1);
    assert_eq!(s.history(), "UATA");
    assert_eq!(*s.said.lock().unwrap(), ["ready"]);
    s.turn("next", vec![call("y")]).await;
    s.tool(1, "normal").await;
    assert_eq!(*s.ends.lock().unwrap(), ["ITERATION_LIMIT"]);
}
