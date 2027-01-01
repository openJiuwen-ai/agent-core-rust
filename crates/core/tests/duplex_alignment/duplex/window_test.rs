use super::*;
#[tokio::test(start_paused = true)]
async fn eligible_latest_turn_extends_once_then_releases_partial_and_late_terminal() {
    let s = Scenario::custom(
        definition(
            r#"{"mergeJudgmentEnabled":true,"mergeWaitMs":4000,"mergeWindowExtendMs":2000}"#,
        ),
        |p, _| {
            p.policies
                .lock()
                .unwrap()
                .get_mut("local")
                .unwrap()
                .window_eligible = true
        },
    )
    .await;
    s.turn("u", vec![call("x"), call("y")]).await;
    s.tool(0, "first").await;
    s.report(1, fact(ReportKind::Started, "")).await;
    advance(4000).await;
    assert_eq!(s.count(), 1);
    advance(1999).await;
    assert_eq!(s.count(), 1);
    advance(1).await;
    assert_eq!(s.bodies(), ["first", "local 正在执行中"]);
    assert!(s.last().input[1].progress);
    s.tool(1, "final").await;
    s.finish("partial", vec![]).await;
    assert_eq!(s.bodies(), ["final"]);
    s.finish("all", vec![]).await;
    assert_eq!(s.history(), "UATTATA");
}

