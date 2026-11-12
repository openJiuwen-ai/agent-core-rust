//! 无状态组合求值器（Java `CompositeConditionEvaluator`）。
//!
//! 对 `AllOfCondition` 在 [`ConditionFactSet`] 上求三值逻辑
//! TRUE/FALSE/UNKNOWN + 逐叶匹配理由；不维护任何边沿 / 持续 / 冷却状态
//! （那是 T07 `AggregateEdgeState` 的职责），不触 SQLite / HTTP，不改写
//! 传入的事实集或条件。
//!
//! 每个叶子经类型化的 [`InformationCapability`] 目录解析：
//! - `EventCondition` 经 `EventCapability` 映射：`STATE_TRANSITION` 叶把
//!   事实的 state 值与 `capability.state_value` 比较，state 事实缺失 →
//!   UNKNOWN（无法判定），值不匹配 → FALSE；`OCCURRENCE` 叶按能力的
//!   `occurrence_window` 检查最近发生事实，缺失或已过窗 → FALSE。
//!   subject / attributes 过滤只作用于 occurrence 事实——state 事实不
//!   携带 subject。
//! - `SignalThresholdCondition` 查轮询读数：缺失或不新鲜 → UNKNOWN，
//!   阈值不满足 → FALSE。
//! - `TimeWindowCondition` 用事实集的求值时刻而非墙钟（同一事实集任意
//!   时刻复算同结果）。
//!
//! 叶子结果按严格三值逻辑合并：任一 FALSE 支配出整体 FALSE；否则任一
//! UNKNOWN 出整体 UNKNOWN；全部 TRUE 才出 TRUE。整体 TRUE 时
//! `true_since` = 全部匹配叶 `observedAt` 的最大值——整表达式**同时**
//! 满足的最早时刻。

use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

use crate::awareness::errors::AwarenessError;
use crate::awareness::information::{EventCapability, EventSemanticKind, InformationCapability};
use crate::awareness::trigger::composite::evaluation::{CompositeEvaluation, Truth};
use crate::awareness::trigger::composite::fact_set::ConditionFactSet;
use crate::awareness::trigger::model::TriggerCondition;

use super::{
    event_leaf_id, java_double, java_duration_ms, java_instant, java_local_time,
    java_operator_name, java_type_name, render_java_map, render_scalar, time_window_leaf_id,
};

/// 叶子真值（Java 私有 enum `LeafTruth`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LeafTruth {
    True,
    False,
    Unknown,
}

impl LeafTruth {
    fn java_name(self) -> &'static str {
        match self {
            LeafTruth::True => "TRUE",
            LeafTruth::False => "FALSE",
            LeafTruth::Unknown => "UNKNOWN",
        }
    }
}

/// 单叶求值中间结果（Java 私有 record `LeafResult`）。
struct LeafResult {
    leaf_id: String,
    truth: LeafTruth,
    reason: String,
    observed_at: Option<DateTime<Utc>>,
}

impl LeafResult {
    /// Java 紧凑构造器不变式：TRUE 必带 `observed_at`，非 TRUE 必为空。
    fn new(
        leaf_id: String,
        truth: LeafTruth,
        reason: String,
        observed_at: Option<DateTime<Utc>>,
    ) -> Self {
        assert!(
            truth != LeafTruth::True || observed_at.is_some(),
            "observedAt must be present when leaf truth is TRUE",
        );
        assert!(
            truth == LeafTruth::True || observed_at.is_none(),
            "observedAt must be empty when leaf truth is {}",
            truth.java_name(),
        );
        Self {
            leaf_id,
            truth,
            reason,
            observed_at,
        }
    }
}

/// 无状态组合求值器（Java `CompositeConditionEvaluator`）。
#[derive(Debug, Default)]
pub struct CompositeConditionEvaluator;

impl CompositeConditionEvaluator {
    pub fn new() -> Self {
        Self
    }

    /// `evaluate(AllOfCondition, …)`：Java 以静态类型约束入参，Rust enum
    /// 收敛后由运行时变体检查承担（非 `AllOf` → `InvalidContract`）。
    pub fn evaluate(
        &self,
        condition: &TriggerCondition,
        capability: &InformationCapability,
        facts: &ConditionFactSet,
    ) -> Result<CompositeEvaluation, AwarenessError> {
        let TriggerCondition::AllOf { conditions, .. } = condition else {
            return Err(AwarenessError::InvalidContract(format!(
                "unsupported composite condition: {}",
                java_type_name(condition),
            )));
        };
        Ok(self.evaluate_leaves(conditions, capability, facts))
    }

    /// `evaluateAny(TriggerCondition, …)`：AllOf → [`Self::evaluate`]，
    /// AnyOf → [`Self::evaluate_any_of`]，其余 → `InvalidContract`。
    pub fn evaluate_any(
        &self,
        condition: &TriggerCondition,
        capability: &InformationCapability,
        facts: &ConditionFactSet,
    ) -> Result<CompositeEvaluation, AwarenessError> {
        match condition {
            TriggerCondition::AllOf { .. } => self.evaluate(condition, capability, facts),
            TriggerCondition::AnyOf { .. } => self.evaluate_any_of(condition, capability, facts),
            _ => Err(AwarenessError::InvalidContract(format!(
                "unsupported composite condition: {}",
                java_type_name(condition),
            ))),
        }
    }

