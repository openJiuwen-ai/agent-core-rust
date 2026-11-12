//! 聚合执行策略（Java `com.openjiuwen.core.awareness.trigger.composite.AggregateExecutionPolicy`）。
//!
//! Java 在 composite 包，但被 model 的 `AllOfCondition` / `AnyOfCondition`
//! 默认构造依赖（`immediateEdge()`），故作为 model 伴生数据随 T04 先行落地；
//! T06 的组合求值器消费它。

use serde::{Deserialize, Serialize};

use crate::awareness::errors::AwarenessError;

/// 聚合边沿策略（Java `AggregateExecutionPolicy.Strategy`；wire 名保持
/// Java enum 名）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AggregateStrategy {
    /// 每个 false→true 迁移触发一次（回到 false/unknown 后重臂）。
    Edge,
    /// 保持 true 期间重复触发，按 `cooldown_ms` 节流（必填）。
    Periodic,
}

/// 整表达式执行策略（Java `AggregateExecutionPolicy` record）。
///
/// `sustained_for_ms` 去抖上升沿（复合条件须保持 TRUE 整段时间才触发）；
/// 缺省 = 立即。`cooldown_ms` 仅 `Periodic` 必填；`Edge` 缺省 = 触发后
/// 立即重臂。两 Duration 一律为正。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregateExecutionPolicy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sustained_for_ms: Option<i64>,
    strategy: AggregateStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cooldown_ms: Option<i64>,
}

impl Default for AggregateExecutionPolicy {
    /// 默认 = immediate edge（与 Java 缺省策略一致）。
    fn default() -> Self {
        Self::immediate_edge()
    }
}

impl AggregateExecutionPolicy {
    /// 校验构造（Java 紧凑构造器的 `IllegalArgumentException` → `Err`）。
    pub fn new(
        sustained_for_ms: Option<i64>,
        strategy: AggregateStrategy,
        cooldown_ms: Option<i64>,
    ) -> Result<Self, AwarenessError> {
        if sustained_for_ms.is_some_and(|ms| ms <= 0) {
            return Err(AwarenessError::InvalidContract(
                "sustainedFor must be positive".into(),
            ));
        }
        if cooldown_ms.is_some_and(|ms| ms <= 0) {
            return Err(AwarenessError::InvalidContract(
                "cooldown must be positive".into(),
            ));
        }
        if strategy == AggregateStrategy::Periodic && cooldown_ms.is_none() {
            return Err(AwarenessError::InvalidContract(
                "cooldown is required for PERIODIC strategy".into(),
            ));
        }
        Ok(Self {
            sustained_for_ms,
            strategy,
            cooldown_ms,
        })
    }

    /// `AggregateExecutionPolicy.immediateEdge()`——`AllOf` / `AnyOf` 的默认策略。
    pub fn immediate_edge() -> Self {
        Self {
            sustained_for_ms: None,
            strategy: AggregateStrategy::Edge,
            cooldown_ms: None,
        }
    }

    /// serde variant 字段缺省钩子（`AllOf` / `AnyOf` 的 `executionPolicy`）。
    pub(crate) fn immediate_edge_default() -> Self {
        Self::immediate_edge()
    }

    pub fn sustained_for_ms(&self) -> Option<i64> {
        self.sustained_for_ms
    }

    pub fn strategy(&self) -> AggregateStrategy {
        self.strategy
    }

    pub fn cooldown_ms(&self) -> Option<i64> {
        self.cooldown_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn immediate_edge_is_the_null_policy() {
        let policy = AggregateExecutionPolicy::immediate_edge();
        assert_eq!(policy.strategy(), AggregateStrategy::Edge);
        assert_eq!(policy.sustained_for_ms(), None);
        assert_eq!(policy.cooldown_ms(), None);
    }

    #[test]
    fn edge_policy_keeps_durations() {
        // Java AnyOfConditionTest.twoArgConstructorPreservesExecutionPolicy 的
        // 策略值：sustainedFor=2s EDGE / cooldown=None。
        let policy = AggregateExecutionPolicy::new(Some(2_000), AggregateStrategy::Edge, None)
            .expect("valid edge policy");
        assert_eq!(policy.sustained_for_ms(), Some(2_000));
        assert_eq!(policy.strategy(), AggregateStrategy::Edge);
        assert_eq!(policy.cooldown_ms(), None);
    }

    #[test]
    fn periodic_requires_cooldown() {
        assert!(AggregateExecutionPolicy::new(None, AggregateStrategy::Periodic, None).is_err());
        assert!(
            AggregateExecutionPolicy::new(None, AggregateStrategy::Periodic, Some(300_000)).is_ok()
        );
    }

    #[test]
    fn non_positive_durations_are_rejected() {
        assert!(AggregateExecutionPolicy::new(Some(0), AggregateStrategy::Edge, None).is_err());
        assert!(AggregateExecutionPolicy::new(Some(-1), AggregateStrategy::Edge, None).is_err());
        assert!(AggregateExecutionPolicy::new(None, AggregateStrategy::Periodic, Some(0)).is_err());
        assert!(
            AggregateExecutionPolicy::new(None, AggregateStrategy::Periodic, Some(-60_000))
                .is_err()
        );
    }
}
