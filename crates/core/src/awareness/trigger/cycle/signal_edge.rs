//! 信号边沿状态（Java `SignalEdgeState` + `InMemorySignalEdgeState`）。

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::{DateTime, Utc};

use crate::awareness::trigger::model::{SignalExecutionStrategy, TriggerCondition};

/// 信号阈值任务的触发判定协作者（Java `SignalEdgeState` 接口）。
///
/// 决定一次轮询求值是否应产生 run。有状态：按任务在内存跟踪瞬态状态，
/// 由 store 在其加锁的物化路径内咨询（Java javadoc 同语义）。
///
/// EDGE：false→true 迁移触发一次（可选 `sustained_for` 去抖、跨迁移
/// `cooldown` 节流）；PERIODIC：条件保持 true 期间重复触发、按
/// `cooldown` 节流。`false` 求值清除该任务的边沿状态（重臂），下一次
/// 上升沿可再次触发。
pub trait SignalEdgeState: Send + Sync {
    /// `condition` 必须是 `TriggerCondition::SignalThreshold` 变体——Java
    /// 以 `SignalThresholdCondition` 静态类型约束入参，Rust enum 收敛后
    /// 由运行时变体检查承担（其他变体 = 调用方 bug → panic）。
    fn should_fire(
        &self,
        trigger_id: &str,
        currently_true: bool,
        observed_at: DateTime<Utc>,
        condition: &TriggerCondition,
    ) -> bool;
}

/// 内存实现（Java `InMemorySignalEdgeState`）。
///
/// 按任务维护三张 map：`condition_true_since`（上升沿基线，false 清除）、
/// `fired_this_edge`（EDGE 本沿是否已触发，false 清除）、`last_fired_at`
///（冷却参照，仅 `false` 求值**不**清除——快速再起仍受节流）。重启丢失
/// ——信号边沿跟踪天然瞬态，全新启动等价于全部重臂。
#[derive(Debug, Default)]
pub struct InMemorySignalEdgeState {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    condition_true_since: HashMap<String, DateTime<Utc>>,
    last_fired_at: HashMap<String, DateTime<Utc>>,
    fired_this_edge: HashMap<String, bool>,
}

