//! 触发执行 worker（Java `TriggerRunWorker`）——claim / dispatch / retry /
//! recover 循环。
//!
//! 一个确定性单步是 [`TriggerRunWorker::run_once`]（Java package-visible
//! `runOnce(Instant)`，D3 保留为 `pub(crate) async fn` 可测单步）：恢复
//! 过期租约与到点重试 → 认领本 worker 的 `ACCEPTED` run → 逐个标记
//! `RUNNING`、经 [`ExecutionGateway`] 派发、持久化终态/重试迁移。
//! **observer 事件在每次持久化状态变更之后发**（design §4.4：崩溃窗口内
//! 事件可能重放——顺序保证是语义，照搬 Java）。
//!
//! 重试仅在解析出的 [`RetryPolicy`] 允许时排程，指数退避
//! `backoffBase * 2^(attempt-1)`；非幂等动作不重试（design §4.5）。耗尽
//! 重试预算的超时持久化为 `TIMED_OUT` 而非塌缩 `FAILED`。
//!
//! D3 口径：Java 的 `ScheduledExecutorService` 构造参数消亡——`start()`
//! 在调用方的 tokio runtime context 内 `tokio::spawn` 循环任务
//! （fixed-delay：单步完成后睡 `poll_interval`，首步立即）；`stop()` 停
//! intake 在先、撞 watch 唤醒循环令其自退，**在飞的同步派发自然跑完**
//! （终态由该次执行报告，绝不强停）。Java `scheduledTick` 的外层 catch
//! `RuntimeException` 无对应分支——`run_once` 内部已把各步失败收敛为
//! 告警（recover / claim / per-run 三处 `log::warn`），Rust 的观察者端口
//! 亦无可抛异常。
//!
//! Java `ConcurrentHashMap<String, CancellationHandle>` → [`Mutex`] 包装
//! 的 `HashMap`；锁从不跨 await 持有（派发前插入、派发后两参移除各自
//! 短临界区）。`[OJW][TRIGGER-RUN]` 结构化 log 的字段语义
//! （null/空 → `-`、ID 列表封顶、内容截断）以局部 helper 复刻
//! （`OjwLogSupport` 本体按 design §6 不移植）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::execution::{
    CancellationHandle, ExecutionContext, ExecutionGateway, ExecutionResult, ExecutionStatus,
    FlagCancellationHandle,
};
use crate::awareness::trigger::model::{TriggerAction, TriggerRun, TriggerRunStatus};
use crate::awareness::trigger::policy::{OwnerContext, PermissionPolicy, TriggerObserver};
use crate::awareness::trigger::run::RetryPolicy;
use crate::awareness::trigger::source::Clock;
use crate::awareness::trigger::store::TriggerStore;

/// 取消结果（Java `TriggerRunWorker.CancelOutcome` record）。
#[derive(Clone, Debug, PartialEq)]
pub struct CancelOutcome {
    cancel_type: CancelType,
    /// Java 可空 `TriggerRun`（未找到 / BEST_EFFORT 快照缺失时为 null）。
    run: Option<TriggerRun>,
}

impl CancelOutcome {
    /// Java canonical 构造器（record 全参形态）。
    pub fn new(cancel_type: CancelType, run: Option<TriggerRun>) -> Self {
        Self { cancel_type, run }
    }

    pub fn cancel_type(&self) -> CancelType {
        self.cancel_type
    }

    pub fn run(&self) -> Option<&TriggerRun> {
        self.run.as_ref()
    }
}

/// 取消结果类型（Java `CancelOutcome.Type` enum）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CancelType {
    /// 确定性取消（`ACCEPTED` / `RETRY_WAITING` → `CANCELED`）。
    DeterministicCanceled,
    /// 在飞 run 的尽力信号（终态由该次执行报告，绝不强停）。
    BestEffortSignalSent,
    /// 不可取消（终态 / 未找到 / store 错误）。
    NotCancelable,
}