async fn window(extra: serde_json::Value) -> Scenario {
    let mut config = serde_json::json!({"mergeJudgmentEnabled":true,"mergeWaitMs":4000,"mergeWindowExtendMs":2000});
    config
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    Scenario::custom(definition(&config.to_string()), |p, _| {
        let mut policies = p.policies.lock().unwrap();
        policies.get_mut("local").unwrap().window_eligible = true;
        policies.insert(
            "outside".into(),
            Policy {
                progress_allowed: true,
                ..Default::default()
            },
        );
    })
    .await
}
async fn sent(s: &Scenario, i: usize) {
    s.report(i, fact(ReportKind::Started, "")).await
}
async fn plan(s: &Scenario, id: &str) {
    s.turn(&format!("u{id}"), vec![call(id)]).await;
    let index = s.calls.lock().unwrap().len() - 1;
    sent(s, index).await;
}
fn ids(s: &Scenario) -> Vec<String> {
    s.last()
        .input
        .into_iter()
        .map(|m| m.call_id.unwrap())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn failure_and_working_release_the_latest_eligible_version() {
    for done_first in [false, true] {
        let s = window(serde_json::json!({})).await;
        s.turn("u", vec![call("search"), call("media")]).await;
        sent(&s, 0).await;
        sent(&s, 1).await;
        advance(100).await;
        if !done_first {
            s.report(0, fact(ReportKind::Failed, "failed")).await;
        }
        advance(200).await;
        s.report(1, fact(ReportKind::Working, "working")).await;
        if done_first {
            advance(2000).await;
            s.tool(1, "done").await;
            assert_eq!(s.count(), 1);
            s.report(0, fact(ReportKind::Failed, "failed")).await;
            assert_eq!(s.bodies(), ["failed", "done"]);
            s.finish("final", vec![]).await;
            assert_eq!(s.history(), "UATTA");
        } else {
            assert_eq!(s.bodies(), ["failed", "working"]);
            s.finish("partial", vec![]).await;
            s.tool(1, "done").await;
            assert_eq!(s.bodies(), ["done"]);
            s.finish("final", vec![]).await;
            assert_eq!(s.history(), "UATTATA");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn real_terminal_before_or_after_placeholder_is_consumed_once() {
    for seconds in [1, 5, 8, 0] {
        let s = window(serde_json::json!({})).await;
        plan(&s, "a").await;
        if seconds == 1 || seconds == 5 {
            advance(seconds * 1000).await;
            assert_eq!(s.count(), 1);
        } else {
            advance(5999).await;
            assert_eq!(s.count(), 1);
            advance(1).await;
            assert_eq!(s.bodies(), ["local 正在执行中"]);
            assert!(s.last().input[0].progress);
            s.finish("progress", vec![]).await;
            advance(2000).await;
            assert_eq!(s.count(), 2);
            if seconds == 0 {
                continue;
            }
        }
        s.tool(0, "real").await;
        assert_eq!(s.bodies(), ["real"]);
        assert!(!s.last().input[0].progress);
        s.finish("done", vec![]).await;
        advance(6000).await;
        assert_eq!(s.history(), if seconds == 8 { "UATATA" } else { "UATA" });
    }
}

#[tokio::test(start_paused = true)]
async fn only_the_latest_eligible_registration_can_extend_the_clock() {
    for latest in [false, true] {
        let s = window(serde_json::json!({})).await;
        plan(&s, "a").await;
        advance(1000).await;
        plan(&s, "b").await;
        advance(1000).await;
        s.user("u3").await;
        s.finish("plain", vec![]).await;
        s.tool(if latest { 0 } else { 1 }, "real").await;
        advance(2999).await;
        assert_eq!(s.count(), 3);
        advance(1).await;
        if latest {
            assert_eq!(s.count(), 3);
            advance(1999).await;
            assert_eq!(s.count(), 3);
            advance(1).await;
        }
        assert_eq!(s.count(), 4);
        assert_eq!(ids(&s), ["a", "b"]);
    }
}

#[tokio::test(start_paused = true)]
async fn disabling_placeholders_releases_only_whole_groups() {
    let s = window(serde_json::json!({"mergeWindowExtendMs":0,"timeoutSettleEnabled":false})).await;
    plan(&s, "1").await;
    plan(&s, "2").await;
    s.turn("u3", vec![call("3"), call("4")]).await;
    sent(&s, 2).await;
    sent(&s, 3).await;
    advance(3200).await;
    for (i, body) in ["a", "b", "c"].into_iter().enumerate() {
        s.tool(i, body).await;
    }
    advance(799).await;
    assert_eq!(s.count(), 3);
    advance(1).await;
    assert_eq!(ids(&s), ["1", "2"]);
    s.finish("both", vec![]).await;
    s.tool(3, "d").await;
    assert_eq!(ids(&s), ["3", "4"]);
    s.finish("late", vec![]).await;
    assert_eq!(s.history(), "UAUAUATTATTA");
}

#[tokio::test(start_paused = true)]
async fn without_placeholder_waits_for_execution_timeout_and_ignores_late_report() {
    let s = window(serde_json::json!({"timeoutSettleEnabled":false,"toolMs":8000})).await;
    plan(&s, "x").await;
    advance(7999).await;
    assert_eq!(s.count(), 1);
    advance(1).await;
    assert_eq!(s.count(), 2);
    assert!(s.bodies()[0].contains("未知"));
    s.tool(0, "late").await;
    s.finish("unknown", vec![]).await;
    assert_eq!(s.history(), "UATA");
}

#[tokio::test(start_paused = true)]
async fn queued_progress_does_not_consume_a_tool_permit() {
    let s = window(serde_json::json!({"maxConcurrentToolCalls":1})).await;
    s.turn("u", vec![call("a"), call("b")]).await;
    sent(&s, 0).await;
    advance(6000).await;
    assert_eq!(s.calls.lock().unwrap().len(), 1);
    assert_eq!(s.bodies(), ["local 正在执行中", "local 等待执行"]);
    assert_eq!(ids(&s), ["a", "b"]);
    s.finish("progress", vec![]).await;
    s.stop(1, "STOPPED");
    pump().await;
    sent(&s, 1).await;
    s.tool(1, "B").await;
    assert_eq!(ids(&s), ["b"]);
}

#[tokio::test(start_paused = true)]
async fn ineligible_sibling_never_extends_or_splits_a_group() {
    let s = window(serde_json::json!({})).await;
    s.turn("one", vec![call("old")]).await;
    advance(1000).await;
    s.turn("two", vec![call("latest"), named("other", "outside")])
        .await;
    advance(2500).await;
    for i in 0..3 {
        sent(&s, i).await;
    }
    s.tool(1, "latest").await;
    advance(1499).await;
    assert_eq!(s.count(), 2);
    advance(1).await;
    assert_eq!(ids(&s), ["old"]);
    s.finish("old", vec![]).await;
    advance(2500).await;
    assert_eq!(s.count(), 3);
    s.tool(2, "other").await;
    assert_eq!(ids(&s), ["latest", "other"]);
}

#[tokio::test(start_paused = true)]
async fn repeated_started_does_not_restart_the_window() {
    let s = window(serde_json::json!({})).await;
    s.turn("u", vec![call("a"), call("b")]).await;
    sent(&s, 0).await;
    advance(3500).await;
    sent(&s, 0).await;
    sent(&s, 1).await;
    advance(2499).await;
    assert_eq!(s.count(), 1);
    advance(1).await;
    assert_eq!(s.count(), 2);
    assert_eq!(ids(&s), ["a", "b"]);
    assert!(s.last().input.iter().all(|m| m.progress));
}

#[tokio::test(start_paused = true)]
async fn pending_user_holds_complete_group_until_commit_or_timeout() {
    for timeout in [false, true] {
        let s = window(serde_json::json!({})).await;
        plan(&s, "a").await;
        s.user("u2").await;
        s.tool(0, "A").await;
        assert_eq!(s.count(), 2);
        if timeout {
            advance(4000).await;
            s.finish("", vec![call("b")]).await;
        } else {
            s.finish("plain", vec![]).await;
        }
        assert_eq!(ids(&s), ["a"]);
        if timeout {
            sent(&s, 1).await;
            s.tool(1, "B").await;
            s.finish("first", vec![]).await;
            assert_eq!(ids(&s), ["b"]);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn tool_spawned_by_combined_answer_has_a_new_group_outside_the_window() {
    let s = window(serde_json::json!({})).await;
    plan(&s, "a").await;
    plan(&s, "b").await;
    s.tool(1, "B").await;
    assert_eq!(s.count(), 2);
    s.tool(0, "A").await;
    assert_eq!(ids(&s), ["a", "b"]);
    s.finish("", vec![call("c")]).await;
    sent(&s, 2).await;
    assert_eq!(
        s.writes.lock().unwrap()[2].commit_id,
        s.calls.lock().unwrap()[2].group_id
    );
    assert_eq!(s.history(), "UAUATTA");
    advance(6000).await;
    assert_eq!(s.count(), 3);
    s.tool(2, "C").await;
    assert_eq!(ids(&s), ["c"]);
    s.finish("done", vec![]).await;
    assert_eq!(s.history(), "UAUATTATA");
}

#[tokio::test(start_paused = true)]
async fn fully_queued_group_dispatches_both_calls_after_its_progress_commit() {
    let s = window(serde_json::json!({"maxConcurrentToolCalls":2})).await;
    s.turn("busy", vec![named("x", "outside"), named("y", "outside")])
        .await;
    sent(&s, 0).await;
    sent(&s, 1).await;
    s.turn("u", vec![call("a"), call("b")]).await;
    advance(4000).await;
    advance(1999).await;
    assert_eq!(s.count(), 2);
    advance(1).await;
    assert_eq!(s.calls.lock().unwrap().len(), 2);
    assert_eq!(s.bodies(), ["local 等待执行", "local 等待执行"]);
    s.finish("queued", vec![]).await;
    s.stop(1, "APPLIED");
    s.stop(2, "APPLIED");
    pump().await;
    assert_eq!(s.calls.lock().unwrap().len(), 4);
    sent(&s, 2).await;
    sent(&s, 3).await;
    sent(&s, 3).await;
    s.tool(2, "A").await;
    s.tool(3, "B").await;
    assert_eq!(s.bodies(), ["A"]);
    s.finish("first", vec![]).await;
    assert_eq!(s.bodies(), ["B"]);
    s.finish("second", vec![]).await;
    assert_eq!(s.history(), "UAUATTATATA");
}

async fn interrupt_for(s: &Scenario, id: &str, tool: &str) {
    let index = s.stops.lock().unwrap().len() - 1;
    let mut next = input(id);
    next.attributes
        .insert("duplex.rejoinTool".into(), tool.into());
    s.session.submit(next);
    pump().await;
    s.stop(index, "STOPPED");
    pump().await;
    assert_eq!(s.last().view.origin_id, id);
}

#[tokio::test(start_paused = true)]
async fn interrupted_terminal_batch_can_rejoin_twice_without_redispatch() {
    let s = window(serde_json::json!({})).await;
    plan(&s, "temperature").await;
    s.tool(0, "23").await;
    assert_eq!(s.last().view.source, "T");
    interrupt_for(&s, "second", "local").await;
    s.finish("", vec![call("fan")]).await;
    sent(&s, 1).await;
    assert_eq!(s.history(), "UAUA");
    s.tool(1, "3").await;
    assert_eq!(ids(&s), ["temperature", "fan"]);
    interrupt_for(&s, "third", "local").await;
    s.finish("", vec![call("seat")]).await;
    sent(&s, 2).await;
    s.tool(2, "off").await;
    assert_eq!(ids(&s), ["temperature", "fan", "seat"]);
    s.finish("all", vec![]).await;
    assert_eq!(s.history(), "UAUAUATTTA");
    assert_eq!(
        s.calls
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.call.call_id.as_str())
            .collect::<Vec<_>>(),
        ["temperature", "fan", "seat"]
    );
}

#[tokio::test(start_paused = true)]
async fn unrelated_or_expiring_batches_stay_separate() {
    for mode in ["ordinary", "unrelated", "expiring"] {
        let config = if mode == "expiring" {
            serde_json::json!({"roundMs":6000})
        } else {
            serde_json::json!({})
        };
        let s = window(config).await;
        plan(&s, "a").await;
        s.tool(0, "one").await;
        match mode {
            "ordinary" => {
                s.user("two").await;
            }
            "unrelated" => interrupt_for(&s, "two", "different").await,
            _ => interrupt_for(&s, "two", "local").await,
        }
        s.finish("", vec![call("b")]).await;
        sent(&s, 1).await;
        s.tool(1, "two").await;
        assert_eq!(ids(&s), ["a"], "{mode}");
        s.finish("first", vec![]).await;
        assert_eq!(ids(&s), ["b"]);
        s.finish("second", vec![]).await;
        assert_eq!(s.history(), "UAUATATA");
    }
}

#[tokio::test(start_paused = true)]
async fn rejoin_never_renews_the_original_batch_budget() {
    let s = window(serde_json::json!({"roundMs":12000})).await;
    plan(&s, "a").await;
    s.tool(0, "one").await;
    advance(2000).await;
    interrupt_for(&s, "two", "local").await;
    s.finish("", vec![call("b")]).await;
    sent(&s, 1).await;
    s.tool(1, "two").await;
    assert_eq!(ids(&s), ["a", "b"]);
    assert!(s.last().remaining <= Duration::from_secs(10));
}
