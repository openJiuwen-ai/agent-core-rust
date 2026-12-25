use super::*;
#[tokio::test(start_paused = true)]
async fn output_and_followup_keep_the_original_input_binding() {
    let s = Scenario::new("{}").await;
    let mut a = input("a");
    a.attributes.insert("requestWire".into(), "first".into());
    a.attributes.insert("groupId".into(), "forged".into());
    s.session.submit(a);
    pump().await;
    assert_ne!(s.last().view.environment["groupId"], "forged");
    s.finish("", vec![call("tool")]).await;
    s.turn("b", vec![]).await;
    s.tool(0, "response").await;
    assert_eq!(s.last().view.environment["requestWire"], "first");
    assert_eq!(s.last().view.environment["inputId"], "a");
    s.finish("follow", vec![call("again")]).await;
    s.tool(1, "response").await;
    assert_eq!(s.last().view.environment["inputId"], "a");
}
#[tokio::test(start_paused = true)]
async fn idle_da_is_evicted_without_a_user() {
    let s = domain(r#"{"idleMs":100}"#).await;
    pump().await;
    advance(101).await;
    assert_eq!(s.session.released().await.reason, "idle");
    let replacement = s
        .agent
        .open_session(scope(), Attributes::new())
        .await
        .unwrap();
    assert!(replacement.generation() > s.session.generation());
    assert_eq!(s.session.release("old").await.reason, "idle");
    assert_eq!(replacement.release("requested").await.reason, "requested");
}
