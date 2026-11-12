//! Worker 测试族（Java `TriggerRunWorkerTest` 8 用例 +
//! `TriggerRunWorkerActionPlanTest` 1 用例，逐条对齐）。
//!
//! Java 测试直连真 `SqliteTriggerStore`（`@TempDir` 文件库）——本文件
//! 同构直连真 store，但用 `Connection::open_in_memory()`（仓内 T11 起的
//! 惯例：worker 用例无跨连接可见性需求；`newStore` 的
//! `PRAGMA busy_timeout = 5000` 已由 store 构造器内建）。Java 测试只走
//! `runOnce` 单步（executor 从未 start），teardown 的 `worker.stop()` /
//! `executor.shutdownNow()` 不迁移；D3 循环机器（`select!` + watch）在
//! Java 无对应用例，另有两个 Rust 独有防线用例覆盖起停。
//!
//! Java `gateway.worker = worker` 的回指（取消用例的网关行为在执行中途
//! 再入 `cancelRun`）→ FakeGateway 的 behavior 闭包直接捕获测试侧
//! `Arc<TriggerRunWorker>` 的 [`Weak`]（避免 worker → gateway → worker
//! 的 Arc 环）。

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::Connection;

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::execution::{ExecutionContext, ExecutionGateway, ExecutionResult};
use crate::awareness::trigger::model::{
    ActionPlanAction, ActionStep, ResourceRef, ToolAction, TriggerAction, TriggerCondition,
    TriggerDefinition, TriggerRun, TriggerRunStatus,
};
use crate::awareness::trigger::policy::{
    Decision, OwnerContext, PermissionPolicy, TriggerObserver,
};
use crate::awareness::trigger::run::{CancelType, RetryPolicy, TriggerRunWorker};
use crate::awareness::trigger::source::{Clock, MutableClock};
use crate::awareness::trigger::store::sqlite::SqliteTriggerStore;
use crate::awareness::trigger::store::TriggerStore;

/// Java `TIMEZONE = ZoneId.of("Asia/Shanghai")`。
const TIMEZONE: Tz = Tz::Asia__Shanghai;
/// Java `INTERVAL = Duration.ofSeconds(60)`（FixedInterval 的毫秒口径）。
const INTERVAL_MS: i64 = 60_000;
/// Java `LEASE = Duration.ofSeconds(60)`。
const LEASE: chrono::Duration = chrono::Duration::seconds(60);

/// Java `TriggerRunWorkerTest.NOW`。
fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap()
}

/// Java `TriggerRunWorkerActionPlanTest.NOW`。
fn action_plan_now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 9, 8, 10, 0, 0).unwrap()
}

type Resolver = Arc<dyn Fn(&TriggerAction) -> RetryPolicy + Send + Sync>;
/// behavior 取 `Arc`（`Box<dyn Fn>` 不可 clone——execute 需先复制、释放
/// 锁后再 await）。
type GatewayBehavior =
    Arc<dyn Fn(&TriggerRun) -> Pin<Box<dyn Future<Output = ExecutionResult> + Send>> + Send + Sync>;

struct Fixture {
    clock: Arc<MutableClock>,
    store: Arc<SqliteTriggerStore>,
    gateway: Arc<FakeGateway>,
    observer: Arc<RecordingObserver>,
}

/// Java `setUp`：`MutableClock(start, UTC)` + store（同钟）+ FakeGateway +
/// RecordingObserver；worker 按用例逐个创建（`setResolver` 会重造）。
fn fixture(start: DateTime<Utc>) -> Fixture {
    let clock = Arc::new(MutableClock::new(start));
    let conn = Connection::open_in_memory().expect("open in-memory db");
    let store = Arc::new(SqliteTriggerStore::with_clock(conn, clock.clone()).expect("open store"));
    let gateway = Arc::new(FakeGateway::new());
    let observer = Arc::new(RecordingObserver::default());
    Fixture {
        clock,
        store,
        gateway,
        observer,
    }
}

