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

// 无关输入不参与绑定。迟到的单条回执只能回到自己所属的输入。
#[tokio::test(start_paused = true)]
async fn merged_binding_preserves_result_order_and_late_result_ownership() {
    for latest in [false, true] {
        let mut options = serde_json::json!({
            "mergeJudgmentEnabled":true, "mergeWaitMs":40, "mergeWindowExtendMs":10
        });
        if latest {
            options["mergeBindLatestInput"] = true.into();
        }
        let s = Scenario::custom(definition(&options.to_string()), |ports, _| {
            ports
                .policies
                .lock()
                .unwrap()
                .get_mut("local")
                .unwrap()
                .window_eligible = true;
        })
        .await;
        s.turn("weather", vec![call("temperature")]).await;
        s.report(0, fact(ReportKind::Started, "")).await;
        s.turn("air", vec![call("quality")]).await;
        s.report(1, fact(ReportKind::Started, "")).await;
        s.user("unrelated").await;
        s.finish("ok", vec![]).await;
        s.tool(1, "ready").await;
        advance(39).await;
        assert_eq!(s.count(), 3);
        advance(1).await;
        let batch = s.last();
        assert_eq!(
            batch.view.environment["inputId"],
            if latest { "air" } else { "weather" }
        );
        assert_eq!(batch.input[0].call_id.as_deref(), Some("temperature"));
        assert!(batch.input[0].progress);
        assert_eq!(batch.input[1].call_id.as_deref(), Some("quality"));
        s.finish("partial", vec![]).await;
        s.tool(0, "late").await;
        assert_eq!(s.bodies(), ["late"]);
        assert_eq!(s.last().view.environment["inputId"], "weather");
        s.finish("supplement", vec![]).await;
        advance(6000).await;
        assert_eq!(s.count(), 5);
    }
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
