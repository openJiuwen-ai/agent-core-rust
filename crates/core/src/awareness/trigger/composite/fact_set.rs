//! 事实快照（Java `ConditionFactSet`）。
//!
//! `CompositeConditionEvaluator` 消费的不可变事实快照：最近观测的 state
//! 值、最近轮询的 signal 读数（含新鲜度）、最近的 occurrence 事件，以及
//! `TimeWindowCondition` 使用的求值时刻。事实集经 [`ConditionFactSet::builder`]
//! 构建后不可变；后续批次（T11 的 `SqliteTriggerStore` / 主动场景路径）
//! 负责从各自内部存储装配事实集后再调用求值器——求值器本身永不越出本
//! 对象取数。
//!
//! Java 各 record 紧凑构造器抛出的 `IllegalArgumentException`（非标量
//! state 值、非有限 signal 值）在此照搬为 fail-fast panic（未检查异常的
//! 直接对应物；事实值来自上游已校验数据，违约即调用方 bug）。
//!
//! signal 事实存为 `f64`：求值器只做数值阈值比较；非数值读数应由装配方
//! 过滤或标记为不新鲜（`fresh = false` → 求值为 UNKNOWN，而非静默转型）。

use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::HashMap;

/// 最近观测的某 state key 的值（Java `ConditionFactSet.StateFact`）。
///
/// `value` 限定标量（string / bool / number），与
/// `EventCapability.state_value` 的标量约束对齐；比较按 `Value` 相等
/// （数值的装箱类型差异在两侧同样判不等，语义同 Java `Objects.equals`）。
#[derive(Clone, Debug, PartialEq)]
pub struct StateFact {
    value: Value,
    observed_at: DateTime<Utc>,
}

impl StateFact {
    /// 校验构造（Java 紧凑构造器：value 非 null 且必须标量）。
    pub fn new(value: Value, observed_at: DateTime<Utc>) -> Self {
        assert!(
            value.is_string() || value.is_boolean() || value.is_number(),
            "state value must be a scalar: {value}",
        );
        Self { value, observed_at }
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn observed_at(&self) -> DateTime<Utc> {
        self.observed_at
    }
}

/// 某 signal URI 的最近轮询读数（Java `ConditionFactSet.SignalFact`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SignalFact {
    value: f64,
    observed_at: DateTime<Utc>,
    fresh: bool,
}

impl SignalFact {
    /// 校验构造（Java 紧凑构造器：value 必须有限）。
    ///
    /// `fresh = false`（过期或读取失败）使求值器把叶子判为 UNKNOWN。
    pub fn new(value: f64, observed_at: DateTime<Utc>, fresh: bool) -> Self {
        assert!(value.is_finite(), "signal value must be finite: {value}");
        Self {
            value,
            observed_at,
            fresh,
        }
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    pub fn observed_at(&self) -> DateTime<Utc> {
        self.observed_at
    }

    pub fn fresh(&self) -> bool {
        self.fresh
    }
}

/// 最近发生的某类型 occurrence 事件（Java `ConditionFactSet.OccurrenceFact`）。
///
/// 事实只在匹配 `EventCapability.occurrence_window` 未过期间有效；
/// `subject = None` 匹配任意主体，`attributes` 空匹配任意属性集。
#[derive(Clone, Debug, PartialEq)]
pub struct OccurrenceFact {
    event_id: String,
    occurred_at: DateTime<Utc>,
    subject: Option<String>,
    attributes: HashMap<String, Value>,
}

impl OccurrenceFact {
    /// 构造（Java 紧凑构造器：eventId / occurredAt 非 null；attributes
    /// null 归一为空 map——Rust 侧由调用方直接传空 map 承担）。
    pub fn new(
        event_id: impl Into<String>,
        occurred_at: DateTime<Utc>,
        subject: Option<String>,
        attributes: HashMap<String, Value>,
    ) -> Self {
        Self {
            event_id: event_id.into(),
            occurred_at,
            subject,
            attributes,
        }
    }

    pub fn event_id(&self) -> &str {
        &self.event_id
    }

    pub fn occurred_at(&self) -> DateTime<Utc> {
        self.occurred_at
    }

    pub fn subject(&self) -> Option<&str> {
        self.subject.as_deref()
    }

    pub fn attributes(&self) -> &HashMap<String, Value> {
        &self.attributes
    }
}

/// 不可变事实快照（Java `ConditionFactSet`）。
#[derive(Clone, Debug, PartialEq)]
pub struct ConditionFactSet {
    evaluation_instant: DateTime<Utc>,
    states: HashMap<String, StateFact>,
    signals: HashMap<String, SignalFact>,
    occurrences: HashMap<String, OccurrenceFact>,
}

impl ConditionFactSet {
    /// Java `ConditionFactSet.builder(Instant)`。
    pub fn builder(evaluation_instant: DateTime<Utc>) -> Builder {
        Builder::new(evaluation_instant)
    }

    /// 求值时刻（`TimeWindowCondition` 据此判定，而非墙钟——同一事实集
    /// 任意时刻复算得到同一结果）。
    pub fn evaluation_instant(&self) -> DateTime<Utc> {
        self.evaluation_instant
    }

