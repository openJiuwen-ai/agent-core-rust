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

#[tokio::test(start_paused = true)]
async fn completed_input_ids_replay_the_receipt_without_retaining_or_preparing_the_request() {
    let s = Scenario::new("{}").await;
    let first = s.user("receipt").await;
    s.finish("answer", vec![]).await;
    let completed = first.completed().await;
    let mut retry = input("receipt");
    retry.text = "different text".into();
    retry
        .attributes
        .insert("rail.request.retry".into(), "1".into());
    let duplicate = s.session.submit(retry);
    assert_eq!(first.admitted().await, duplicate.admitted().await);
    assert_eq!(completed, duplicate.completed().await);
    pump().await;
    assert_eq!(s.count(), 1);
    assert_eq!(
        *s.invocations.lock().unwrap(),
        ["before:receipt", "after:receipt"]
    );
}
