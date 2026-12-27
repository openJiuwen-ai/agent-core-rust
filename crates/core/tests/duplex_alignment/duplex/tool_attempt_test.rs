use super::*;
fn failed(evidence: SendEvidence) -> Report {
    Report {
        evidence,
        retryable: true,
        ..fact(ReportKind::AttemptFailed, "peer unavailable")
    }
}
async fn retriable() -> Scenario {
    Scenario::custom(definition(r#"{"toolBackoffMs":10}"#), |p, _| {
        p.policies
            .lock()
            .unwrap()
            .get_mut("local")
            .unwrap()
            .max_retries = 1
    })
    .await
}
#[tokio::test(start_paused = true)]
async fn unknown_or_contradictory_delivery_cannot_reissue_non_idempotent_effect() {
    for sent in [true, false] {
        let s = retriable().await;
        s.turn("q", vec![call("x")]).await;
        if sent {
            s.report(0, fact(ReportKind::Started, "")).await;
        }
        s.report(
            0,
            failed(if sent {
                SendEvidence::NotSent
            } else {
                SendEvidence::Unknown
            }),
        )
        .await;
        s.stop(1, "STOPPED");
        advance(50).await;
        assert_eq!(s.calls.lock().unwrap().len(), 1);
        assert_eq!(s.bodies(), ["执行结果未知：peer unavailable"]);
    }
}
#[tokio::test(start_paused = true)]
async fn retry_waits_for_physical_stop_and_reuses_the_operation_key() {
    let s = retriable().await;
    s.turn("q", vec![call("x")]).await;
    s.report(0, failed(SendEvidence::NotSent)).await;
    advance(20).await;
    assert_eq!(s.calls.lock().unwrap().len(), 1);
    s.stop(1, "STOPPED");
    pump().await;
    {
        let calls = s.calls.lock().unwrap();
        assert_eq!(calls[1].attempt, 2);
        assert_eq!(calls[1].operation_key, calls[0].operation_key);
    }
    s.tool(0, "stale").await;
    s.tool(1, "real").await;
    assert_eq!(s.bodies(), ["real"]);
}
#[tokio::test(start_paused = true)]
async fn late_send_proof_during_backoff_prevents_unsafe_retry() {
    let s = retriable().await;
    s.turn("u", vec![call("x")]).await;
    s.report(0, failed(SendEvidence::NotSent)).await;
    s.report(0, fact(ReportKind::Started, "")).await;
    s.stop(1, "STOPPED");
    advance(20).await;
    assert_eq!(s.calls.lock().unwrap().len(), 1);
    assert_eq!(s.bodies(), ["执行结果未知：peer unavailable"]);
}

