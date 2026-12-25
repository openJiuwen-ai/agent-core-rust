use super::*;
#[tokio::test(start_paused = true)]
async fn user_arrival_and_batch_readiness_have_independent_order() {
    let s = Scenario::new("{}").await;
    s.turn("first", vec![call("a")]).await;
    s.turn("second", vec![call("b")]).await;
    s.user("third").await;
    s.tool(1, "B").await;
    s.tool(0, "A").await;
    s.finish("third", vec![]).await;
    assert_eq!(s.bodies(), ["B"]);
    s.finish("b", vec![]).await;
    assert_eq!(s.bodies(), ["A"]);
}
