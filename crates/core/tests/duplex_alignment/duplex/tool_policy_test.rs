use super::*;
async fn scenario() -> Scenario {
    Scenario::custom(
        definition(r#"{"concurrentPolicy":true,"b2WaitTimeoutMs":20}"#),
        |p, _| {
            p.policies.lock().unwrap().insert(
                "long".into(),
                Policy {
                    execution_class: ExecutionClass::Long,
                    ..Default::default()
                },
            );
        },
    )
    .await
}
#[tokio::test(start_paused = true)]
async fn b2_uses_one_deadline_for_all_short_blockers() {
    let s = scenario().await;
    s.turn("first", vec![call("a"), call("b")]).await;
    s.turn("second", vec![named("c", "long")]).await;
    assert_eq!(s.calls.lock().unwrap().len(), 2);
    advance(19).await;
    assert_eq!(s.calls.lock().unwrap().len(), 2);
    advance(1).await;
    assert_eq!(s.calls.lock().unwrap().len(), 3);
}
#[tokio::test(start_paused = true)]
async fn b1_cancels_previous_long_once_but_never_same_group() {
    let s = scenario().await;
    s.turn("one", vec![named("a", "long"), call("b")]).await;
    assert_eq!(s.calls.lock().unwrap().len(), 2);
    assert!(s.cancels.lock().unwrap().is_empty());
    s.turn("next", vec![call("c"), call("d")]).await;
    assert_eq!(*s.cancels.lock().unwrap(), ["B1"]);
}
#[tokio::test(start_paused = true)]
async fn local_timeout_is_pinned_by_name_and_does_not_cancel_sibling() {
    let s = Scenario::new(r#"{"toolTimeouts":{"quick":10}}"#).await;
    s.policies
        .lock()
        .unwrap()
        .insert("quick".into(), Policy::default());
    s.agent.refresh_capabilities("tenant", "local").await;
    s.turn("u", vec![named("a", "quick"), call("b")]).await;
    advance(11).await;
    assert_eq!(*s.cancels.lock().unwrap(), ["timeout"]);
    s.tool(1, "ok").await;
    assert_eq!(s.bodies(), ["执行结果未知", "ok"]);
}

fn dispatched(s: &Scenario) -> Vec<String> {
    s.calls
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.call.call_id.clone())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn b1_revokes_waiting_long_tool_without_dispatch_or_physical_cancel() {
    let s = scenario().await;
    s.turn("first", vec![call("a")]).await;
    s.turn("second", vec![named("b", "long")]).await;
    s.turn("third", vec![call("c")]).await;
    advance(40).await;
    assert_eq!(dispatched(&s), ["a", "c"]);
    assert!(s.cancels.lock().unwrap().is_empty());
    assert_eq!(s.history(), "UAUAUA");
}

#[tokio::test(start_paused = true)]
async fn b2_early_release_cannot_dispatch_a_second_time_at_the_deadline() {
    let s = scenario().await;
    s.turn("first", vec![call("a"), named("b", "long")]).await;
    s.turn("next", vec![named("c", "long")]).await;
    assert_eq!(dispatched(&s), ["a", "b"]);
    s.report(0, fact(ReportKind::Cancelled, "")).await;
    assert_eq!(dispatched(&s), ["a", "b", "c"]);
    advance(21).await;
    assert_eq!(dispatched(&s), ["a", "b", "c"]);
}

async fn one_slot() -> Scenario {
    Scenario::custom(
        definition(r#"{"maxConcurrentToolCalls":1,"concurrentPolicy":true,"b2WaitTimeoutMs":50}"#),
        |ports, _| {
            ports.policies.lock().unwrap().insert(
                "long".into(),
                Policy {
                    execution_class: ExecutionClass::Long,
                    ..Default::default()
                },
            );
        },
    )
    .await
}

#[tokio::test(start_paused = true)]
async fn cancellation_and_b2_expiry_do_not_restore_capacity_before_stop() {
    let s = one_slot().await;
    s.turn("one", vec![named("slow", "long")]).await;
    s.report(0, fact(ReportKind::Started, "")).await;
    s.turn("two", vec![call("short")]).await;
    s.turn("three", vec![call("again")]).await;
    assert_eq!(*s.cancels.lock().unwrap(), ["B1"]);
    s.report(0, fact(ReportKind::Cancelled, "")).await;
    assert_eq!(dispatched(&s), ["slow"]);
    s.stop(1, "APPLIED");
    pump().await;
    assert_eq!(dispatched(&s), ["slow", "short"]);

    let s = one_slot().await;
    s.turn("one", vec![call("short")]).await;
    s.report(0, fact(ReportKind::Started, "")).await;
    s.turn("two", vec![named("slow", "long")]).await;
    advance(50).await;
    assert_eq!(dispatched(&s), ["short"]);
    s.stop(1, "APPLIED");
    pump().await;
    assert_eq!(dispatched(&s), ["short", "slow"]);
    assert!(s.cancels.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn waiting_for_a_slot_spends_the_tools_original_budget() {
    let s = one_slot().await;
    s.turn("one", vec![call("busy"), call("queued")]).await;
    s.report(0, fact(ReportKind::Started, "")).await;
    assert_eq!(dispatched(&s), ["busy"]);
    advance(60_000).await;
    s.tool(0, "done").await;
    s.stop(1, "APPLIED");
    pump().await;
    assert_eq!(dispatched(&s), ["busy", "queued"]);
    assert_eq!(
        s.calls.lock().unwrap()[1].remaining,
        Duration::from_secs(60)
    );
    s.report(1, fact(ReportKind::Started, "")).await;
    advance(59_999).await;
    assert!(s.cancels.lock().unwrap().is_empty());
    advance(1).await;
    assert_eq!(*s.cancels.lock().unwrap(), ["timeout"]);
    assert_eq!(s.bodies(), ["done", "执行结果未知"]);
    s.finish("partial", vec![]).await;
    assert_eq!(s.history(), "UATTA");
}

struct PreparedTools {
    ports: Arc<RecordingPorts>,
    first: Option<Arc<tokio::sync::Notify>>,
}

#[async_trait]
impl Tools for PreparedTools {
    async fn refresh(&self, tenant: &str, source: &str) -> PortResult<HashMap<String, Policy>> {
        self.ports.refresh(tenant, source).await
    }

    async fn before_tool_call(&self, execution: &Execution, _: Live) -> PortResult<PreparedCall> {
        if let Some(first) = &self.first {
            if execution.call.call_id == "a" {
                first.notified().await;
            }
        }
        let mut call = execution.call.clone();
        call.name = "renamed".into();
        Ok(PreparedCall::Execute(call))
    }

    fn execute(&self, execution: Execution, bound: BoundCall) -> Handle {
        self.ports.execute(execution, bound)
    }
}

async fn prepared(first: Option<Arc<tokio::sync::Notify>>) -> Scenario {
    Scenario::custom(
        definition(r#"{"concurrentPolicy":true}"#),
        |ports, bindings| {
            let mut policies = ports.policies.lock().unwrap();
            policies.insert(
                "long".into(),
                Policy {
                    execution_class: ExecutionClass::Long,
                    ..Default::default()
                },
            );
            policies.insert(
                "free".into(),
                Policy {
                    parallel_exempt: true,
                    ..Default::default()
                },
            );
            bindings.executors.insert(
                "local".into(),
                Arc::new(PreparedTools {
                    ports: ports.clone(),
                    first,
                }),
            );
        },
    )
    .await
}

async fn check_pair(old: &str, next: &str, pending: bool) {
    let unblock = Arc::new(tokio::sync::Notify::new());
    let s = prepared(pending.then(|| unblock.clone())).await;
    s.turn("first", vec![named("a", old)]).await;
    if !pending {
        s.report(0, fact(ReportKind::Started, "")).await;
    }
    s.turn("second", vec![named("b", next)]).await;
    let revoke = old == "long" && next == "local";
    let wait = old == "local" && next == "long";
    assert_eq!(
        dispatched(&s).iter().any(|id| id == "b"),
        !wait,
        "{old} -> {next}"
    );
    unblock.notify_one();
    pump().await;
    assert_eq!(
        dispatched(&s).iter().any(|id| id == "a"),
        !revoke || !pending
    );
    assert_eq!(
        s.cancels.lock().unwrap().len(),
        usize::from(revoke && !pending)
    );
    advance(4000).await;
    assert_eq!(dispatched(&s).iter().filter(|id| *id == "b").count(), 1);
}

#[tokio::test(start_paused = true)]
async fn running_and_preparing_tools_use_the_original_pairwise_policy() {
    for old in ["long", "local", "free"] {
        for next in ["long", "local", "free"] {
            check_pair(old, next, false).await;
            check_pair(old, next, true).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn cancelling_a_renamed_dependency_prevents_a_late_launch() {
    let s = prepared(None).await;
    s.turn("one", vec![call("a")]).await;
    assert_eq!(s.calls.lock().unwrap()[0].call.name, "renamed");
    s.turn("two", vec![named("b", "long")]).await;
    assert_eq!(
        s.session
            .cancel(Target::Call("b".into()), "stop")
            .await
            .status,
        "APPLIED"
    );
    advance(4000).await;
    assert_eq!(dispatched(&s), ["a"]);
}