    /// `evaluateAnyOf(AnyOfCondition, …)`。
    pub fn evaluate_any_of(
        &self,
        condition: &TriggerCondition,
        capability: &InformationCapability,
        facts: &ConditionFactSet,
    ) -> Result<CompositeEvaluation, AwarenessError> {
        let TriggerCondition::AnyOf { conditions, .. } = condition else {
            return Err(AwarenessError::InvalidContract(format!(
                "unsupported composite condition: {}",
                java_type_name(condition),
            )));
        };
        let results = conditions
            .iter()
            .map(|leaf| self.evaluate_leaf(leaf, capability, facts))
            .collect();
        Ok(Self::combine_any_of(results))
    }

    fn evaluate_leaves(
        &self,
        leaves: &[TriggerCondition],
        capability: &InformationCapability,
        facts: &ConditionFactSet,
    ) -> CompositeEvaluation {
        let results = leaves
            .iter()
            .map(|leaf| self.evaluate_leaf(leaf, capability, facts))
            .collect();
        Self::combine(results)
    }

    fn evaluate_leaf(
        &self,
        leaf: &TriggerCondition,
        capability: &InformationCapability,
        facts: &ConditionFactSet,
    ) -> LeafResult {
        match leaf {
            TriggerCondition::Event { .. } => self.evaluate_event(leaf, capability, facts),
            TriggerCondition::SignalThreshold { .. } => Self::evaluate_signal(leaf, facts),
            TriggerCondition::TimeWindow { .. } => Self::evaluate_time_window(leaf, facts),
            TriggerCondition::AnyOf { .. } => self.evaluate_any_of_leaf(leaf, capability, facts),
            _ => LeafResult::new(
                leaf_id(leaf),
                LeafTruth::Unknown,
                format!("unsupported leaf type: {}", java_type_name(leaf)),
                None,
            ),
        }
    }

    fn evaluate_event(
        &self,
        event: &TriggerCondition,
        capability: &InformationCapability,
        facts: &ConditionFactSet,
    ) -> LeafResult {
        let TriggerCondition::Event { event_type, .. } = event else {
            unreachable!("evaluate_event requires the Event variant");
        };
        let leaf = leaf_id(event);
        let Some(cap) = capability.event_capabilities().get(event_type) else {
            return LeafResult::new(
                leaf,
                LeafTruth::Unknown,
                format!("unknown event capability: {event_type}"),
                None,
            );
        };
        if cap.kind() == EventSemanticKind::StateTransition {
            Self::evaluate_state_event(cap, leaf, facts)
        } else {
            Self::evaluate_occurrence_event(event, cap, leaf, facts)
        }
    }

    fn evaluate_state_event(
        cap: &EventCapability,
        leaf_id: String,
        facts: &ConditionFactSet,
    ) -> LeafResult {
        // STATE_TRANSITION 的 state_key/state_value 由 EventCapability 构造校验
        // 保证必填；防御分支按「事实缺失 → UNKNOWN」降级。
        let state_key = cap.state_key().unwrap_or_default();
        let Some(fact) = facts.state(state_key) else {
            return LeafResult::new(
                leaf_id,
                LeafTruth::Unknown,
                format!("state fact missing for stateKey='{state_key}'"),
                None,
            );
        };
        let expected = cap.state_value().cloned().unwrap_or(Value::Null);
        if fact.value() != &expected {
            return LeafResult::new(
                leaf_id,
                LeafTruth::False,
                format!(
                    "state mismatch on '{state_key}': expected {}, got {}",
                    render_scalar(&expected),
                    render_scalar(fact.value()),
                ),
                None,
            );
        }
        LeafResult::new(
            leaf_id,
            LeafTruth::True,
            format!("state '{state_key}'={}", render_scalar(fact.value())),
            Some(fact.observed_at()),
        )
    }

    fn evaluate_occurrence_event(
        event: &TriggerCondition,
        cap: &EventCapability,
        leaf_id: String,
        facts: &ConditionFactSet,
    ) -> LeafResult {
        let TriggerCondition::Event {
            event_type,
            subject,
            attributes,
            ..
        } = event
        else {
            unreachable!("evaluate_occurrence_event requires the Event variant");
        };
        let Some(fact) = facts.occurrence(event_type) else {
            return LeafResult::new(
                leaf_id,
                LeafTruth::False,
                format!("occurrence missing for eventType='{event_type}'"),
                None,
            );
        };
        // OCCURRENCE 的 occurrence_window 由 EventCapability 构造校验保证必填。
        let window_ms = cap.occurrence_window_ms().unwrap_or(0);
        let expires_at = fact.occurred_at() + chrono::Duration::milliseconds(window_ms);
        if facts.evaluation_instant() > expires_at {
            return LeafResult::new(
                leaf_id,
                LeafTruth::False,
                format!(
                    "occurrence '{event_type}' expired: occurredAt={}, window={}, \
evaluationInstant={}",
                    java_instant(&fact.occurred_at()),
                    java_duration_ms(window_ms),
                    java_instant(&facts.evaluation_instant()),
                ),
                None,
            );
        }
        if let Some(expected) = subject.as_deref() {
            if !expected.trim().is_empty() && fact.subject() != Some(expected) {
                return LeafResult::new(
                    leaf_id,
                    LeafTruth::False,
                    format!(
                        "subject mismatch: expected '{expected}', got '{}'",
                        fact.subject().unwrap_or("null"),
                    ),
                    None,
                );
            }
        }
        if !attributes_subset(attributes, fact.attributes()) {
            return LeafResult::new(
                leaf_id,
                LeafTruth::False,
                format!(
                    "attributes mismatch: expected {}, got {}",
                    render_java_map(attributes),
                    render_java_map(fact.attributes()),
                ),
                None,
            );
        }
        LeafResult::new(
            leaf_id,
            LeafTruth::True,
            format!("occurrence '{event_type}' eventId={}", fact.event_id()),
            Some(fact.occurred_at()),
        )
    }

