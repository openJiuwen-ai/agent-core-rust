//! 时钟注入（design D9）与触发源（Java `trigger.source` 包）。
//!
//! - T08 批次先落 [`Clock`] trait 族——[`TriggerDefinitionValidator`]
//!   （`trigger/validation/`）的构造注入依赖它：Java 侧直接用 JDK
//!   `java.time.Clock`，Rust 无对应物，按 D9 以自定义 trait 平移。
//! - T13 批次落时间源（`time` 模块：[`TimeSource`] /
//!   [`ScheduledTimeSource`] + [`TimeSourceContext`] /
//!   [`StoreBackedTimeSourceContext`]——wake-up 循环按 D3 以 tokio 任务
//!   承载，`tick(now)` 保留可测单步）。
//! - T14 批次落信号轮询源（`signal` 模块：[`SignalPollingSource`] +
//!   [`SignalSourceContext`] / [`StoreBackedSignalSourceContext`]）与
//!   感知事件源（`perception` 模块：[`EventSource`] /
//!   [`CallbackEventSource`] + [`EventSourceContext`] /
//!   [`StoreBackedEventSourceContext`]）——与时间源同构的 D3 循环
//!   （`select!` + watch）与可测单步。
//!
//! 确定性原则（design 事实 5）：所有 now 决策来自注入的 [`Clock`]，
//! 不依赖 tokio 真实时钟做逻辑决策；仅 sleep 用 tokio 时间。
//!
//! [`TriggerDefinitionValidator`]: crate::awareness::trigger::validation::TriggerDefinitionValidator

mod perception;
mod signal;
mod time;

pub use perception::{
    CallbackEventSource, EventSource, EventSourceContext, StoreBackedEventSourceContext,
    DEFAULT_EVENT_FANOUT_LIMIT,
};
pub use signal::{SignalPollingSource, SignalSourceContext, StoreBackedSignalSourceContext};
pub use time::{ScheduledTimeSource, StoreBackedTimeSourceContext, TimeSource, TimeSourceContext};

use chrono::{DateTime, Utc};
use std::sync::{Arc, Mutex};

/// 逻辑时钟端口（Java `java.time.Clock` 的对应物，design D9）。
///
/// `Send + Sync` 上界沿用仓内并发 port 惯例（T16 的 `TriggerRuntime`
/// 将在 tokio 任务间共享同一时钟实例）。
pub trait Clock: Send + Sync {
    /// 当前时刻（Java `Clock.instant()`）。
    fn now(&self) -> DateTime<Utc>;
}

/// `Arc<dyn Clock>` 自身实现 [`Clock`]`——T16 的 `TriggerRuntime` 以
/// `TriggerDefinitionValidator<Arc<dyn Clock>>` 为字段类型（泛型承载需要
/// 一个可命名的 dyn 时钟具体类型）。
impl Clock for Arc<dyn Clock> {
    fn now(&self) -> DateTime<Utc> {
        (**self).now()
    }
}

/// 恒定时钟（Java `Clock.fixed(instant, zone)`——zone 在此无意义，
/// `Clock` 端口只取 instant）。测试与确定性回放的主力。
#[derive(Clone, Copy, Debug)]
pub struct FixedClock {
    now: DateTime<Utc>,
}

impl FixedClock {
    pub fn new(now: DateTime<Utc>) -> Self {
        Self { now }
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.now
    }
}

/// 系统时钟（Java `Clock.systemUTC()`）。
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// 可变时钟（Java test-support `MutableClock` 的对应物）。
///
/// `set_instant` / `advance` 提供确定性时间推进，让 schedule / worker
/// 逻辑不靠 `Thread::sleep` 或真实墙钟也能被测到。Java 的 `volatile`
/// 字段 → `Mutex` + `Send + Sync`（仓内并发 port 惯例）。
#[derive(Debug)]
pub struct MutableClock {
    now: Mutex<DateTime<Utc>>,
}

impl MutableClock {
    pub fn new(start: DateTime<Utc>) -> Self {
        Self {
            now: Mutex::new(start),
        }
    }

    /// Java `setInstant(Instant)`。
    pub fn set_instant(&self, instant: DateTime<Utc>) {
        *self.now.lock().expect("mutable clock lock") = instant;
    }

    /// Java `advance(Duration)`：前进并返回新时刻。
    pub fn advance(&self, duration: chrono::Duration) -> DateTime<Utc> {
        let mut now = self.now.lock().expect("mutable clock lock");
        *now += duration;
        *now
    }
}

impl Clock for MutableClock {
    fn now(&self) -> DateTime<Utc> {
        *self.now.lock().expect("mutable clock lock")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn instant(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_785_000_000 + secs, 0).unwrap()
    }

    #[test]
    fn fixed_clock_now_is_constant() {
        let clock = FixedClock::new(instant(0));
        assert_eq!(Clock::now(&clock), instant(0));
        assert_eq!(Clock::now(&clock), instant(0));
    }

    #[test]
    fn system_clock_now_advances() {
        // 冒烟：两次取值都在「今天」附近且不倒退（真实时钟，无精确断言）。
        let first = SystemClock.now();
        let second = SystemClock.now();
        assert!(second >= first);
    }

    #[test]
    fn mutable_clock_set_and_advance() {
        // Java MutableClock 语义：setInstant 覆盖、advance 前进并返回新值。
        let clock = MutableClock::new(instant(0));
        assert_eq!(Clock::now(&clock), instant(0));

        clock.set_instant(instant(600));
        assert_eq!(Clock::now(&clock), instant(600));

        let advanced = clock.advance(chrono::Duration::seconds(300));
        assert_eq!(advanced, instant(900));
        assert_eq!(Clock::now(&clock), instant(900));
    }
}