impl Fixture {
    /// Java setUp 的默认 worker（idempotent 5s / 2 重试 / 100ms 退避）。
    fn worker(&self) -> Arc<TriggerRunWorker> {
        self.worker_with_resolver(default_idempotent_resolver())
    }

    /// Java `setResolver`（换策略重造 worker）。
    fn worker_with_resolver(&self, resolver: Resolver) -> Arc<TriggerRunWorker> {
        self.worker_with_policy(resolver, Arc::new(AllowAllPermissionPolicy))
    }

    /// permissionDenial 用例：连权限策略一起换（Java 重造 worker 时注入
    /// `DenyForTriggerPermissionPolicy`）。
    fn worker_with_policy(
        &self,
        resolver: Resolver,
        policy: Arc<dyn PermissionPolicy>,
    ) -> Arc<TriggerRunWorker> {
        Arc::new(
            TriggerRunWorker::new(
                self.store.clone(),
                self.gateway.clone(),
                resolver,
                policy,
                self.observer.clone(),
                self.clock.clone(),
                "worker-1",
                Duration::from_millis(50),
                LEASE,
                4,
            )
            .expect("worker"),
        )
    }

    /// Java `createDueRun`：FixedInterval 定义 + `claimDueOccurrences`
    /// 物化出恰好一条 ACCEPTED run。
    fn create_due_run(&self, trigger_id: &str, at: DateTime<Utc>) -> TriggerRun {
        let definition = TriggerDefinition::builder()
            .trigger_id(trigger_id)
            .owner_id("person-1")
            .device_id("car-1")
            .session_id("session-1")
            .delivery_key("person-1:car-1")
            .name(trigger_id)
            .condition(TriggerCondition::FixedInterval {
                interval_ms: INTERVAL_MS,
                timezone: TIMEZONE,
                schedule_anchor: Some(at),
                max_iterations: None,
            })
            .action(TriggerAction::Tool(ToolAction::approved(
                "echo",
                HashMap::new(),
            )))
            .enabled(true)
            .next_fire_at(Some(at))
            .created_at(Some(at))
            .updated_at(Some(at))
            .build();
        self.store
            .create_definition(&definition)
            .expect("create definition");
        let due = self
            .store
            .claim_due_occurrences(at, 4)
            .expect("claim due occurrences");
        assert_eq!(due.len(), 1, "恰好物化一条到期 occurrence");
        due.into_iter().next().expect("one due run")
    }

    fn read_run(&self, run_id: &str) -> TriggerRun {
        self.store
            .find_run(run_id)
            .expect("read run")
            .expect("run persisted")
    }
}

fn default_idempotent_resolver() -> Resolver {
    Arc::new(|_action: &TriggerAction| {
        RetryPolicy::idempotent_tool(
            chrono::Duration::seconds(5),
            2,
            chrono::Duration::milliseconds(100),
        )
    })
}

// ---------- Java TriggerRunWorkerTest（8 用例） ----------