    fn evaluate_signal(signal: &TriggerCondition, facts: &ConditionFactSet) -> LeafResult {
        let TriggerCondition::SignalThreshold {
            signal_uri,
            operator,
            threshold,
            ..
        } = signal
        else {
            unreachable!("evaluate_signal requires the SignalThreshold variant");
        };
        let leaf = leaf_id(signal);
        let Some(reading) = facts.signal(signal_uri) else {
            return LeafResult::new(
                leaf,
                LeafTruth::Unknown,
                format!("signal fact missing for uri='{signal_uri}'"),
                None,
            );
        };
        if !reading.fresh() {
            return LeafResult::new(
                leaf,
                LeafTruth::Unknown,
                format!("signal '{signal_uri}' is not fresh"),
                None,
            );
        }
        let Some(satisfied) = signal.evaluate_signal_threshold(reading.value()) else {
            unreachable!("evaluate_signal requires the SignalThreshold variant");
        };
        if !satisfied {
            return LeafResult::new(
                leaf,
                LeafTruth::False,
                format!(
                    "threshold not satisfied for '{signal_uri}': {} {} {} is false",
                    java_double(reading.value()),
                    java_operator_name(*operator),
                    java_double(*threshold),
                ),
                None,
            );
        }
        LeafResult::new(
            leaf,
            LeafTruth::True,
            format!(
                "signal '{signal_uri}'={} {} {}",
                java_double(reading.value()),
                java_operator_name(*operator),
                java_double(*threshold),
            ),
            Some(reading.observed_at()),
        )
    }

    fn evaluate_time_window(window: &TriggerCondition, facts: &ConditionFactSet) -> LeafResult {
        let TriggerCondition::TimeWindow {
            start_time,
            end_time,
            timezone,
            ..
        } = window
        else {
            unreachable!("evaluate_time_window requires the TimeWindow variant");
        };
        let leaf = leaf_id(window);
        let evaluation_instant = facts.evaluation_instant();
        let Some(within) = window.is_within_time_window(&evaluation_instant) else {
            unreachable!("evaluate_time_window requires the TimeWindow variant");
        };
        if !within {
            return LeafResult::new(
                leaf,
                LeafTruth::False,
                format!(
                    "evaluation instant {} outside window [{}, {}] in {timezone}",
                    java_instant(&evaluation_instant),
                    java_local_time(*start_time),
                    end_time
                        .map(java_local_time)
                        .unwrap_or_else(|| "end-of-day".to_owned()),
                ),
                None,
            );
        }
        LeafResult::new(
            leaf,
            LeafTruth::True,
            format!(
                "evaluation instant {} within window",
                java_instant(&evaluation_instant),
            ),
            Some(evaluation_instant),
        )
    }

    fn evaluate_any_of_leaf(
        &self,
        any_of: &TriggerCondition,
        capability: &InformationCapability,
        facts: &ConditionFactSet,
    ) -> LeafResult {
        // 调用方已保证 AnyOf 变体，evaluate_any_of 的错误分支在此不可达。
        let nested = self
            .evaluate_any_of(any_of, capability, facts)
            .expect("AnyOf leaf evaluates without error");
        let TriggerCondition::AnyOf { conditions, .. } = any_of else {
            unreachable!("evaluate_any_of_leaf requires the AnyOf variant");
        };
        let leaf_truth = match nested.truth() {
            Truth::True => LeafTruth::True,
            Truth::False => LeafTruth::False,
            Truth::Unknown => LeafTruth::Unknown,
        };
        LeafResult::new(
            format!("AnyOfCondition[conditions={}]", conditions.len()),
            leaf_truth,
            nested.reasons().join("; "),
            nested.true_since(),
        )
    }

