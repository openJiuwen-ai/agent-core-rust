use super::*;
#[tokio::test(start_paused = true)]
async fn hooks_pair_once_across_retries_duplicates_and_tool_rounds() {
    let s = Scenario::new(r#"{"retryMs":10}"#).await;
    let first = s.user("a").await;
    let duplicate = s.user("a").await;
    s.sink().fail("broken", true);
    pump().await;
    advance(10).await;
    s.finish("", vec![call("x")]).await;
    s.tool(0, "ok").await;
    s.finish("done", vec![]).await;
    assert_eq!(first.completed().await, duplicate.completed().await);
    assert_eq!(*s.invocations.lock().unwrap(), ["before:a", "after:a"]);
    assert_eq!(*s.faults.lock().unwrap(), ["MODEL_FAILED"]);
}
