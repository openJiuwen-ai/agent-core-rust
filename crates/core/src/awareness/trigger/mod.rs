//! 触发器运行时——Java `com.openjiuwen.core.awareness.trigger` 包的 Rust 对应。
//!
//! 迁移批次（OpenSpec change `2026-10-29-awareness-eca-migration`）：
//! - T04：`model/`（条件树 + `AggregateExecutionPolicy`——后者 Java 在
//!   composite 包，但被 `AllOf` / `AnyOf` 的默认构造依赖，作为 model
//!   伴生数据先行落地）
//! - T05：`model/` 动作与运行记录
//! - T06：`composite/`（事实集 + 三值求值器 + 语义校验器；
//!   `AggregateExecutionPolicy` 已在 model，见上）
//! - T07：`cycle/`（驾驶周期 + 信号/聚合边沿状态，trait + 内存实现）
//! - T08：`validation/`（`TriggerDefinitionValidator`）+ `source/` 的
//!   `Clock` trait 族（Java 用 JDK `java.time.Clock`，Rust 按 design D9
//!   自定义 trait 平移；T13 的时间源继续落 `source/`）
//! - T09：`store/`（`TriggerStore` port + Mockito 形态宽松哑元
//!   `StubTriggerStore`；异常并入 `errors.rs`，D4）
//! - T10：`store/sqlite/`（`SqliteCodec` + schema `PRAGMA user_version`
//!   顺序迁移，D5；随 `awareness-sqlite` 刀）
//! - T11：`store/sqlite/`（`SqliteTriggerStore`：CRUD + 乐观锁 + 四路径
//!   物化 + 投递流）
//! - T12：`store/sqlite/`（`SqliteRuntimeLock` 哨兵行锁）
//! - T13：`source/`（时间源：`ScheduledTimeSource` 的 wake-up 循环按
//!   D3 落 tokio 任务——`select!` + watch 通道；`TimeSourceContext` /
//!   `StoreBackedTimeSourceContext`）
//! - T14：`source/`（信号轮询源 `SignalPollingSource` + 感知事件源
//!   `CallbackEventSource` / `EventSource` 族——同构的 D3 循环；
//!   扇出 16 具名常量 `DEFAULT_EVENT_FANOUT_LIMIT`）
//! - T15：`execution/`（宿主执行端口：`ExecutionGateway`
//!   （`#[async_trait]` 异步化，D3——Java 的阻塞 execute 由 worker 的
//!   async 单步承载）/ `ExecutionContext` / `ExecutionResult` /
//!   `CancellationHandle` / `ResourceResolver`）+ `policy/`
//!   （`PermissionPolicy` / `TriggerObserver` 端口）+ `run/`
//!   （`RetryPolicy` 指数退避 + `TriggerRunWorker` 的确定性单步
//!   `run_once(now)`——observer 事件在持久化之后发）
//! - T16：本文件——顶层装配 [`TriggerRuntime`] + [`TriggerHealth`] + D8
//!   默认实现（[`NoopExecutionGateway`] / [`AllowAllPermissionPolicy`] /
//!   [`NoopTriggerObserver`]；JNI 桥第二刀时由宿主注入替换）
//!
//! serde 口径（design D5）：多态 → `enum` + `#[serde(tag = "kind")]`，
//! 变体与字段 `camelCase`；`Duration` 字段一律毫秒 `i64`（`*_ms` 后缀）。
//! execution / policy / run 与本文件的运行期端口、纯数据（Java 侧不走
//! jackson、不持久化），不带 serde。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::execution::{ExecutionContext, ExecutionGateway, ExecutionResult};
use crate::awareness::trigger::model::{
    ResourceRef, TriggerDefinition, TriggerRun, TriggerRunStatus,
};
use crate::awareness::trigger::policy::{
    Decision, OwnerContext, PermissionPolicy, TriggerObserver,
};
use crate::awareness::trigger::run::TriggerRunWorker;
use crate::awareness::trigger::source::{Clock, EventSource, TimeSource};
use crate::awareness::trigger::store::TriggerStore;
use crate::awareness::trigger::validation::TriggerDefinitionValidator;

