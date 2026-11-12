//! 执行端口（Java `trigger.execution` 包，5 文件收敛：
//! `CancellationHandle` / `ExecutionGateway` / `ExecutionContext` /
//! `ExecutionResult` / `ResourceResolver`）。
//!
//! 宿主注入面（design D8）：core 内默认实现（`NoopExecutionGateway`）随
//! T16 顶层装配落地，本批只落端口与纯数据。类型映射：
//!
//! - Java 的**阻塞式** `execute`（worker 在派发循环内同步等待）→ Rust
//!   按 D3 以 `#[async_trait]` 异步端口承载（`BaseDbStore` 的既有先例）：
//!   worker 的确定性单步
//!   [`run_once`](crate::awareness::trigger::run::TriggerRunWorker::run_once)
//!   await 网关执行，tokio 任务不被阻塞式网关占住 runtime 线程；
//! - Java `execute` / `cancel` 抛未检查异常 → `Result<_, AwarenessError>`；
//!   worker 把 `execute` 的 `Err` 归一化为 `FAILED` 结果（Java catch
//!   `RuntimeException` 的同位分支）；
//! - Java record 的 null 语义：`ExecutionContext.sessionId`（定义缺失时
//!   worker 传 null）→ `Option<String>`；`ExecutionResult` 的
//!   `output` / `error` / `routePath` → `Option`（`FAILED` 结果的 output
//!   为 null 是真实语义）；`elapsed` 在 Java 可空但全部工厂必传，由非
//!   Option 类型承担（worker 日志的 null 分支随之消亡）。
//!
//! 本模块类型不进持久化（Java 侧不走 jackson），不带 serde。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::model::{ResourceRef, TriggerRun};

/// 协作式取消句柄（Java `CancellationHandle` interface）。
///
/// worker 为每个在飞 run 创建一个句柄，既放进
/// [`ExecutionContext`]（网关协作轮询）也放进自己的 in-flight 表
/// （[`cancel_run`](crate::awareness::trigger::run::TriggerRunWorker::cancel_run)
/// 为 RUNNING run 翻旗）。Java javadoc 原语义：刻意用显式 token 而非
/// `Thread.interrupt()`——非阻塞 I/O 的网关靠不可靠的中断，协作旗标让
/// 网关能回报干净的 [`ExecutionStatus::Canceled`] 结果。
pub trait CancellationHandle: Send + Sync {
    /// 是否已请求取消。
    fn is_cancel_requested(&self) -> bool;

    /// 请求取消（幂等）。
    fn request_cancel(&self);
}

/// Java `CancellationHandle.create()` 的匿名实现（`volatile boolean` →
/// [`AtomicBool`]）。工厂返回 trait object——网关上下文与 worker 的
/// in-flight 表共享同一句柄实例。
#[derive(Debug, Default)]
pub struct FlagCancellationHandle {
    canceled: AtomicBool,
}

impl FlagCancellationHandle {
    /// Java 静态工厂 `CancellationHandle.create()`（返回接口类型）。
    pub fn create() -> Arc<dyn CancellationHandle> {
        Arc::new(Self::default())
    }
}

impl CancellationHandle for FlagCancellationHandle {
    fn is_cancel_requested(&self) -> bool {
        self.canceled.load(Ordering::Acquire)
    }

    fn request_cancel(&self) {
        self.canceled.store(true, Ordering::Release)
    }
}

/// 交给执行网关的单次执行上下文（Java `ExecutionContext` record）。
///
/// `deadline` 的**执行责任在网关**（Java javadoc 原文：worker 不起看门狗
/// 线程；阻塞式网关无视截止会占住 worker 的派发线程——Rust 版同理，
/// 网关应在超限时回报 [`ExecutionResult::timed_out`]）。
#[derive(Clone)]
pub struct ExecutionContext {
    run_id: String,
    owner_id: String,
    device_id: String,
    /// Java 可空 String（worker 在定义缺失时传 null）。
    session_id: Option<String>,
    /// 1 起算的尝试序号。
    attempt: i32,
    /// 硬截止（`now + RetryPolicy.timeout`）。
    deadline: DateTime<Utc>,
    /// 网关可用于 at-least-once 去重的键（occurrence key）。
    idempotency_key: String,
    /// 显式协作取消句柄。
    cancellation: Arc<dyn CancellationHandle>,
}

