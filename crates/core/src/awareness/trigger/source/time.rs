//! 时间源（Java `trigger.source` 包的 `TimeSource` / `ScheduledTimeSource` /
//! `TimeSourceContext` / `StoreBackedTimeSourceContext`，T13 批次）。
//!
//! Java 版把 wake-up 循环挂在注入的 `ScheduledExecutorService` 上；Rust 按
//! design D3 不自持 runtime——[`TimeSource::start`] 在调用方的 tokio
//! runtime context 内 `tokio::spawn` 循环任务（宿主侧自带 runtime 驱动，
//! 同 `runner` 的既有约定）。等待结构对应替换：
//!
//! - `wakeLock.wait(ms)` + `notifyAll` → `tokio::select!` 对
//!   `tokio::time::sleep` 与 [`tokio::sync::watch`] 的竞争等待；
//! - `volatile definitionChanged` 旗标随之消解——Java 里该旗标触发的
//!   `continue` 与落到循环尾等价，任何唤醒（超时或 notify）都回到循环
//!   顶重估；
//! - executor 构造参数（及它的非空校验）不复存在。
//!
//! 确定性口径不变（design 事实 5 / D9）：所有 now 决策来自注入的
//! [`Clock`]，tokio 时间只承载 sleep；[`ScheduledTimeSource::tick`] 是
//! 可测单步（Java package-visible `tick(Instant)` 的对应物，D3 对
//! worker `run_once` 的同款保留），逻辑测试不依赖循环与墙钟。
//!
//! [`Clock`]: super::Clock

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::model::TriggerRun;
use crate::awareness::trigger::store::TriggerStore;

use super::Clock;

/// 时间源端口（Java `TimeSource` interface）。
///
/// `start` 在 Java 可因 `refreshNextFireAt` 的 store 读失败而抛出
/// （T16 `TriggerRuntime` 的 start 失败降级用例即此路径），故映射为
/// `Result`；`notifyDefinitionChanged` 是宿主在 CRUD 成功后调用的
/// void 方法，保持 infallible——刷新失败降级为告警、唤醒照发（循环醒来
/// 后的 tick 会重查自愈）。
pub trait TimeSource: Send + Sync {
    /// 启动 wake-up 循环。**须在 tokio runtime context 内调用**（D3：
    /// `tokio::spawn` 挂到调用方的 runtime，仓内不自持 runtime）。
    /// 重复 start 是幂等 no-op（Java `if (running) return`）。
    fn start(&self) -> Result<(), AwarenessError>;

    /// 停止循环（幂等；唤醒在睡的循环，令其在下一轮退出）。
    fn stop(&self);

    /// 定义被创建/更新/启停/删除后通知：打断当前 sleep、重查
    /// `nextFireAt`，让变更即时生效而不是等上一个 sleep 睡完
    /// （Java javadoc：实现须 cheap 且 non-blocking）。
    fn notify_definition_changed(&self);
}

/// 时间源取用的窄视图（Java `TimeSourceContext` interface）。
///
/// 源从不扫全量定义：唤醒目标问
/// [`next_fire_at`](TimeSourceContext::next_fire_at)，物化委托
/// [`materialize_due`](TimeSourceContext::materialize_due)——与 store
/// 解耦，框架默认适配是 [`StoreBackedTimeSourceContext`]。
pub trait TimeSourceContext: Send + Sync {
    /// enabled 定义的最早 `nextFireAt`；无可调度者 → `None`
    /// （Java `Instant` 或 null）。
    fn next_fire_at(&self) -> Result<Option<DateTime<Utc>>, AwarenessError>;