/// 触发执行 worker（Java `TriggerRunWorker`，final class）。
///
/// 句柄克隆语义与 [`ScheduledTimeSource`](crate::awareness::trigger::source::ScheduledTimeSource)
/// 同构：本体状态集中在 [`WorkerInner`]（`Arc` 共享）。
pub struct TriggerRunWorker {
    inner: Arc<WorkerInner>,
}

/// 句柄与循环任务共享的全部状态（Java 的实例字段集中；executor 字段随
/// D3 消亡）。
struct WorkerInner {
    store: Arc<dyn TriggerStore>,
    gateway: Arc<dyn ExecutionGateway>,
    retry_policy_resolver: Arc<dyn Fn(&TriggerAction) -> RetryPolicy + Send + Sync>,
    permission_policy: Arc<dyn PermissionPolicy>,
    observer: Arc<dyn TriggerObserver>,
    clock: Arc<dyn Clock>,
    worker_id: String,
    /// 仅 tokio sleep 用（D9：逻辑时刻走注入 clock；T13 的 poll_interval
    /// 同款 std Duration）。
    poll_interval: Duration,
    /// `now + leaseDuration` 的租约算术（chrono）。
    lease_duration: chrono::Duration,
    claim_limit: usize,
    /// Java `ConcurrentHashMap<String, CancellationHandle> inFlight`——
    /// 锁从不跨 await 持有。
    in_flight: Mutex<HashMap<String, Arc<dyn CancellationHandle>>>,
    /// Java `volatile boolean running`。
    running: AtomicBool,
    /// Java `volatile boolean stopped`（`run_once` 的认领闸：恢复步照跑、
    /// 认领步让行）。
    stopped: AtomicBool,
    /// `stop` 的唤醒通道（Java `future.cancel(false)` 的 tokio 对应物——
    /// 撞代数计数器令循环自退；T13 同构）。
    wake_tx: watch::Sender<u64>,
    /// 主接收端（每次 `start` clone 进循环任务）。
    wake_rx: watch::Receiver<u64>,
    /// 循环任务句柄（`await_stop` 消费；stop 保留不清空——T13 同构差异，
    /// 保留才能让 stop → await_stop 真等到循环退出）。
    loop_task: Mutex<Option<JoinHandle<()>>>,
}

impl WorkerInner {
    /// 撞代数计数器唤醒循环（`notifyAll` 的对应物；T13 同构）。
    fn wake(&self) {
        self.wake_tx.send_modify(|generation| *generation += 1);
    }
}