pub mod composite;
pub mod cycle;
pub mod execution;
pub mod model;
pub mod policy;
pub mod run;
pub mod source;
pub mod store;
pub mod validation;

// ---------- D8 默认实现（core 内；JNI 桥第二刀时由宿主注入替换） ----------

/// 默认执行网关（design D8）——恒定成功。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopExecutionGateway;

#[async_trait]
impl ExecutionGateway for NoopExecutionGateway {
    async fn execute(
        &self,
        _run: &TriggerRun,
        _context: &ExecutionContext,
    ) -> Result<ExecutionResult, AwarenessError> {
        Ok(ExecutionResult::succeeded("ok", chrono::Duration::zero()))
    }

    async fn cancel(&self, _run_id: &str) -> Result<(), AwarenessError> {
        Ok(())
    }
}

/// 默认权限策略（design D8）——恒放行。
#[derive(Clone, Copy, Debug, Default)]
pub struct AllowAllPermissionPolicy;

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

/// 默认观测者（design D8）——全部钩子 no-op。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTriggerObserver;

impl TriggerObserver for NoopTriggerObserver {
    fn on_definition_created(&self, _definition: &TriggerDefinition) {}

    fn on_definition_updated(&self, _definition: &TriggerDefinition) {}

    fn on_run_created(&self, _run: &TriggerRun) {}

    fn on_run_status_changed(&self, _run: &TriggerRun, _previous: TriggerRunStatus) {}

    fn on_run_finished(&self, _run: &TriggerRun) {}
}

// ---------- TriggerHealth（Java TriggerHealth record） ----------

/// 健康状态（Java `TriggerHealth.State` enum）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TriggerHealthState {
    Ready,
    NotReady,
    Degraded,
    Stopped,
}

/// 触发运行时健康报告（Java `TriggerHealth` record）。
///
/// `State::Stopped` 与 [`TriggerHealth::stopped`] 工厂在 Java 主代码无人
/// 调用——`stop()` 之后 health 走 `NOT_READY`（`started = false` 且
/// failureReason 为空），API 完整性照搬。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerHealth {
    state: TriggerHealthState,
    is_ready: bool,
    message: Option<String>,
}

impl TriggerHealth {
    /// Java canonical 构造器（record 全参形态）。
    pub fn new(state: TriggerHealthState, is_ready: bool, message: Option<String>) -> Self {
        Self {
            state,
            is_ready,
            message,
        }
    }

    /// Java `TriggerHealth.ready()`。
    pub fn ready() -> Self {
        Self::new(TriggerHealthState::Ready, true, None)
    }

    /// Java `TriggerHealth.notReady(message)`。
    pub fn not_ready(message: &str) -> Self {
        Self::new(
            TriggerHealthState::NotReady,
            false,
            Some(message.to_owned()),
        )
    }

    /// Java `TriggerHealth.degraded(message)`。
    pub fn degraded(message: &str) -> Self {
        Self::new(
            TriggerHealthState::Degraded,
            false,
            Some(message.to_owned()),
        )
    }

    /// Java `TriggerHealth.stopped()`（见类型文档——Java 主代码未消费）。
    pub fn stopped() -> Self {
        Self::new(TriggerHealthState::Stopped, false, None)
    }

    pub fn state(&self) -> TriggerHealthState {
        self.state
    }