impl ExecutionContext {
    /// Java canonical 构造器（record 全参形态）。紧凑构造器对 null
    /// cancellation 的缺省补建由非 Option 类型承担。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        run_id: &str,
        owner_id: &str,
        device_id: &str,
        session_id: Option<String>,
        attempt: i32,
        deadline: DateTime<Utc>,
        idempotency_key: &str,
        cancellation: Arc<dyn CancellationHandle>,
    ) -> Self {
        Self {
            run_id: run_id.to_owned(),
            owner_id: owner_id.to_owned(),
            device_id: device_id.to_owned(),
            session_id,
            attempt,
            deadline,
            idempotency_key: idempotency_key.to_owned(),
            cancellation,
        }
    }

    /// Java 6 参便捷构造器（sessionId 缺省 null、自建取消句柄）。
    #[allow(clippy::too_many_arguments)]
    pub fn without_session(
        run_id: &str,
        owner_id: &str,
        device_id: &str,
        attempt: i32,
        deadline: DateTime<Utc>,
        idempotency_key: &str,
    ) -> Self {
        Self::new(
            run_id,
            owner_id,
            device_id,
            None,
            attempt,
            deadline,
            idempotency_key,
            FlagCancellationHandle::create(),
        )
    }

    /// Java 7 参便捷构造器（sessionId 缺省 null、显式取消句柄）。
    #[allow(clippy::too_many_arguments)]
    pub fn without_session_with_cancellation(
        run_id: &str,
        owner_id: &str,
        device_id: &str,
        attempt: i32,
        deadline: DateTime<Utc>,
        idempotency_key: &str,
        cancellation: Arc<dyn CancellationHandle>,
    ) -> Self {
        Self::new(
            run_id,
            owner_id,
            device_id,
            None,
            attempt,
            deadline,
            idempotency_key,
            cancellation,
        )
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub fn attempt(&self) -> i32 {
        self.attempt
    }

    pub fn deadline(&self) -> &DateTime<Utc> {
        &self.deadline
    }

    pub fn idempotency_key(&self) -> &str {
        &self.idempotency_key
    }

    pub fn cancellation(&self) -> &Arc<dyn CancellationHandle> {
        &self.cancellation
    }
}

/// 执行结果状态（Java `ExecutionResult.Status` enum）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExecutionStatus {
    Succeeded,
    Failed,
    TimedOut,
    Canceled,
}

/// 单次执行结果（Java `ExecutionResult` record）。
///
/// `output` / `error` / `route_path` 保持 `Option`（Java null 语义）；
/// 工厂方法以非空 `&str` 承载 Java 主路径的非 null 调用点，落库时
/// `Option::unwrap_or("")`（store 端口自 T09 起即为 `&str` 形状）。
#[derive(Clone, Debug, PartialEq)]
pub struct ExecutionResult {
    status: ExecutionStatus,
    output: Option<String>,
    error: Option<String>,
    /// Java `Duration elapsed`（可空但全部工厂必传 → 非 Option）。
    elapsed: chrono::Duration,
    route_path: Option<String>,
}

impl ExecutionResult {
    /// Java canonical 构造器（record 全参形态）。
    pub fn new(
        status: ExecutionStatus,
        output: Option<String>,
        error: Option<String>,
        elapsed: chrono::Duration,
        route_path: Option<String>,
    ) -> Self {
        Self {
            status,
            output,
            error,
            elapsed,
            route_path,
        }
    }

    /// Java `ExecutionResult.succeeded(output, elapsed)`。
    pub fn succeeded(output: &str, elapsed: chrono::Duration) -> Self {
        Self::new(
            ExecutionStatus::Succeeded,
            Some(output.to_owned()),
            None,
            elapsed,
            None,
        )
    }

    /// Java `ExecutionResult.failed(error, elapsed)`。
    pub fn failed(error: &str, elapsed: chrono::Duration) -> Self {
        Self::new(
            ExecutionStatus::Failed,
            None,
            Some(error.to_owned()),
            elapsed,
            None,
        )
    }

    /// Java `ExecutionResult.timedOut(error, elapsed)`。
    pub fn timed_out(error: &str, elapsed: chrono::Duration) -> Self {
        Self::new(
            ExecutionStatus::TimedOut,
            None,
            Some(error.to_owned()),
            elapsed,
            None,
        )
    }

    /// Java `ExecutionResult.canceled(elapsed)`。
    pub fn canceled(elapsed: chrono::Duration) -> Self {
        Self::new(ExecutionStatus::Canceled, None, None, elapsed, None)
    }

    /// Java `withRoutePath(routePath)` wither。
    pub fn with_route_path(&self, route_path: Option<String>) -> Self {
        let mut next = self.clone();
        next.route_path = route_path;
        next
    }

    pub fn status(&self) -> ExecutionStatus {
        self.status
    }

    pub fn output(&self) -> Option<&str> {
        self.output.as_deref()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn elapsed(&self) -> chrono::Duration {
        self.elapsed
    }

    pub fn route_path(&self) -> Option<&str> {
        self.route_path.as_deref()
    }
}

/// 执行网关端口（Java `ExecutionGateway` interface）。
///
/// 实现须遵守 `context.deadline()` 并在超限时回报
/// [`ExecutionResult::timed_out`]；`cancel` 是对在飞执行的尽力取消信号
/// （Java javadoc 原语义），失败由 worker 告警吞掉、不影响尽力语义。
#[async_trait]
pub trait ExecutionGateway: Send + Sync {
    /// 执行一个 run。`Err` 对应 Java 抛未检查异常——worker 归一化为
    /// `FAILED` 结果（异常文本进 errorMessage）。
    async fn execute(
        &self,
        run: &TriggerRun,
        context: &ExecutionContext,
    ) -> Result<ExecutionResult, AwarenessError>;

    /// 尽力取消（Java `void cancel(String runId)`；失败 → `Err`）。
    async fn cancel(&self, run_id: &str) -> Result<(), AwarenessError>;
}

/// 资源解析端口（Java `ResourceResolver` interface）。
///
/// Java 主代码零消费方（预留给宿主把 `(serverId, name)` 解析为具体
/// [`ResourceRef`]，design §3 execution 5 文件之一）；未检查异常可能 →
/// `Result`（D4 口径）。
pub trait ResourceResolver: Send + Sync {
    /// 按 `(serverId, name)` 解析资源引用。
    fn resolve(&self, server_id: &str, name: &str) -> Result<ResourceRef, AwarenessError>;
}
