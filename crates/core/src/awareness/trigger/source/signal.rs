//! 信号轮询源（Java `trigger.source` 包的 `SignalPollingSource` /
//! `SignalSourceContext` / `StoreBackedSignalSourceContext`，T14 批次）。
//!
//! 按 `ScheduledTimeSource` 的同构口径平移（design D3）：executor 构造
//! 参数消亡，`start` 在调用方 tokio runtime context 内 `tokio::spawn`
//! 轮询循环；`wakeLock.wait/notifyAll` → `tokio::select!` 对 sleep 与
//! [`tokio::sync::watch`] 的竞争等待。差异：信号轴无 `nextFireAt` 唤醒
//! 目标，循环恒睡满 `poll_interval`（`wait(0)` 防卡死守卫的 1ms 下限照
//! Java 保留）。
//!
//! 源不盲查信息中心通告的全部 URI：经
//! [`SignalSourceContext::required_signal_uris`] 只查 enabled 定义真正
//! 依赖的 URI——无信号驱动的 enabled 定义时一次查询都不发。EDGE /
//! PERIODIC / cooldown / sustainedFor 状态在 store 侧的
//! `SignalEdgeState` / `AggregateEdgeState`（`trigger/cycle/`），本源除
//! 缓存 required-URI 集外有意无状态。
//!
//! Java `SignalPollingSource` 是无接口的 final class（`TriggerRuntime`
//! 不接线信号源，由宿主直连），Rust 保持固有方法形态。

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::awareness::errors::AwarenessError;
use crate::awareness::information::{InformationCenterPort, QueryRequest};
use crate::awareness::trigger::model::TriggerRun;
use crate::awareness::trigger::store::TriggerStore;

use super::Clock;

/// 信号源上下文（Java `SignalSourceContext` interface）——轮询源与 store
/// 之间的桥：轮询源从感知中心查到当前信号值后交给上下文，由它物化匹配
/// 的信号阈值任务（edge / periodic / cooldown 状态在 store 侧协作者里）。
pub trait SignalSourceContext: Send + Sync {
    fn materialize_signal(
        &self,
        device_id: &str,
        signal_values: &HashMap<String, serde_json::Value>,
        observed_at: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError>;

    /// 设备上 enabled 信号驱动定义真正依赖的信号 URI 全集（顶层
    /// SignalThreshold + 纯信号 AllOf 的每个叶子）。轮询源以此把查询
    /// 收敛到活跃任务需要的 URI，而不是盲查信息中心通告的全部面。
    fn required_signal_uris(&self, device_id: &str) -> Result<HashSet<String>, AwarenessError>;
}

/// [`SignalSourceContext`] 的 [`TriggerStore`] 薄适配（Java
/// `StoreBackedSignalSourceContext`）——让轮询源与 SQLite 实现解耦。
pub struct StoreBackedSignalSourceContext {
    store: Arc<dyn TriggerStore>,
}

impl StoreBackedSignalSourceContext {
    /// Java `requireNonNull(store, "store")` → Rust 类型系统免除。
    pub fn new(store: Arc<dyn TriggerStore>) -> Self {
        Self { store }
    }
}

impl SignalSourceContext for StoreBackedSignalSourceContext {
    fn materialize_signal(
        &self,
        device_id: &str,
        signal_values: &HashMap<String, serde_json::Value>,
        observed_at: DateTime<Utc>,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        self.store
            .materialize_signal(device_id, signal_values, observed_at, limit)
    }

