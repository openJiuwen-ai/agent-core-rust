use std::sync::Arc;

use serde_json::json;
use tokio::sync::Barrier;

use super::*;

fn request(session: &str, call_id: &str) -> StartAsyncToolRequest {
    let mut req = StartAsyncToolRequest::new(session, call_id, "carControlAgent");
    req.user_query = Some("把空调调到24度".to_string());
    req.host_task_id = Some("host-task-1".to_string());
    req.ua_turn_seq = Some(1);
    req.merge_group_id = Some("turn-1".to_string());
    req.deadline_ms = Some(60_000);
    req.payload = json!({});
    req
}

fn completion(task_id: &str, output: &str) -> AsyncToolCompletion {
    AsyncToolCompletion::new(task_id, json!({"output": output}))
}

fn failure(task_id: &str) -> AsyncToolFailure {
    AsyncToolFailure::new(task_id, "DA_ERROR", "da failed")
}

fn progress(task_id: &str, seq: u64) -> AsyncToolProgress {
    AsyncToolProgress {
        task_id: task_id.to_string(),
        stage: "working".to_string(),
        message: Some("正在执行".to_string()),
        payload: json!({}),
        seq: Some(seq),
    }
}

fn arrival(call_id: &str, group_id: &str, output: &str) -> MergeArrival {
    MergeArrival::new(
        call_id,
        format!("task-{call_id}"),
        group_id,
        json!({"output": output}),
    )
}

fn coordinator() -> MergeWindowCoordinator {
    MergeWindowCoordinator::new(MergeSettings::default())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

// ===========================================================================
// L1: LocalAsyncToolTask
// ===========================================================================

#[tokio::test]
async fn lat_t_001_start_creates_task() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    assert!(!handle.task_id.is_empty());
    assert_eq!(handle.status, LocalAsyncToolStatus::Started);
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Started)
    );
}

#[tokio::test]
async fn lat_t_002_mark_running_is_idempotent() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("first");
    svc.mark_running(&handle.task_id).await.expect("second");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Running)
    );
}

#[tokio::test]
async fn lat_t_003_complete_sets_completed() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.complete(completion(&handle.task_id, "ok"))
        .await
        .expect("complete");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Completed)
    );
}

#[tokio::test]
async fn lat_t_004_duplicate_complete_is_idempotent() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.complete(completion(&handle.task_id, "first"))
        .await
        .expect("first complete");
    let second = svc.complete(completion(&handle.task_id, "second")).await;
    assert!(second.is_err(), "second complete must be rejected");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Completed)
    );
}

#[tokio::test]
async fn lat_t_005_fail_sets_failed() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.fail(failure(&handle.task_id)).await.expect("fail");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Failed)
    );
}

#[tokio::test]
async fn lat_t_006_cancel_sets_cancelled() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    assert!(svc
        .cancel(&handle.task_id, CancelReason::UserBargeIn)
        .await
        .expect("cancel"));
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Cancelled)
    );
    assert!(svc.is_cancelled(&handle.task_id).await);
}

#[tokio::test]
async fn lat_t_007_complete_after_cancel_is_late() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.cancel(&handle.task_id, CancelReason::NewUserTurn)
        .await
        .expect("cancel");
    svc.complete(completion(&handle.task_id, "late"))
        .await
        .expect("late completion accepted");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Late)
    );
}

#[tokio::test]
async fn lat_t_008_fail_after_cancel_is_late() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.cancel(&handle.task_id, CancelReason::SessionRelease)
        .await
        .expect("cancel");
    svc.fail(failure(&handle.task_id)).await.expect("late failure");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Late)
    );
}

#[tokio::test]
async fn lat_t_009_cancel_after_complete_is_rejected() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.complete(completion(&handle.task_id, "ok"))
        .await
        .expect("complete");
    let cancelled = svc
        .cancel(&handle.task_id, CancelReason::Explicit)
        .await
        .unwrap_or(false);
    assert!(!cancelled, "completed task must not be cancelled");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Completed)
    );
}

#[tokio::test]
async fn lat_t_010_session_release_abandons_task() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.release_session("s1").await.expect("release");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Abandoned)
    );
}

#[tokio::test]
async fn lat_t_011_unknown_task_is_not_found() {
    let svc = LocalAsyncToolService::new();
    let result = svc.complete(completion("missing", "x")).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn lat_t_012_deadline_fails_task() {
    let svc = LocalAsyncToolService::new();
    let mut req = request("s1", "c1");
    req.deadline_ms = Some(1);
    let handle = svc.start(req).await.expect("start");
    let changed = svc.sweep(now_ms() + 2).await;
    assert!(changed >= 1);
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Failed)
    );
}

#[tokio::test]
async fn lat_t_013_ttl_sweep_removes_terminal_task() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.complete(completion(&handle.task_id, "ok"))
        .await
        .expect("complete");
    svc.sweep(i64::MAX / 2).await;
    assert_eq!(svc.status(&handle.task_id).await, None);
}

#[tokio::test]
async fn lat_t_014_duplicate_call_id_is_rejected() {
    let svc = LocalAsyncToolService::new();
    svc.start(request("s1", "c1")).await.expect("first");
    let second = svc.start(request("s1", "c1")).await;
    assert!(second.is_err());
}

#[tokio::test]
async fn lat_t_015_list_open_excludes_terminal() {
    let svc = LocalAsyncToolService::new();
    let first = svc.start(request("s1", "c1")).await.expect("first");
    let _second = svc.start(request("s1", "c2")).await.expect("second");
    svc.mark_running(&first.task_id).await.expect("running");
    svc.complete(completion(&first.task_id, "ok"))
        .await
        .expect("complete");
    let open = svc.list_open("s1").await;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].call_id, "c2");
}

#[tokio::test]
async fn lat_t_016_progress_is_accepted_in_order() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.progress(progress(&handle.task_id, 1)).await.expect("p1");
    svc.progress(progress(&handle.task_id, 2)).await.expect("p2");
}

#[tokio::test]
async fn lat_t_017_start_after_release_is_rejected() {
    let svc = LocalAsyncToolService::new();
    svc.release_session("s1").await.expect("release");
    let result = svc.start(request("s1", "c1")).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn lat_t_018_fields_are_propagated() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    let open = svc.list_open("s1").await;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].task_id, handle.task_id);
    assert_eq!(open[0].call_id, "c1");
    assert_eq!(open[0].merge_group_id.as_deref(), Some("turn-1"));
}

#[tokio::test]
async fn lat_t_019_result_is_immutable() {
    let svc = LocalAsyncToolService::new();
    let handle = svc.start(request("s1", "c1")).await.expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.complete(completion(&handle.task_id, "first"))
        .await
        .expect("first");
    let second = svc.complete(completion(&handle.task_id, "second")).await;
    assert!(second.is_err());
    assert_eq!(
        svc.result(&handle.task_id).await,
        Some(json!({"output": "first"}))
    );
}

#[tokio::test]
async fn lat_t_020_sessions_are_isolated() {
    let svc = LocalAsyncToolService::new();
    svc.start(request("s1", "c1")).await.expect("s1");
    svc.start(request("s2", "c1")).await.expect("s2");
    assert_eq!(svc.list_open("s1").await.len(), 1);
    assert_eq!(svc.list_open("s2").await.len(), 1);
}

// ===========================================================================
// L1: MergeWindow
// ===========================================================================