    pub fn is_ready(&self) -> bool {
        self.is_ready
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
}

// ---------- TriggerRuntime（Java TriggerRuntime，final class） ----------

/// 触发运行时生命周期装配（Java `TriggerRuntime`）。
///
/// 宿主在打开 store、取得 runtime lock 之后以全部协作者构造本类型并调
/// [`start`](TriggerRuntime::start)；[`stop`](TriggerRuntime::stop) 逆序。
/// start 顺序 **time → event → worker**、stop 逆序 **worker → event →
/// time**；health 仅在全组件启动后 `READY`。
///
/// D3：本类型**不自持 tokio runtime**——三个组件的 `start` 各自在调用方
/// 的 runtime context 内派生自己的循环任务（worker 的 `tokio::spawn` 要求
/// `start` 在 runtime context 内调用）。event source 可缺省（Java 双构造
/// 器的 6 参重载 = `None`）。
pub struct TriggerRuntime {
    store: Arc<dyn TriggerStore>,
    time_source: Arc<dyn TimeSource>,
    event_source: Option<Arc<dyn EventSource>>,
    worker: Arc<TriggerRunWorker>,
    #[allow(dead_code)]
    execution_gateway: Arc<dyn ExecutionGateway>,
    #[allow(dead_code)]
    permission_policy: Arc<dyn PermissionPolicy>,
    validator: TriggerDefinitionValidator<Arc<dyn Clock>>,
    /// Java `volatile boolean started`。
    started: AtomicBool,
    /// Java `volatile String failureReason`。
    failure_reason: Mutex<Option<String>>,
}

impl TriggerRuntime {
    /// Java 七参构造器（6 参无 event source 的重载 = `event_source: None`；
    /// `Objects.requireNonNull` 由类型系统承担）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        store: Arc<dyn TriggerStore>,
        time_source: Arc<dyn TimeSource>,
        event_source: Option<Arc<dyn EventSource>>,
        worker: Arc<TriggerRunWorker>,
        execution_gateway: Arc<dyn ExecutionGateway>,
        permission_policy: Arc<dyn PermissionPolicy>,
        validator: TriggerDefinitionValidator<Arc<dyn Clock>>,
    ) -> Self {
        Self {
            store,
            time_source,
            event_source,
            worker,
            execution_gateway,
            permission_policy,
            validator,
            started: AtomicBool::new(false),
            failure_reason: Mutex::new(None),
        }
    }

    /// Java `store()`。
    pub fn store(&self) -> &Arc<dyn TriggerStore> {
        &self.store
    }

    /// Java `timeSource()`。
    pub fn time_source(&self) -> &Arc<dyn TimeSource> {
        &self.time_source
    }

    /// Java `eventSource()`（可空 → `Option`）。
    pub fn event_source(&self) -> Option<&Arc<dyn EventSource>> {
        self.event_source.as_ref()
    }

    /// Java `worker()`。
    pub fn worker(&self) -> &Arc<TriggerRunWorker> {
        &self.worker
    }

    /// Java `validator()`。
    pub fn validator(&self) -> &TriggerDefinitionValidator<Arc<dyn Clock>> {
        &self.validator
    }

    /// 启动全部组件（幂等——已启动则 no-op）。顺序 time → event → worker；
    /// 任一失败：记录 `failureReason`（health 转入 `DEGRADED`）、`started`
    /// 保持 false，并向上传播**底层错误**（Java 以 `IllegalStateException`
    /// 重抛、消息同 failureReason——Rust 不再包一层，`trigger runtime
    /// start failed: …` 上下文进 failure_reason）。实际可失败点只有
    /// time source 的 start（事件源与 worker 的 start 均为 infallible，
    /// 与 Java 各自的实现面一致）。
    pub fn start(&self) -> Result<(), AwarenessError> {
        if self.started.load(Ordering::Acquire) {
            return Ok(());
        }
        if let Err(err) = self.time_source.start() {
            *self.failure_reason.lock().expect("runtime health lock") =
                Some(format!("trigger runtime start failed: {err}"));
            return Err(err);
        }
        if let Some(event_source) = &self.event_source {
            event_source.start();
        }
        self.worker.start();
        self.started.store(true, Ordering::Release);
        *self.failure_reason.lock().expect("runtime health lock") = None;
        Ok(())
    }

