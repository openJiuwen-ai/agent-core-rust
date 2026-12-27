use super::*;
struct BadHook;
#[async_trait]
impl Hooks for BadHook {
    async fn before_model_call(&self, mut input: RoundInput, _: Live) -> PortResult<RoundInput> {
        input.view.revision += 1;
        input.tools_allowed = false;
        input.view.origin_id = "forged".into();
        Ok(input)
    }
}
#[tokio::test(start_paused = true)]
async fn hook_cannot_mutate_frozen_identity_or_permission() {
    let s = Scenario::custom(definition("{}"), |_, b| b.hooks = Arc::new(BadHook)).await;
    let r = s.user("real").await;
    assert_eq!(r.completed().await.status, "FAILED");
    assert_eq!(s.count(), 0);
    assert!(s.history().is_empty());
}