#[tokio::test]
async fn lat_t_030_first_arrival_opens_window() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    let decision = coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("arrival");
    assert_eq!(decision.action, MergeDecisionAction::Wait);
    let snapshot = coord.snapshot("s1").await.expect("snapshot");
    assert_eq!(snapshot.status, MergeWindowStatus::Wait);
    assert_eq!(snapshot.expected, vec!["c1".to_string(), "c2".to_string()]);
    assert_eq!(snapshot.arrived, vec!["c1".to_string()]);
}

#[tokio::test]
async fn lat_t_031_all_arrived_merges() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    let decision = coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "b"))
        .await
        .expect("c2");
    assert_eq!(decision.action, MergeDecisionAction::Merge);
    let emit = decision.emit.expect("emit plan");
    assert_eq!(emit.leader_call_id, "c2");
    assert_eq!(emit.emit_call_ids, vec!["c1".to_string(), "c2".to_string()]);
}

#[tokio::test]
async fn lat_t_032_timeout_settles_partial() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    let plan = coord.on_timeout("s1", "g1").await.expect("timeout");
    assert!(plan.timed_out);
    assert_eq!(plan.leader_call_id, "c1");
}

#[tokio::test]
async fn lat_t_033_cancel_member_shrinks_expected() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    let _ = coord
        .on_cancel("s1", "c2")
        .await
        .expect("cancel");
    let decision = coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "b"))
        .await
        .expect("late c2");
    assert!(decision.emit.is_none(), "cancelled member must not emit");
}

#[tokio::test]
async fn lat_t_034_new_user_turn_closes_window() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    let plan = coord.on_new_user_turn("s1").await.expect("new turn");
    assert!(plan.is_some(), "partial window should emit on new turn");
    let snapshot = coord.snapshot("s1").await;
    assert!(snapshot.is_none() || snapshot.unwrap().status == MergeWindowStatus::Closed);
}

#[tokio::test]
async fn lat_t_035_session_release_closes_window() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord.on_session_release("s1").await.expect("release");
    assert!(coord.snapshot("s1").await.is_none());
}

#[tokio::test]
async fn lat_t_036_duplicate_arrival_is_deduped() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1 dup");
    let snapshot = coord.snapshot("s1").await.expect("snapshot");
    assert_eq!(snapshot.arrived, vec!["c1"]);
}

#[tokio::test]
async fn lat_t_037_leader_order_prefers_later_foreground() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "b"))
        .await
        .expect("c2");
    let decision = coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    let emit = decision.emit.expect("emit");
    assert_eq!(emit.leader_call_id, "c1");
    assert_eq!(emit.emit_call_ids.last().map(String::as_str), Some("c1"));
}

#[tokio::test]
async fn lat_t_038_one_speak_only() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "b"))
        .await
        .expect("c2");
    let again = coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("again");
    assert!(again.emit.is_none());
}

#[tokio::test]
async fn lat_t_039_tombstone_prevents_reemit() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into()])
        .await
        .expect("open");
    let first = coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    assert!(first.emit.is_some());
    let again = coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("again");
    assert!(again.emit.is_none());
}

#[tokio::test]
async fn lat_t_040_empty_expected_is_single() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec![])
        .await
        .expect("open");
    let decision = coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    assert_eq!(decision.action, MergeDecisionAction::Single);
}

#[tokio::test]
async fn lat_t_041_group_isolation() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into()])
        .await
        .expect("open g1");
    coord
        .open_expected("s1", "g2", vec!["c2".into()])
        .await
        .expect("open g2");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    coord
        .on_arrival("s1", "g2", arrival("c2", "g2", "b"))
        .await
        .expect("c2");
}

#[tokio::test]
async fn lat_t_042_working_control_is_not_leader() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    let mut working = arrival("c1", "g1", "working");
    working.working_control = true;
    coord
        .on_arrival("s1", "g1", working)
        .await
        .expect("working");
    let decision = coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "answer"))
        .await
        .expect("c2");
    let emit = decision.emit.expect("emit");
    assert_eq!(emit.leader_call_id, "c2");
}

#[tokio::test]
async fn lat_t_043_late_after_close_does_not_emit() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    let _ = coord.on_new_user_turn("s1").await.expect("new turn");
    let late = coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "late"))
        .await
        .expect("late");
    assert!(late.emit.is_none());
}

#[tokio::test]
async fn lat_t_044_timeout_boundary_is_deterministic() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    let first = coord.on_timeout("s1", "g1").await;
    let second = coord.on_timeout("s1", "g1").await;
    assert!(first.is_ok());
    assert!(second.is_err() || second.expect("second").timed_out);
}

#[tokio::test]
async fn lat_t_045_cancelled_arrival_does_not_merge() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    let mut cancelled = arrival("c1", "g1", "cancelled");
    cancelled.cancelled = true;
    let decision = coord
        .on_arrival("s1", "g1", cancelled)
        .await
        .expect("cancelled");
    assert!(decision.emit.is_none());
}

#[tokio::test]
async fn lat_t_050_timeout_includes_pending_placeholder() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");

    let plan = coord.on_timeout("s1", "g1").await.expect("timeout");

    assert!(plan.timed_out);
    assert_eq!(plan.leader_call_id, "c1");
    assert_eq!(plan.pending_call_ids, vec!["c2".to_string()]);
    let merged = plan.merged_result["merged"]
        .as_array()
        .expect("merged array");
    assert!(merged.iter().any(|entry| {
        entry["callId"] == "c2"
            && entry["pending"] == true
            && entry["result"]["status"] == "执行中"
    }));
}

#[tokio::test]
async fn lat_t_051_leader_prefers_foreground_then_turn_seq() {
    let coord = coordinator();
    coord
        .open_expected(
            "s1",
            "g1",
            vec!["c1".into(), "c2".into(), "c3".into()],
        )
        .await
        .expect("open");

    let mut first = arrival("c1", "g1", "a");
    first.ua_turn_seq = Some(1);
    let mut background = arrival("c2", "g1", "b");
    background.background = true;
    background.ua_turn_seq = Some(9);
    let mut latest = arrival("c3", "g1", "c");
    latest.ua_turn_seq = Some(2);

    coord.on_arrival("s1", "g1", first).await.expect("c1");
    coord
        .on_arrival("s1", "g1", background)
        .await
        .expect("c2");
    let decision = coord
        .on_arrival("s1", "g1", latest)
        .await
        .expect("c3");
    let emit = decision.emit.expect("emit");
    assert_eq!(
        emit.leader_call_id, "c3",
        "foreground + highest uaTurnSeq wins over a background result with a higher seq"
    );
}

#[tokio::test]
async fn lat_t_052_merge_policy_spi_selects_leader() {
    struct FixedPolicy;

    impl MergePolicy for FixedPolicy {
        fn select_leader(
            &self,
            _arrivals: &[MergeArrival],
            emit_ids: &[String],
        ) -> Option<String> {
            emit_ids.first().cloned()
        }

        fn should_merge(&self, expected_len: usize, _arrivals: &[MergeArrival]) -> bool {
            expected_len > 0
        }
    }

    let coord = MergeWindowCoordinator::with_policy(
        MergeSettings::default(),
        Arc::new(FixedPolicy),
    );
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    let decision = coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "b"))
        .await
        .expect("c2");
    let emit = decision.emit.expect("emit");
    assert_eq!(emit.leader_call_id, "c1");
}