    /// 逆序停全部组件：worker 先停（在飞派发自然跑完，见
    /// [`TriggerRunWorker::stop`]），再 event、再 time；`started` 复位在
    /// 最后（Java try/finally 的顺序语义——三个 stop 均 infallible）。
    pub fn stop(&self) {
        self.worker.stop();
        if let Some(event_source) = &self.event_source {
            event_source.stop();
        }
        self.time_source.stop();
        self.started.store(false, Ordering::Release);
    }

    /// 聚合健康：有 failureReason → `DEGRADED`；未启动 → `NOT_READY`
    /// （stop 之后同样走这里，见 [`TriggerHealth`] 类型文档）；否则
    /// `READY`。
    pub fn health(&self) -> TriggerHealth {
        if let Some(reason) = self
            .failure_reason
            .lock()
            .expect("runtime health lock")
            .clone()
        {
            return TriggerHealth::degraded(&reason);
        }
        if !self.started.load(Ordering::Acquire) {
            return TriggerHealth::not_ready("trigger runtime not started");
        }
        TriggerHealth::ready()
    }
}

#[cfg(test)]
mod runtime_tests {
    //! 顶层装配测试族（Java `TriggerRuntimeEventSourceTest`，3 用例逐条
    //! 对齐）。
    //!
    //! Java 对 `TriggerRunWorker` 与 `TriggerStore` 用 Mockito mock（前者
    //! 以 `doAnswer` 记 start 顺序、`verify(stop)`；后者是纯哑元）。Rust
    //! 的具体类型不可 mock：store 换 T09 的宽松哑元 `StubTriggerStore`
    //! （worker 循环的 recover/claim 落到 lenient 空返回）；worker 用
    //! **真**实例（协作者全是 D8 默认实现——顺带证明默认件可用），其
    //! start/stop 的验证以 `is_running` 运行旗标观察代替（含顺序判据：
    //! time/event 各自 start 时记录 worker 尚未运行、event start 时记录
    //! time 已启动、event stop 时记录 worker 已停）。
    //!
    //! Java 的 inline `noopGateway` / `allowAll` 匿名实现与 D8 默认件行为
    //! 逐字相同（`succeeded("ok", ZERO)` / `Decision.allow()`），直接以
    //! 默认件承载。时间源 start 失败（Java 抛 `RuntimeException`）→
    //! `Err`（T13 的 `TimeSource::start` 口径）。

    use super::*;
    use crate::awareness::information::InformationEvent;
    use crate::awareness::trigger::run::RetryPolicy;
    use crate::awareness::trigger::source::SystemClock;
    use crate::awareness::trigger::store::testing::StubTriggerStore;

    /// Java `static final List<String> startOrder`（CopyOnWriteArrayList）
    /// + 各观察点快照。
    #[derive(Default)]
    struct OrderLog {
        order: Mutex<Vec<String>>,
        /// time source start 时刻的 worker 运行态（期望 false——worker
        /// 最后启动）。
        worker_running_at_time_start: Mutex<Option<bool>>,
        /// event source start 时刻的 worker 运行态（期望 false）。
        worker_running_at_event_start: Mutex<Option<bool>>,
        /// event source start 时刻的 time source 启动态（期望 true——
        /// time 先于 event）。
        time_started_at_event_start: Mutex<Option<bool>>,
        /// event source stop 时刻的 worker 运行态（期望 false——stop
        /// 逆序，worker 先停）。
        worker_running_at_event_stop: Mutex<Option<bool>>,
    }

    impl OrderLog {
        fn push(&self, name: &str) {
            self.order.lock().expect("order log").push(name.to_owned());
        }

        fn snapshot(slot: &Mutex<Option<bool>>, value: bool) {
            *slot.lock().expect("order log") = Some(value);
        }

        fn took(&self, slot: &Mutex<Option<bool>>) -> Option<bool> {
            *slot.lock().expect("order log")
        }
    }

