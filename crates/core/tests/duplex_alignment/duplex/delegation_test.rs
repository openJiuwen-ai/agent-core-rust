use super::*;
#[tokio::test(start_paused = true)]
async fn progress_receipt_is_single_use_and_terminal_uses_original_target() {
    let s = domain("{}").await;
    let r = s.user("request").await;
    s.finish("preamble", vec![call("x")]).await;
    for v in [1, 2] {
        s.report(
            0,
            Report {
                version: v,
                ..fact(ReportKind::Working, "running")
            },
        )
        .await;
    }
    assert_eq!(s.replies.lock().unwrap().len(), 1);
    s.tool(0, "result").await;
    s.finish("answer", vec![]).await;
    assert_eq!(r.completed().await.status, "REPLIED");
    let replies = s.replies.lock().unwrap();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[1].target, "reply-request");
    assert_eq!(replies[1].kind, "FINAL");
    let json: serde_json::Value = serde_json::from_str(&replies[1].payload_json).unwrap();
    assert_eq!(json["facts"], serde_json::json!(["result"]));
    assert_eq!(json["delivered"], serde_json::json!(["preamble", "answer"]));
}

fn progress() -> Report {
    Report {
        prepared_text: Some("mock notify_sa_msg".into()),
        ..fact(ReportKind::Working, "working")
    }
}
fn notify(question: bool, text: &str) -> Report {
    Report {
        prepared_text: Some(text.into()),
        answerable: false,
        ..fact(
            if question {
                ReportKind::ReplyQuestion
            } else {
                ReportKind::ReplyAnswer
            },
            "payload",
        )
    }
}
fn payload(s: &Scenario, i: usize) -> serde_json::Value {
    serde_json::from_str(&s.replies.lock().unwrap()[i].payload_json).unwrap()
}
fn replies(s: &Scenario) -> Vec<(String, String)> {
    s.replies
        .lock()
        .unwrap()
        .iter()
        .map(|r| (r.target.clone(), r.kind.clone()))
        .collect()
}
#[tokio::test(start_paused = true)]
async fn unconfirmed_work_cannot_publish_but_prepared_progress_commits_once() {
    let s = domain("{}").await;
    s.turn("a", vec![call("x")]).await;
    s.report(
        0,
        Report {
            delivery_id: "early".into(),
            evidence: SendEvidence::None,
            ..progress()
        },
    )
    .await;
    assert!(s.replies.lock().unwrap().is_empty());
    assert_eq!(s.history(), "UA");
    s.report(0, fact(ReportKind::Started, "")).await;
    // 同一投递版本更改发送证据属于冲突，后续进度必须有独立投递标识。
    s.report(
        0,
        Report {
            delivery_id: "early".into(),
            ..progress()
        },
    )
    .await;
    assert!(s.replies.lock().unwrap().is_empty());
    s.report(0, progress()).await;
    s.report(0, progress()).await;
    assert_eq!(s.replies.lock().unwrap().len(), 1);
    assert_eq!(s.history(), "UATA");
    assert_eq!(s.count(), 1);
    assert_eq!(
        s.writes.lock().unwrap()[1].segment[1].content,
        "mock notify_sa_msg"
    );
    assert!(s.said.lock().unwrap().is_empty());
    s.tool(0, "real").await;
    s.finish("ok", vec![]).await;
    assert_eq!(s.history(), "UATATA");
    assert_eq!(s.replies.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn interrupted_uncommitted_user_closes_only_the_original_target() {
    let s = domain("{}").await;
    let a = s.user("a").await;
    let old = s.sink();
    let b = s.user("b").await;
    advance(3000).await;
    assert_eq!(s.last().view.origin_id, "b");
    assert_eq!(a.completed().await.status, "CANCELLED");
    assert_eq!(s.replies.lock().unwrap()[0].reason, "PREEMPTED");
    assert!(s.last().view.history.is_empty());
    assert_eq!(
        old.accept(frame(1, "stale", vec![call("ghost")])).status,
        "CLOSED"
    );
    s.finish("ok", vec![]).await;
    assert_eq!(b.completed().await.status, "REPLIED");
    assert_eq!(
        replies(&s),
        [
            ("reply-a".into(), "CANCELLED".into()),
            ("reply-b".into(), "FINAL".into())
        ]
    );
    assert_eq!(s.history(), "UA");
    assert!(s.calls.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn progress_stage_and_terminal_use_distinct_business_facts() {
    let s = domain("{}").await;
    let ticket = s.user("a").await;
    s.finish("", vec![call("ui"), call("play")]).await;
    s.report(0, progress()).await;
    assert_eq!(s.replies.lock().unwrap()[0].reason, "CONTROL");
    assert_eq!(payload(&s, 0)["replyFactCount"], 0);
    s.tool(1, "playing").await;
    assert_eq!(s.last().input.len(), 2);
    s.finish("", vec![call("notify")]).await;
    for _ in 0..2 {
        s.report(2, notify(false, "playing, opening")).await;
    }
    assert_eq!(s.replies.lock().unwrap()[1].reason, "STAGE");
    assert_eq!(
        payload(&s, 1)["delivered"],
        serde_json::json!(["playing, opening"])
    );
    assert_eq!(payload(&s, 1)["replyFactCount"], 1);
    assert_eq!(s.history(), "UATTA");
    assert_eq!(s.count(), 2);
    s.tool(0, "opened").await;
    s.finish("", vec![call("final")]).await;
    s.report(3, notify(true, "next?")).await;
    assert_eq!(ticket.completed().await.status, "REPLIED");
    assert_eq!(s.replies.lock().unwrap().len(), 3);
    assert_eq!(s.replies.lock().unwrap()[2].reason, "NEEDS_INPUT");
    assert_eq!(payload(&s, 2)["delivered"], serde_json::json!(["next?"]));
    assert_eq!(payload(&s, 2)["replyFactCount"], 1);
    assert_eq!(s.history(), "UATTATA");
    assert!(s.said.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn committed_delegations_are_never_merged_across_targets() {
    let s = Scenario::custom(
        Definition {
            role: "DA".into(),
            ..definition(r#"{"mergeJudgmentEnabled":true}"#)
        },
        |p, _| {
            p.policies
                .lock()
                .unwrap()
                .get_mut("local")
                .unwrap()
                .window_eligible = true;
        },
    )
    .await;
    s.turn("a", vec![call("a")]).await;
    s.turn("b", vec![call("b")]).await;
    s.tool(1, "B").await;
    s.tool(0, "A").await;
    assert_eq!(s.last().view.output_target, "reply-b");
    assert_eq!(s.bodies(), ["B"]);
    s.finish("B", vec![]).await;
    assert_eq!(s.last().view.output_target, "reply-a");
    assert_eq!(s.bodies(), ["A"]);
    s.finish("A", vec![]).await;
    assert_eq!(
        replies(&s),
        [
            ("reply-b".into(), "FINAL".into()),
            ("reply-a".into(), "FINAL".into())
        ]
    );
    assert_eq!(s.history(), "UAUATATA");
}

#[tokio::test(start_paused = true)]
async fn deadline_or_cancellation_cannot_consume_another_delegations_result() {
    for timeout in [false, true] {
        let s = domain("{}").await;
        let a = s.user("a").await;
        s.finish("", vec![call("x")]).await;
        s.report(0, fact(ReportKind::Started, "")).await;
        if timeout {
            advance(119000).await;
            s.report(0, progress()).await;
        }
        s.turn("b", vec![call("y")]).await;
        s.report(1, fact(ReportKind::Started, "")).await;
        if timeout {
            advance(1000).await;
            assert_eq!(a.completed().await.status, "TIMEOUT");
            assert_eq!(replies(&s)[1], ("reply-a".into(), "FAILED".into()));
        } else {
            assert_eq!(
                s.session
                    .cancel(Target::Delegation("a".into()), "external")
                    .await
                    .status,
                "APPLIED"
            );
            pump().await;
            assert_eq!(s.cancels.lock().unwrap().len(), 1);
            assert_eq!(replies(&s)[0], ("reply-a".into(), "CANCELLED".into()));
        }
        s.tool(0, "obsolete").await;
        s.tool(1, "current").await;
        assert_eq!(s.bodies(), ["current"]);
        s.finish("B", vec![]).await;
        assert_eq!(
            replies(&s).last().unwrap(),
            &("reply-b".into(), "FINAL".into())
        );
        assert_eq!(replies(&s).len(), if timeout { 3 } else { 2 });
    }
}

#[tokio::test(start_paused = true)]
async fn interrupted_progress_preserves_unfinished_delegated_work() {
    let s = domain(r#"{"streamingSayPolicy":"INTERRUPT"}"#).await;
    s.turn("a", vec![call("p"), call("q")]).await;
    s.report(0, progress()).await;
    s.tool(1, "Q").await;
    s.chunk(1, "prefix", false).await;
    s.user("b").await;
    assert_eq!(replies(&s), [("reply-a".into(), "PROGRESS".into())]);
    s.finish("B", vec![]).await;
    s.tool(0, "P").await;
    s.finish("A", vec![]).await;
    assert_eq!(
        replies(&s)[1..],
        [
            ("reply-b".into(), "FINAL".into()),
            ("reply-a".into(), "FINAL".into())
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn partial_failure_preserves_facts_and_iteration_limit_is_not_success() {
    let s = domain("{}").await;
    s.turn("a", vec![call("yes"), call("no")]).await;
    s.tool(0, "succeeded").await;
    s.report(1, fact(ReportKind::Failed, "refused")).await;
    s.finish("partial", vec![]).await;
    assert_eq!(replies(&s)[0].1, "FINAL");
    assert_eq!(
        payload(&s, 0)["facts"],
        serde_json::json!(["succeeded", "refused"])
    );
    s.turn("b", vec![call("which")]).await;
    s.report(2, fact(ReportKind::NeedsInput, "where")).await;
    s.finish("where", vec![]).await;
    assert_eq!(s.replies.lock().unwrap()[1].reason, "NEEDS_INPUT");
    let limited = domain(r#"{"maxIterations":1}"#).await;
    limited.turn("u", vec![call("x")]).await;
    limited.tool(0, "done").await;
    assert_eq!(replies(&limited), [("reply-u".into(), "FAILED".into())]);
    assert_eq!(limited.replies.lock().unwrap()[0].reason, "ITERATION_LIMIT");
}

#[tokio::test(start_paused = true)]
async fn echo_on_same_plan_is_coalesced_without_losing_the_tool_receipt() {
    let s = domain("{}").await;
    s.user("one").await;
    s.finish("played", vec![call("notify")]).await;
    s.report(0, notify(false, "played")).await;
    assert_eq!(payload(&s, 0)["delivered"], serde_json::json!(["played"]));
    assert_eq!(payload(&s, 0)["facts"], serde_json::json!(["payload"]));
    s.user("two").await;
    s.finish("several", vec![call("ask")]).await;
    s.report(1, notify(true, "choose")).await;
    assert_eq!(
        payload(&s, 1)["delivered"],
        serde_json::json!(["several", "choose"])
    );
}

async fn silent(s: &Scenario, calls: Vec<Call>) {
    let mut f = frame(1, "", calls);
    f.final_answer.as_mut().unwrap().silent = true;
    assert_eq!(s.sink().accept(f).status, "ACCEPTED");
    pump().await;
}
#[tokio::test(start_paused = true)]
async fn explicit_silence_does_not_swallow_business_facts() {
    let s = domain("{}").await;
    let empty = s.user("one").await;
    silent(&s, vec![]).await;
    assert_eq!(empty.completed().await.status, "REPLIED");
    assert_eq!(s.replies.lock().unwrap()[0].reason, "SILENT");
    let tools = s.user("two").await;
    silent(&s, vec![call("echo")]).await;
    assert_eq!(s.replies.lock().unwrap().len(), 1);
    s.tool(0, "raw business answer").await;
    silent(&s, vec![]).await;
    assert_eq!(tools.completed().await.status, "REPLIED");
    assert_eq!(s.replies.lock().unwrap()[1].reason, "");
    assert_eq!(
        payload(&s, 1)["facts"],
        serde_json::json!(["raw business answer"])
    );
    assert!(s.said.lock().unwrap().is_empty());
    assert_eq!(s.history(), "UAUATA");
}

struct PartialOutput(&'static str);
#[async_trait]
impl Output for PartialOutput {
    async fn send(&self, view: &View, seq: u64, _: String) -> PortResult<Receipt> {
        if view.source == "U" && seq == 2 && self.0 != "seal" {
            if self.0 == "pending" {
                tokio::time::sleep(Duration::from_millis(50)).await;
            } else {
                return Ok(Receipt::new(&view.origin_id, self.0, "lost", 0));
            }
        }
        Ok(Receipt::applied(&view.origin_id, 0))
    }
    async fn seal(&self, view: &View, _: u64, _: &str) -> PortResult<Receipt> {
        if self.0 == "seal" && view.source == "U" {
            return Ok(Receipt::new(&view.origin_id, "FAILED", "flush", 0));
        }
        Ok(Receipt::applied(&view.origin_id, 0))
    }
}
async fn with_partial_output(failure: &'static str) -> Scenario {
    Scenario::custom(
        Definition {
            role: "DA".into(),
            ..definition(r#"{"streamingSayPolicy":"INTERRUPT"}"#)
        },
        |_, b| {
            b.output = Arc::new(PartialOutput(failure));
        },
    )
    .await
}

#[tokio::test(start_paused = true)]
async fn only_confirmed_segments_and_business_facts_reach_the_reply() {
    for status in [
        "NOT_SENT", "FAILED", "UNKNOWN", "CLOSED", "ACCEPTED", "seal",
    ] {
        let s = with_partial_output(status).await;
        let r = s.user("ask").await;
        s.chunk(1, "prefix", false).await;
        s.end(2, "prefix lost", vec![call("a")]).await;
        s.tool(0, "fact").await;
        s.finish("confirmed", vec![]).await;
        assert_eq!(r.completed().await.status, "REPLIED");
        assert_eq!(replies(&s), [("reply-ask".into(), "FINAL".into())]);
        assert_eq!(
            payload(&s, 0)["delivered"],
            serde_json::json!(["confirmed"])
        );
        assert_eq!(payload(&s, 0)["facts"], serde_json::json!(["fact"]));
        assert_eq!(
            s.writes.lock().unwrap()[0].segment[1].content,
            "prefix lost"
        );
        assert_eq!(s.history(), "UATA");
    }
}

#[tokio::test(start_paused = true)]
async fn interrupted_delegation_exposes_only_a_contiguous_confirmed_utf8_prefix() {
    let s = with_partial_output("pending").await;
    s.user("a").await;
    s.chunk(1, "听到🔊", false).await;
    s.chunk(2, "待确认", false).await;
    s.user("b").await;
    assert_eq!(replies(&s), [("reply-a".into(), "CANCELLED".into())]);
    assert_eq!(payload(&s, 0)["delivered"], serde_json::json!(["听到🔊"]));
    assert_eq!(
        s.writes.lock().unwrap()[0].segment[1].content,
        "听到🔊待确认[incomplete_say]"
    );
    s.finish("下一轮", vec![]).await;
    advance(51).await;
    assert_eq!(replies(&s).len(), 2);
    assert_eq!(payload(&s, 1)["delivered"], serde_json::json!(["下一轮"]));
    assert_eq!(replies(&s)[1].0, "reply-b");
}

#[tokio::test(start_paused = true)]
async fn published_progress_survives_a_terminal_during_preparation() {
    struct HoldProgress(tokio::sync::Notify);

    #[async_trait]
    impl Hooks for HoldProgress {
        async fn before_round(&self, view: View, _: Duration, _: Live) -> PortResult<View> {
            if view.source == "T" && view.revision == 1 {
                self.0.notified().await;
            }
            Ok(view)
        }
    }

    let gate = Arc::new(HoldProgress(tokio::sync::Notify::new()));
    let s = Scenario::custom(
        Definition {
            role: "DA".into(),
            ..definition("{}")
        },
        |_, bindings| bindings.hooks = gate.clone(),
    )
    .await;
    s.turn("task", vec![call("screen")]).await;
    s.report(0, progress()).await;
    assert_eq!(s.replies.lock().unwrap()[0].kind, "PROGRESS");
    assert_eq!(s.history(), "UA");
    s.tool(0, "completed").await;
    gate.0.notify_one();
    pump().await;
    assert_eq!(s.history(), "UATA");
    assert_eq!(
        s.writes.lock().unwrap()[1].segment[1].content,
        "mock notify_sa_msg"
    );
    assert_eq!(s.bodies(), ["completed"]);
    s.finish("answer", vec![]).await;
    assert_eq!(s.history(), "UATATA");
    assert_eq!(s.replies.lock().unwrap().len(), 2);
}