#[tokio::test]
async fn idempotent_tool_failure_retries_twice_with_exponential_backoff() {
    // Java: idempotentToolFailureRetriesTwiceWithExponentialBackoff
    //（policy：幂等、至多 2 次重试、100ms 基础退避）。
    let f = fixture(now());
    let worker = f.worker_with_resolver(Arc::new(|_action: &TriggerAction| {
        RetryPolicy::idempotent_tool(
            chrono::Duration::seconds(5),
            2,
            chrono::Duration::milliseconds(100),
        )
    }));
    f.gateway.set_behavior(Arc::new(|_run: &TriggerRun| {
        Box::pin(async { ExecutionResult::failed("boom", chrono::Duration::zero()) })
    }));

    let first = f.create_due_run("retry-1", now());
    let run_id = first.run_id().to_owned();

    // attempt 1 失败 → 排程重试，退避 = 100ms
    let t1 = now() + chrono::Duration::milliseconds(1);
    worker.run_once(t1).await;
    let after_first = f.read_run(&run_id);
    assert_eq!(after_first.status(), TriggerRunStatus::RetryWaiting);
    assert_eq!(after_first.attempt(), 2);
    assert_eq!(
        *after_first.scheduled_at(),
        t1 + chrono::Duration::milliseconds(100)
    );

    // Rust 防线（design §4.4）：observer 事件在持久化之后发——状态变迁
    // 事件携带的是已落库的 run 快照（CLAIMED→RUNNING、RUNNING→RETRY_WAITING
    // 各一条，后者带新 attempt）。
    let changes = f.observer.status_changes();
    assert_eq!(changes.len(), 2, "首步恰好两桩状态变迁事件");
    assert_eq!(changes[0].1, TriggerRunStatus::Claimed);
    assert_eq!(changes[1].0.status(), TriggerRunStatus::RetryWaiting);
    assert_eq!(changes[1].0.attempt(), 2);
    assert!(f.observer.finished().is_empty(), "重试未终态");

    // attempt 2 失败 → 排程重试，退避 = 2 * 100ms = 200ms
    let t2 = t1 + chrono::Duration::milliseconds(101);
    f.clock.set_instant(t2);
    worker.run_once(t2).await;
    let after_second = f.read_run(&run_id);
    assert_eq!(after_second.status(), TriggerRunStatus::RetryWaiting);
    assert_eq!(after_second.attempt(), 3);
    assert_eq!(
        *after_second.scheduled_at(),
        t2 + chrono::Duration::milliseconds(200)
    );

    // attempt 3 失败 → 预算耗尽 → FAILED（终态）
    let t3 = t2 + chrono::Duration::milliseconds(201);
    f.clock.set_instant(t3);
    worker.run_once(t3).await;
    let after_third = f.read_run(&run_id);
    assert_eq!(after_third.status(), TriggerRunStatus::Failed);
    assert_eq!(after_third.attempt(), 3);

    assert_eq!(f.gateway.execute_calls().len(), 3);
    let finished = f.observer.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].status(), TriggerRunStatus::Failed);
}

#[tokio::test]
async fn non_idempotent_tool_failure_does_not_retry() {
    // Java: nonIdempotentToolFailureDoesNotRetry——design §4.5 的产品语义。
    let f = fixture(now());
    let worker = f.worker_with_resolver(Arc::new(|_action: &TriggerAction| {
        RetryPolicy::non_idempotent_tool(
            chrono::Duration::seconds(5),
            chrono::Duration::milliseconds(100),
        )
    }));
    f.gateway.set_behavior(Arc::new(|_run: &TriggerRun| {
        Box::pin(async { ExecutionResult::failed("nope", chrono::Duration::zero()) })
    }));

    let first = f.create_due_run("nonidem-1", now());
    worker
        .run_once(now() + chrono::Duration::milliseconds(1))
        .await;

    let after = f.read_run(first.run_id());
    assert_eq!(after.status(), TriggerRunStatus::Failed);
    assert_eq!(after.attempt(), 1);
    assert_eq!(f.gateway.execute_calls().len(), 1);
    assert_eq!(f.observer.finished().len(), 1);
}

#[tokio::test]
async fn timeout_becomes_timed_out_and_retries_until_budget_exhausted() {
    // Java: timeoutBecomesTimedOutAndRetriesUntilBudgetExhausted——超时
    // 区别保留（TIMED_OUT 不塌缩为 FAILED）。
    let f = fixture(now());
    let worker = f.worker_with_resolver(Arc::new(|_action: &TriggerAction| {
        RetryPolicy::idempotent_tool(
            chrono::Duration::seconds(5),
            1,
            chrono::Duration::milliseconds(100),
        )
    }));
    f.gateway.set_behavior(Arc::new(|_run: &TriggerRun| {
        Box::pin(async { ExecutionResult::timed_out("slow", chrono::Duration::zero()) })
    }));

    let first = f.create_due_run("timeout-1", now());
    let run_id = first.run_id().to_owned();

    // attempt 1 超时 → 重试（预算 1 允许）
    let t1 = now() + chrono::Duration::milliseconds(1);
    worker.run_once(t1).await;
    let after_first = f.read_run(&run_id);
    assert_eq!(after_first.status(), TriggerRunStatus::RetryWaiting);
    assert_eq!(after_first.attempt(), 2);

    // attempt 2 超时 → 预算耗尽 → TIMED_OUT（终态）
    let t2 = t1 + chrono::Duration::milliseconds(101);
    f.clock.set_instant(t2);
    worker.run_once(t2).await;
    let after_second = f.read_run(&run_id);
    assert_eq!(after_second.status(), TriggerRunStatus::TimedOut);
    assert_eq!(after_second.attempt(), 2);

    assert_eq!(f.gateway.execute_calls().len(), 2);
    let finished = f.observer.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].status(), TriggerRunStatus::TimedOut);
}