    /// 把 `now` 及之前的到期 occurrence 物化为 ACCEPTED run 并推进各定义
    /// 的 `nextFireAt`；返回本次新建的 run。
    fn materialize_due(
        &self,
        now: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError>;
}

/// 框架默认的时间源上下文（Java `StoreBackedTimeSourceContext`）：把两个
/// 窄调用原样转发给 [`TriggerStore`] 的薄适配——调度决策在源、持久化决策
/// 在 store，此类只路由；claim limit 由源（调用方）控制。
pub struct StoreBackedTimeSourceContext {
    store: Arc<dyn TriggerStore>,
}

impl StoreBackedTimeSourceContext {
    /// Java `requireNonNull(store, "store")` → Rust 类型系统免除。
    pub fn new(store: Arc<dyn TriggerStore>) -> Self {
        Self { store }
    }
}

impl TimeSourceContext for StoreBackedTimeSourceContext {
    fn next_fire_at(&self) -> Result<Option<DateTime<Utc>>, AwarenessError> {
        self.store.earliest_next_fire_at()
    }

    fn materialize_due(
        &self,
        now: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        // Java `Math.max(1, limit)`：防御 limit<=0 的调用方（SQL LIMIT
        // 的非正值语义无定义）。
        self.store.claim_due_occurrences(now, limit.max(1))
    }
}

/// 在固定调度轴上物化 Once / FixedInterval occurrence 的时间源（Java
/// `ScheduledTimeSource`，final class）。
///
/// 循环睡到 `nextFireAt`（无可调度者睡满 `poll_interval`），物化到期项，
/// 再重查 `nextFireAt`（store 在物化事务内原子推进）。瞬态 store 失败
/// **不会**杀死调度循环：`materializeDue` 的失败在 tick 内吞掉、
/// `nextFireAt` 读失败由循环兜——log 后继续，下一轮自愈。
pub struct ScheduledTimeSource {
    inner: Arc<SourceInner>,
}

/// 源句柄与循环任务共享的全部状态（Java 的实例字段集中）。
struct SourceInner {
    context: Arc<dyn TimeSourceContext>,
    clock: Arc<dyn Clock>,
    poll_interval: std::time::Duration,
    claim_limit: usize,
    /// Java `volatile boolean running`。
    running: AtomicBool,
    /// Java `AtomicReference<Instant> lastNextFireAt`（测试断言源在物化
    /// 与 notify 后重查的观测面）。
    last_next_fire_at: Mutex<Option<DateTime<Utc>>>,
    /// 唤醒通道：`stop` / `notify_definition_changed` 撞代数计数器
    /// （Java `wakeLock.notifyAll` 的对应物；`volatile
    /// definitionChanged` 旗标不再需要——唤醒即回到循环顶）。
    wake_tx: watch::Sender<u64>,
    /// 主接收端（每次 `start` clone 进循环任务）。
    wake_rx: watch::Receiver<u64>,
    /// 循环任务句柄（`await_stop` 消费）。
    loop_task: Mutex<Option<JoinHandle<()>>>,
}

impl SourceInner {
    /// 撞代数计数器唤醒循环（`notifyAll` 的对应物）。`send_modify`
    /// 无失败分支——即使无接收端也只是值被更新。
    fn wake(&self) {
        self.wake_tx.send_modify(|generation| *generation += 1);
    }

    fn current_next_fire_at(&self) -> Option<DateTime<Utc>> {
        *self.last_next_fire_at.lock().expect("time source lock")
    }
}

impl ScheduledTimeSource {
    /// Java 五参构造器的 D3 形态：executor 参数消亡（循环由 tokio 任务
    /// 承载，`start` 须在 runtime context 内调用），其余参数与校验原样
    /// 平移——`pollInterval` 非正、`claimLimit` 非正 →
    /// [`AwarenessError::InvalidContract`]（Java
    /// `IllegalArgumentException` 同消息；`std::time::Duration` 无负值，
    /// 只检零）。
    pub fn new(
        context: Arc<dyn TimeSourceContext>,
        clock: Arc<dyn Clock>,
        poll_interval: std::time::Duration,
        claim_limit: usize,
    ) -> Result<Self, AwarenessError> {
        if poll_interval.is_zero() {
            return Err(AwarenessError::InvalidContract(
                "pollInterval must be positive".into(),
            ));
        }
        if claim_limit == 0 {
            return Err(AwarenessError::InvalidContract(
                "claimLimit must be positive".into(),
            ));
        }
        let (wake_tx, wake_rx) = watch::channel(0u64);
        Ok(Self {
            inner: Arc::new(SourceInner {
                context,
                clock,
                poll_interval,
                claim_limit,
                running: AtomicBool::new(false),
                last_next_fire_at: Mutex::new(None),
                wake_tx,
                wake_rx,
                loop_task: Mutex::new(None),
            }),
        })
    }