#[tokio::test]
async fn lat_t_053_late_result_reconciler_drop_and_background() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");

    let late = coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "late"))
        .await
        .expect("late");
    let late_arrival = late.late.expect("late arrival");
    assert!(late.emit.is_none());

    let drop_decision = LateResultReconciler::new(LateResultPolicy::Drop)
        .reconcile(&late_arrival, Some("mw_1"));
    assert!(matches!(drop_decision, LateResultDecision::Drop { .. }));

    let background = LateResultReconciler::new(LateResultPolicy::Background)
        .reconcile(&late_arrival, Some("mw_1"));
    assert_eq!(background.delivery(), "background");
    match background {
        LateResultDecision::Background { call_id, payload } => {
            assert_eq!(call_id, "c2");
            assert_eq!(payload["callId"], "c2");
        }
        other => panic!("unexpected decision: {other:?}"),
    }
}

#[tokio::test]
async fn lat_t_054_ensure_expected_does_not_reset_an_open_window() {
    let coord = coordinator();
    coord
        .ensure_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("ensure");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    coord
        .ensure_expected("s1", "g1", vec!["c9".into()])
        .await
        .expect("ensure again");

    let snapshot = coord.snapshot("s1").await.expect("snapshot");
    assert_eq!(snapshot.expected, vec!["c1".to_string(), "c2".to_string()]);
    assert_eq!(snapshot.arrived, vec!["c1".to_string()]);
}

#[tokio::test]
async fn lat_t_055_expired_windows_reports_wait_timeout() {
    let coord = MergeWindowCoordinator::new(MergeSettings {
        wait_ms: 1,
        extend_ms: 0,
        max_results: 16,
        window_ttl_ms: 600_000,
    });
    coord
        .open_expected("s1", "g1", vec!["c1".into()])
        .await
        .expect("open");

    let expired = coord.expired_windows(now_ms() + 10).await;
    assert_eq!(expired, vec![("s1".to_string(), "g1".to_string())]);
}

#[tokio::test]
async fn lat_t_056_add_expected_while_window_is_open() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into()])
        .await
        .expect("open");
    coord.add_expected("s1", "g1", "c2").await;
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    let decision = coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "b"))
        .await
        .expect("c2");
    assert_eq!(decision.action, MergeDecisionAction::Merge);
}

#[tokio::test]
async fn lat_t_057_timeout_without_arrivals_emits_placeholders() {
    let coord = coordinator();
    coord
        .open_expected("s1", "g1", vec!["c1".into(), "c2".into()])
        .await
        .expect("open");

    let plan = coord.on_timeout("s1", "g1").await.expect("timeout");
    assert_eq!(plan.leader_call_id, "c1");
    assert_eq!(
        plan.pending_call_ids,
        vec!["c1".to_string(), "c2".to_string()]
    );
    assert_eq!(
        plan.emit_call_ids,
        vec!["c1".to_string(), "c2".to_string()]
    );
}


#[tokio::test]
async fn lat_t_058_service_merges_group_completions() {
    let svc = LocalAsyncToolService::with_merge(MergeSettings::default());
    let sink = Arc::new(RecordingSink::default());
    let sink_ref: Arc<dyn AsyncToolEventSink> = sink.clone();
    svc.set_event_sink(Some(sink_ref));

    let first = svc
        .start(request("s-merge-svc", "c1"))
        .await
        .expect("c1");
    let second = svc
        .start(request("s-merge-svc", "c2"))
        .await
        .expect("c2");
    svc.mark_running(&first.task_id).await.expect("r1");
    svc.mark_running(&second.task_id).await.expect("r2");

    svc.complete(completion(&first.task_id, "a"))
        .await
        .expect("complete c1");
    let events = sink.take();
    assert!(
        events
            .iter()
            .all(|event| event.event_type != LocalAsyncToolEventType::Merged),
        "window must wait for the peer"
    );
    assert!(events
        .iter()
        .any(|event| event.event_type == LocalAsyncToolEventType::Completed));

    svc.complete(completion(&second.task_id, "b"))
        .await
        .expect("complete c2");
    let events = sink.take();
    let merged: Vec<_> = events
        .iter()
        .filter(|event| event.event_type == LocalAsyncToolEventType::Merged)
        .collect();
    assert_eq!(merged.len(), 1, "one-speak: exactly one merged event");
    let event = merged[0];
    assert_eq!(event.merge_group_id.as_deref(), Some("turn-1"));
    assert_eq!(event.leader_call_id.as_deref(), Some("c2"));
    assert_eq!(event.payload["toolName"], "carControlAgent");
    assert_eq!(event.payload["userQuery"], "把空调调到24度");
    assert_eq!(event.payload["timedOut"], false);
    assert_eq!(
        event.payload["mergedResult"]["merged"]
            .as_array()
            .expect("merged array")
            .len(),
        2
    );
}

#[tokio::test]
async fn lat_t_059_service_merge_timeout_placeholders() {
    let svc = LocalAsyncToolService::with_merge(MergeSettings {
        wait_ms: 1,
        extend_ms: 0,
        max_results: 16,
        window_ttl_ms: 600_000,
    });
    let sink = Arc::new(RecordingSink::default());
    let sink_ref: Arc<dyn AsyncToolEventSink> = sink.clone();
    svc.set_event_sink(Some(sink_ref));

    let first = svc
        .start(request("s-merge-timeout", "c1"))
        .await
        .expect("c1");
    let _second = svc
        .start(request("s-merge-timeout", "c2"))
        .await
        .expect("c2");
    svc.complete(completion(&first.task_id, "a"))
        .await
        .expect("complete c1");
    let _ = sink.take();

    let emitted = svc.sweep_merges(now_ms() + 10).await;
    assert_eq!(emitted, 1);

    let events = sink.take();
    let merged = events
        .iter()
        .find(|event| event.event_type == LocalAsyncToolEventType::Merged)
        .expect("merged event");
    assert_eq!(merged.payload["timedOut"], true);
    assert_eq!(merged.payload["pendingCallIds"], json!(["c2"]));
    assert_eq!(merged.leader_call_id.as_deref(), Some("c1"));
}

#[tokio::test]
async fn lat_t_060_service_failure_feeds_error_arrival() {
    let svc = LocalAsyncToolService::with_merge(MergeSettings::default());
    let sink = Arc::new(RecordingSink::default());
    let sink_ref: Arc<dyn AsyncToolEventSink> = sink.clone();
    svc.set_event_sink(Some(sink_ref));

    let first = svc
        .start(request("s-merge-fail", "c1"))
        .await
        .expect("c1");
    let second = svc
        .start(request("s-merge-fail", "c2"))
        .await
        .expect("c2");
    svc.complete(completion(&first.task_id, "a"))
        .await
        .expect("complete c1");
    let _ = sink.take();

    svc.fail(failure(&second.task_id)).await.expect("fail c2");
    let events = sink.take();
    let merged = events
        .iter()
        .find(|event| event.event_type == LocalAsyncToolEventType::Merged)
        .expect("merged event");
    let entries = merged.payload["mergedResult"]["merged"]
        .as_array()
        .expect("merged array");
    let failed = entries
        .iter()
        .find(|entry| entry["callId"] == "c2")
        .expect("c2 entry");
    assert_eq!(failed["result"]["error"]["code"], "DA_ERROR");
}