    fn required_signal_uris(&self, device_id: &str) -> Result<HashSet<String>, AwarenessError> {
        self.store.required_signal_uris(device_id)
    }
}

/// 按固定节奏轮询感知中心信号值并物化匹配任务的时间源同族（Java
/// `SignalPollingSource`，final class）。
///
/// now 决策全部来自注入的 [`Clock`]（design 事实 5），`tick(now)` 是可测
/// 单步；瞬态失败（查询 / 物化）在 tick 内吞掉告警，循环不死。
pub struct SignalPollingSource {
    inner: Arc<SignalInner>,
}

/// 源句柄与循环任务共享的全部状态（Java 的实例字段集中）。
struct SignalInner {
    context: Arc<dyn SignalSourceContext>,
    port: Arc<dyn InformationCenterPort + Send + Sync>,
    clock: Arc<dyn Clock>,
    poll_interval: std::time::Duration,
    claim_limit: usize,
    device_id: String,
    /// Java `volatile boolean running`。
    running: AtomicBool,
    /// Java `AtomicReference<Set<String>> cachedSignalUris`（初始空集）。
    cached_signal_uris: Mutex<HashSet<String>>,
    /// 唤醒通道（与 `ScheduledTimeSource` 同构，D3）。
    wake_tx: watch::Sender<u64>,
    /// 主接收端（每次 `start` clone 进循环任务）。
    wake_rx: watch::Receiver<u64>,
    /// 循环任务句柄（`await_stop` 消费）。
    loop_task: Mutex<Option<JoinHandle<()>>>,
}

impl SignalInner {
    fn wake(&self) {
        self.wake_tx.send_modify(|generation| *generation += 1);
    }

    fn cached_uris(&self) -> HashSet<String> {
        self.cached_signal_uris
            .lock()
            .expect("signal source lock")
            .clone()
    }
}

impl SignalPollingSource {
    /// Java 七参构造器的 D3 形态（executor 消亡），校验消息原样平移：
    /// `pollInterval must be positive` / `claimLimit must be positive` /
    /// `deviceId must be non-blank`（顺序同 Java；`std::time::Duration`
    /// 无负值只检零）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        context: Arc<dyn SignalSourceContext>,
        port: Arc<dyn InformationCenterPort + Send + Sync>,
        clock: Arc<dyn Clock>,
        poll_interval: std::time::Duration,
        claim_limit: usize,
        device_id: &str,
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
        if device_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "deviceId must be non-blank".into(),
            ));
        }
        let (wake_tx, wake_rx) = watch::channel(0u64);
        Ok(Self {
            inner: Arc::new(SignalInner {
                context,
                port,
                clock,
                poll_interval,
                claim_limit,
                device_id: device_id.to_owned(),
                running: AtomicBool::new(false),
                cached_signal_uris: Mutex::new(HashSet::new()),
                wake_tx,
                wake_rx,
                loop_task: Mutex::new(None),
            }),
        })
    }

    /// 启动轮询循环。**须在 tokio runtime context 内调用**（D3）。Java
    /// 的 start 不可失败（`refreshCapabilities` 内部吞掉 store 异常），
    /// 保持 infallible；running 置位在 refresh 之前，同 Java 顺序。
    pub fn start(&self) {
        // loop_task 锁把并发 start 串行化。
        let mut task = self.inner.loop_task.lock().expect("signal source lock");
        if self.inner.running.load(Ordering::Acquire) {
            return;
        }
        self.inner.running.store(true, Ordering::Release);
        refresh_capabilities(&self.inner);
        let inner = Arc::clone(&self.inner);
        *task = Some(tokio::spawn(async move { run_loop(inner).await }));
    }

    /// 停止循环（幂等；唤醒在睡的循环，令其在下一轮退出）。
    pub fn stop(&self) {
        self.inner.running.store(false, Ordering::Release);
        self.inner.wake();
    }

    /// 定义增改启停删后通知：重查 required-URI 集、打断当前 sleep。
    pub fn notify_definition_changed(&self) {
        refresh_capabilities(&self.inner);
        self.inner.wake();
    }

    /// 一个确定性的轮询单步（Java package-visible `tick(Instant)`）：
    /// 查缓存 URI 的当前值并转发给上下文物化。查询 / 物化的失败在
    /// Java 由 tick 内的 catch 兜住（`signal poll failed`），Rust 同样
    /// 吞掉告警、返回 `()`。
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "信号源单步是测试口径（Java package-visible tick），D3"
        )
    )]
    pub(crate) fn tick(&self, now: DateTime<Utc>) {
        tick_on(&self.inner, now);
    }

    /// Java package-visible `cachedSignalUris()`（测试观测面）。
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "测试观测面（Java package-visible cachedSignalUris）"
        )
    )]
    pub(crate) fn cached_signal_uris(&self) -> HashSet<String> {
        self.inner.cached_uris()
    }

    /// Java `awaitStop(timeoutMillis)` 的同款收尾便利（差异注见
    /// `ScheduledTimeSource::await_stop`：保留句柄，stop 后仍可等待）。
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
            .expect("signal source lock")
            .take();
        if let Some(handle) = handle {
            let _ = tokio::time::timeout(timeout, handle).await;
        }
    }
}