    /// 一个确定性的调度单步（Java package-visible `tick(Instant)`）：
    /// 物化 `now` 及之前的到期项并重查 `nextFireAt`（下一唤醒目标反映
    /// store 的原子推进）。`materializeDue` 的失败吞掉告警；
    /// `nextFireAt` 读失败向上传播（Java 由循环的 catch 兜住）。
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "时间源单步是测试口径（Java package-visible tick），D3"
        )
    )]
    pub(crate) fn tick(&self, now: DateTime<Utc>) -> Result<(), AwarenessError> {
        tick_on(&self.inner, now)
    }

    /// Java package-visible `lastNextFireAt()`——最近一次观测到的
    /// `nextFireAt`（每次物化与每次 notify 后重查）。
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "测试观测面（Java package-visible lastNextFireAt），D3"
        )
    )]
    pub(crate) fn last_next_fire_at(&self) -> Option<DateTime<Utc>> {
        self.inner.current_next_fire_at()
    }

    /// Java `awaitStop(timeoutMillis)`——best-effort 等循环收尾。
    ///
    /// 差异：Java 的 `stop()` 会把 `loopFuture` 置 null，awaitStop 在
    /// stop 之后便是空转；Rust 保留句柄，让「stop → await_stop」真能
    /// 等到循环退出。超时即放弃（Java 吞 `TimeoutException`），句柄随
    /// take 离手而 detach，循环靠 running 检查自退。
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "测试/集成的收尾便利（Java package-visible awaitStop）"
        )
    )]
    pub(crate) async fn await_stop(&self, timeout: std::time::Duration) {
        let handle = self
            .inner
            .loop_task
            .lock()
            .expect("time source lock")
            .take();
        if let Some(handle) = handle {
            let _ = tokio::time::timeout(timeout, handle).await;
        }
    }
}

impl TimeSource for ScheduledTimeSource {
    fn start(&self) -> Result<(), AwarenessError> {
        // loop_task 锁把并发 start 串行化（Java 靠 running 检查 +
        // executor 提交的天然时序）。
        let mut task = self.inner.loop_task.lock().expect("time source lock");
        if self.inner.running.load(Ordering::Acquire) {
            return Ok(());
        }
        // Java 先置 running 再 refresh，refresh 抛出即留下「已置位、无
        // 循环」的空壳；Rust 把置位挪到 refresh 成功之后——失败时无半
        // 启动状态（无测试覆盖的错误路径怪癖，不照搬）。
        refresh_next_fire_at(&self.inner)?;
        self.inner.running.store(true, Ordering::Release);
        let inner = Arc::clone(&self.inner);
        *task = Some(tokio::spawn(async move { run_loop(inner).await }));
        Ok(())
    }

    fn stop(&self) {
        self.inner.running.store(false, Ordering::Release);
        // Java 另有 future.cancel(false)——对已运行任务是 no-op；Rust 靠
        // 唤醒 + 循环顶的 running 检查退出（差异见 await_stop 文档）。
        self.inner.wake();
    }

    fn notify_definition_changed(&self) {
        // Java 的 refreshNextFireAt 异常会抛给调用方；对应 Java interface
        // 的 void 契约，此处降级为告警——唤醒照发，循环醒来后的 tick 会
        // 重查自愈。
        if let Err(err) = refresh_next_fire_at(&self.inner) {
            log::warn!("time source failed to refresh nextFireAt: {err}");
        }
        self.inner.wake();
    }
}