impl TriggerRunWorker {
    /// Java 十一参构造器的 D3 形态：executor 参数消亡（循环由 tokio 任务
    /// 承载，`start` 须在 runtime context 内调用），其余参数与校验原样
    /// 平移——`requireNonNull` 由类型系统承担；
    /// `workerId` 非 blank、`pollInterval` / `leaseDuration` 正、
    /// `claimLimit` 正 → [`AwarenessError::InvalidContract`]（Java
    /// `IllegalArgumentException` 同消息；std Duration 无负值只检零）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        store: Arc<dyn TriggerStore>,
        gateway: Arc<dyn ExecutionGateway>,
        retry_policy_resolver: Arc<dyn Fn(&TriggerAction) -> RetryPolicy + Send + Sync>,
        permission_policy: Arc<dyn PermissionPolicy>,
        observer: Arc<dyn TriggerObserver>,
        clock: Arc<dyn Clock>,
        worker_id: &str,
        poll_interval: Duration,
        lease_duration: chrono::Duration,
        claim_limit: usize,
    ) -> Result<Self, AwarenessError> {
        if worker_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "workerId must be non-blank".into(),
            ));
        }
        if poll_interval.is_zero() {
            return Err(AwarenessError::InvalidContract(
                "pollInterval must be positive".into(),
            ));
        }
        if lease_duration <= chrono::Duration::zero() {
            return Err(AwarenessError::InvalidContract(
                "leaseDuration must be positive".into(),
            ));
        }
        if claim_limit == 0 {
            return Err(AwarenessError::InvalidContract(
                "claimLimit must be positive".into(),
            ));
        }
        let (wake_tx, wake_rx) = watch::channel(0u64);
        Ok(Self {
            inner: Arc::new(WorkerInner {
                store,
                gateway,
                retry_policy_resolver,
                permission_policy,
                observer,
                clock,
                worker_id: worker_id.to_owned(),
                poll_interval,
                lease_duration,
                claim_limit,
                in_flight: Mutex::new(HashMap::new()),
                running: AtomicBool::new(false),
                stopped: AtomicBool::new(false),
                wake_tx,
                wake_rx,
                loop_task: Mutex::new(None),
            }),
        })
    }

    /// 启动循环（Java `start()`：幂等——已运行则 no-op）。**须在 tokio
    /// runtime context 内调用**（D3：`tokio::spawn` 挂到调用方的 runtime，
    /// 仓内不自持 runtime；外部调用即 panic 是调用方 bug）。Java 无失败
    /// 路径（worker 的 start 不做初始 store 读），保持 infallible。
    pub fn start(&self) {
        // loop_task 锁把并发 start 串行化（T13 同构）。
        let mut task = self.inner.loop_task.lock().expect("worker loop lock");
        if self.inner.running.load(Ordering::Acquire) {
            return;
        }
        // Java 顺序：先置 running / 清 stopped，再提交循环任务
        // （scheduleWithFixedDelay 初始延迟 0——首步立即执行）。
        self.inner.running.store(true, Ordering::Release);
        self.inner.stopped.store(false, Ordering::Release);
        let inner = Arc::clone(&self.inner);
        *task = Some(tokio::spawn(async move { run_loop(inner).await }));
        log::info!(
            "[OJW][TRIGGER-RUN] op=start workerId={}, pollMs={}, leaseMs={}, claimLimit={}",
            self.inner.worker_id,
            self.inner.poll_interval.as_millis(),
            self.inner.lease_duration.num_milliseconds(),
            self.inner.claim_limit
        );
    }

    /// 停止 intake（不再认领）并取消循环任务（Java `stop()`）。**在飞的
    /// 同步派发自然跑完**——stop 不打断当前 `run_once`（Java 注释原语义）。
    /// 注入的 executor 在 Java 不归 worker 关闭（宿主所有）；Rust 侧循环
    /// 任务由唤醒 + running 检查自退，worker 无自有资源可关。
    pub fn stop(&self) {
        self.inner.running.store(false, Ordering::Release);
        self.inner.stopped.store(true, Ordering::Release);
        // Java future.cancel(false) 对已运行任务是 no-op；tokio 任务无法
        // 外部 cancel——撞 watch 唤醒，循环在下一轮顶部自退（T13 同构差异）。
        self.inner.wake();
        log::info!(
            "[OJW][TRIGGER-RUN] op=stop workerId={}, inFlight={}",
            self.inner.worker_id,
            self.inner
                .in_flight
                .lock()
                .expect("worker in-flight lock")
                .len()
        );
    }

    /// 一个确定性的 claim/dispatch/recover 单步（Java package-visible
    /// `runOnce(Instant)`）。所有 now 决策来自入参（D9 确定性原则），
    /// 各步失败收敛为告警、不向上传播（Java 各 catch 的对应物）。
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "worker 单步是测试口径（Java package-visible runOnce），D3"
        )
    )]
    pub(crate) async fn run_once(&self, now: DateTime<Utc>) {
        run_once_on(&self.inner, now).await;
    }

    /// Java `volatile boolean running` 的观测面（T16 runtime 测试用：
    /// Java 侧以 Mockito mock worker 的 start/stop 验证承载的断言，Rust
    /// 的具体类型不可 mock，以运行旗标观察代替）。
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "测试观测面（Java 的 Mockito mock 验证对应物，T16）"
        )
    )]
    pub(crate) fn is_running(&self) -> bool {
        self.inner.running.load(Ordering::Acquire)
    }

    /// best-effort 等循环收尾（T13 `awaitStop` 的同款收尾便利；Java worker
    /// 无此方法，为 D3 循环任务与 T16 装配引入的 Rust 侧观测面）。
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "测试/T16 装配的收尾便利（D3 循环任务的退出观测面）"
        )
    )]
    pub(crate) async fn await_stop(&self, timeout: Duration) {
        let handle = self
            .inner
            .loop_task
            .lock()
            .expect("worker loop lock")
            .take();
        if let Some(handle) = handle {
            let _ = tokio::time::timeout(timeout, handle).await;
        }
    }

    /// 取消一个 run（Java `cancelRun`）。
    ///
    /// `ACCEPTED` / `RETRY_WAITING` 确定性取消（→ `CANCELED`）；`RUNNING`
    /// 收到尽力信号（协作句柄 + 网关 cancel），**终态由在飞执行报告**
    /// （`CANCELED` 或取消后 `SUCCEEDED`），绝不强停。blank `runId` →
    /// [`AwarenessError::InvalidContract`]（Java `IllegalArgumentException`）。
    pub async fn cancel_run(&self, run_id: &str) -> Result<CancelOutcome, AwarenessError> {
        cancel_run_on(&self.inner, run_id).await
    }
}