    struct StubTimeSource {
        fail_on_start: bool,
        started: Arc<AtomicBool>,
        stopped: Arc<AtomicBool>,
        log: Arc<OrderLog>,
        worker: Arc<TriggerRunWorker>,
    }

    impl TimeSource for StubTimeSource {
        fn start(&self) -> Result<(), AwarenessError> {
            if self.fail_on_start {
                // Java `throw new RuntimeException("timeSource boom")`。
                return Err(AwarenessError::InvalidContract("timeSource boom".into()));
            }
            self.started.store(true, Ordering::Release);
            OrderLog::snapshot(
                &self.log.worker_running_at_time_start,
                self.worker.is_running(),
            );
            self.log.push("timeSource");
            Ok(())
        }

        fn stop(&self) {
            self.stopped.store(true, Ordering::Release);
        }

        fn notify_definition_changed(&self) {}
    }

    struct StubEventSource {
        started: Arc<AtomicBool>,
        stopped: Arc<AtomicBool>,
        time_started: Arc<AtomicBool>,
        log: Arc<OrderLog>,
        worker: Arc<TriggerRunWorker>,
    }

    impl EventSource for StubEventSource {
        fn start(&self) {
            self.started.store(true, Ordering::Release);
            OrderLog::snapshot(
                &self.log.worker_running_at_event_start,
                self.worker.is_running(),
            );
            OrderLog::snapshot(
                &self.log.time_started_at_event_start,
                self.time_started.load(Ordering::Acquire),
            );
            self.log.push("eventSource");
        }

        fn stop(&self) {
            OrderLog::snapshot(
                &self.log.worker_running_at_event_stop,
                self.worker.is_running(),
            );
            self.stopped.store(true, Ordering::Release);
        }

        fn on_event(&self, _event: &InformationEvent) {}
    }

    struct RuntimeFixture {
        log: Arc<OrderLog>,
        ts: Arc<StubTimeSource>,
        es: Option<Arc<StubEventSource>>,
        worker: Arc<TriggerRunWorker>,
        runtime: TriggerRuntime,
    }

    fn fixture(fail_time_source: bool, with_event_source: bool) -> RuntimeFixture {
        let log = Arc::new(OrderLog::default());
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        // 真 worker：协作者全取 D8 默认件 + T09 宽松哑元 store；poll 拉
        // 满 1h——首 tick（立即）只会对着哑元 store 空转，不干扰断言。
        let worker = Arc::new(
            TriggerRunWorker::new(
                Arc::new(StubTriggerStore),
                Arc::new(NoopExecutionGateway),
                Arc::new(
                    |_action: &crate::awareness::trigger::model::TriggerAction| {
                        RetryPolicy::idempotent_tool(
                            chrono::Duration::seconds(5),
                            2,
                            chrono::Duration::milliseconds(100),
                        )
                    },
                ),
                Arc::new(AllowAllPermissionPolicy),
                Arc::new(NoopTriggerObserver),
                clock.clone(),
                "worker-1",
                std::time::Duration::from_secs(3600),
                chrono::Duration::seconds(60),
                4,
            )
            .expect("worker"),
        );
        let ts = Arc::new(StubTimeSource {
            fail_on_start: fail_time_source,
            started: Arc::new(AtomicBool::new(false)),
            stopped: Arc::new(AtomicBool::new(false)),
            log: Arc::clone(&log),
            worker: Arc::clone(&worker),
        });
        let es = with_event_source.then(|| {
            Arc::new(StubEventSource {
                started: Arc::new(AtomicBool::new(false)),
                stopped: Arc::new(AtomicBool::new(false)),
                time_started: Arc::clone(&ts.started),
                log: Arc::clone(&log),
                worker: Arc::clone(&worker),
            })
        });
        let runtime = TriggerRuntime::new(
            Arc::new(StubTriggerStore),
            Arc::clone(&ts) as Arc<dyn TimeSource>,
            es.clone().map(|es| es as Arc<dyn EventSource>),
            Arc::clone(&worker),
            Arc::new(NoopExecutionGateway),
            Arc::new(AllowAllPermissionPolicy),
            TriggerDefinitionValidator::new(clock),
        );
        RuntimeFixture {
            log,
            ts,
            es,
            worker,
            runtime,
        }
    }