/// Java `loop()`——wake-up 循环本体（D3：tokio 任务承载，由 `start` 在
/// runtime context 内派生）。
///
/// 30s 心跳 log 照 Java；`InterruptedException` 分支不可表达（tokio 任务
/// 无中断概念，停止走唤醒 + running 检查）。
async fn run_loop(inner: Arc<SourceInner>) {
    let mut wake_rx = inner.wake_rx.clone();
    let mut last_heartbeat_ms: i64 = 0;
    while inner.running.load(Ordering::Acquire) {
        let now = inner.clock.now();
        if let Err(err) = tick_on(&inner, now) {
            // tick 内已吞 materializeDue 失败；这里兜 nextFireAt 读失败
            // ——瞬态 store 故障不得杀死调度循环。
            log::warn!("time source tick failed at {now}: {err}");
        }
        let now_ms = now.timestamp_millis();
        if now_ms - last_heartbeat_ms >= 30_000 {
            last_heartbeat_ms = now_ms;
            log::info!(
                "time source loop alive; nextFireAt={:?} running={}",
                inner.current_next_fire_at(),
                inner.running.load(Ordering::Acquire)
            );
        }
        let sleep = compute_sleep(now, inner.current_next_fire_at(), inner.poll_interval);
        // Java 在持 wakeLock 重检 running 后才 wait——对应物：select 前
        // 重检。
        if !inner.running.load(Ordering::Acquire) {
            break;
        }
        let wait = wait_duration(sleep, inner.poll_interval);
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = wake_rx.changed() => {}
        }
    }
}

/// Java `tick(Instant)` 本体（源句柄与循环任务共用）。
fn tick_on(inner: &SourceInner, now: DateTime<Utc>) -> Result<(), AwarenessError> {
    let next = inner.context.next_fire_at()?;
    if next.is_none_or(|at| at > now) {
        *inner.last_next_fire_at.lock().expect("time source lock") = next;
        return Ok(());
    }
    match inner.context.materialize_due(now, inner.claim_limit) {
        Ok(created) => {
            if !created.is_empty() {
                log::debug!(
                    "materialized {} due occurrence(s) at {}",
                    created.len(),
                    now
                );
            }
        }
        Err(err) => {
            log::warn!("materializeDue failed at {now}: {err}");
        }
    }
    let refreshed = inner.context.next_fire_at()?;
    *inner.last_next_fire_at.lock().expect("time source lock") = refreshed;
    Ok(())
}

/// Java `computeSleep(now, next)`：无目标 → pollInterval；已到期 → 零
/// （wait 侧再抬起 ≥1ms）；未来 → 到目标的距离。
fn compute_sleep(
    now: DateTime<Utc>,
    next: Option<DateTime<Utc>>,
    poll_interval: std::time::Duration,
) -> std::time::Duration {
    match next {
        None => poll_interval,
        Some(next) => {
            let delay = next - now;
            if delay <= chrono::Duration::zero() {
                std::time::Duration::ZERO
            } else {
                // 正向 duration 恒可转 std；溢出仅在天文数字时发生，兜零。
                delay.to_std().unwrap_or(std::time::Duration::ZERO)
            }
        }
    }
}

/// Java `loop()` 的 wait 时长守卫：`wait(0)` 是无限等待，且 `Duration
/// .toMillis()` 截断可产生 0——任何等待至少 1ms，循环不会在将到期的
/// occurrence 前一步卡死。tokio 的 sleep(0) 本是立即返回，守卫按 Java
/// 原样保留（顺带对 select 的就绪竞争节流）。
fn wait_duration(
    sleep: std::time::Duration,
    poll_interval: std::time::Duration,
) -> std::time::Duration {
    if sleep.is_zero() {
        return std::time::Duration::from_millis(1);
    }
    let capped = sleep.min(poll_interval);
    if capped < std::time::Duration::from_millis(1) {
        std::time::Duration::from_millis(1)
    } else {
        capped
    }
}