#[tokio::test]
async fn lat_t_061_service_cancel_group_member_merges_remaining() {
    let svc = LocalAsyncToolService::with_merge(MergeSettings::default());
    let sink = Arc::new(RecordingSink::default());
    let sink_ref: Arc<dyn AsyncToolEventSink> = sink.clone();
    svc.set_event_sink(Some(sink_ref));

    let first = svc
        .start(request("s-merge-cancel", "c1"))
        .await
        .expect("c1");
    let second = svc
        .start(request("s-merge-cancel", "c2"))
        .await
        .expect("c2");
    let third = svc
        .start(request("s-merge-cancel", "c3"))
        .await
        .expect("c3");
    svc.complete(completion(&first.task_id, "a"))
        .await
        .expect("complete c1");
    svc.complete(completion(&second.task_id, "b"))
        .await
        .expect("complete c2");
    let _ = sink.take();

    assert!(svc
        .cancel_by_call_id("s-merge-cancel", "c3", CancelReason::UserBargeIn)
        .await
        .expect("cancel c3"));
    assert_eq!(
        svc.status(&third.task_id).await,
        Some(LocalAsyncToolStatus::Cancelled)
    );

    let events = sink.take();
    let merged = events
        .iter()
        .find(|event| event.event_type == LocalAsyncToolEventType::Merged)
        .expect("merged after cancel");
    assert_eq!(merged.leader_call_id.as_deref(), Some("c2"));
    assert_eq!(merged.payload["emitCallIds"], json!(["c1", "c2"]));
    assert_eq!(merged.payload["pendingCallIds"], json!([]));
}

#[tokio::test]
async fn lat_t_062_service_late_after_timeout_publishes_late_event() {
    let svc = LocalAsyncToolService::with_merge(MergeSettings {
        wait_ms: 1,
        extend_ms: 0,
        max_results: 16,
        window_ttl_ms: 600_000,
    });
    let sink = Arc::new(RecordingSink::default());
    let sink_ref: Arc<dyn AsyncToolEventSink> = sink.clone();
    svc.set_event_sink(Some(sink_ref));

    let first = svc
        .start(request("s-merge-late", "c1"))
        .await
        .expect("c1");
    let second = svc
        .start(request("s-merge-late", "c2"))
        .await
        .expect("c2");
    svc.complete(completion(&first.task_id, "a"))
        .await
        .expect("complete c1");
    let _ = sink.take();
    svc.sweep_merges(now_ms() + 10).await;
    let _ = sink.take();

    // The window is closed; a late completion is reconciled (default: drop).
    svc.complete(completion(&second.task_id, "late"))
        .await
        .expect("late complete");
    let events = sink.take();
    let late = events
        .iter()
        .find(|event| event.event_type == LocalAsyncToolEventType::Late)
        .expect("late event");
    assert_eq!(late.payload["delivery"], "drop");
    assert_eq!(late.payload["callId"], "c2");
}



#[tokio::test]
async fn lat_t_121_registry_capacity_evicts_terminal_tasks() {
    let svc = LocalAsyncToolService::new();
    let mut handles = Vec::new();
    for n in 0..registry::MAX_TASKS {
        handles.push(
            svc.start(request("s-cap", &format!("c{n}")))
                .await
                .expect("start"),
        );
    }
    let rejected = svc.start(request("s-cap", "overflow-open")).await;
    assert!(
        rejected.is_err(),
        "all-open ledger must reject with LAT_CAPACITY_EXCEEDED"
    );

    svc.complete(completion(&handles[0].task_id, "ok"))
        .await
        .expect("complete oldest");
    let accepted = svc
        .start(request("s-cap", "overflow-after-complete"))
        .await;
    assert!(
        accepted.is_ok(),
        "a terminal record must be evicted to admit a new task"
    );
}

#[tokio::test]
async fn lat_t_123_closed_window_expires_after_ttl() {
    let coord = MergeWindowCoordinator::new(MergeSettings {
        wait_ms: 4_000,
        extend_ms: 0,
        max_results: 16,
        window_ttl_ms: 1,
    });
    coord
        .open_expected("s1", "g1", vec!["c1".into()])
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    assert!(coord.snapshot("s1").await.is_some());

    assert_eq!(coord.sweep_closed_windows(now_ms() + 10).await, 1);
    assert!(coord.snapshot("s1").await.is_none());
}

#[tokio::test]
async fn lat_t_124_max_results_overflow_is_late() {
    let coord = MergeWindowCoordinator::new(MergeSettings {
        wait_ms: 4_000,
        extend_ms: 0,
        max_results: 2,
        window_ttl_ms: 600_000,
    });
    coord
        .open_expected(
            "s1",
            "g1",
            vec!["c1".into(), "c2".into(), "c3".into()],
        )
        .await
        .expect("open");
    coord
        .on_arrival("s1", "g1", arrival("c1", "g1", "a"))
        .await
        .expect("c1");
    coord
        .on_arrival("s1", "g1", arrival("c2", "g1", "b"))
        .await
        .expect("c2");
    let overflow = coord
        .on_arrival("s1", "g1", arrival("c3", "g1", "c"))
        .await
        .expect("c3");

    assert!(overflow.emit.is_none());
    assert_eq!(overflow.reason, "max_results_exceeded");
    assert!(overflow.late.is_some());
    let snapshot = coord.snapshot("s1").await.expect("snapshot");
    assert_eq!(snapshot.arrived.len(), 2, "window size stays at max_results");
}

// ===========================================================================
// P1.7: concurrency / race
// ===========================================================================