#[tokio::test]
async fn accepted_run_cancel_is_deterministic() {
    // Java: acceptedRunCancelIsDeterministic
    let f = fixture(now());
    let worker = f.worker();
    let accepted = f.create_due_run("cancel-accepted", now());

    let outcome = worker.cancel_run(accepted.run_id()).await.expect("cancel");

    assert_eq!(outcome.cancel_type(), CancelType::DeterministicCanceled);
    assert_eq!(
        outcome.run().expect("canceled run").status(),
        TriggerRunStatus::Canceled
    );
    assert!(f.gateway.cancel_calls().is_empty());
    assert!(f.gateway.execute_calls().is_empty());
    let finished = f.observer.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].status(), TriggerRunStatus::Canceled);
}

#[tokio::test]
async fn running_cancel_is_best_effort_and_may_finish_canceled() {
    // Java: runningCancelIsBestEffortAndMayFinishCanceled——非幂等策略让
    // 取消确认的结果为终态。网关行为模拟取消信号在执行中途到达：execute
    // 内再入 cancelRun（同任务重入），必须观察到 run 为在飞且只发尽力
    // 信号，随后网关报告 CANCELED。
    let f = fixture(now());
    let worker = f.worker_with_resolver(Arc::new(|_action: &TriggerAction| {
        RetryPolicy::non_idempotent_tool(
            chrono::Duration::seconds(5),
            chrono::Duration::milliseconds(100),
        )
    }));
    let accepted = f.create_due_run("cancel-running", now());
    let run_id = accepted.run_id().to_owned();

    let weak = Arc::downgrade(&worker);
    f.gateway.set_behavior(Arc::new(move |run: &TriggerRun| {
        let run_id = run.run_id().to_owned();
        let worker = weak.clone();
        Box::pin(async move {
            let worker = worker.upgrade().expect("worker alive");
            let outcome = worker.cancel_run(&run_id).await.expect("reentrant cancel");
            // running cancel must be best-effort, not a forced stop
            assert_eq!(
                outcome.cancel_type(),
                CancelType::BestEffortSignalSent,
                "running cancel must be best-effort, not a forced stop"
            );
            ExecutionResult::canceled(chrono::Duration::zero())
        })
    }));

    worker
        .run_once(now() + chrono::Duration::milliseconds(1))
        .await;

    let after = f.read_run(&run_id);
    assert_eq!(after.status(), TriggerRunStatus::Canceled);
    assert_eq!(f.gateway.cancel_calls(), vec![run_id.clone()]);
    assert_eq!(f.gateway.execute_calls().len(), 1);
    assert_eq!(f.observer.finished().len(), 1);
}

#[tokio::test]
async fn running_cancel_may_succeed_after_signal() {
    // Java: runningCancelMaySucceedAfterSignal——动作在取消生效前完成。
    let f = fixture(now());
    let worker = f.worker_with_resolver(Arc::new(|_action: &TriggerAction| {
        RetryPolicy::non_idempotent_tool(
            chrono::Duration::seconds(5),
            chrono::Duration::milliseconds(100),
        )
    }));
    let accepted = f.create_due_run("cancel-succeed", now());
    let run_id = accepted.run_id().to_owned();

    let weak = Arc::downgrade(&worker);
    f.gateway.set_behavior(Arc::new(move |run: &TriggerRun| {
        let run_id = run.run_id().to_owned();
        let worker = weak.clone();
        Box::pin(async move {
            let worker = worker.upgrade().expect("worker alive");
            worker.cancel_run(&run_id).await.expect("reentrant cancel");
            ExecutionResult::succeeded("done", chrono::Duration::zero())
        })
    }));

    worker
        .run_once(now() + chrono::Duration::milliseconds(1))
        .await;

    let after = f.read_run(&run_id);
    assert_eq!(after.status(), TriggerRunStatus::Succeeded);
    assert_eq!(f.gateway.cancel_calls(), vec![run_id]);
}

