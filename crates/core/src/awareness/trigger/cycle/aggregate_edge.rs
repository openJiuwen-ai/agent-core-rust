//! 聚合边沿状态（Java `AggregateEdgeState` + `InMemoryAggregateEdgeState`）。

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::{DateTime, Utc};

use crate::awareness::trigger::composite::Truth;
use crate::awareness::trigger::model::{AggregateExecutionPolicy, AggregateStrategy};

/// 复合条件（AllOf）的触发判定协作者（Java `AggregateEdgeState` 接口）。
///
/// 封装 [`AggregateExecutionPolicy`] 定义的整表达式 EDGE / PERIODIC 语义：
/// EDGE 每个 false→true 迁移触发一次（复合回到 false/unknown 后重臂，
/// 可选 `sustained_for` 去抖、跨迁移 `cooldown` 节流）；PERIODIC 复合
/// 保持 true 期间重复触发、按必填 `cooldown` 节流。
///
/// `Truth::False` 与 `Truth::Unknown` 都重臂边沿：清除 `true_since` 基线
/// 与已触发标志，但**不清除** `last_fired_at`——之后的再上升仍须尊重以
/// 最近一次触发为参照的冷却。这是设计文档的严格读法：缺失/过期事实重臂
/// 边沿，但不让条件静默逃脱冷却节流。
///
/// 这是 [`SignalEdgeState`](crate::awareness::trigger::cycle::SignalEdgeState)
/// 的聚合层对应物：信号层协作者只看到布尔 `currently_true`，聚合层协作者
/// 消费无状态求值器发出的三值 [`Truth`]。
pub trait AggregateEdgeState: Send + Sync {
    /// `state_key` 是复合求值键（通常 `triggerId + "#" + conditionRevision`），
    /// 限定一条逻辑边沿流。
    fn should_fire(
        &self,
        state_key: &str,
        truth: Truth,
        observed_at: DateTime<Utc>,
        policy: &AggregateExecutionPolicy,
    ) -> bool;

    /// 彻底丢弃该键的全部瞬态状态（含冷却历史）。用于所属任务被删除、
    /// 禁用或条件 revision 变化导致旧求值键退役时。
    fn clear(&self, state_key: &str);
}

/// 内存实现（Java `InMemoryAggregateEdgeState`）。
///
/// 按 `state_key` 维护三张 map：`true_since`（复合保持 TRUE 的最早时刻，
/// FALSE/UNKNOWN 与 [`AggregateEdgeState::clear`] 清除）、`fired_this_edge`
///（EDGE 任务本上升沿是否已触发，同前两者清除）、`last_fired_at`（上次
/// 触发时刻，冷却参照，**仅** `clear` 清除——FALSE/UNKNOWN 求值刻意保留，
/// 快速再起不能逃脱冷却节流）。重启丢失——全新启动等价于全部重臂。
#[derive(Debug, Default)]
pub struct InMemoryAggregateEdgeState {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    true_since: HashMap<String, DateTime<Utc>>,
    last_fired_at: HashMap<String, DateTime<Utc>>,
    fired_this_edge: HashMap<String, bool>,
}

impl InMemoryAggregateEdgeState {
    pub fn new() -> Self {
        Self::default()
    }
}

impl AggregateEdgeState for InMemoryAggregateEdgeState {
    fn should_fire(
        &self,
        state_key: &str,
        truth: Truth,
        observed_at: DateTime<Utc>,
        policy: &AggregateExecutionPolicy,
    ) -> bool {
        let mut inner = self.inner.lock().expect("aggregate edge state lock");
        if truth != Truth::True {
            // 重臂：清上升沿基线与已触发标志，保留 last_fired_at ——
            // 冷却仍节流快速再起。
            inner.true_since.remove(state_key);
            inner.fired_this_edge.remove(state_key);
            return false;
        }
        let since = *inner
            .true_since
            .entry(state_key.to_owned())
            .or_insert(observed_at);
        if let Some(sustained_for) = policy.sustained_for_ms() {
            if observed_at - since < chrono::Duration::milliseconds(sustained_for) {
                return false;
            }
        }
        if policy.strategy() == AggregateStrategy::Edge {
            if inner.fired_this_edge.get(state_key).copied() == Some(true) {
                return false;
            }
            if !cooldown_elapsed(
                &inner.last_fired_at,
                state_key,
                observed_at,
                policy.cooldown_ms(),
            ) {
                return false;
            }
            inner.fired_this_edge.insert(state_key.to_owned(), true);
            inner
                .last_fired_at
                .insert(state_key.to_owned(), observed_at);
            return true;
        }
        // PERIODIC —— cooldown 由策略紧凑构造器契约保证必填。
        if !cooldown_elapsed(
            &inner.last_fired_at,
            state_key,
            observed_at,
            policy.cooldown_ms(),
        ) {
            return false;
        }
        inner
            .last_fired_at
            .insert(state_key.to_owned(), observed_at);
        true
    }

    fn clear(&self, state_key: &str) {
        let mut inner = self.inner.lock().expect("aggregate edge state lock");
        inner.true_since.remove(state_key);
        inner.last_fired_at.remove(state_key);
        inner.fired_this_edge.remove(state_key);
    }
}