async fn idempotent() -> Scenario {
    Scenario::custom(
        definition(r#"{"toolMs":800,"toolBackoffMs":100}"#),
        |p, _| {
            let mut policies = p.policies.lock().unwrap();
            let local = policies.get_mut("local").unwrap();
            local.max_retries = 1;
            local.idempotent = true;
        },
    )
    .await
}
fn lost() -> Report {
    Report {
        payload_json: "{}".into(),
        ..failed(SendEvidence::Unknown)
    }
}
async fn backoff() -> Scenario {
    let s = idempotent().await;
    s.turn("u", vec![call("x")]).await;
    s.report(0, fact(ReportKind::Started, "")).await;
    s.report(0, lost()).await;
    s
}

#[tokio::test(start_paused = true)]
async fn rejection_proving_non_execution_can_retry_even_after_dispatch() {
    let s = retriable().await;
    s.turn("a", vec![call("x")]).await;
    s.report(0, fact(ReportKind::Started, "")).await;
    s.report(0, failed(SendEvidence::NotExecuted)).await;
    advance(500).await;
    assert_eq!(s.calls.lock().unwrap().len(), 1);
    s.stop(1, "STOPPED");
    pump().await;
    {
        let calls = s.calls.lock().unwrap();
        assert_eq!(calls[1].attempt, 2);
        assert_eq!(calls[1].operation_key, calls[0].operation_key);
        assert!(calls[1].remaining < calls[0].remaining);
    }
    s.tool(0, "stale").await;
    assert_eq!(s.count(), 1);
    s.tool(1, "answer").await;
    assert_eq!(s.bodies(), ["answer"]);
}

#[tokio::test(start_paused = true)]
async fn terminal_or_explicit_cancel_during_backoff_prevents_replay() {
    for kind in ["answered", "cancelled", "explicit"] {
        let s = backoff().await;
        match kind {
            "answered" => s.tool(0, "real").await,
            "cancelled" => s.report(0, fact(ReportKind::Cancelled, "")).await,
            _ => assert_eq!(
                s.session
                    .cancel(Target::Call("x".into()), "stop")
                    .await
                    .status,
                "APPLIED"
            ),
        }
        s.stop(1, "APPLIED");
        advance(500).await;
        assert_eq!(s.calls.lock().unwrap().len(), 1);
        if kind == "answered" {
            assert_eq!(s.bodies(), ["real"]);
            s.finish("answer", vec![]).await;
            assert_eq!(s.history(), "UATA");
        } else {
            assert_eq!(s.history(), "UA");
            assert_eq!(s.count(), 1);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn cancellation_requested_by_adapter_still_waits_for_real_confirmation() {
    let s = backoff().await;
    s.report(0, fact(ReportKind::CancelRequested, "pending"))
        .await;
    s.stop(1, "STOPPED");
    advance(500).await;
    assert_eq!(s.calls.lock().unwrap().len(), 1);
    assert_eq!(s.count(), 1);
    s.tool(0, "finished first").await;
    assert_eq!(s.bodies(), ["finished first"]);
    s.finish("answer", vec![]).await;
    assert_eq!(s.history(), "UATA");
}

#[tokio::test(start_paused = true)]
async fn contradictory_send_preserves_key_and_reduces_the_original_retry_budget() {
    let s = idempotent().await;
    s.turn("u", vec![call("x")]).await;
    s.report(0, fact(ReportKind::Started, "")).await;
    s.report(0, failed(SendEvidence::NotSent)).await;
    advance(500).await;
    s.stop(1, "APPLIED");
    pump().await;
    {
        let calls = s.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].attempt, 2);
        assert_eq!(calls[1].operation_key, calls[0].operation_key);
        assert!(calls[1].remaining < calls[0].remaining);
    }
    s.report(1, fact(ReportKind::Started, "")).await;
    s.report(1, failed(SendEvidence::NotSent)).await;
    s.stop(2, "APPLIED");
    advance(500).await;
    assert_eq!(s.calls.lock().unwrap().len(), 2);
    assert_eq!(s.bodies(), ["执行结果未知：peer unavailable"]);
}

#[tokio::test(start_paused = true)]
async fn first_attempt_remains_uncertain_after_timeout_or_rejected_retry() {
    for retry in [false, true] {
        let s = idempotent().await;
        s.turn("u", vec![call("x")]).await;
        s.report(0, lost()).await;
        if retry {
            s.stop(1, "STOPPED");
            advance(500).await;
            assert_eq!(s.calls.lock().unwrap().len(), 2);
            s.report(
                1,
                Report {
                    evidence: SendEvidence::NotSent,
                    ..lost()
                },
            )
            .await;
        } else {
            advance(800).await;
        }
        assert_eq!(s.bodies(), ["执行结果未知"]);
        s.finish("unknown", vec![]).await;
        assert_eq!(s.history(), "UATA");
    }
}

#[tokio::test(start_paused = true)]
async fn delayed_failure_cannot_move_backoff_twice() {
    let s = backoff().await;
    s.stop(1, "STOPPED");
    advance(99).await;
    s.report(
        0,
        Report {
            delivery_id: "second".into(),
            ..lost()
        },
    )
    .await;
    assert_eq!(s.calls.lock().unwrap().len(), 1);
    advance(1).await;
    assert_eq!(s.calls.lock().unwrap().len(), 2);
    s.tool(0, "stale").await;
    assert_eq!(s.count(), 1);
    s.tool(1, "valid").await;
    assert_eq!(s.bodies(), ["valid"]);
}

#[tokio::test(start_paused = true)]
async fn finish_scope_closes_only_the_requested_answer_obligation() {
    for scope in [FinishScope::Call, FinishScope::Group] {
        let s = idempotent().await;
        s.turn("u", vec![call("a"), call("b")]).await;
        for i in 0..2 {
            s.report(i, fact(ReportKind::Started, "")).await;
        }
        s.report(0, lost()).await;
        s.report(
            0,
            Report {
                finish_scope: Some(scope),
                receipt_id: Some("proof".into()),
                ..fact(ReportKind::ForceFinish, "{}")
            },
        )
        .await;
        s.tool(1, "sibling").await;
        if scope == FinishScope::Call {
            assert_eq!(s.bodies(), ["sibling"]);
            s.finish("answer", vec![]).await;
        }
        s.stop(1, "APPLIED");
        advance(500).await;
        {
            let calls = s.calls.lock().unwrap();
            assert_eq!(calls.len(), 3);
            assert_eq!(calls[2].attempt, 2);
            assert_eq!(calls[2].call.call_id, "a");
        }
        s.tool(2, "a").await;
        assert_eq!(
            s.history(),
            if scope == FinishScope::Call {
                "UATA"
            } else {
                "UA"
            }
        );
    }
}