    fn order_of(log: &OrderLog) -> Vec<String> {
        log.order.lock().expect("order log").clone()
    }

    // ---------- Java TriggerRuntimeEventSourceTest（3 用例） ----------

    #[tokio::test]
    async fn start_starts_time_then_event_then_worker() {
        // Java: startStartsTimeThenEventThenWorker——start 顺序
        // time → event → worker（worker 的顺序经观察旗标钉住：time/event
        // 启动时刻它都未运行、启动后即在运行），health READY，stop 逆序
        // （worker 先停，event stop 时它已停）。
        let f = fixture(false, true);

        f.runtime.start().expect("start");

        assert_eq!(order_of(&f.log), vec!["timeSource", "eventSource"]);
        assert_eq!(
            f.log.took(&f.log.worker_running_at_time_start),
            Some(false),
            "worker 必须晚于 time source 启动"
        );
        assert_eq!(
            f.log.took(&f.log.worker_running_at_event_start),
            Some(false),
            "worker 必须晚于 event source 启动"
        );
        assert_eq!(
            f.log.took(&f.log.time_started_at_event_start),
            Some(true),
            "time source 必须先于 event source 启动"
        );
        assert!(f.worker.is_running(), "worker 已启动");
        let health = f.runtime.health();
        assert!(health.is_ready());
        assert_eq!(health.state(), TriggerHealthState::Ready);

        f.runtime.stop();
        assert!(!f.worker.is_running(), "Java verify(mockWorker).stop()");
        assert_eq!(
            f.log.took(&f.log.worker_running_at_event_stop),
            Some(false),
            "stop 逆序：worker 先于 event source 停止"
        );
        let es = f.es.as_ref().expect("event source present");
        assert!(es.stopped.load(Ordering::Acquire));
        assert!(f.ts.stopped.load(Ordering::Acquire));
        // Java 行为照搬：stop 后 failureReason 为空、started=false →
        // NOT_READY（`TriggerHealth::stopped()` 工厂在 Java 主代码同样
        // 无人调用）。
        let after_stop = f.runtime.health();
        assert!(!after_stop.is_ready());
        assert_eq!(after_stop.state(), TriggerHealthState::NotReady);
        assert_eq!(after_stop.message(), Some("trigger runtime not started"));
    }

    #[tokio::test]
    async fn no_event_source_constructor_works_for_time_only() {
        // Java: noEventSourceConstructorWorksForTimeOnly——6 参构造器
        //（Rust 取 `event_source: None`）。
        let f = fixture(false, false);

        f.runtime.start().expect("start");

        assert!(f.runtime.health().is_ready());
        assert!(f.runtime.event_source().is_none());
        assert!(f.worker.is_running());

        f.runtime.stop();
        assert!(f.ts.stopped.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn start_failure_marks_degraded() {
        // Java: startFailureMarksDegraded——time source start 失败 →
        // start 传播错误、health DEGRADED 且消息含 "start failed"、后续
        // 组件（event/worker）未被启动。
        let f = fixture(true, true);

        assert!(
            f.runtime.start().is_err(),
            "Java assertThrows(IllegalStateException)"
        );

        let health = f.runtime.health();
        assert!(!health.is_ready());
        assert_eq!(health.state(), TriggerHealthState::Degraded);
        assert!(health
            .message()
            .expect("failure message")
            .contains("start failed"));
        let es = f.es.as_ref().expect("event source present");
        assert!(!es.started.load(Ordering::Acquire), "event source 未被启动");
        assert!(!f.worker.is_running(), "worker 未被启动");
    }
}
