//! 感知事件源（Java `trigger.source.perception` 包：`EventSource` /
//! `EventSourceContext` / `StoreBackedEventSourceContext` /
//! `CallbackEventSource`，T14 批次）。
//!
//! 事件驱动的进入面：demo 宿主的 HTTP 回调端点直接调
//! [`CallbackEventSource::on_event`] 物化匹配的 [`TriggerRun`]。D8 的
//! 宿主端口形态：[`EventSource`] 是 trait（T16 的 `TriggerRuntime` 持有
//! 它，缺省用 no-op 源），core 内的默认实现即本模块的
//! [`CallbackEventSource`]。
//!
//! Java `onEvent` 的 null 事件静默忽略分支不可表达（Rust 入参为
//! `&InformationEvent`，非空由类型系统承载；Java 的对应测试
//! `nullEventIsIgnored` 随之不可迁移，T06/T07 的 NPE 用例同款处理）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::awareness::errors::AwarenessError;
use crate::awareness::information::InformationEvent;
use crate::awareness::trigger::model::TriggerRun;
use crate::awareness::trigger::store::TriggerStore;

/// 扇出上限默认值：单事件一次物化至多产出的 run 数（Java
/// `CallbackEventSource` 构造器缺省的 16 魔数；design §4.3 有意保留同值
/// 并提为具名常量）。
pub const DEFAULT_EVENT_FANOUT_LIMIT: usize = 16;

/// 感知事件源端口（Java `perception.EventSource` interface；design D8 的
/// 宿主面——T16 `TriggerRuntime` 以 `Arc<dyn EventSource>` 持有）。
pub trait EventSource: Send + Sync {
    fn start(&self);

    fn stop(&self);

    /// 事件进入面（demo 宿主的回调端点调用）。
    fn on_event(&self, event: &InformationEvent);
}

/// 事件源取用的窄视图（Java `perception.EventSourceContext` interface）。
pub trait EventSourceContext: Send + Sync {
    /// 把匹配 `EventCondition` 的定义物化为 ACCEPTED run
    /// （`event:{eventId}:trigger:{triggerId}` 幂等键，同一事件绝不重复）。
    fn materialize_event(
        &self,
        event: &InformationEvent,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError>;
}

/// [`EventSourceContext`] 的 [`TriggerStore`] 薄适配（Java
/// `StoreBackedEventSourceContext`）。
pub struct StoreBackedEventSourceContext {
    store: Arc<dyn TriggerStore>,
}

impl StoreBackedEventSourceContext {
    /// Java `requireNonNull(store, "store")` → Rust 类型系统免除。
    pub fn new(store: Arc<dyn TriggerStore>) -> Self {
        Self { store }
    }
}

impl EventSourceContext for StoreBackedEventSourceContext {
    fn materialize_event(
        &self,
        event: &InformationEvent,
        limit: usize,
    ) -> Result<Vec<TriggerRun>, AwarenessError> {
        self.store.materialize_event(event, limit)
    }
}

/// 回调式事件源（Java `CallbackEventSource`，final class）：接收
/// `InformationEvent` 并经 [`EventSourceContext`] 物化匹配的
/// [`TriggerRun`]。
///
/// 未 start 时事件被静默丢弃（Java `volatile boolean started` 同语义）；
/// 物化失败不向调用方传播（HTTP 回调端点不能因 store 瞬态故障而 500，
/// log 后吞掉——Java 同款）。
pub struct CallbackEventSource {
    context: Arc<dyn EventSourceContext>,
    limit: usize,
    /// Java `volatile boolean started`。
    started: AtomicBool,
}

impl CallbackEventSource {
    /// Java `CallbackEventSource(context)`——扇出上限取
    /// [`DEFAULT_EVENT_FANOUT_LIMIT`]。
    pub fn new(context: Arc<dyn EventSourceContext>) -> Self {
        Self::with_limit(context, DEFAULT_EVENT_FANOUT_LIMIT)
    }

    /// Java `CallbackEventSource(context, limit)`（`Math.max(1, limit)`）。
    pub fn with_limit(context: Arc<dyn EventSourceContext>, limit: usize) -> Self {
        Self {
            context,
            limit: limit.max(1),
            started: AtomicBool::new(false),
        }
    }

    /// 源的扇出上限（测试 / 宿主观测面）。
    pub fn limit(&self) -> usize {
        self.limit
    }
}

impl EventSource for CallbackEventSource {
    fn start(&self) {
        self.started.store(true, Ordering::Release);
        log::info!("[event-source] started");
    }

    fn stop(&self) {
        self.started.store(false, Ordering::Release);
        log::info!("[event-source] stopped");
    }