#[tokio::test]
async fn recovery_at_startup_scans_and_recovers_expired_leases() {
    // Java: recoveryAtStartupScansAndRecoversExpiredLeases——前任 worker
    // 认领了 run 但在标记 RUNNING 前崩溃；租约现已过期。
    let f = fixture(now());
    let worker = f.worker();
    let accepted = f.create_due_run("recover-1", now());
    let run_id = accepted.run_id().to_owned();

    let claim_time = now() + chrono::Duration::milliseconds(1);
    f.clock.set_instant(claim_time);
    let claimed = f
        .store
        .claim_accepted_runs("worker-1", claim_time + LEASE, 4)
        .expect("claim by previous worker");
    assert_eq!(claimed.len(), 1, "前任 worker 应认领到该 run");

    // 推进到租约过期之后，让 recoverExpiredRuns 接管。
    let after_expiry = claim_time + LEASE + chrono::Duration::seconds(1);
    f.clock.set_instant(after_expiry);
    f.gateway.set_behavior(Arc::new(|_run: &TriggerRun| {
        Box::pin(async { ExecutionResult::succeeded("ok", chrono::Duration::zero()) })
    }));

    worker.run_once(after_expiry).await;

    let after = f.read_run(&run_id);
    assert_eq!(after.status(), TriggerRunStatus::Succeeded);
    assert_eq!(f.gateway.execute_calls(), vec![run_id]);
}

#[tokio::test]
async fn permission_denial_finishes_run_as_failed_without_dispatch() {
    // Java: permissionDenialFinishesRunAsFailedWithoutDispatch
    let f = fixture(now());
    let worker = f.worker_with_policy(
        default_idempotent_resolver(),
        Arc::new(DenyForTriggerPermissionPolicy {
            denied_trigger_id: "denied-1".to_owned(),
        }),
    );
    let accepted = f.create_due_run("denied-1", now());
    worker
        .run_once(now() + chrono::Duration::milliseconds(1))
        .await;

    let after = f.read_run(accepted.run_id());
    assert_eq!(after.status(), TriggerRunStatus::Failed);
    assert!(after
        .error_message()
        .expect("error message")
        .contains("denied"));
    assert!(f.gateway.execute_calls().is_empty());
}

// ---------- Java TriggerRunWorkerActionPlanTest（1 用例） ----------

#[tokio::test]
async fn action_plan_run_passes_through_check_permission_and_succeeds() {
    // Java: actionPlanRunPassesThroughCheckPermissionAndSucceeds——
    // checkPermission 对 ActionPlan 按非 Tool 动作处理（resource = None）
    // 直通策略，策略放行 + 网关成功 → SUCCEEDED。
    let start = action_plan_now();
    let f = fixture(start);
    let worker = f.worker();

    let mut first_args = HashMap::new();
    first_args.insert("text".to_owned(), serde_json::Value::String("hello".into()));
    let action = TriggerAction::ActionPlan(
        ActionPlanAction::new(vec![
            ActionStep::new("echo", first_args).expect("valid step"),
            ActionStep::new("persist", HashMap::new()).expect("valid step"),
        ])
        .expect("valid plan"),
    );
    let definition = TriggerDefinition::builder()
        .trigger_id("action-plan-1")
        .owner_id("person-1")
        .device_id("car-1")
        .session_id("session-1")
        .delivery_key("person-1:car-1")
        .name("action-plan-1")
        .condition(TriggerCondition::FixedInterval {
            interval_ms: INTERVAL_MS,
            timezone: TIMEZONE,
            schedule_anchor: Some(start),
            max_iterations: None,
        })
        .action(action)
        .enabled(true)
        .next_fire_at(Some(start))
        .created_at(Some(start))
        .updated_at(Some(start))
        .build();
    f.store
        .create_definition(&definition)
        .expect("create definition");
    let due = f
        .store
        .claim_due_occurrences(start, 4)
        .expect("claim due occurrences");
    assert_eq!(due.len(), 1);
    let accepted = due.into_iter().next().expect("one due run");
    let run_id = accepted.run_id().to_owned();

    f.gateway.set_behavior(Arc::new(|_run: &TriggerRun| {
        Box::pin(async { ExecutionResult::succeeded("plan-done", chrono::Duration::zero()) })
    }));

    worker
        .run_once(start + chrono::Duration::milliseconds(1))
        .await;

    let after = f.read_run(&run_id);
    assert_eq!(after.status(), TriggerRunStatus::Succeeded);
    assert_eq!(f.gateway.execute_calls(), vec![run_id]);
    let finished = f.observer.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].status(), TriggerRunStatus::Succeeded);
}