/// Java `scheduledTick` + `scheduleWithFixedDelay` 的 D3 对应物：循环任务
/// 顶部检 running（Java `scheduledTick` 的 `if (!running) return`），单步
/// 完成后睡 `poll_interval`（fixed-delay 语义：上一步**结束**到下一步
/// 开始），stop 的唤醒与 sleep 竞争。
async fn run_loop(inner: Arc<WorkerInner>) {
    let mut wake_rx = inner.wake_rx.clone();
    while inner.running.load(Ordering::Acquire) {
        let now = inner.clock.now();
        run_once_on(&inner, now).await;
        if !inner.running.load(Ordering::Acquire) {
            break;
        }
        tokio::select! {
            _ = tokio::time::sleep(inner.poll_interval) => {}
            _ = wake_rx.changed() => {}
        }
    }
}

/// Java `runOnce(Instant)` 本体（句柄方法与循环任务共用）。
async fn run_once_on(inner: &WorkerInner, now: DateTime<Utc>) {
    // 1. 恢复过期租约（CLAIMED/RUNNING）与到点重试（RETRY_WAITING）——
    //    失败仅告警，不阻断本步（Java catch RuntimeException 同位）。
    if let Err(err) = inner.store.recover_expired_runs(now) {
        log::warn!("recoverExpiredRuns failed at {now}: {err}");
    }

    // 2. stop 后不再认领（恢复步照跑——幂等且安全；Java 同位顺序）。
    if inner.stopped.load(Ordering::Acquire) {
        return;
    }

    // 3. 认领本 worker 的 ACCEPTED run——失败告警后整步放弃（Java return）。
    let lease_until = now + inner.lease_duration;
    let claimed =
        match inner
            .store
            .claim_accepted_runs(&inner.worker_id, lease_until, inner.claim_limit)
        {
            Ok(claimed) => claimed,
            Err(err) => {
                log::warn!("claimAcceptedRuns failed for {}: {err}", inner.worker_id);
                return;
            }
        };

    log::debug!(
        "[OJW][TRIGGER-RUN] op=claim workerId={}, claimed={}, runIds={}",
        inner.worker_id,
        claimed.len(),
        join_run_ids(&claimed, 8)
    );
    // 4. 逐个派发——单 run 失败不杀批（Java per-run catch）。
    for run in &claimed {
        if let Err(err) = dispatch_one(inner, run, now).await {
            log::warn!(
                "worker {} failed to dispatch run {}: {err}",
                inner.worker_id,
                run.run_id()
            );
        }
    }
}

