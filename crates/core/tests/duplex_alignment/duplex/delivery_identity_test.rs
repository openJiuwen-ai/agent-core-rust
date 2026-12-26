use super::*;
#[tokio::test(start_paused = true)]
async fn escaped_components_and_reserved_wire_names_are_injective() {
    let s = Scenario::new("{}").await;
    s.turn("u", vec![call("a/b%"), call("a%2Fb%")]).await;
    for n in 0..2 {
        let r = Report {
            delivery_id: "window-1".into(),
            ..fact(ReportKind::Completed, "ok")
        };
        s.report(n, r.clone()).await;
        s.report(n, r).await;
    }
    let items = s.last().input;
    assert_eq!(items.len(), 2);
    assert_ne!(items[0].id, items[1].id);
    assert!(items[0].id.contains("a%2Fb%25/1/~window-1/1"));
    assert_eq!(items[1].delivery_id.as_deref(), Some("~window-1"));
    assert_eq!(s.accepted.lock().unwrap().len(), 2);
}
