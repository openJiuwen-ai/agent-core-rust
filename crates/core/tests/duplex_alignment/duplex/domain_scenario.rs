use super::*;
pub(super) fn delegated(id: &str, ms: u64) -> Input {
    Input {
        reply_to: Some(format!("reply-{id}")),
        remaining: Duration::from_millis(ms),
        ..input(id)
    }
}
pub(super) async fn domain(config: &str) -> Scenario {
    Scenario::custom(
        Definition {
            role: "DA".into(),
            ..definition(config)
        },
        |_, _| {},
    )
    .await
}