// ---------- Rust 独有防线（D3 循环机器与构造校验；Java 无对应用例） ----------

#[tokio::test]
async fn tokio_loop_dispatches_claimed_runs_and_stops_cleanly() {
    // start 后循环任务立即首步（Java scheduleWithFixedDelay 初始延迟 0）：
    // ACCEPTED run 被认领派发为 SUCCEEDED；stop 撞 watch 唤醒循环退出，
    // await_stop 收尾后再无新派发。单线程 runtime 上以轮询等待
    // （cooperative 调度；2s 截止防挂死）。
    let f = fixture(now());
    let worker = f.worker();
    let run = f.create_due_run("loop-1", now());
    let run_id = run.run_id().to_owned();

    worker.start();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        if f.read_run(&run_id).status() == TriggerRunStatus::Succeeded {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "首 tick 应在 2s 内完成派发"
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }

    worker.stop();
    worker.await_stop(Duration::from_secs(2)).await;
    // 循环已退出：唯一的派发来自首 tick。
    assert_eq!(f.gateway.execute_calls().len(), 1);
}

#[tokio::test]
async fn stop_without_start_is_a_safe_noop() {
    // 未 start 即 stop：无循环可唤醒，幂等（T13 同款防线）；
    // await_stop 在无循环任务时即刻返回。
    let f = fixture(now());
    let worker = f.worker();
    worker.stop();
    worker.await_stop(Duration::from_millis(100)).await;
}

#[test]
fn constructor_validates_contract() {
    // Java 构造器的 requireNonBlank(workerId) / requirePositive(pollInterval,
    // leaseDuration) / claimLimit 检查（IllegalArgumentException 消息逐字）
    // → InvalidContract。T13/T14 同款 Rust 防线——Java 上游未测这些分支。
    let f = fixture(now());
    let new_worker =
        |worker_id: &str, poll: Duration, lease: chrono::Duration, claim_limit: usize| {
            TriggerRunWorker::new(
                f.store.clone(),
                f.gateway.clone(),
                default_idempotent_resolver(),
                Arc::new(AllowAllPermissionPolicy),
                f.observer.clone(),
                f.clock.clone(),
                worker_id,
                poll,
                lease,
                claim_limit,
            )
        };

    // 合法基线
    assert!(new_worker("worker-1", Duration::from_millis(50), LEASE, 4).is_ok());
    for (expected, worker_id, poll, lease, claim_limit) in [
        (
            "workerId must be non-blank",
            "  ",
            Duration::from_millis(50),
            LEASE,
            4,
        ),
        (
            "pollInterval must be positive",
            "worker-1",
            Duration::ZERO,
            LEASE,
            4,
        ),
        (
            "leaseDuration must be positive",
            "worker-1",
            Duration::from_millis(50),
            chrono::Duration::zero(),
            4,
        ),
        (
            "claimLimit must be positive",
            "worker-1",
            Duration::from_millis(50),
            LEASE,
            0,
        ),
    ] {
        let Err(err) = new_worker(worker_id, poll, lease, claim_limit) else {
            panic!("must reject invalid contract: {expected}");
        };
        assert!(
            err.to_string().contains(expected),
            "消息应含 {expected}，实得 {err}"
        );
    }
}