    fn on_event(&self, event: &InformationEvent) {
        if !self.started.load(Ordering::Acquire) {
            return;
        }
        log::info!(
            "[event-source] received event={} type={} device={}",
            event.event_id(),
            event.event_type(),
            event.device_id()
        );
        match self.context.materialize_event(event, self.limit) {
            Ok(created) if created.is_empty() => {
                log::debug!(
                    "[event-source] no matching definitions for event {}",
                    event.event_id()
                );
            }
            Ok(created) => {
                log::info!(
                    "[event-source] created {} run(s) for event {}",
                    created.len(),
                    event.event_id()
                );
            }
            // Java catch RuntimeException → LOG.error（回调端点不得 500）。
            Err(err) => {
                log::error!(
                    "[event-source] failed to materialize event {}: {err}",
                    event.event_id()
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::trigger::model::{AgentAction, TriggerAction, TriggerRunStatus};
    use chrono::{DateTime, TimeZone, Utc};
    use std::collections::HashMap;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex;

    fn occurred_at() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap()
    }

    /// Java `testEvent(eventId)`：subject="subj"、oldValue=false、
    /// newValue=true、attributes 空。
    fn test_event(event_id: &str) -> InformationEvent {
        InformationEvent::new(
            event_id,
            "driving.started",
            "dev-1",
            Some("subj".to_owned()),
            Some(serde_json::Value::Bool(false)),
            Some(serde_json::Value::Bool(true)),
            occurred_at(),
            None,
            HashMap::new(),
        )
        .expect("valid event")
    }

    /// 计数 + 可编程失败 / 返回值的上下文（Java 测试的 lambda 对应物）。
    struct CountingContext {
        calls: AtomicUsize,
        fail: bool,
        runs: Mutex<Vec<TriggerRun>>,
    }

    impl CountingContext {
        fn empty() -> Self {
            Self {
                calls: AtomicUsize::new(0),
                fail: false,
                runs: Mutex::new(Vec::new()),
            }
        }

        fn failing() -> Self {
            Self {
                calls: AtomicUsize::new(0),
                fail: true,
                runs: Mutex::new(Vec::new()),
            }
        }

        fn returning(runs: Vec<TriggerRun>) -> Self {
            Self {
                calls: AtomicUsize::new(0),
                fail: false,
                runs: Mutex::new(runs),
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::Relaxed)
        }
    }

    impl EventSourceContext for CountingContext {
        fn materialize_event(
            &self,
            _event: &InformationEvent,
            _limit: usize,
        ) -> Result<Vec<TriggerRun>, AwarenessError> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            if self.fail {
                return Err(AwarenessError::InvalidContract("boom".into()));
            }
            Ok(self.runs.lock().unwrap().clone())
        }
    }

    // Java 的 `nullEventIsIgnored` 用例不可表达：`on_event` 入参为
    // `&InformationEvent`，null 静默忽略分支由类型系统消除（模块文档）。

    #[test]
    fn start_enables_event_processing() {
        // Java: startEnablesEventProcessing
        let ctx = Arc::new(CountingContext::empty());
        let source = CallbackEventSource::new(ctx.clone());
        source.on_event(&test_event("e1"));
        assert_eq!(ctx.calls(), 0, "should not process before start");
        source.start();
        source.on_event(&test_event("e2"));
        assert_eq!(ctx.calls(), 1);
    }

    #[test]
    fn stop_disables_event_processing() {
        // Java: stopDisablesEventProcessing
        let ctx = Arc::new(CountingContext::empty());
        let source = CallbackEventSource::new(ctx.clone());
        source.start();
        source.on_event(&test_event("e1"));
        assert_eq!(ctx.calls(), 1);
        source.stop();
        source.on_event(&test_event("e2"));
        assert_eq!(ctx.calls(), 1, "should not process after stop");
    }

    #[test]
    fn context_exception_does_not_propagate() {
        // Java: contextExceptionDoesNotPropagate —— 回调端点不能因 store
        // 瞬态故障 500。
        let ctx = Arc::new(CountingContext::failing());
        let source = CallbackEventSource::new(ctx.clone());
        source.start();
        // 不 panic 即通过（Java assertDoesNotThrow）；顺带断言确实进入了
        // 上下文。
        source.on_event(&test_event("e1"));
        assert_eq!(ctx.calls(), 1);
    }

    #[test]
    fn returns_created_runs() {
        // Java: returnsCreatedRuns —— 原用例仅调用不断言；此处补「上下文
        // 确被调用」防线（构造 16 参 TriggerRun 的伴生面照 Java 走到）。
        let run = TriggerRun::new(
            "run-1",
            "t1",
            "occ-1",
            "owner",
            "dev",
            TriggerAction::Agent(AgentAction::new("sa://x", HashMap::new())),
            TriggerRunStatus::Accepted,
            1,
            false,
            occurred_at(),
            None,
            None,
            None,
            None,
            None,
            None,
        );
        let ctx = Arc::new(CountingContext::returning(vec![run]));
        let source = CallbackEventSource::new(ctx.clone());
        source.start();
        source.on_event(&test_event("e1"));
        assert_eq!(ctx.calls(), 1);
    }

    #[test]
    fn default_limit_is_sixteen_and_clamped_to_one() {
        // Java 构造器缺省 16 / Math.max(1, limit)（Rust 补防线，design
        // §4.3 的具名常量断言）。
        let ctx = Arc::new(CountingContext::empty());
        assert_eq!(
            CallbackEventSource::new(ctx.clone()).limit(),
            DEFAULT_EVENT_FANOUT_LIMIT
        );
        assert_eq!(DEFAULT_EVENT_FANOUT_LIMIT, 16);
        assert_eq!(CallbackEventSource::with_limit(ctx.clone(), 0).limit(), 1);
        assert_eq!(CallbackEventSource::with_limit(ctx, 99).limit(), 99);
    }
}