/// Java `loop()`——轮询循环本体（D3：tokio 任务承载）。信号轴无唤醒
/// 目标，恒睡满 pollInterval（≥1ms）；心跳 log 照 Java。Java 循环体包
/// 了 tick 的外层 catch，但 tick 内部已吞全部失败——该分支无可兜的
/// 错误，Rust 不再需要。
async fn run_loop(inner: Arc<SignalInner>) {
    let mut wake_rx = inner.wake_rx.clone();
    let mut last_heartbeat_ms: i64 = 0;
    while inner.running.load(Ordering::Acquire) {
        let now = inner.clock.now();
        tick_on(&inner, now);
        let now_ms = now.timestamp_millis();
        if now_ms - last_heartbeat_ms >= 30_000 {
            last_heartbeat_ms = now_ms;
            log::info!(
                "signal source loop alive; uris={} running={}",
                inner.cached_uris().len(),
                inner.running.load(Ordering::Acquire)
            );
        }
        if !inner.running.load(Ordering::Acquire) {
            break;
        }
        let wait = poll_wait(inner.poll_interval);
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = wake_rx.changed() => {}
        }
    }
}

/// Java `loop()` 的 wait 守卫：`pollInterval.toMillis()` 截断可产生 0，
/// 而 `wait(0)` 是无限等待——任何等待至少 1ms。
fn poll_wait(poll_interval: std::time::Duration) -> std::time::Duration {
    if poll_interval < std::time::Duration::from_millis(1) {
        std::time::Duration::from_millis(1)
    } else {
        poll_interval
    }
}

/// Java `tick(Instant)` 本体。
fn tick_on(inner: &SignalInner, now: DateTime<Utc>) {
    let uris = inner.cached_uris();
    let uris = if uris.is_empty() {
        let refreshed = refresh_capabilities(inner);
        if refreshed.is_empty() {
            return;
        }
        refreshed
    } else {
        uris
    };
    match poll_once(inner, uris) {
        Ok((created, observed_at)) => {
            if !created.is_empty() {
                log::debug!(
                    "materialized {} signal occurrence(s) at {}",
                    created.len(),
                    observed_at
                );
            }
        }
        Err(err) => log::warn!("signal poll failed at {now}: {err}"),
    }
}

/// 一次查询 + 转发（Java tick 的 try 块）：查询失败 / 物化失败 /
/// `QueryRequest` 构造校验失败（Java 的 record `IllegalArgumentException`）
/// 全数收敛为 `Err`，由 [`tick_on`] 以同一条 `signal poll failed` 记录。
/// 成功时带回 `(created, observedAt)`——debug log 用 observedAt 记账
///（Java 同款）。
fn poll_once(
    inner: &SignalInner,
    uris: HashSet<String>,
) -> Result<(Vec<TriggerRun>, DateTime<Utc>), AwarenessError> {
    // Java `new QueryRequest(UUID.randomUUID().toString(), deviceId,
    // new ArrayList<>(uris))`。
    let request = QueryRequest::new(
        Some(uuid::Uuid::new_v4().to_string()),
        &inner.device_id,
        uris.into_iter().collect(),
    )?;
    let result = inner.port.query(request)?;
    // Java 的 `result == null` 与 `observedAt == null → now` 回退分支不可
    // 表达：Rust 端口返回 Result、`observed_at` 非 Option——非空由类型
    // 系统承载。
    let observed_at = *result.observed_at();
    let created = inner.context.materialize_signal(
        &inner.device_id,
        result.values(),
        observed_at,
        inner.claim_limit,
    )?;
    Ok((created, observed_at))
}