/// L5 矩阵：任务级竞态 1000 轮、merge 竞态 1000 轮、多 session 并发 100 轮。
const TASK_RACE_ITERATIONS: usize = 1_000;
const MERGE_RACE_ITERATIONS: usize = 1_000;
const MULTI_SESSION_ITERATIONS: usize = 100;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_110_complete_vs_cancel_has_one_winner() {
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let session = format!("s-race-{i}");
        let call_id = format!("c-race-{i}");
        let handle = svc
            .start(request(&session, &call_id))
            .await
            .expect("start");
        svc.mark_running(&handle.task_id).await.expect("running");

        let barrier = Arc::new(Barrier::new(2));
        let complete_task_id = handle.task_id.clone();
        let complete_svc = Arc::clone(&svc);
        let complete_barrier = Arc::clone(&barrier);
        let complete = tokio::spawn(async move {
            complete_barrier.wait().await;
            complete_svc
                .complete(completion(&complete_task_id, "done"))
                .await
        });

        let cancel_task_id = handle.task_id.clone();
        let cancel_svc = Arc::clone(&svc);
        let cancel_barrier = Arc::clone(&barrier);
        let cancel = tokio::spawn(async move {
            cancel_barrier.wait().await;
            cancel_svc
                .cancel(&cancel_task_id, CancelReason::UserBargeIn)
                .await
        });

        let complete_result = complete.await.expect("complete join");
        let cancelled = cancel
            .await
            .expect("cancel join")
            .expect("cancel result");
        assert!(
            complete_result.is_ok(),
            "complete must be Ok in either race order"
        );

        let status = svc.status(&handle.task_id).await.expect("status");
        match (cancelled, status) {
            (true, LocalAsyncToolStatus::Late) => {}
            (false, LocalAsyncToolStatus::Completed) => {}
            other => panic!("unexpected complete/cancel race outcome: {other:?}"),
        }
        assert!(svc.result(&handle.task_id).await.is_some());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_114_duplicate_complete_has_one_winner() {
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let session = format!("s-dup-{i}");
        let call_id = format!("c-dup-{i}");
        let handle = svc
            .start(request(&session, &call_id))
            .await
            .expect("start");
        svc.mark_running(&handle.task_id).await.expect("running");

        let barrier = Arc::new(Barrier::new(4));
        let mut joins = Vec::new();
        for n in 0..4 {
            let svc = Arc::clone(&svc);
            let task_id = handle.task_id.clone();
            let barrier = Arc::clone(&barrier);
            joins.push(tokio::spawn(async move {
                barrier.wait().await;
                svc.complete(completion(&task_id, &format!("v{n}"))).await
            }));
        }

        let mut ok_count = 0;
        for join in joins {
            if join.await.expect("join").is_ok() {
                ok_count += 1;
            }
        }
        assert_eq!(ok_count, 1, "exactly one complete may win");
        assert_eq!(
            svc.status(&handle.task_id).await,
            Some(LocalAsyncToolStatus::Completed)
        );
        let result = svc.result(&handle.task_id).await.expect("result");
        let matched = (0..4).any(|n| result == json!({"output": format!("v{n}")}));
        assert!(matched, "result must be one of the racing completions");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_110b_cancel_vs_cancel_has_one_winner() {
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let session = format!("s-cancel-{i}");
        let call_id = format!("c-cancel-{i}");
        let handle = svc
            .start(request(&session, &call_id))
            .await
            .expect("start");
        svc.mark_running(&handle.task_id).await.expect("running");

        let barrier = Arc::new(Barrier::new(4));
        let mut joins = Vec::new();
        for _ in 0..4 {
            let svc = Arc::clone(&svc);
            let task_id = handle.task_id.clone();
            let barrier = Arc::clone(&barrier);
            joins.push(tokio::spawn(async move {
                barrier.wait().await;
                svc.cancel(&task_id, CancelReason::Explicit).await
            }));
        }

        let mut cancelled_count = 0;
        for join in joins {
            if join.await.expect("join").expect("cancel") {
                cancelled_count += 1;
            }
        }
        assert_eq!(cancelled_count, 1, "exactly one cancel may win");
        assert_eq!(
            svc.status(&handle.task_id).await,
            Some(LocalAsyncToolStatus::Cancelled)
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_113_release_vs_complete_is_consistent() {
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let session = format!("s-release-{i}");
        let call_id = format!("c-release-{i}");
        let handle = svc
            .start(request(&session, &call_id))
            .await
            .expect("start");
        svc.mark_running(&handle.task_id).await.expect("running");

        let barrier = Arc::new(Barrier::new(2));
        let release_svc = Arc::clone(&svc);
        let release_session = session.clone();
        let release_barrier = Arc::clone(&barrier);
        let release = tokio::spawn(async move {
            release_barrier.wait().await;
            release_svc.release_session(&release_session).await
        });

        let complete_svc = Arc::clone(&svc);
        let complete_task_id = handle.task_id.clone();
        let complete_barrier = Arc::clone(&barrier);
        let complete = tokio::spawn(async move {
            complete_barrier.wait().await;
            complete_svc
                .complete(completion(&complete_task_id, "done"))
                .await
        });

        release.await.expect("release join").expect("release");
        let complete_result = complete.await.expect("complete join");

        let status = svc.status(&handle.task_id).await;
        assert!(
            matches!(
                status,
                Some(LocalAsyncToolStatus::Completed) | Some(LocalAsyncToolStatus::Abandoned)
            ),
            "unexpected release/complete status: {status:?}"
        );
        assert!(
            svc.list_open(&session).await.is_empty(),
            "released session must have no open tasks"
        );
        if complete_result.is_ok() {
            assert_eq!(status, Some(LocalAsyncToolStatus::Completed));
        } else {
            assert_eq!(status, Some(LocalAsyncToolStatus::Abandoned));
        }
        assert!(
            svc.start(request(&session, &format!("{call_id}-after")))
                .await
                .is_err(),
            "start after release must be rejected"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_112_concurrent_merge_arrivals_emit_once() {
    for i in 0..MERGE_RACE_ITERATIONS {
        let coord = Arc::new(MergeWindowCoordinator::new(MergeSettings::default()));
        let session = format!("s-merge-{i}");
        let group = format!("g-merge-{i}");
        let expected: Vec<String> = (1..=4).map(|n| format!("c{n}")).collect();
        coord
            .open_expected(&session, &group, expected)
            .await
            .expect("open");

        let barrier = Arc::new(Barrier::new(4));
        let mut joins = Vec::new();
        for n in 1..=4 {
            let coord = Arc::clone(&coord);
            let barrier = Arc::clone(&barrier);
            let session = session.clone();
            let group = group.clone();
            let call_id = format!("c{n}");
            joins.push(tokio::spawn(async move {
                barrier.wait().await;
                coord
                    .on_arrival(&session, &group, arrival(&call_id, &group, "out"))
                    .await
            }));
        }

        let mut emit_count = 0;
        for join in joins {
            let decision = join.await.expect("join").expect("arrival");
            if let Some(plan) = decision.emit {
                emit_count += 1;
                assert_eq!(plan.emit_call_ids.len(), 4);
                assert_eq!(
                    plan.emit_call_ids.last().map(String::as_str),
                    Some(plan.leader_call_id.as_str()),
                    "leader must be ordered last"
                );
            }
        }
        assert_eq!(emit_count, 1, "exactly one merged emit may win");

        let snapshot = coord.snapshot(&session).await.expect("snapshot");
        assert_eq!(snapshot.arrived.len(), 4);
        assert!(snapshot.leader_call_id.is_some());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_110c_complete_vs_fail_has_one_winner() {
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let session = format!("s-cf-{i}");
        let call_id = format!("c-cf-{i}");
        let handle = svc
            .start(request(&session, &call_id))
            .await
            .expect("start");
        svc.mark_running(&handle.task_id).await.expect("running");

        let barrier = Arc::new(Barrier::new(2));
        let complete_svc = Arc::clone(&svc);
        let complete_task_id = handle.task_id.clone();
        let complete_barrier = Arc::clone(&barrier);
        let complete = tokio::spawn(async move {
            complete_barrier.wait().await;
            complete_svc
                .complete(completion(&complete_task_id, "done"))
                .await
        });

        let fail_svc = Arc::clone(&svc);
        let fail_task_id = handle.task_id.clone();
        let fail_barrier = Arc::clone(&barrier);
        let fail = tokio::spawn(async move {
            fail_barrier.wait().await;
            fail_svc.fail(failure(&fail_task_id)).await
        });

        let complete_result = complete.await.expect("complete join");
        let fail_result = fail.await.expect("fail join");
        let status = svc.status(&handle.task_id).await.expect("status");

        assert_eq!(
            usize::from(complete_result.is_ok()) + usize::from(fail_result.is_ok()),
            1,
            "exactly one terminal transition may win"
        );
        match status {
            LocalAsyncToolStatus::Completed => {
                assert!(complete_result.is_ok(), "completed requires complete to win");
                assert_eq!(
                    svc.result(&handle.task_id).await,
                    Some(json!({"output": "done"}))
                );
            }
            LocalAsyncToolStatus::Failed => {
                assert!(fail_result.is_ok(), "failed requires fail to win");
                assert_eq!(svc.result(&handle.task_id).await, None);
            }
            other => panic!("unexpected complete/fail race outcome: {other:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_113b_cancel_vs_release_is_consistent() {
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let session = format!("s-cr-{i}");
        let call_id = format!("c-cr-{i}");
        let handle = svc
            .start(request(&session, &call_id))
            .await
            .expect("start");
        svc.mark_running(&handle.task_id).await.expect("running");

        let barrier = Arc::new(Barrier::new(2));
        let cancel_svc = Arc::clone(&svc);
        let cancel_task_id = handle.task_id.clone();
        let cancel_barrier = Arc::clone(&barrier);
        let cancel = tokio::spawn(async move {
            cancel_barrier.wait().await;
            cancel_svc
                .cancel(&cancel_task_id, CancelReason::UserBargeIn)
                .await
        });

        let release_svc = Arc::clone(&svc);
        let release_session = session.clone();
        let release_barrier = Arc::clone(&barrier);
        let release = tokio::spawn(async move {
            release_barrier.wait().await;
            release_svc.release_session(&release_session).await
        });

        let cancelled = cancel.await.expect("cancel join").expect("cancel result");
        release.await.expect("release join").expect("release");
        let status = svc.status(&handle.task_id).await.expect("status");

        match (cancelled, status) {
            (true, LocalAsyncToolStatus::Cancelled) => {}
            (false, LocalAsyncToolStatus::Abandoned) => {}
            other => panic!("unexpected cancel/release race outcome: {other:?}"),
        }
        assert!(
            svc.list_open(&session).await.is_empty(),
            "released session must have no open tasks"
        );
        assert!(
            svc.start(request(&session, &format!("{call_id}-after")))
                .await
                .is_err(),
            "start after release must be rejected"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_114b_concurrent_start_same_call_id_has_one_winner() {
    const CONTENDERS: usize = 8;
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let session = format!("s-start-{i}");
        let call_id = format!("c-start-{i}");
        let barrier = Arc::new(Barrier::new(CONTENDERS));
        let mut joins = Vec::new();
        for _ in 0..CONTENDERS {
            let svc = Arc::clone(&svc);
            let session = session.clone();
            let call_id = call_id.clone();
            let barrier = Arc::clone(&barrier);
            joins.push(tokio::spawn(async move {
                barrier.wait().await;
                svc.start(request(&session, &call_id)).await
            }));
        }

        let mut winners = Vec::new();
        for join in joins {
            if let Ok(handle) = join.await.expect("start join") {
                winners.push(handle.task_id);
            }
        }
        assert_eq!(winners.len(), 1, "exactly one start may win a callId");
        let open = svc.list_open(&session).await;
        assert_eq!(open.len(), 1, "duplicate callId must not create two tasks");
        assert_eq!(open[0].task_id, winners[0]);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_117_deadline_sweep_vs_complete_is_consistent() {
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let session = format!("s-deadline-{i}");
        let call_id = format!("c-deadline-{i}");
        let mut req = request(&session, &call_id);
        req.deadline_ms = Some(1);
        let handle = svc.start(req).await.expect("start");
        svc.mark_running(&handle.task_id).await.expect("running");

        let sweep_at = now_ms() + 2;
        let barrier = Arc::new(Barrier::new(2));
        let complete_svc = Arc::clone(&svc);
        let complete_task_id = handle.task_id.clone();
        let complete_barrier = Arc::clone(&barrier);
        let complete = tokio::spawn(async move {
            complete_barrier.wait().await;
            complete_svc
                .complete(completion(&complete_task_id, "done"))
                .await
        });

        let sweep_svc = Arc::clone(&svc);
        let sweep_barrier = Arc::clone(&barrier);
        let sweep = tokio::spawn(async move {
            sweep_barrier.wait().await;
            sweep_svc.sweep(sweep_at).await
        });

        let complete_result = complete.await.expect("complete join");
        let swept = sweep.await.expect("sweep join");
        let status = svc.status(&handle.task_id).await.expect("status");

        match status {
            LocalAsyncToolStatus::Completed => {
                assert!(complete_result.is_ok(), "completed requires complete to win");
                assert_eq!(
                    svc.result(&handle.task_id).await,
                    Some(json!({"output": "done"}))
                );
            }
            LocalAsyncToolStatus::Failed => {
                assert!(complete_result.is_err(), "failed task must reject complete");
                assert_eq!(svc.result(&handle.task_id).await, None);
                assert!(swept >= 1, "sweep must report the deadline transition");
            }
            other => panic!("unexpected deadline/complete race outcome: {other:?}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_118_multi_session_concurrency_is_isolated() {
    const SESSIONS: usize = 8;
    const TASKS_PER_SESSION: usize = 4;

    for i in 0..MULTI_SESSION_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let barrier = Arc::new(Barrier::new(SESSIONS * TASKS_PER_SESSION));
        let mut joins = Vec::new();
        for s in 0..SESSIONS {
            for t in 0..TASKS_PER_SESSION {
                let svc = Arc::clone(&svc);
                let barrier = Arc::clone(&barrier);
                joins.push(tokio::spawn(async move {
                    let session = format!("s-multi-{i}-{s}");
                    // 同 callId 跨 session 复用，验证 call_index 按 (session, callId) 隔离
                    let call_id = format!("c-multi-{t}");
                    barrier.wait().await;
                    let handle = svc.start(request(&session, &call_id)).await.expect("start");
                    (s, t, handle.task_id)
                }));
            }
        }

        let mut tasks = Vec::new();
        for join in joins {
            tasks.push(join.await.expect("start join"));
        }

        let barrier = Arc::new(Barrier::new(tasks.len()));
        let mut joins = Vec::new();
        for (s, t, task_id) in tasks {
            let svc = Arc::clone(&svc);
            let barrier = Arc::clone(&barrier);
            joins.push(tokio::spawn(async move {
                barrier.wait().await;
                let status = if t % 2 == 0 {
                    svc.complete(completion(&task_id, "ok"))
                        .await
                        .expect("complete");
                    LocalAsyncToolStatus::Completed
                } else {
                    svc.cancel(&task_id, CancelReason::Explicit)
                        .await
                        .expect("cancel");
                    LocalAsyncToolStatus::Cancelled
                };
                (s, task_id, status)
            }));
        }

        let mut per_session = vec![0usize; SESSIONS];
        for join in joins {
            let (s, task_id, expected) = join.await.expect("finish join");
            assert_eq!(svc.status(&task_id).await, Some(expected));
            if expected == LocalAsyncToolStatus::Completed {
                assert_eq!(
                    svc.result(&task_id).await,
                    Some(json!({"output": "ok"}))
                );
            } else {
                assert_eq!(svc.result(&task_id).await, None);
            }
            per_session[s] += 1;
        }

        for s in 0..SESSIONS {
            let session = format!("s-multi-{i}-{s}");
            assert_eq!(per_session[s], TASKS_PER_SESSION);
            assert!(svc.list_open(&session).await.is_empty());
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_119_progress_storm_does_not_starve_complete() {
    const PROGRESS_CALLS: usize = 10_000;
    const STORMERS: usize = 4;

    let svc = Arc::new(LocalAsyncToolService::new());
    let handle = svc
        .start(request("s-storm", "c-storm"))
        .await
        .expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");

    let barrier = Arc::new(Barrier::new(STORMERS + 1));
    let mut joins = Vec::new();
    for _ in 0..STORMERS {
        let svc = Arc::clone(&svc);
        let barrier = Arc::clone(&barrier);
        let task_id = handle.task_id.clone();
        joins.push(tokio::spawn(async move {
            barrier.wait().await;
            for seq in 0..(PROGRESS_CALLS / STORMERS) {
                let _ = svc.progress(progress(&task_id, seq as u64)).await;
                if seq % 100 == 0 {
                    tokio::task::yield_now().await;
                }
            }
        }));
    }

    let complete_svc = Arc::clone(&svc);
    let complete_task_id = handle.task_id.clone();
    let complete_barrier = Arc::clone(&barrier);
    let complete = tokio::spawn(async move {
        complete_barrier.wait().await;
        complete_svc
            .complete(completion(&complete_task_id, "done"))
            .await
    });

    let outcome = tokio::time::timeout(std::time::Duration::from_secs(10), complete)
        .await
        .expect("complete must not be starved by progress")
        .expect("complete join");
    outcome.expect("complete should win during the progress storm");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Completed)
    );

    for join in joins {
        join.await.expect("storm join");
    }
}

#[tokio::test]
async fn lat_t_046_cancel_by_call_id_marks_late() {
    let svc = LocalAsyncToolService::new();
    let handle = svc
        .start(request("s1", "c1"))
        .await
        .expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");

    assert!(svc
        .cancel_by_call_id("s1", "c1", CancelReason::UserBargeIn)
        .await
        .expect("cancel by callId"));
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Cancelled)
    );
    assert!(!svc
        .cancel_by_call_id("s1", "unknown", CancelReason::Explicit)
        .await
        .expect("unknown callId"));

    svc.complete(completion(&handle.task_id, "late"))
        .await
        .expect("late completion");
    assert_eq!(
        svc.status(&handle.task_id).await,
        Some(LocalAsyncToolStatus::Late)
    );
}

#[tokio::test]
async fn lat_t_047_tombstone_blocks_duplicate_after_task_ttl() {
    let svc = LocalAsyncToolService::new();
    let handle = svc
        .start(request("s1", "c1"))
        .await
        .expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.complete(completion(&handle.task_id, "ok"))
        .await
        .expect("complete");

    // Past the terminal-record TTL: the record and call index are removed, but
    // the tombstone is refreshed at removal time.
    let sweep_at = now_ms() + 600_001;
    svc.sweep(sweep_at).await;
    assert_eq!(svc.status(&handle.task_id).await, None);
    let duplicate = svc.start(request("s1", "c1")).await;
    assert!(
        duplicate.is_err(),
        "unexpired tombstone must reject the duplicate callId"
    );

    // Past the tombstone TTL: a re-submission is allowed again.
    svc.sweep(sweep_at + 600_001).await;
    let replayed = svc
        .start(request("s1", "c1"))
        .await
        .expect("tombstone expired");
    assert_ne!(replayed.task_id, handle.task_id);
}

#[tokio::test]
async fn lat_t_048_release_rejects_duplicates_and_clears_session_state() {
    let svc = LocalAsyncToolService::new();
    let handle = svc
        .start(request("s1", "c1"))
        .await
        .expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.complete(completion(&handle.task_id, "ok"))
        .await
        .expect("complete");

    svc.release_session("s1").await.expect("release");
    // Released beats duplicate: the call index/tombstones for the session are gone,
    // but no new work may start.
    let duplicate = svc.start(request("s1", "c1")).await;
    assert!(duplicate.is_err());
    // Idempotent.
    svc.release_session("s1").await.expect("release again");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_120_cancel_complete_window_close_stress_emits_once() {
    for i in 0..MERGE_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let coord = Arc::new(MergeWindowCoordinator::new(MergeSettings::default()));
        let session = format!("s-p3-{i}");
        let group = format!("g-p3-{i}");
        let expected: Vec<String> = (1..=4).map(|n| format!("c{n}")).collect();
        coord
            .open_expected(&session, &group, expected)
            .await
            .expect("open");

        // 4 arrival/completion workers + 2 closers (cancel session, new UA).
        let barrier = Arc::new(Barrier::new(6));
        let mut joins = Vec::new();
        for n in 1..=4 {
            let svc = Arc::clone(&svc);
            let coord = Arc::clone(&coord);
            let session = session.clone();
            let group = group.clone();
            let barrier = Arc::clone(&barrier);
            joins.push(tokio::spawn(async move {
                barrier.wait().await;
                let call_id = format!("c{n}");
                let handle = svc
                    .start(request(&session, &call_id))
                    .await
                    .expect("start");
                let emit = coord
                    .on_arrival(&session, &group, arrival(&call_id, &group, "out"))
                    .await
                    .expect("arrival")
                    .emit;
                let _ = svc
                    .complete(completion(&handle.task_id, "ok"))
                    .await;
                emit
            }));
        }
        for closer in 0..2 {
            let svc = Arc::clone(&svc);
            let coord = Arc::clone(&coord);
            let session = session.clone();
            let barrier = Arc::clone(&barrier);
            joins.push(tokio::spawn(async move {
                barrier.wait().await;
                if closer == 0 {
                    let _ = svc
                        .cancel_by_session(&session, CancelReason::UserBargeIn)
                        .await;
                } else {
                    let _ = coord.on_new_user_turn(&session).await;
                }
                None
            }));
        }

        let mut emit_count = 0;
        for join in joins {
            if join.await.expect("join").is_some() {
                emit_count += 1;
            }
        }
        assert!(emit_count <= 1, "window must emit at most once");
        let open = svc.list_open(&session).await;
        assert!(open.is_empty(), "no task may remain open: {open:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_111_cancel_vs_window_close_emits_at_most_once() {
    for i in 0..MERGE_RACE_ITERATIONS {
        let coord = Arc::new(MergeWindowCoordinator::new(MergeSettings::default()));
        let session = format!("s-close-{i}");
        let group = format!("g-close-{i}");
        let expected: Vec<String> = (1..=4).map(|n| format!("c{n}")).collect();
        coord
            .open_expected(&session, &group, expected)
            .await
            .expect("open");

        let barrier = Arc::new(Barrier::new(6));
        let mut joins = Vec::new();
        for n in 1..=4 {
            let coord = Arc::clone(&coord);
            let barrier = Arc::clone(&barrier);
            let session = session.clone();
            let group = group.clone();
            joins.push(tokio::spawn(async move {
                barrier.wait().await;
                coord
                    .on_arrival(&session, &group, arrival(&format!("c{n}"), &group, "out"))
                    .await
                    .expect("arrival")
                    .emit
            }));
        }

        let cancel_coord = Arc::clone(&coord);
        let cancel_barrier = Arc::clone(&barrier);
        let cancel_session = session.clone();
        joins.push(tokio::spawn(async move {
            cancel_barrier.wait().await;
            cancel_coord
                .on_cancel(&cancel_session, "c2")
                .await
                .expect("cancel")
        }));

        let turn_coord = Arc::clone(&coord);
        let turn_barrier = Arc::clone(&barrier);
        let turn_session = session.clone();
        joins.push(tokio::spawn(async move {
            turn_barrier.wait().await;
            turn_coord
                .on_new_user_turn(&turn_session)
                .await
                .expect("new turn")
        }));

        let mut emit_count = 0;
        for join in joins {
            if join.await.expect("join").is_some() {
                emit_count += 1;
            }
        }
        assert!(emit_count <= 1, "window close must emit at most once");

        let late = coord
            .on_arrival(&session, &group, arrival("c4", &group, "late"))
            .await
            .expect("late arrival");
        assert!(late.emit.is_none(), "arrival after close must not emit");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_116_lock_stress_finishes_without_deadlock() {
    const WORKERS: usize = 8;
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let coord = Arc::new(MergeWindowCoordinator::new(MergeSettings::default()));
        let session = format!("s-lock-{i}");
        let group = format!("g-lock-{i}");
        let expected: Vec<String> = (0..WORKERS).map(|n| format!("c{n}")).collect();
        coord
            .open_expected(&session, &group, expected)
            .await
            .expect("open");

        // 写路径 + 读/清理路径同时压同一个 session/window
        let barrier = Arc::new(Barrier::new(WORKERS * 2));
        let mut joins = Vec::new();
        for n in 0..WORKERS {
            let writer_svc = Arc::clone(&svc);
            let writer_coord = Arc::clone(&coord);
            let writer_session = session.clone();
            let writer_group = group.clone();
            let writer_barrier = Arc::clone(&barrier);
            joins.push(tokio::spawn(async move {
                let call_id = format!("c{n}");
                writer_barrier.wait().await;
                let handle = writer_svc
                    .start(request(&writer_session, &call_id))
                    .await
                    .expect("start");
                writer_coord
                    .on_arrival(&writer_session, &writer_group, arrival(&call_id, &writer_group, "x"))
                    .await
                    .expect("arrival");
                if n % 2 == 0 {
                    // 与下面的 cancel_by_session 竞争，取消后 complete 会转 Late 且仍返回 Ok
                    writer_svc
                        .complete(completion(&handle.task_id, "ok"))
                        .await
                        .expect("complete");
                }
            }));

            let reader_svc = Arc::clone(&svc);
            let reader_coord = Arc::clone(&coord);
            let reader_session = session.clone();
            let reader_group = group.clone();
            let reader_barrier = Arc::clone(&barrier);
            joins.push(tokio::spawn(async move {
                reader_barrier.wait().await;
                let _ = reader_svc.list_open(&reader_session).await;
                let _ = reader_svc
                    .cancel_by_session(&reader_session, CancelReason::NewUserTurn)
                    .await;
                let _ = reader_coord.snapshot(&reader_session).await;
                let _ = reader_coord.on_timeout(&reader_session, &reader_group).await;
            }));
        }

        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            for join in joins {
                join.await.expect("worker join");
            }
        })
        .await
        .expect("lock stress must not deadlock");
    }
}

// ===========================================================================
// P2.3: event sink
// ===========================================================================

#[derive(Default)]
struct RecordingSink {
    events: std::sync::Mutex<Vec<LocalAsyncToolEvent>>,
}

impl RecordingSink {
    fn take(&self) -> Vec<LocalAsyncToolEvent> {
        std::mem::take(
            &mut *self
                .events
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }
}

impl AsyncToolEventSink for RecordingSink {
    fn publish(&self, event: LocalAsyncToolEvent) {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(event);
    }
}

fn event_types(events: &[LocalAsyncToolEvent]) -> Vec<LocalAsyncToolEventType> {
    events.iter().map(|event| event.event_type).collect()
}

#[tokio::test]
async fn lat_t_115_event_sequence_covers_lifecycle() {
    let svc = LocalAsyncToolService::new();
    let sink = Arc::new(RecordingSink::default());
    let sink_ref: Arc<dyn AsyncToolEventSink> = sink.clone();
    svc.set_event_sink(Some(sink_ref));

    let handle = svc
        .start(request("s-events", "c1"))
        .await
        .expect("start");
    svc.mark_running(&handle.task_id).await.expect("running");
    svc.progress(progress(&handle.task_id, 1))
        .await
        .expect("progress");
    svc.complete(completion(&handle.task_id, "done"))
        .await
        .expect("complete");
    let events = sink.take();
    assert_eq!(
        event_types(&events),
        vec![
            LocalAsyncToolEventType::Progress,
            LocalAsyncToolEventType::Completed
        ]
    );
    assert_eq!(events[0].task_id.as_deref(), Some(handle.task_id.as_str()));
    assert_eq!(events[0].session_id, "s-events");
    assert_eq!(events[1].payload["result"]["output"], "done");

    // cancel → complete：先 Cancelled，后 Late，且不会出现 Completed。
    let handle = svc
        .start(request("s-events", "c2"))
        .await
        .expect("start");
    svc.cancel(&handle.task_id, CancelReason::UserBargeIn)
        .await
        .expect("cancel");
    svc.complete(completion(&handle.task_id, "late"))
        .await
        .expect("late");
    let events = sink.take();
    assert_eq!(
        event_types(&events),
        vec![
            LocalAsyncToolEventType::Cancelled,
            LocalAsyncToolEventType::Late
        ]
    );
    assert_eq!(events[0].payload["reason"], "UserBargeIn");

    // deadline 超时 → Failed(LAT_TIMEOUT)。
    let mut req = request("s-events", "c3");
    req.deadline_ms = Some(1);
    let handle = svc.start(req).await.expect("start");
    svc.sweep(now_ms() + 2).await;
    let events = sink.take();
    assert_eq!(event_types(&events), vec![LocalAsyncToolEventType::Failed]);
    assert_eq!(events[0].payload["code"], "LAT_TIMEOUT");

    // 清除 sink 后不再投递。
    svc.set_event_sink(None);
    let handle = svc
        .start(request("s-events", "c4"))
        .await
        .expect("start");
    svc.complete(completion(&handle.task_id, "x"))
        .await
        .expect("complete");
    assert!(sink.take().is_empty(), "cleared sink must receive nothing");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lat_t_115_concurrent_events_are_not_lost_or_reordered() {
    for i in 0..TASK_RACE_ITERATIONS {
        let svc = Arc::new(LocalAsyncToolService::new());
        let sink = Arc::new(RecordingSink::default());
        let sink_ref: Arc<dyn AsyncToolEventSink> = sink.clone();
        svc.set_event_sink(Some(sink_ref));

        let session = format!("s-ev-{i}");
        let call_id = format!("c-ev-{i}");
        let handle = svc
            .start(request(&session, &call_id))
            .await
            .expect("start");
        svc.mark_running(&handle.task_id).await.expect("running");

        let barrier = Arc::new(Barrier::new(2));
        let complete_svc = Arc::clone(&svc);
        let complete_task_id = handle.task_id.clone();
        let complete_barrier = Arc::clone(&barrier);
        let complete = tokio::spawn(async move {
            complete_barrier.wait().await;
            complete_svc
                .complete(completion(&complete_task_id, "done"))
                .await
        });

        let cancel_svc = Arc::clone(&svc);
        let cancel_task_id = handle.task_id.clone();
        let cancel_barrier = Arc::clone(&barrier);
        let cancel = tokio::spawn(async move {
            cancel_barrier.wait().await;
            cancel_svc
                .cancel(&cancel_task_id, CancelReason::UserBargeIn)
                .await
        });

        complete.await.expect("complete join").expect("complete");
        cancel.await.expect("cancel join").expect("cancel");

        let status = svc.status(&handle.task_id).await.expect("status");
        let events = sink.take();
        let types = event_types(&events);
        match status {
            LocalAsyncToolStatus::Completed => {
                assert_eq!(types, vec![LocalAsyncToolEventType::Completed]);
            }
            LocalAsyncToolStatus::Late => {
                assert_eq!(
                    types,
                    vec![
                        LocalAsyncToolEventType::Cancelled,
                        LocalAsyncToolEventType::Late
                    ]
                );
            }
            other => panic!("unexpected event/status outcome: {other:?}"),
        }
        assert!(
            events
                .iter()
                .all(|event| event.task_id.as_deref() == Some(handle.task_id.as_str())),
            "events must belong to the racing task"
        );
    }
}
