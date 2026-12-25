use super::*;
struct ChainHook;
#[async_trait]
impl Hooks for ChainHook {
    async fn before_round(&self, mut v: View, _: Duration, live: Live) -> PortResult<View> {
        let chain = RailChain::compile(
            [("C", 1), ("A", 2), ("B", 2), ("-", 3), ("D", 0)]
                .into_iter()
                .map(Arc::new)
                .collect(),
            |r| r.0 != "-",
            |r| r.0,
            |r| r.1,
        )?;
        let value = chain
            .run(
                String::new(),
                &live,
                |rule, current| Box::pin(async move { Ok(format!("{}{}", current, rule.0)) }),
                |_, _, patch| Ok(patch),
                |value| value.ends_with('C'),
            )
            .await?;
        v.environment.insert("ordered".into(), value);
        Ok(v)
    }
}
#[tokio::test(start_paused = true)]
async fn stable_filtered_chain_stops_early_and_refuses_duplicate_ids() {
    let s = Scenario::custom(definition("{}"), |_, b| b.hooks = Arc::new(ChainHook)).await;
    s.user("one").await;
    assert_eq!(s.last().view.environment["ordered"], "ABC");
    assert!(
        RailChain::compile(vec![Arc::new("a"), Arc::new("a")], |_| true, |v| *v, |_| 0).is_err()
    );
}