/// Java `dispatchOne`（try/finally 的句柄摘除由两条出口显式承担）。
async fn dispatch_one(
    inner: &WorkerInner,
    claimed_run: &TriggerRun,
    now: DateTime<Utc>,
) -> Result<(), AwarenessError> {
    let run_id = claimed_run.run_id().to_owned();
    let running = inner.store.mark_running(&run_id, fencing_of(claimed_run))?;
    // observer 事件在持久化之后发（design §4.4）。
    inner
        .observer
        .on_run_status_changed(&running, TriggerRunStatus::Claimed);

    let handle = FlagCancellationHandle::create();
    inner
        .in_flight
        .lock()
        .expect("worker in-flight lock")
        .insert(run_id.clone(), Arc::clone(&handle));
    let outcome = dispatch_locked(inner, claimed_run, &running, &handle, now).await;
    // Java finally 的 `inFlight.remove(runId, handle)`（两参移除）。
    remove_in_flight_if_same(inner, &run_id, &handle);
    outcome
}

/// Java `dispatchOne` 的 try 体（权限 → 解析策略 → 组装上下文 → 派发 →
/// 持久化）。
async fn dispatch_locked(
    inner: &WorkerInner,
    claimed_run: &TriggerRun,
    running: &TriggerRun,
    handle: &Arc<dyn CancellationHandle>,
    now: DateTime<Utc>,
) -> Result<(), AwarenessError> {
    if !check_permission(inner, claimed_run)? {
        return Ok(());
    }
    let policy = (inner.retry_policy_resolver)(claimed_run.action());
    let deadline = now + policy.timeout();
    // Java occurrenceKey 的 null 回退（? runId）由非 Option 类型消除。
    let idempotency_key = claimed_run.occurrence_key().to_owned();
    // 第二次 findDefinition（Java 同构——checkPermission 各查各的，容忍
    // 定义在两查之间消失）。
    let session_id = inner
        .store
        .find_definition(claimed_run.trigger_id())?
        .map(|definition| definition.session_id().to_owned());
    let context = ExecutionContext::new(
        claimed_run.run_id(),
        claimed_run.owner_id(),
        claimed_run.device_id(),
        session_id.clone(),
        running.attempt(),
        deadline,
        &idempotency_key,
        Arc::clone(handle),
    );
    log::info!(
        "[OJW][TRIGGER-RUN] op=dispatch-start runId={}, triggerId={}, sessionId={}, attempt={}, deadline={}",
        claimed_run.run_id(),
        claimed_run.trigger_id(),
        log_str(session_id.as_deref()),
        running.attempt(),
        deadline
    );
    let result = match inner.gateway.execute(running, &context).await {
        Ok(result) => result,
        // Java catch RuntimeException → failed(e.toString(), ZERO)。
        Err(err) => ExecutionResult::failed(&err.to_string(), chrono::Duration::zero()),
    };
    persist_result(inner, running, result, &policy, now)
}

/// Java `checkPermission`（同步）：已授权动作 = `RoutedAction` 取 primary、
/// `ToolAction` 取 resource，其余 resource 为 None；拒绝 → run 直接落
/// `FAILED`（不经网关）。
fn check_permission(inner: &WorkerInner, claimed_run: &TriggerRun) -> Result<bool, AwarenessError> {
    let definition = inner.store.find_definition(claimed_run.trigger_id())?;
    let definition_ref = definition.as_ref();
    let authorized_action = match claimed_run.action() {
        TriggerAction::Routed(routed) => routed.primary_action(),
        action => action,
    };
    let resource = match authorized_action {
        TriggerAction::Tool(tool) => tool.resource(),
        _ => None,
    };
    let owner_context = OwnerContext::new(
        claimed_run.owner_id(),
        claimed_run.device_id(),
        // Java `def != null ? def.sessionId() : null`。
        definition_ref.map(|definition| definition.session_id().to_owned()),
    );
    let decision = inner
        .permission_policy
        .check(definition_ref, resource, &owner_context);
    if decision.allowed() {
        return Ok(true);
    }
    log::warn!(
        "[OJW][TRIGGER-RUN] op=permission-denied runId={}, triggerId={}, denialCode={}, owner={}, device={}, sessionId={}",
        claimed_run.run_id(),
        claimed_run.trigger_id(),
        decision.denial_code().unwrap_or_default(),
        claimed_run.owner_id(),
        claimed_run.device_id(),
        log_str(definition_ref.map(|definition| definition.session_id())),
    );
    // Java `"denied: " + denialCode + (reason != null ? " " + reason : "")`。
    let error = format!(
        "denied: {}{}",
        decision.denial_code().unwrap_or_default(),
        decision
            .reason()
            .map(|reason| format!(" {reason}"))
            .unwrap_or_default()
    );
    let failed =
        inner
            .store
            .finish_failed(claimed_run.run_id(), fencing_of(claimed_run), &error)?;
    inner
        .observer
        .on_run_status_changed(&failed, TriggerRunStatus::Running);
    inner.observer.on_run_finished(&failed);
    Ok(false)
}