/// Java `refreshCapabilities()`：重查 required-URI 集并落缓存；失败吞掉
/// 告警、**返回现有缓存**（不是空集——cache-空重查的调用方据此短路）。
fn refresh_capabilities(inner: &SignalInner) -> HashSet<String> {
    match inner.context.required_signal_uris(&inner.device_id) {
        Ok(uris) => {
            *inner.cached_signal_uris.lock().expect("signal source lock") = uris.clone();
            uris
        }
        Err(err) => {
            log::warn!("failed to read required signal URIs from context: {err}");
            inner.cached_uris()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::information::{
        InformationCapability, QueryResult, SubscriptionHandle, SubscriptionRequest,
    };
    use chrono::TimeZone;

    /// Java `URI`。
    const URI: &str = "car://Vehicle/Cabin/Climate/InteriorTemperature";
    /// Java `URI_PM25`。
    const URI_PM25: &str = "car://Vehicle/Cabin/Climate/InteriorPM25";
    const DEVICE: &str = "demo-device-001";

    /// Java `OBSERVED = Instant.parse("2026-09-01T12:30:00Z")`。
    fn observed() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 9, 1, 12, 30, 0).unwrap()
    }

    /// Java `RecordingContext`——`Mutex` 内部可变 + `Arc` 共享（测试直改
    /// `requiredUris` 字段的 Rust 对应物）。
    struct RecordingContext {
        device_id: Mutex<Option<String>>,
        values: Mutex<Option<HashMap<String, serde_json::Value>>>,
        observed_at: Mutex<Option<DateTime<Utc>>>,
        limit: Mutex<Option<usize>>,
        required_uris: Mutex<HashSet<String>>,
    }

    impl RecordingContext {
        fn new(required_uris: HashSet<String>) -> Self {
            Self {
                device_id: Mutex::new(None),
                values: Mutex::new(None),
                observed_at: Mutex::new(None),
                limit: Mutex::new(None),
                required_uris: Mutex::new(required_uris),
            }
        }

        fn device_id(&self) -> Option<String> {
            self.device_id.lock().unwrap().clone()
        }

        fn values(&self) -> Option<HashMap<String, serde_json::Value>> {
            self.values.lock().unwrap().clone()
        }

        fn observed_at(&self) -> Option<DateTime<Utc>> {
            *self.observed_at.lock().unwrap()
        }

        fn limit(&self) -> Option<usize> {
            *self.limit.lock().unwrap()
        }

        fn set_required_uris(&self, uris: HashSet<String>) {
            *self.required_uris.lock().unwrap() = uris;
        }
    }

    impl SignalSourceContext for RecordingContext {
        fn materialize_signal(
            &self,
            device_id: &str,
            signal_values: &HashMap<String, serde_json::Value>,
            observed_at: DateTime<Utc>,
            limit: usize,
        ) -> Result<Vec<TriggerRun>, AwarenessError> {
            *self.device_id.lock().unwrap() = Some(device_id.to_owned());
            *self.values.lock().unwrap() = Some(signal_values.clone());
            *self.observed_at.lock().unwrap() = Some(observed_at);
            *self.limit.lock().unwrap() = Some(limit);
            Ok(Vec::new())
        }

        fn required_signal_uris(
            &self,
            _device_id: &str,
        ) -> Result<HashSet<String>, AwarenessError> {
            Ok(self.required_uris.lock().unwrap().clone())
        }
    }

    /// Java `FakePort`：能力面从 values 的键构造（每个 URI 一条
    /// `QuerySignalCapability(uri, 1000, 5000)`）；query 计数、可编程失败、
    /// 记录最近查询的 URI 列表。Java `UnsupportedOperationException` →
    /// `Err`（测试从不调用订阅面）。
    struct FakePort {
        values: HashMap<String, serde_json::Value>,
        observed_at: DateTime<Utc>,
        query_count: std::sync::atomic::AtomicUsize,
        query_fails: std::sync::atomic::AtomicBool,
        last_queried_uris: Mutex<Vec<String>>,
    }

    impl FakePort {
        fn new(values: HashMap<String, serde_json::Value>, observed_at: DateTime<Utc>) -> Self {
            Self {
                values,
                observed_at,
                query_count: std::sync::atomic::AtomicUsize::new(0),
                query_fails: std::sync::atomic::AtomicBool::new(false),
                last_queried_uris: Mutex::new(Vec::new()),
            }
        }

        fn query_count(&self) -> usize {
            self.query_count.load(Ordering::Relaxed)
        }

        fn last_queried_uris(&self) -> Vec<String> {
            self.last_queried_uris.lock().unwrap().clone()
        }
    }

    impl InformationCenterPort for FakePort {
        fn capabilities(&self) -> InformationCapability {
            let caps = self
                .values
                .keys()
                .map(|uri| {
                    (
                        uri.clone(),
                        crate::awareness::information::QuerySignalCapability::new(uri, 1000, 5000)
                            .expect("valid signal"),
                    )
                })
                .collect();
            InformationCapability::new(HashMap::new(), caps)
        }

        fn query(&self, request: QueryRequest) -> Result<QueryResult, AwarenessError> {
            self.query_count.fetch_add(1, Ordering::Relaxed);
            *self.last_queried_uris.lock().unwrap() = request.signal_uris().to_vec();
            if self.query_fails.load(Ordering::Relaxed) {
                return Err(AwarenessError::InvalidContract("boom".into()));
            }
            Ok(QueryResult::new(
                request.request_id().map(str::to_owned),
                self.values.clone(),
                HashMap::new(),
                self.observed_at,
            ))
        }

        fn subscribe(
            &self,
            _request: SubscriptionRequest,
        ) -> Result<SubscriptionHandle, AwarenessError> {
            Err(AwarenessError::InvalidContract(
                "FakePort does not support subscribe".into(),
            ))
        }

        fn unsubscribe(&self, _subscription_id: &str) -> Result<(), AwarenessError> {
            Err(AwarenessError::InvalidContract(
                "FakePort does not support unsubscribe".into(),
            ))
        }
    }

    /// Java `newSource`（100ms poll、claimLimit 16、`demo-device-001`）。
    fn new_source(port: Arc<FakePort>, ctx: Arc<RecordingContext>) -> SignalPollingSource {
        SignalPollingSource::new(
            ctx,
            port,
            Arc::new(super::super::SystemClock),
            std::time::Duration::from_millis(100),
            16,
            DEVICE,
        )
        .expect("valid source")
    }

    fn uris(uris: &[&str]) -> HashSet<String> {
        uris.iter().map(|uri| (*uri).to_owned()).collect()
    }

    fn values(entries: &[(&str, f64)]) -> HashMap<String, serde_json::Value> {
        entries
            .iter()
            .map(|(uri, value)| ((*uri).to_owned(), serde_json::Value::from(*value)))
            .collect()
    }

    // ---------- Java SignalPollingSourceTest ----------

    #[test]
    fn tick_forwards_queried_values_to_context() {
        // Java: tickForwardsQueriedValuesToContext
        let port = Arc::new(FakePort::new(values(&[(URI, 31.0)]), observed()));
        let ctx = Arc::new(RecordingContext::new(uris(&[URI])));
        let source = new_source(port.clone(), ctx.clone());

        source.tick(observed() + chrono::Duration::seconds(1));

        assert_eq!(ctx.device_id().as_deref(), Some(DEVICE));
        assert_eq!(
            ctx.values().expect("values").get(URI),
            Some(&serde_json::Value::from(31.0))
        );
        assert_eq!(ctx.observed_at(), Some(observed()));
        assert_eq!(ctx.limit(), Some(16));
        assert_eq!(port.query_count(), 1);
    }

    #[test]
    fn tick_refreshes_required_uris_when_cache_empty() {
        // Java: tickRefreshesRequiredUrisWhenCacheEmpty
        let port = Arc::new(FakePort::new(values(&[(URI, 25.0)]), observed()));
        let ctx = Arc::new(RecordingContext::new(uris(&[URI])));
        let source = new_source(port.clone(), ctx);

        assert!(source.cached_signal_uris().is_empty());
        source.tick(observed());

        assert_eq!(source.cached_signal_uris(), uris(&[URI]));
        assert_eq!(port.query_count(), 1);
    }

    #[test]
    fn tick_swallows_query_failure() {
        // Java: tickSwallowsQueryFailure —— 查询抛错被 tick 吞掉，上下文
        // 不被调用。
        let port = Arc::new(FakePort::new(values(&[(URI, 25.0)]), observed()));
        port.query_fails.store(true, Ordering::Relaxed);
        let ctx = Arc::new(RecordingContext::new(uris(&[URI])));
        let source = new_source(port.clone(), ctx.clone());

        source.tick(observed());

        assert_eq!(ctx.device_id(), None);
        assert_eq!(port.query_count(), 1);
    }

    #[test]
    fn tick_skips_when_no_required_signal_uris() {
        // Java: tickSkipsWhenNoRequiredSignalUris —— 无 enabled 信号驱动
        // 定义 → 一次查询都不发。
        let port = Arc::new(FakePort::new(HashMap::new(), observed()));
        let ctx = Arc::new(RecordingContext::new(HashSet::new()));
        let source = new_source(port.clone(), ctx.clone());

        source.tick(observed());

        assert_eq!(port.query_count(), 0);
        assert_eq!(ctx.device_id(), None);
    }

    #[tokio::test]
    async fn notify_definition_changed_refreshes_required_uris_from_context() {
        // Java: notifyDefinitionChangedRefreshesRequiredUrisFromContext ——
        // start/notify 需要 runtime context（D3 的 tokio::spawn），Java 的
        // daemon executor 对应 #[tokio::test]。
        let port = Arc::new(FakePort::new(
            values(&[(URI, 31.0), (URI_PM25, 45.0)]),
            observed(),
        ));
        let ctx = Arc::new(RecordingContext::new(uris(&[URI])));
        let source = new_source(port, ctx.clone());

        source.start();
        assert_eq!(source.cached_signal_uris(), uris(&[URI]));

        // 新定义依赖 PM2.5——上下文现在报两个 URI。
        ctx.set_required_uris(uris(&[URI, URI_PM25]));
        source.notify_definition_changed();

        assert_eq!(source.cached_signal_uris(), uris(&[URI, URI_PM25]));
        source.stop();
    }

    #[test]
    fn tick_only_queries_required_uris_not_all_advertised_signals() {
        // Java: tickOnlyQueriesRequiredUrisNotAllAdvertisedSignals —— 端口
        // 通告两个信号，但定义只依赖其一。
        let port = Arc::new(FakePort::new(
            values(&[(URI, 31.0), (URI_PM25, 45.0)]),
            observed(),
        ));
        let ctx = Arc::new(RecordingContext::new(uris(&[URI])));
        let source = new_source(port.clone(), ctx);

        source.tick(observed());

        assert_eq!(port.last_queried_uris(), vec![URI.to_owned()]);
        assert!(!port.last_queried_uris().iter().any(|uri| uri == URI_PM25));
    }

    // ---------- 构造校验（Java 无显式用例，Rust 补防线） ----------

    #[test]
    fn constructor_validations_match_java_messages() {
        let ctx = Arc::new(RecordingContext::new(uris(&[URI])));
        let port = Arc::new(FakePort::new(HashMap::new(), observed()));
        let clock = Arc::new(super::super::SystemClock);

        let err = SignalPollingSource::new(
            ctx.clone(),
            port.clone(),
            clock.clone(),
            std::time::Duration::ZERO,
            16,
            DEVICE,
        )
        .map(|_| ())
        .expect_err("must reject");
        assert!(err.to_string().contains("pollInterval must be positive"));

        let err = SignalPollingSource::new(
            ctx.clone(),
            port.clone(),
            clock.clone(),
            std::time::Duration::from_secs(1),
            0,
            DEVICE,
        )
        .map(|_| ())
        .expect_err("must reject");
        assert!(err.to_string().contains("claimLimit must be positive"));

        let err = SignalPollingSource::new(
            ctx,
            port,
            clock,
            std::time::Duration::from_secs(1),
            16,
            "  ",
        )
        .map(|_| ())
        .expect_err("must reject");
        assert!(err.to_string().contains("deviceId must be non-blank"));
    }

    // ---------- Rust 独有防线（D3 循环机器，Java 无对应用例） ----------

    #[tokio::test]
    async fn tokio_loop_polls_and_forwards_values() {
        let port = Arc::new(FakePort::new(values(&[(URI, 31.0)]), observed()));
        let ctx = Arc::new(RecordingContext::new(uris(&[URI])));
        let source = new_source(port, ctx.clone());

        source.start();
        let mut forwarded = false;
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while ctx.device_id().is_none() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            forwarded = true;
        })
        .await;
        assert!(forwarded, "循环首个 tick 应查询并转发信号值");
        assert_eq!(ctx.limit(), Some(16));

        source.stop();
        source.await_stop(std::time::Duration::from_secs(2)).await;
    }
}