/// Java `cooldownElapsed`：无 cooldown 直接放行；参照 `last_fired_at`，
/// 距上次触发不足 cooldown 则节流。
fn cooldown_elapsed(
    last_fired_at: &HashMap<String, DateTime<Utc>>,
    state_key: &str,
    observed_at: DateTime<Utc>,
    cooldown_ms: Option<i64>,
) -> bool {
    let Some(cooldown) = cooldown_ms else {
        return true;
    };
    match last_fired_at.get(state_key) {
        None => true,
        Some(last) => observed_at - *last >= chrono::Duration::milliseconds(cooldown),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> DateTime<Utc> {
        "2026-09-03T02:00:00Z".parse().expect("valid instant")
    }

    fn secs(n: i64) -> chrono::Duration {
        chrono::Duration::seconds(n)
    }

    fn edge(sustained_for_ms: Option<i64>, cooldown_ms: Option<i64>) -> AggregateExecutionPolicy {
        AggregateExecutionPolicy::new(sustained_for_ms, AggregateStrategy::Edge, cooldown_ms)
            .expect("valid edge policy")
    }

    fn periodic(cooldown_ms: i64) -> AggregateExecutionPolicy {
        AggregateExecutionPolicy::new(None, AggregateStrategy::Periodic, Some(cooldown_ms))
            .expect("valid periodic policy")
    }

    // ---------- EDGE immediate ----------

    #[test]
    fn edge_immediate_fires_once_on_rising_edge_and_blocks_while_true() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(None, None);
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(1), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(2), &policy));
    }

    // ---------- EDGE sustainedFor ----------

    #[test]
    fn edge_sustained_for_debounces_rising_edge_until_window_completes() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(Some(30_000), None);
        assert!(!state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(29), &policy));
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(30), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(31), &policy));
    }

    #[test]
    fn edge_sustained_for_resets_when_condition_goes_false() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(Some(30_000), None);
        state.should_fire("task-1", Truth::True, t0(), &policy);
        state.should_fire("task-1", Truth::True, t0() + secs(10), &policy);
        // 去抖窗未满即转 false → 基线重置。
        assert!(!state.should_fire("task-1", Truth::False, t0() + secs(11), &policy));
        // 再上升必须重新累计完整 sustainedFor。
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(12), &policy));
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(42), &policy));
    }

    // ---------- FALSE / UNKNOWN 重臂 ----------

    #[test]
    fn edge_re_arms_after_false_and_fires_on_next_rise() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(None, None);
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::False, t0() + secs(1), &policy));
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(2), &policy));
    }

    #[test]
    fn unknown_re_arms_the_edge_just_like_false() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(None, None);
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::Unknown, t0() + secs(1), &policy));
        // 再上升：边沿已重臂，新 true 应触发。
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(2), &policy));
    }

    #[test]
    fn false_or_unknown_does_not_clear_last_fired_at() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(None, Some(10_000));
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        // 经 UNKNOWN 重臂——但冷却历史保留。
        assert!(!state.should_fire("task-1", Truth::Unknown, t0() + secs(1), &policy));
        // 冷却窗内再上升 → 被 last_fired_at 挡下（而非已触发标志）。
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(2), &policy));
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(11), &policy));
    }

    #[test]
    fn false_also_preserves_last_fired_at_across_re_arm() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(None, Some(10_000));
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::False, t0() + secs(1), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(2), &policy));
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(11), &policy));
    }

    // ---------- EDGE cooldown ----------

    #[test]
    fn edge_cooldown_throttles_rapid_re_rise_after_false() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(None, Some(10_000));
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::False, t0() + secs(1), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(2), &policy));
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(11), &policy));
    }

    // ---------- PERIODIC ----------

    #[test]
    fn periodic_fires_on_cooldown_intervals_while_true() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = periodic(300_000);
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(60), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(240), &policy));
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(300), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(540), &policy));
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(600), &policy));
    }

    #[test]
    fn periodic_false_resets_sustained_but_cooldown_still_references_last_fire() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = periodic(300_000);
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::False, t0() + secs(10), &policy));
        // 冷却窗内再上升 → 节流。
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(11), &policy));
        // 原冷却期满后 → 触发。
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(301), &policy));
    }

    #[test]
    fn periodic_unknown_also_preserves_last_fired_at() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = periodic(300_000);
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::Unknown, t0() + secs(10), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(11), &policy));
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(301), &policy));
    }

    // ---------- 按 stateKey 隔离 ----------

    #[test]
    fn state_is_tracked_per_state_key() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(None, None);
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(state.should_fire("task-2", Truth::True, t0(), &policy));
        assert!(!state.should_fire("task-1", Truth::True, t0() + secs(1), &policy));
        assert!(!state.should_fire("task-2", Truth::True, t0() + secs(1), &policy));
    }

    // ---------- clear() ----------

    #[test]
    fn clear_removes_all_state_for_one_key_but_leaves_others_intact() {
        let state = InMemoryAggregateEdgeState::new();
        let policy = edge(None, Some(10_000));
        assert!(state.should_fire("task-1", Truth::True, t0(), &policy));
        assert!(state.should_fire("task-2", Truth::True, t0(), &policy));

        state.clear("task-1");

        // task-1 完全重置：无冷却历史，下次上升立即触发。
        assert!(state.should_fire("task-1", Truth::True, t0() + secs(1), &policy));
        // task-2 保留状态：仍处 T0 起算的冷却窗内，被挡下。
        assert!(!state.should_fire("task-2", Truth::True, t0() + secs(1), &policy));
    }

    #[test]
    fn clear_is_idempotent_on_unknown_key() {
        // 键从未被跟踪也不得抛错。
        let state = InMemoryAggregateEdgeState::new();
        state.clear("never-seen");
        state.clear("never-seen");
    }

    // ---------- 入参校验 ----------

    // Java shouldFireRejectsNullArguments / clearRejectsNullStateKey 的 NPE
    // 用例在 Rust 引用类型下不可表达（引用与 enum 值均不可空）。
}