/// Java `persistResult`（同步）：按结果状态落终态或排程重试；observer
/// 事件在每个持久化变更之后发。
fn persist_result(
    inner: &WorkerInner,
    running: &TriggerRun,
    result: ExecutionResult,
    policy: &RetryPolicy,
    now: DateTime<Utc>,
) -> Result<(), AwarenessError> {
    let run_id = running.run_id();
    let fencing = fencing_of(running);
    match result.status() {
        ExecutionStatus::Succeeded => {
            // Java 单调 `finishSucceeded(…, output, routePath)`（routePath 可
            // null）→ Rust 端口按 Some/None 分流（同落 NULL route 列）。
            // output 的 null 由 `unwrap_or("")` 承载（T09 锁定的 &str 形状）。
            let output = result.output().unwrap_or("");
            let done = match result.route_path() {
                Some(route) => inner
                    .store
                    .finish_succeeded_with_route(run_id, fencing, output, route)?,
                None => inner.store.finish_succeeded(run_id, fencing, output)?,
            };
            inner
                .observer
                .on_run_status_changed(&done, TriggerRunStatus::Running);
            inner.observer.on_run_finished(&done);
            log::info!(
                "[OJW][TRIGGER-RUN] op=finish runId={}, status=SUCCEEDED, route={}, elapsedMs={}, outputLen={}",
                run_id,
                log_str(result.route_path()),
                result.elapsed().num_milliseconds(),
                result.output().map(str::len).unwrap_or(0)
            );
        }
        ExecutionStatus::Failed => handle_failure(
            inner,
            running,
            result.error(),
            result.route_path(),
            policy,
            now,
            false,
        )?,
        ExecutionStatus::TimedOut => handle_failure(
            inner,
            running,
            result.error(),
            result.route_path(),
            policy,
            now,
            true,
        )?,
        ExecutionStatus::Canceled => {
            let canceled = inner.store.finish_canceled(run_id, fencing)?;
            inner
                .observer
                .on_run_status_changed(&canceled, TriggerRunStatus::Running);
            inner.observer.on_run_finished(&canceled);
            log::info!(
                "[OJW][TRIGGER-RUN] op=finish runId={}, status=CANCELED, elapsedMs={}",
                run_id,
                result.elapsed().num_milliseconds()
            );
        }
    }
    Ok(())
}

