use super::*;
#[tokio::test(start_paused = true)]
async fn reload_pins_generation_and_catalog_refresh_is_tenant_local() {
    let s = Scenario::new("{}").await;
    assert_eq!(s.agent.reload_definition(definition("{}")).version, 2);
    s.turn("a", vec![call("x")]).await;
    assert_eq!(s.last().view.definition_version, 1);
    let other = s
        .agent
        .open_session(
            Scope {
                tenant_id: "other".into(),
                ..scope()
            },
            Attributes::new(),
        )
        .await
        .unwrap();
    other.submit(input("other"));
    pump().await;
    assert_eq!(s.last().view.catalog_revision, 0);
    s.finish("ok", vec![]).await;
    s.policies.lock().unwrap().clear();
    assert_eq!(
        s.agent
            .refresh_capabilities("tenant", "local")
            .await
            .version,
        2
    );
    s.turn("b", vec![call("removed")]).await;
    assert_eq!(s.last().view.catalog_revision, 2);
    assert_eq!(s.bodies(), ["unroutable"]);
    s.finish("unavailable", vec![]).await;
    s.tool(0, "old").await;
    assert_eq!(s.calls.lock().unwrap()[0].catalog_revision, 1);
    assert_eq!(s.bodies(), ["old"]);
}