/// Java `refreshNextFireAt()`（`start` / `notifyDefinitionChanged` 用）。
fn refresh_next_fire_at(inner: &SourceInner) -> Result<(), AwarenessError> {
    let next = inner.context.next_fire_at()?;
    *inner.last_next_fire_at.lock().expect("time source lock") = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::trigger::source::SystemClock;
    use crate::awareness::trigger::store::testing::StubTriggerStore;
    use chrono::TimeZone;

    fn stub_context() -> Arc<dyn TimeSourceContext> {
        Arc::new(StoreBackedTimeSourceContext::new(Arc::new(
            StubTriggerStore,
        )))
    }

    fn instant() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap()
    }

    #[test]
    fn zero_poll_interval_is_rejected() {
        // Java requirePositive(pollInterval, "pollInterval") 同消息。
        let err = ScheduledTimeSource::new(
            stub_context(),
            Arc::new(SystemClock),
            std::time::Duration::ZERO,
            16,
        )
        .map(|_| ())
        .expect_err("must reject");
        assert!(err.to_string().contains("pollInterval must be positive"));
    }

    #[test]
    fn zero_claim_limit_is_rejected() {
        // Java `if (claimLimit <= 0) throw new IllegalArgumentException(
        // "claimLimit must be positive")`。
        let err = ScheduledTimeSource::new(
            stub_context(),
            Arc::new(SystemClock),
            std::time::Duration::from_secs(1),
            0,
        )
        .map(|_| ())
        .expect_err("must reject");
        assert!(err.to_string().contains("claimLimit must be positive"));
    }

    #[test]
    fn stop_and_notify_are_safe_without_start() {
        // 未 start 即 stop / notify：无循环可唤醒，操作幂等（Java 同构）。
        // 顺带证明 trait 可作 object（T16 以 Arc<dyn TimeSource> 持有）。
        let source: Arc<dyn TimeSource> = Arc::new(
            ScheduledTimeSource::new(
                stub_context(),
                Arc::new(SystemClock),
                std::time::Duration::from_secs(1),
                16,
            )
            .expect("valid source"),
        );
        source.notify_definition_changed();
        source.stop();
    }

    #[test]
    fn compute_sleep_matches_java_semantics() {
        let poll = std::time::Duration::from_secs(1);
        let now = instant();
        // 无目标 → 睡满 pollInterval
        assert_eq!(compute_sleep(now, None, poll), poll);
        // 已过期 / 恰好到点 → 零（wait 侧抬起 ≥1ms）
        assert_eq!(
            compute_sleep(now, Some(now - chrono::Duration::seconds(1)), poll),
            std::time::Duration::ZERO
        );
        assert_eq!(
            compute_sleep(now, Some(now), poll),
            std::time::Duration::ZERO
        );
        // 未来 → 到目标的距离
        assert_eq!(
            compute_sleep(now, Some(now + chrono::Duration::seconds(3)), poll),
            std::time::Duration::from_secs(3)
        );
    }

    #[test]
    fn wait_duration_is_at_least_one_millisecond() {
        let poll = std::time::Duration::from_secs(1);
        // 零 / 亚毫秒 → 1ms（Java wait(0) 无限等待的防卡死守卫）
        assert_eq!(
            wait_duration(std::time::Duration::ZERO, poll),
            std::time::Duration::from_millis(1)
        );
        assert_eq!(
            wait_duration(std::time::Duration::from_nanos(500), poll),
            std::time::Duration::from_millis(1)
        );
        // 超过 pollInterval → 封顶
        assert_eq!(
            wait_duration(std::time::Duration::from_secs(10), poll),
            poll
        );
        // 之间 → 原样
        assert_eq!(
            wait_duration(std::time::Duration::from_millis(250), poll),
            std::time::Duration::from_millis(250)
        );
    }
}

#[cfg(all(test, feature = "awareness-sqlite"))]
#[path = "time_tests.rs"]
mod time_tests;