impl InMemorySignalEdgeState {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SignalEdgeState for InMemorySignalEdgeState {
    fn should_fire(
        &self,
        trigger_id: &str,
        currently_true: bool,
        observed_at: DateTime<Utc>,
        condition: &TriggerCondition,
    ) -> bool {
        let (sustained_for_ms, execution_strategy, cooldown_ms) =
            signal_threshold_fields(condition);
        let mut inner = self.inner.lock().expect("signal edge state lock");
        if !currently_true {
            inner.condition_true_since.remove(trigger_id);
            inner.fired_this_edge.remove(trigger_id);
            return false;
        }
        let true_since = *inner
            .condition_true_since
            .entry(trigger_id.to_owned())
            .or_insert(observed_at);
        if let Some(sustained_for) = sustained_for_ms {
            if observed_at - true_since < chrono::Duration::milliseconds(sustained_for) {
                return false;
            }
        }
        if execution_strategy == SignalExecutionStrategy::Edge {
            if inner.fired_this_edge.get(trigger_id).copied() == Some(true) {
                return false;
            }
            if !cooldown_elapsed(&inner.last_fired_at, trigger_id, observed_at, cooldown_ms) {
                return false;
            }
            inner.fired_this_edge.insert(trigger_id.to_owned(), true);
            inner
                .last_fired_at
                .insert(trigger_id.to_owned(), observed_at);
            return true;
        }
        // PERIODIC —— cooldown 由模型紧凑构造器契约保证必填。
        if !cooldown_elapsed(&inner.last_fired_at, trigger_id, observed_at, cooldown_ms) {
            return false;
        }
        inner
            .last_fired_at
            .insert(trigger_id.to_owned(), observed_at);
        true
    }
}

/// Java `cooldownElapsed`：无 cooldown 直接放行；参照 `last_fired_at`，
/// 距上次触发不足 cooldown 则节流。
fn cooldown_elapsed(
    last_fired_at: &HashMap<String, DateTime<Utc>>,
    trigger_id: &str,
    observed_at: DateTime<Utc>,
    cooldown_ms: Option<i64>,
) -> bool {
    let Some(cooldown) = cooldown_ms else {
        return true;
    };
    match last_fired_at.get(trigger_id) {
        None => true,
        Some(last) => observed_at - *last >= chrono::Duration::milliseconds(cooldown),
    }
}

/// 提取信号阈值条件的时序三元组（非 `SignalThreshold` 变体 → 调用方 bug）。
fn signal_threshold_fields(
    condition: &TriggerCondition,
) -> (Option<i64>, SignalExecutionStrategy, Option<i64>) {
    let TriggerCondition::SignalThreshold {
        sustained_for_ms,
        execution_strategy,
        cooldown_ms,
        ..
    } = condition
    else {
        panic!(
            "SignalEdgeState::should_fire requires the SignalThreshold variant, got {}",
            crate::awareness::trigger::composite::java_type_name(condition),
        )
    };
    (*sustained_for_ms, *execution_strategy, *cooldown_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::trigger::model::SignalOperator;

    const URI: &str = "car://Vehicle/Cabin/Climate/InteriorTemperature";

    fn t0() -> DateTime<Utc> {
        "2026-09-01T12:30:00Z".parse().expect("valid instant")
    }

    fn secs(n: i64) -> chrono::Duration {
        chrono::Duration::seconds(n)
    }

    fn edge(sustained_for_ms: Option<i64>, cooldown_ms: Option<i64>) -> TriggerCondition {
        TriggerCondition::signal_threshold(
            URI,
            SignalOperator::Gt,
            30.0,
            sustained_for_ms,
            SignalExecutionStrategy::Edge,
            cooldown_ms,
        )
        .expect("valid signal condition")
    }

    fn periodic(cooldown_ms: i64) -> TriggerCondition {
        TriggerCondition::signal_threshold(
            URI,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Periodic,
            Some(cooldown_ms),
        )
        .expect("valid signal condition")
    }

    #[test]
    fn edge_fires_once_on_rising_edge_and_blocks_while_true() {
        let state = InMemorySignalEdgeState::new();
        let condition = edge(None, None);
        assert!(state.should_fire("t1", true, t0(), &condition));
        assert!(!state.should_fire("t1", true, t0() + secs(1), &condition));
        assert!(!state.should_fire("t1", true, t0() + secs(2), &condition));
    }

    #[test]
    fn edge_re_arms_after_false_and_fires_on_next_rise() {
        let state = InMemorySignalEdgeState::new();
        let condition = edge(None, None);
        assert!(state.should_fire("t1", true, t0(), &condition));
        assert!(!state.should_fire("t1", false, t0() + secs(1), &condition));
        assert!(state.should_fire("t1", true, t0() + secs(2), &condition));
    }

    #[test]
    fn edge_sustained_for_debounces_rising_edge() {
        let state = InMemorySignalEdgeState::new();
        let condition = edge(Some(3_000), None);
        assert!(!state.should_fire("t1", true, t0(), &condition));
        assert!(!state.should_fire("t1", true, t0() + secs(2), &condition));
        assert!(state.should_fire("t1", true, t0() + secs(3), &condition));
        assert!(!state.should_fire("t1", true, t0() + secs(4), &condition));
    }

    #[test]
    fn edge_sustained_for_resets_when_condition_goes_false() {
        let state = InMemorySignalEdgeState::new();
        let condition = edge(Some(3_000), None);
        state.should_fire("t1", true, t0(), &condition);
        state.should_fire("t1", true, t0() + secs(1), &condition);
        // 去抖窗未满即转 false → 基线重置。
        assert!(!state.should_fire("t1", false, t0() + secs(2), &condition));
        // 再上升必须重新累计完整 sustainedFor。
        assert!(!state.should_fire("t1", true, t0() + secs(3), &condition));
        assert!(state.should_fire("t1", true, t0() + secs(6), &condition));
    }

    #[test]
    fn edge_cooldown_blocks_rapid_re_rise() {
        let state = InMemorySignalEdgeState::new();
        let condition = edge(None, Some(10_000));
        assert!(state.should_fire("t1", true, t0(), &condition));
        assert!(!state.should_fire("t1", false, t0() + secs(1), &condition));
        assert!(!state.should_fire("t1", true, t0() + secs(2), &condition));
        assert!(state.should_fire("t1", true, t0() + secs(11), &condition));
    }

    #[test]
    fn periodic_fires_on_cooldown_intervals() {
        let state = InMemorySignalEdgeState::new();
        let condition = periodic(300_000);
        assert!(state.should_fire("t1", true, t0(), &condition));
        assert!(!state.should_fire("t1", true, t0() + secs(60), &condition));
        assert!(!state.should_fire("t1", true, t0() + secs(240), &condition));
        assert!(state.should_fire("t1", true, t0() + secs(300), &condition));
        assert!(!state.should_fire("t1", true, t0() + secs(540), &condition));
        assert!(state.should_fire("t1", true, t0() + secs(600), &condition));
    }

    #[test]
    fn periodic_false_resets_but_cooldown_still_references_last_fire() {
        let state = InMemorySignalEdgeState::new();
        let condition = periodic(300_000);
        assert!(state.should_fire("t1", true, t0(), &condition));
        assert!(!state.should_fire("t1", false, t0() + secs(10), &condition));
        // 冷却窗内再上升 → 节流。
        assert!(!state.should_fire("t1", true, t0() + secs(11), &condition));
        // 原冷却期满后 → 触发。
        assert!(state.should_fire("t1", true, t0() + secs(301), &condition));
    }

    #[test]
    fn state_is_tracked_per_task() {
        let state = InMemorySignalEdgeState::new();
        let condition = edge(None, None);
        assert!(state.should_fire("t1", true, t0(), &condition));
        assert!(state.should_fire("t2", true, t0(), &condition));
        assert!(!state.should_fire("t1", true, t0() + secs(1), &condition));
        assert!(!state.should_fire("t2", true, t0() + secs(1), &condition));
    }
}