// ---------- 测试替身（Java 测试类的私有 double） ----------

struct FakeGateway {
    execute_calls: Mutex<Vec<String>>,
    cancel_calls: Mutex<Vec<String>>,
    behavior: Mutex<GatewayBehavior>,
}

impl FakeGateway {
    fn new() -> Self {
        Self {
            execute_calls: Mutex::new(Vec::new()),
            cancel_calls: Mutex::new(Vec::new()),
            behavior: Mutex::new(Arc::new(|_run: &TriggerRun| {
                Box::pin(async { ExecutionResult::succeeded("ok", chrono::Duration::zero()) })
            })),
        }
    }

    /// Java `gateway.behavior = run -> …`。
    fn set_behavior(&self, behavior: GatewayBehavior) {
        *self.behavior.lock().expect("gateway behavior lock") = behavior;
    }

    fn execute_calls(&self) -> Vec<String> {
        self.execute_calls
            .lock()
            .expect("gateway execute log")
            .clone()
    }

    fn cancel_calls(&self) -> Vec<String> {
        self.cancel_calls
            .lock()
            .expect("gateway cancel log")
            .clone()
    }
}

#[async_trait]
impl ExecutionGateway for FakeGateway {
    async fn execute(
        &self,
        run: &TriggerRun,
        _context: &ExecutionContext,
    ) -> Result<ExecutionResult, AwarenessError> {
        self.execute_calls
            .lock()
            .expect("gateway execute log")
            .push(run.run_id().to_owned());
        // 先 clone behavior 再 await——锁不跨 await（与生产 in-flight 锁
        // 同纪律）。
        let behavior = self.behavior.lock().expect("gateway behavior lock").clone();
        Ok(behavior(run).await)
    }

    async fn cancel(&self, run_id: &str) -> Result<(), AwarenessError> {
        self.cancel_calls
            .lock()
            .expect("gateway cancel log")
            .push(run_id.to_owned());
        Ok(())
    }
}

#[derive(Default)]
struct RecordingObserver {
    status_changes: Mutex<Vec<(TriggerRun, TriggerRunStatus)>>,
    finished: Mutex<Vec<TriggerRun>>,
}

impl RecordingObserver {
    fn status_changes(&self) -> Vec<(TriggerRun, TriggerRunStatus)> {
        self.status_changes
            .lock()
            .expect("observer status log")
            .clone()
    }

    fn finished(&self) -> Vec<TriggerRun> {
        self.finished.lock().expect("observer finished log").clone()
    }
}

impl TriggerObserver for RecordingObserver {
    fn on_definition_created(&self, _definition: &TriggerDefinition) {}

    fn on_definition_updated(&self, _definition: &TriggerDefinition) {}

    fn on_run_created(&self, _run: &TriggerRun) {}

    fn on_run_status_changed(&self, run: &TriggerRun, previous: TriggerRunStatus) {
        self.status_changes
            .lock()
            .expect("observer status log")
            .push((run.clone(), previous));
    }

    fn on_run_finished(&self, run: &TriggerRun) {
        self.finished
            .lock()
            .expect("observer finished log")
            .push(run.clone());
    }
}

struct AllowAllPermissionPolicy;

impl PermissionPolicy for AllowAllPermissionPolicy {
    fn check(
        &self,
        _definition: Option<&TriggerDefinition>,
        _resource: Option<&ResourceRef>,
        _owner_context: &OwnerContext,
    ) -> Decision {
        Decision::allow()
    }
}

struct DenyForTriggerPermissionPolicy {
    denied_trigger_id: String,
}

impl PermissionPolicy for DenyForTriggerPermissionPolicy {
    fn check(
        &self,
        definition: Option<&TriggerDefinition>,
        _resource: Option<&ResourceRef>,
        _owner_context: &OwnerContext,
    ) -> Decision {
        if definition
            .map(|definition| definition.trigger_id() == self.denied_trigger_id)
            .unwrap_or(false)
        {
            return Decision::deny("FORBIDDEN", Some("policy denies this trigger"));
        }
        Decision::allow()
    }
}