    pub fn state(&self, state_key: &str) -> Option<&StateFact> {
        self.states.get(state_key)
    }

    pub fn signal(&self, signal_uri: &str) -> Option<&SignalFact> {
        self.signals.get(signal_uri)
    }

    pub fn occurrence(&self, event_type: &str) -> Option<&OccurrenceFact> {
        self.occurrences.get(event_type)
    }
}

/// [`ConditionFactSet`] 的链式构建器（Java `ConditionFactSet.Builder`）。
#[derive(Debug)]
pub struct Builder {
    evaluation_instant: DateTime<Utc>,
    states: HashMap<String, StateFact>,
    signals: HashMap<String, SignalFact>,
    occurrences: HashMap<String, OccurrenceFact>,
}

impl Builder {
    fn new(evaluation_instant: DateTime<Utc>) -> Self {
        Self {
            evaluation_instant,
            states: HashMap::new(),
            signals: HashMap::new(),
            occurrences: HashMap::new(),
        }
    }

    /// 记录一条 state 事实（同 key 后写覆盖，对应 Java map put）。
    pub fn state(mut self, state_key: &str, value: Value, observed_at: DateTime<Utc>) -> Self {
        self.states
            .insert(state_key.to_owned(), StateFact::new(value, observed_at));
        self
    }

    /// 记录一条 signal 读数（同 URI 后写覆盖）。
    pub fn signal(
        mut self,
        uri: &str,
        value: f64,
        observed_at: DateTime<Utc>,
        fresh: bool,
    ) -> Self {
        self.signals
            .insert(uri.to_owned(), SignalFact::new(value, observed_at, fresh));
        self
    }

    /// 记录一条 occurrence 事件（同 eventType 后写覆盖）。
    pub fn occurrence(
        mut self,
        event_type: &str,
        event_id: &str,
        occurred_at: DateTime<Utc>,
        subject: Option<&str>,
        attributes: HashMap<String, Value>,
    ) -> Self {
        self.occurrences.insert(
            event_type.to_owned(),
            OccurrenceFact::new(
                event_id,
                occurred_at,
                subject.map(str::to_owned),
                attributes,
            ),
        );
        self
    }

    /// 构建不可变事实集。
    pub fn build(self) -> ConditionFactSet {
        ConditionFactSet {
            evaluation_instant: self.evaluation_instant,
            states: self.states,
            signals: self.signals,
            occurrences: self.occurrences,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn instant(s: &str) -> DateTime<Utc> {
        s.parse().expect("valid instant")
    }

    #[test]
    fn builder_assembles_all_three_fact_kinds() {
        let now = instant("2026-09-03T02:00:30Z");
        let facts = ConditionFactSet::builder(now)
            .state("cabin.occupancy", json!("present"), now)
            .signal("car://Temp", 36.0, now, true)
            .occurrence("navigation.arrived", "evt-1", now, None, HashMap::new())
            .build();

        assert_eq!(facts.evaluation_instant(), now);
        let state = facts.state("cabin.occupancy").expect("state present");
        assert_eq!(state.value(), &json!("present"));
        assert_eq!(state.observed_at(), now);
        let signal = facts.signal("car://Temp").expect("signal present");
        assert_eq!(signal.value(), 36.0);
        assert!(signal.fresh());
        let occurrence = facts.occurrence("navigation.arrived").expect("occurrence");
        assert_eq!(occurrence.event_id(), "evt-1");
        assert_eq!(occurrence.subject(), None);
        assert!(occurrence.attributes().is_empty());
    }

    #[test]
    fn missing_lookups_return_none() {
        let facts = ConditionFactSet::builder(instant("2026-09-03T02:00:30Z")).build();
        assert!(facts.state("cabin.occupancy").is_none());
        assert!(facts.signal("car://Temp").is_none());
        assert!(facts.occurrence("navigation.arrived").is_none());
    }

    #[test]
    fn later_fact_for_same_key_wins() {
        // Java builder 的 map put 语义：同 key 后写覆盖。
        let t0 = instant("2026-09-03T02:00:00Z");
        let t1 = instant("2026-09-03T02:30:00Z");
        let facts = ConditionFactSet::builder(t1)
            .state("cabin.occupancy", json!("absent"), t0)
            .state("cabin.occupancy", json!("present"), t1)
            .build();
        assert_eq!(
            facts.state("cabin.occupancy").expect("present").value(),
            &json!("present")
        );
    }

    #[test]
    #[should_panic(expected = "state value must be a scalar")]
    fn non_scalar_state_value_panics() {
        // Java 紧凑构造器的 IllegalArgumentException（非标量 state 值）→
        // fail-fast panic。
        StateFact::new(json!({"nested": 1}), instant("2026-09-03T02:00:30Z"));
    }

    #[test]
    #[should_panic(expected = "signal value must be finite")]
    fn non_finite_signal_value_panics() {
        SignalFact::new(f64::NAN, instant("2026-09-03T02:00:30Z"), true);
    }
}
