use super::*;
#[tokio::test(start_paused = true)]
async fn user_and_tool_segments_are_committed_atomically() {
    let s = Scenario::new("{}").await;
    let r = s.user("first").await;
    assert_eq!(r.admitted().await.status, "ADMITTED");
    s.finish("working", vec![call("x"), call("y")]).await;
    assert_eq!(r.completed().await.status, "COMMITTED");
    assert_eq!(s.history(), "UA");
    s.tool(1, "second").await;
    assert_eq!(s.count(), 1);
    s.tool(0, "first").await;
    assert_eq!(s.bodies(), ["first", "second"]);
    s.finish("ok", vec![]).await;
    assert_eq!(s.history(), "UATTA");
    let writes = s.writes.lock().unwrap();
    assert_eq!((writes[1].expected_revision, writes[1].revision), (1, 2));
    assert_eq!(writes[1].parts.len(), 3);
}
#[tokio::test(start_paused = true)]
async fn duplicate_call_never_commits_half_a_group() {
    let s = Scenario::new("{}").await;
    let r = s.user("u").await;
    s.finish("bad", vec![call("dup"), call("dup")]).await;
    assert_eq!(r.completed().await.status, "FAILED");
    assert!(s.calls.lock().unwrap().is_empty());
    assert!(s.history().is_empty());
}