    /// AllOf 合并：任一 FALSE → FALSE（支配）；否则任一 UNKNOWN →
    /// UNKNOWN；全 TRUE → TRUE，`true_since` 取匹配叶 `observed_at` 最大值。
    fn combine(leaves: Vec<LeafResult>) -> CompositeEvaluation {
        let mut reasons = Vec::with_capacity(leaves.len());
        let mut matched = HashSet::new();
        let mut true_since: Option<DateTime<Utc>> = None;
        let mut any_false = false;
        let mut any_unknown = false;
        for leaf in leaves {
            reasons.push(format!(
                "[{}] {}: {}",
                leaf.truth.java_name(),
                leaf.leaf_id,
                leaf.reason,
            ));
            match leaf.truth {
                LeafTruth::True => {
                    matched.insert(leaf.leaf_id.clone());
                    if let Some(candidate) = leaf.observed_at {
                        if true_since.map_or(true, |current| candidate > current) {
                            true_since = Some(candidate);
                        }
                    }
                }
                LeafTruth::False => any_false = true,
                LeafTruth::Unknown => any_unknown = true,
            }
        }
        let (truth, true_since) = if any_false {
            (Truth::False, None)
        } else if any_unknown {
            (Truth::Unknown, None)
        } else {
            // 全 TRUE 而无一叶携带 observed_at 的防御分支（如 serde 直构的
            // 空 AllOf）→ Java 的 Instant.EPOCH 兜底。
            (
                Truth::True,
                Some(true_since.unwrap_or(DateTime::UNIX_EPOCH)),
            )
        };
        CompositeEvaluation::new(truth, matched, true_since, reasons)
    }

    /// AnyOf 合并：任一 TRUE → TRUE；否则任一 UNKNOWN → UNKNOWN；全
    /// FALSE → FALSE。reasons 首行插入 `AnyOf: {真值}` 总括。
    fn combine_any_of(leaves: Vec<LeafResult>) -> CompositeEvaluation {
        let mut reasons = Vec::with_capacity(leaves.len() + 1);
        let mut matched = HashSet::new();
        let mut true_since: Option<DateTime<Utc>> = None;
        let mut any_true = false;
        let mut any_unknown = false;
        for leaf in leaves {
            reasons.push(format!(
                "[{}] {}: {}",
                leaf.truth.java_name(),
                leaf.leaf_id,
                leaf.reason,
            ));
            match leaf.truth {
                LeafTruth::True => {
                    any_true = true;
                    matched.insert(leaf.leaf_id.clone());
                    if let Some(candidate) = leaf.observed_at {
                        if true_since.map_or(true, |current| candidate > current) {
                            true_since = Some(candidate);
                        }
                    }
                }
                LeafTruth::Unknown => any_unknown = true,
                LeafTruth::False => {}
            }
        }
        let (truth, true_since) = if any_true {
            (
                Truth::True,
                Some(true_since.unwrap_or(DateTime::UNIX_EPOCH)),
            )
        } else if any_unknown {
            (Truth::Unknown, None)
        } else {
            (Truth::False, None)
        };
        reasons.insert(0, format!("AnyOf: {}", truth.java_name()));
        CompositeEvaluation::new(truth, matched, true_since, reasons)
    }
}

/// Java `attributesSubset`：required 逐键在 actual 中存在且
/// `String.valueOf` 字符串相等（actual 值为 null 视为缺失 → false）。
fn attributes_subset(required: &HashMap<String, Value>, actual: &HashMap<String, Value>) -> bool {
    if required.is_empty() {
        return true;
    }
    for (key, expected) in required {
        let Some(found) = actual.get(key) else {
            return false;
        };
        if found.is_null() {
            return false;
        }
        if render_scalar(found) != render_scalar(expected) {
            return false;
        }
    }
    true
}

