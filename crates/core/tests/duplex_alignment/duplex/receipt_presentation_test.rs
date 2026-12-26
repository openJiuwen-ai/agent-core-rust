use super::*;
struct Label;
#[async_trait]
impl Hooks for Label {
    async fn before_round(&self, mut v: View, _: Duration, _: Live) -> PortResult<View> {
        v.environment
            .insert("resultPrefix.a".into(), "previous: ".into());
        Ok(v)
    }
}
#[tokio::test(start_paused = true)]
async fn presentation_metadata_does_not_modify_tool_facts() {
    let s = Scenario::custom(definition("{}"), |_, b| b.hooks = Arc::new(Label)).await;
    s.turn("q", vec![call("a")]).await;
    s.tool(0, "one").await;
    let before = s.last().input[0].clone();
    assert_eq!(before.content, "one");
    assert_eq!(s.last().view.environment["resultPrefix.a"], "previous: ");
    s.finish("done", vec![]).await;
    let writes = s.writes.lock().unwrap();
    assert_eq!(writes[1].segment[0], before);
    assert_eq!(writes[1].parts[&format!("history/{}", before.id)], "one");
}