/// Java `handleFailure`（同步）：`retryOnFailure && attempt <= maxRetries`
/// → 指数退避排程重试（`backoffBase * 2^(attempt-1)`）；否则按 `timeout`
/// 区分 `TIMED_OUT` / `FAILED` 落终态。
fn handle_failure(
    inner: &WorkerInner,
    running: &TriggerRun,
    error: Option<&str>,
    route_path: Option<&str>,
    policy: &RetryPolicy,
    now: DateTime<Utc>,
    timeout: bool,
) -> Result<(), AwarenessError> {
    let run_id = running.run_id();
    let fencing = fencing_of(running);
    let attempt = running.attempt();
    if policy.retry_on_failure() && attempt <= policy.max_retries() {
        // Java `backoffBase.multipliedBy(1L << (attempt - 1))`：attempt 恒
        // ≥ 1（store 创建即 1、重试递增），上界由本判据的 maxRetries 守卫；
        // 钳制仅防不可达 attempt 下 debug 构建的移位 panic（chrono
        // Duration 的 Mul 承载是 i32，故钳 0..=30 保正）。
        let shift = (attempt - 1).clamp(0, 30) as u32;
        let backoff = policy.backoff_base() * (1i32 << shift);
        let next_attempt_at = now + backoff;
        let error_text = error.unwrap_or("");
        let retry = inner
            .store
            .schedule_retry(run_id, fencing, next_attempt_at, error_text)?;
        inner
            .observer
            .on_run_status_changed(&retry, TriggerRunStatus::Running);
        log::info!(
            "[OJW][TRIGGER-RUN] op=retry runId={}, attempt={}, maxRetries={}, backoffMs={}, nextAttemptAt={}",
            run_id,
            attempt,
            policy.max_retries(),
            backoff.num_milliseconds(),
            next_attempt_at
        );
    } else {
        let error_text = error.unwrap_or("");
        let terminal = finish_terminal(inner, run_id, fencing, error_text, route_path, timeout)?;
        inner
            .observer
            .on_run_status_changed(&terminal, TriggerRunStatus::Running);
        inner.observer.on_run_finished(&terminal);
        log::warn!(
            "[OJW][TRIGGER-RUN] op=finish runId={}, status={}, route={}, attempt={}, error={}",
            run_id,
            if timeout { "TIMED_OUT" } else { "FAILED" },
            log_str(route_path),
            attempt,
            log_truncate(error, 512)
        );
    }
    Ok(())
}

/// 终态落库的分流（Java 单调 `finishTimedOut/finishFailed(…, routePath)`
/// → Rust 端口按 Some/None 分流，route 列落 NULL 语义一致）。
fn finish_terminal(
    inner: &WorkerInner,
    run_id: &str,
    fencing: &str,
    error: &str,
    route_path: Option<&str>,
    timeout: bool,
) -> Result<TriggerRun, AwarenessError> {
    Ok(match (timeout, route_path) {
        (true, Some(route)) => inner
            .store
            .finish_timed_out_with_route(run_id, fencing, error, route)?,
        (true, None) => inner.store.finish_timed_out(run_id, fencing, error)?,
        (false, Some(route)) => inner
            .store
            .finish_failed_with_route(run_id, fencing, error, route)?,
        (false, None) => inner.store.finish_failed(run_id, fencing, error)?,
    })
}

/// Java `cancelRun` 本体。
async fn cancel_run_on(inner: &WorkerInner, run_id: &str) -> Result<CancelOutcome, AwarenessError> {
    if run_id.trim().is_empty() {
        return Err(AwarenessError::InvalidContract(
            "runId must be non-blank".into(),
        ));
    }
    // 在飞（RUNNING）：尽力信号——协作句柄 + 网关 cancel，终态由该次执行
    // 报告（findRun 失败照 Java 上抛，不吞）。
    let handle = inner
        .in_flight
        .lock()
        .expect("worker in-flight lock")
        .get(run_id)
        .cloned();
    if let Some(handle) = handle {
        handle.request_cancel();
        // Java catch RuntimeException → 告警继续（快照照取、BEST_EFFORT 照返）。
        if let Err(err) = inner.gateway.cancel(run_id).await {
            log::warn!("gateway cancel for {run_id} failed: {err}");
        }
        let snapshot = inner.store.find_run(run_id)?;
        log::info!(
            "[OJW][TRIGGER-RUN] op=cancel runId={}, outcome=BEST_EFFORT_SIGNAL_SENT, previous={}",
            run_id,
            snapshot
                .as_ref()
                .map(|run| format!("{:?}", run.status()))
                .unwrap_or_else(|| "-".to_owned())
        );
        return Ok(CancelOutcome::new(
            CancelType::BestEffortSignalSent,
            snapshot,
        ));
    }
    let before = match inner.store.find_run(run_id)? {
        Some(before) => before,
        None => {
            log::info!(
                "[OJW][TRIGGER-RUN] op=cancel runId={}, outcome=NOT_CANCELABLE, reason=not-found",
                run_id
            );
            return Ok(CancelOutcome::new(CancelType::NotCancelable, None));
        }
    };
    let previous = before.status();
    if !previous.can_cancel_deterministically() {
        log::info!(
            "[OJW][TRIGGER-RUN] op=cancel runId={}, outcome=NOT_CANCELABLE, previous={:?}",
            run_id,
            previous
        );
        return Ok(CancelOutcome::new(CancelType::NotCancelable, Some(before)));
    }
    match inner.store.cancel_accepted_or_retrying(run_id) {
        Ok(canceled) => {
            inner.observer.on_run_status_changed(&canceled, previous);
            inner.observer.on_run_finished(&canceled);
            log::info!(
                "[OJW][TRIGGER-RUN] op=cancel runId={}, outcome=DETERMINISTIC_CANCELED, previous={:?}",
                run_id,
                previous
            );
            Ok(CancelOutcome::new(
                CancelType::DeterministicCanceled,
                Some(canceled),
            ))
        }
        Err(err) => {
            // Java 只包 TriggerStoreException；Rust 的 store 错误全在
            // AwarenessError::Store 里（无可区分的运行时异常面），同吞。
            log::warn!(
                "[OJW][TRIGGER-RUN] op=cancel runId={}, outcome=NOT_CANCELABLE, reason=store-error, error={}",
                run_id,
                log_truncate(Some(&err.to_string()), 512)
            );
            Ok(CancelOutcome::new(CancelType::NotCancelable, Some(before)))
        }
    }
}