/// 求值器侧 leaf id（Java `CompositeConditionEvaluator.leafId`）。
///
/// 注意与 validator 侧格式的差异：signal 叶**无** `signalUri=` 前缀
/// （Java 两处私有实现即如此）。
fn leaf_id(leaf: &TriggerCondition) -> String {
    match leaf {
        TriggerCondition::Event {
            event_type,
            subject,
            attributes,
            once_per_driving_cycle,
            priority,
        } => event_leaf_id(
            event_type,
            subject.as_deref(),
            attributes,
            *once_per_driving_cycle,
            *priority,
        ),
        TriggerCondition::SignalThreshold {
            signal_uri,
            operator,
            threshold,
            ..
        } => format!(
            "SignalThresholdCondition[{signal_uri} {} {}]",
            java_operator_name(*operator),
            java_double(*threshold),
        ),
        TriggerCondition::TimeWindow {
            scope,
            start_time,
            end_time,
            date,
            timezone,
        } => time_window_leaf_id(*scope, *start_time, *end_time, *date, timezone),
        _ => java_type_name(leaf).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::information::QuerySignalCapability;
    use crate::awareness::trigger::model::{SignalExecutionStrategy, SignalOperator, TimeScope};
    use chrono::NaiveTime;
    use chrono_tz::Tz;
    use serde_json::json;

    const URI_SEAT_DETECT: &str = "car://Vehicle/Cabin/Seat/DetectStatus/Row1/Pos1";
    const URI_WEATHER_CONDITION: &str = "car://Vehicle/Body/Weather/Condition";
    const URI_INTERIOR_TEMP: &str = "car://Vehicle/Cabin/Climate/InteriorTemperature";
    const URI_PM25: &str = "car://Vehicle/Cabin/Climate/InteriorPM25";
    const SHANGHAI: Tz = Tz::Asia__Shanghai;

    fn instant(s: &str) -> DateTime<Utc> {
        s.parse().expect("valid instant")
    }

    fn state_cap(
        event_type: &str,
        state_key: &str,
        state_value: serde_json::Value,
        state_signal_uri: Option<&str>,
        state_signal_value: Option<serde_json::Value>,
    ) -> EventCapability {
        EventCapability::new(
            event_type,
            EventSemanticKind::StateTransition,
            Some(state_key.to_owned()),
            Some(state_value),
            state_signal_uri.map(str::to_owned),
            state_signal_value,
            None,
        )
        .expect("valid state capability")
    }

    fn sample_capability() -> InformationCapability {
        let mut events = HashMap::new();
        events.insert(
            "driver.entered".to_owned(),
            state_cap(
                "driver.entered",
                "cabin.occupancy",
                json!("present"),
                Some(URI_SEAT_DETECT),
                Some(json!(true)),
            ),
        );
        events.insert(
            "driver.left".to_owned(),
            state_cap(
                "driver.left",
                "cabin.occupancy",
                json!("absent"),
                Some(URI_SEAT_DETECT),
                Some(json!(false)),
            ),
        );
        events.insert(
            "weather.clear".to_owned(),
            state_cap(
                "weather.clear",
                "outside.weather",
                json!("clear"),
                Some(URI_WEATHER_CONDITION),
                Some(json!(0)),
            ),
        );
        events.insert(
            "weather.rain".to_owned(),
            state_cap(
                "weather.rain",
                "outside.weather",
                json!("rain"),
                Some(URI_WEATHER_CONDITION),
                Some(json!(1)),
            ),
        );
        events.insert(
            "navigation.arrived".to_owned(),
            EventCapability::new(
                "navigation.arrived",
                EventSemanticKind::Occurrence,
                None,
                None,
                None,
                None,
                Some(30 * 60_000),
            )
            .expect("valid occurrence capability"),
        );

        let mut signals = HashMap::new();
        for uri in [URI_SEAT_DETECT, URI_INTERIOR_TEMP, URI_PM25] {
            signals.insert(
                uri.to_owned(),
                QuerySignalCapability::new(uri, 1000, 5000).expect("valid signal capability"),
            );
        }
        InformationCapability::new(events, signals)
    }

    fn event(event_type: &str) -> TriggerCondition {
        TriggerCondition::event(event_type, None, HashMap::new(), false, 100)
            .expect("valid event condition")
    }

    fn signal(uri: &str, operator: SignalOperator, threshold: f64) -> TriggerCondition {
        TriggerCondition::signal_threshold(
            uri,
            operator,
            threshold,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal condition")
    }

    fn daily_window() -> TriggerCondition {
        TriggerCondition::time_window(
            TimeScope::Daily,
            NaiveTime::from_hms_opt(20, 0, 0).expect("valid time"),
            None,
            None,
            SHANGHAI,
        )
        .expect("valid time window")
    }

    fn all_of(conditions: Vec<TriggerCondition>) -> TriggerCondition {
        TriggerCondition::all_of(conditions).expect("valid all-of")
    }

    fn evaluator() -> CompositeConditionEvaluator {
        CompositeConditionEvaluator::new()
    }

    // ---------- 状态事件顺序无关（Java CompositeConditionEvaluatorTest） ----------

    #[test]
    fn state_event_evaluation_is_order_independent() {
        let condition = all_of(vec![event("driver.entered"), event("weather.rain")]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts_a = ConditionFactSet::builder(observed_at)
            .state("cabin.occupancy", json!("present"), observed_at)
            .state("outside.weather", json!("rain"), observed_at)
            .build();
        let facts_b = ConditionFactSet::builder(observed_at)
            .state("outside.weather", json!("rain"), observed_at)
            .state("cabin.occupancy", json!("present"), observed_at)
            .build();
        let capability = sample_capability();
        let result_a = evaluator()
            .evaluate(&condition, &capability, &facts_a)
            .expect("evaluate");
        let result_b = evaluator()
            .evaluate(&condition, &capability, &facts_b)
            .expect("evaluate");
        assert_eq!(result_a.truth(), Truth::True);
        assert_eq!(result_b.truth(), Truth::True);
        assert_eq!(result_a.matched_leaf_ids(), result_b.matched_leaf_ids());
        assert_eq!(result_a.matched_leaf_ids().len(), 2);
    }

    // ---------- 多 signal ----------

    #[test]
    fn multiple_fresh_signals_all_satisfy_thresholds_produce_true() {
        let condition = all_of(vec![
            signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
            signal(URI_PM25, SignalOperator::Gt, 30.0),
        ]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .signal(URI_INTERIOR_TEMP, 36.0, observed_at, true)
            .signal(URI_PM25, 45.0, observed_at, true)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
        assert_eq!(result.matched_leaf_ids().len(), 2);
    }

    #[test]
    fn stale_signal_makes_leaf_unknown() {
        let condition = all_of(vec![
            signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
            signal(URI_PM25, SignalOperator::Gt, 30.0),
        ]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .signal(URI_INTERIOR_TEMP, 36.0, observed_at, true)
            .signal(URI_PM25, 45.0, observed_at, false)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::Unknown);
        assert_eq!(result.matched_leaf_ids().len(), 1);
        assert!(result.matched_leaf_ids().contains(&format!(
            "SignalThresholdCondition[{URI_INTERIOR_TEMP} GE 28.0]"
        )));
        assert_eq!(result.true_since(), None);
    }

    #[test]
    fn missing_signal_makes_leaf_unknown() {
        let condition = all_of(vec![
            signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
            signal(URI_PM25, SignalOperator::Gt, 30.0),
        ]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .signal(URI_INTERIOR_TEMP, 36.0, observed_at, true)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::Unknown);
    }

    #[test]
    fn unsatisfied_threshold_makes_leaf_false() {
        let condition = all_of(vec![
            signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
            signal(URI_PM25, SignalOperator::Gt, 30.0),
        ]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .signal(URI_INTERIOR_TEMP, 36.0, observed_at, true)
            .signal(URI_PM25, 25.0, observed_at, true)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::False);
        assert_eq!(result.matched_leaf_ids().len(), 1);
    }

    // ---------- mixed event + signal ----------

    #[test]
    fn mixed_event_and_signals_all_match_produce_true() {
        let condition = all_of(vec![
            event("driver.entered"),
            signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
            signal(URI_PM25, SignalOperator::Gt, 30.0),
        ]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .state("cabin.occupancy", json!("present"), observed_at)
            .signal(URI_INTERIOR_TEMP, 36.0, observed_at, true)
            .signal(URI_PM25, 45.0, observed_at, true)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
        assert_eq!(result.matched_leaf_ids().len(), 3);
    }

    // ---------- TimeWindow ----------

    #[test]
    fn time_window_uses_fact_set_evaluation_instant_when_inside() {
        // 12:30 UTC == 20:30 Asia/Shanghai，落在 [20:00, 当日末尾) 内。
        let inside = instant("2026-09-03T12:30:00Z");
        let condition = all_of(vec![event("driver.entered"), daily_window()]);
        let facts = ConditionFactSet::builder(inside)
            .state("cabin.occupancy", json!("present"), inside)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
        assert_eq!(result.matched_leaf_ids().len(), 2);
    }

    #[test]
    fn time_window_outside_makes_composite_false() {
        // 10:00 UTC == 18:00 Asia/Shanghai，早于 20:00。
        let outside = instant("2026-09-03T10:00:00Z");
        let condition = all_of(vec![event("driver.entered"), daily_window()]);
        let facts = ConditionFactSet::builder(outside)
            .state("cabin.occupancy", json!("present"), outside)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::False);
    }

    // ---------- occurrence 窗口 ----------

    #[test]
    fn occurrence_event_within_window_matches() {
        let condition = all_of(vec![event("navigation.arrived")]);
        let occurred_at = instant("2026-09-03T02:00:00Z");
        let evaluation_at = instant("2026-09-03T02:15:00Z");
        let facts = ConditionFactSet::builder(evaluation_at)
            .occurrence(
                "navigation.arrived",
                "evt-1",
                occurred_at,
                None,
                HashMap::new(),
            )
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
        assert_eq!(result.matched_leaf_ids().len(), 1);
    }

    #[test]
    fn occurrence_event_expired_makes_leaf_false() {
        let condition = all_of(vec![event("navigation.arrived")]);
        let occurred_at = instant("2026-09-03T01:30:00Z");
        let evaluation_at = instant("2026-09-03T02:15:00Z");
        let facts = ConditionFactSet::builder(evaluation_at)
            .occurrence(
                "navigation.arrived",
                "evt-1",
                occurred_at,
                None,
                HashMap::new(),
            )
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::False);
    }

    #[test]
    fn missing_occurrence_makes_leaf_false() {
        let condition = all_of(vec![event("navigation.arrived")]);
        let facts = ConditionFactSet::builder(instant("2026-09-03T02:15:00Z")).build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::False);
    }

    // ---------- 状态映射 ----------

    #[test]
    fn state_event_with_mismatched_value_makes_leaf_false() {
        let condition = all_of(vec![event("driver.entered")]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .state("cabin.occupancy", json!("absent"), observed_at)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::False);
    }

    #[test]
    fn missing_state_fact_makes_leaf_unknown() {
        let condition = all_of(vec![event("driver.entered"), event("weather.rain")]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .state("cabin.occupancy", json!("present"), observed_at)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::Unknown);
    }

    #[test]
    fn unknown_event_capability_makes_leaf_unknown() {
        let condition = all_of(vec![
            TriggerCondition::event("capability.missing", None, HashMap::new(), false, 100)
                .expect("valid event"),
            event("driver.entered"),
        ]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .state("cabin.occupancy", json!("present"), observed_at)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::Unknown);
    }

    // ---------- occurrence subject / attributes 匹配 ----------

    #[test]
    fn occurrence_with_mismatched_subject_makes_leaf_false() {
        let condition = all_of(vec![TriggerCondition::event(
            "navigation.arrived",
            Some("vehicle-42".to_owned()),
            HashMap::new(),
            false,
            100,
        )
        .expect("valid event")]);
        let occurred_at = instant("2026-09-03T02:00:00Z");
        let evaluation_at = instant("2026-09-03T02:15:00Z");
        let facts = ConditionFactSet::builder(evaluation_at)
            .occurrence(
                "navigation.arrived",
                "evt-1",
                occurred_at,
                Some("vehicle-99"),
                HashMap::new(),
            )
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::False);
    }

    #[test]
    fn occurrence_with_matching_attributes_subset_makes_leaf_true() {
        let mut required = HashMap::new();
        required.insert("poiType".to_owned(), json!("office"));
        let condition = all_of(vec![TriggerCondition::event(
            "navigation.arrived",
            None,
            required,
            false,
            100,
        )
        .expect("valid event")]);
        let occurred_at = instant("2026-09-03T02:00:00Z");
        let evaluation_at = instant("2026-09-03T02:15:00Z");
        let mut actual = HashMap::new();
        actual.insert("poiType".to_owned(), json!("office"));
        actual.insert("poiName".to_owned(), json!("Tower A"));
        let facts = ConditionFactSet::builder(evaluation_at)
            .occurrence("navigation.arrived", "evt-1", occurred_at, None, actual)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
    }

    // ---------- 整体 true 起始时间 ----------

    #[test]
    fn true_since_is_latest_observed_at_across_matched_leaves() {
        let condition = all_of(vec![
            event("driver.entered"),
            signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
        ]);
        let state_at = instant("2026-09-03T02:00:10Z");
        let signal_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(signal_at)
            .state("cabin.occupancy", json!("present"), state_at)
            .signal(URI_INTERIOR_TEMP, 36.0, signal_at, true)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
        assert_eq!(result.true_since(), Some(signal_at));
    }

    #[test]
    fn true_since_is_empty_when_composite_is_not_true() {
        let condition = all_of(vec![signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0)]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .signal(URI_INTERIOR_TEMP, 20.0, observed_at, true)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::False);
        assert_eq!(result.true_since(), None);
    }

    // ---------- matchedLeafIds 稳定标识 ----------

    #[test]
    fn matched_leaf_ids_use_stable_leaf_identifier() {
        let condition = all_of(vec![
            event("driver.entered"),
            signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
        ]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .state("cabin.occupancy", json!("present"), observed_at)
            .signal(URI_INTERIOR_TEMP, 36.0, observed_at, true)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert!(result.matched_leaf_ids().contains(
            "EventCondition[eventType=driver.entered, subject=null, attributes={}, \
oncePerDrivingCycle=false, priority=100]"
        ));
        assert!(result.matched_leaf_ids().contains(&format!(
            "SignalThresholdCondition[{URI_INTERIOR_TEMP} GE 28.0]"
        )));
    }

    // ---------- 原因列表 ----------

    #[test]
    fn reasons_contain_per_leaf_explanation() {
        let condition = all_of(vec![
            event("driver.entered"),
            signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
        ]);
        let observed_at = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(observed_at)
            .state("cabin.occupancy", json!("present"), observed_at)
            .signal(URI_INTERIOR_TEMP, 20.0, observed_at, true)
            .build();
        let result = evaluator()
            .evaluate(&condition, &sample_capability(), &facts)
            .expect("evaluate");
        assert!(result
            .reasons()
            .iter()
            .any(|r| r.contains("cabin.occupancy")));
        assert!(result
            .reasons()
            .iter()
            .any(|r| r.contains(URI_INTERIOR_TEMP)));
    }

    // ---------- 入参校验 ----------

    // Java evaluatorRejectsNullArguments 的三个 NPE 用例在 Rust 引用类型下
    // 不可表达；非复合条件走 InvalidContract（Java 的静态类型约束 → 运行时
    // 变体检查），与 evaluateAny 的拒绝分支共用同一消息形态。

    #[test]
    fn evaluate_rejects_non_all_of_condition() {
        let facts = ConditionFactSet::builder(instant("2026-09-03T02:00:30Z")).build();
        let err = evaluator()
            .evaluate(&event("driver.entered"), &sample_capability(), &facts)
            .expect_err("must reject non-composite");
        assert!(err.to_string().contains("unsupported composite condition"));
    }

    // ---------- Java CompositeConditionEvaluatorAnyTest ----------

    fn signal_true() -> TriggerCondition {
        TriggerCondition::signal_threshold(
            "car://x",
            SignalOperator::Gt,
            0.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal")
    }

    fn empty_capability() -> InformationCapability {
        InformationCapability::new(HashMap::new(), HashMap::new())
    }

    #[test]
    fn evaluate_any_dispatches_all_of_to_evaluate() {
        let all_of = all_of(vec![signal_true()]);
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://x", 1.0, now, true)
            .build();
        let result = evaluator()
            .evaluate_any(&all_of, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
    }

    #[test]
    fn evaluate_any_dispatches_any_of_to_evaluate_any_of() {
        let any_of = TriggerCondition::any_of(vec![signal_true()]).expect("valid any-of");
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://x", 1.0, now, true)
            .build();
        let result = evaluator()
            .evaluate_any(&any_of, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
    }

    #[test]
    fn evaluate_any_rejects_unsupported_composite() {
        let leaf = signal_true();
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://x", 1.0, now, true)
            .build();
        let err = evaluator()
            .evaluate_any(&leaf, &empty_capability(), &facts)
            .expect_err("must reject unsupported composite");
        assert!(err.to_string().contains("unsupported composite condition"));
    }

    // ---------- Java CompositeConditionEvaluatorAnyOfTest ----------

    fn any_signal(uri: &str, threshold: f64) -> TriggerCondition {
        signal(uri, SignalOperator::Gt, threshold)
    }

    #[test]
    fn any_of_true_when_any_child_true() {
        let any_of = TriggerCondition::any_of(vec![
            any_signal("car://A", 10.0),
            any_signal("car://B", 10.0),
        ])
        .expect("valid any-of");
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://A", 5.0, now, true)
            .signal("car://B", 15.0, now, true)
            .build();
        let result = evaluator()
            .evaluate_any_of(&any_of, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
    }

    #[test]
    fn any_of_false_when_all_children_false() {
        let any_of = TriggerCondition::any_of(vec![
            any_signal("car://A", 10.0),
            any_signal("car://B", 10.0),
        ])
        .expect("valid any-of");
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://A", 5.0, now, true)
            .signal("car://B", 5.0, now, true)
            .build();
        let result = evaluator()
            .evaluate_any_of(&any_of, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::False);
    }

    #[test]
    fn any_of_unknown_when_one_false_and_one_unknown() {
        let any_of = TriggerCondition::any_of(vec![
            any_signal("car://A", 10.0),
            any_signal("car://B", 10.0),
        ])
        .expect("valid any-of");
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://A", 5.0, now, true)
            .signal("car://B", 15.0, now, false) // stale → UNKNOWN
            .build();
        let result = evaluator()
            .evaluate_any_of(&any_of, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::Unknown);
    }

    #[test]
    fn any_of_true_when_one_true_and_one_unknown() {
        let any_of = TriggerCondition::any_of(vec![
            any_signal("car://A", 10.0),
            any_signal("car://B", 10.0),
        ])
        .expect("valid any-of");
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://A", 15.0, now, true)
            .signal("car://B", 15.0, now, false) // stale → UNKNOWN
            .build();
        let result = evaluator()
            .evaluate_any_of(&any_of, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
    }

    #[test]
    fn any_of_unknown_when_all_unknown() {
        let any_of = TriggerCondition::any_of(vec![
            any_signal("car://A", 10.0),
            any_signal("car://B", 10.0),
        ])
        .expect("valid any-of");
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now).build(); // 无 signal 事实
        let result = evaluator()
            .evaluate_any_of(&any_of, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::Unknown);
    }

    #[test]
    fn all_of_containing_any_of_evaluates_correctly() {
        let rain = TriggerCondition::signal_threshold(
            "car://Weather",
            SignalOperator::Eq,
            1.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal");
        let any_window_open = TriggerCondition::any_of(vec![
            any_signal("car://Win1", 0.0),
            any_signal("car://Win2", 0.0),
        ])
        .expect("valid any-of");
        let rain_and_window_open = all_of(vec![rain, any_window_open]);
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://Weather", 1.0, now, true)
            .signal("car://Win1", 0.0, now, true)
            .signal("car://Win2", 5.0, now, true) // win2 开着
            .build();
        let result = evaluator()
            .evaluate(&rain_and_window_open, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::True);
    }

    #[test]
    fn all_of_containing_any_of_false_when_rain_false() {
        let rain = TriggerCondition::signal_threshold(
            "car://Weather",
            SignalOperator::Eq,
            1.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal");
        let any_window_open =
            TriggerCondition::any_of(vec![any_signal("car://Win1", 0.0)]).expect("valid any-of");
        let rain_and_window_open = all_of(vec![rain, any_window_open]);
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://Weather", 0.0, now, true) // 未下雨
            .signal("car://Win1", 5.0, now, true)
            .build();
        let result = evaluator()
            .evaluate(&rain_and_window_open, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::False);
    }

    #[test]
    fn all_of_containing_any_of_unknown_when_signals_stale() {
        let rain = TriggerCondition::signal_threshold(
            "car://Weather",
            SignalOperator::Eq,
            1.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal");
        let any_window_open =
            TriggerCondition::any_of(vec![any_signal("car://Win1", 0.0)]).expect("valid any-of");
        let rain_and_window_open = all_of(vec![rain, any_window_open]);
        let now = instant("2026-09-08T00:00:00Z");
        let facts = ConditionFactSet::builder(now)
            .signal("car://Weather", 1.0, now, true)
            .signal("car://Win1", 5.0, now, false) // stale → UNKNOWN
            .build();
        let result = evaluator()
            .evaluate(&rain_and_window_open, &empty_capability(), &facts)
            .expect("evaluate");
        assert_eq!(result.truth(), Truth::Unknown);
    }
}