// ---------- 局部小工具 ----------

/// 认领路径的 run 恒带 fencing token（claim SQL 生成）；`None` 仅理论
/// 可达（手工构造的行）——空串映射为 store 的非空校验 `Err`（Java 同位
/// 是 SQL 不匹配的 Backend `Err`），同为被 run 级吞掉告警的失败路径。
fn fencing_of(run: &TriggerRun) -> &str {
    run.fencing_token().unwrap_or("")
}

/// Java `inFlight.remove(runId, handle)` 两参语义：仅当映射仍是本句柄才
/// 摘（租约过期被重认领会换新句柄，不得误删）。
fn remove_in_flight_if_same(
    inner: &WorkerInner,
    run_id: &str,
    handle: &Arc<dyn CancellationHandle>,
) {
    let mut guard = inner.in_flight.lock().expect("worker in-flight lock");
    if guard
        .get(run_id)
        .is_some_and(|current| Arc::ptr_eq(current, handle))
    {
        guard.remove(run_id);
    }
}

/// Java `OjwLogSupport.str` 的 null/空 → `-`（log 字段渲染；OjwLogSupport
/// 本体按 design §6 不移植，worker 的 log 形状以局部 helper 承载）。
fn log_str(value: Option<&str>) -> &str {
    match value {
        None | Some("") => "-",
        Some(text) => text,
    }
}

/// Java `OjwLogSupport.truncate(value, max)`：截断 + `...(len=N)` 后缀
/// （多字节安全截断到字符边界）。
fn log_truncate(value: Option<&str>, max: usize) -> String {
    let Some(text) = value else {
        return "-".to_owned();
    };
    if text.len() <= max {
        return text.to_owned();
    }
    let mut cut = max;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}...(len={})", &text[..cut], text.len())
}

/// Java `OjwLogSupport.joinIds(runIds, 8)`：`a|b|c,...`（超限记 `,...`；
/// 空表记 `-`）。
fn join_run_ids(runs: &[TriggerRun], max: usize) -> String {
    if runs.is_empty() {
        return "-".to_owned();
    }
    let mut out = String::new();
    for (index, run) in runs.iter().enumerate() {
        if index >= max {
            out.push_str(",...");
            break;
        }
        if index > 0 {
            out.push('|');
        }
        out.push_str(run.run_id());
    }
    out
}

#[cfg(all(test, feature = "awareness-sqlite"))]
#[path = "worker_tests.rs"]
mod worker_tests;
