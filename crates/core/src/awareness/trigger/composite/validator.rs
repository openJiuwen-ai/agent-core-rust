//! 能力感知的语义校验器（Java `ConditionSemanticValidator`）。
//!
//! 对 [`TriggerCondition`] 在类型化 [`InformationCapability`] 上做确定性
//! 语义一致性校验。与结构性的 `TriggerDefinitionValidator`（T08）不同，
//! 本校验器感知能力目录：拒绝引用未知事件/信号的复合条件、对同一
//! state key 要求冲突值的状态迁移叶子、以及收敛为空数值区间的信号阈值
//! 叶子。
//!
//! 校验器纯函数化：不查询信号、不持久化状态，只检查静态能力目录与
//! 条件形状。它是主动场景策略路径与常驻 `SqliteTriggerStore` 运行时
//! 的共享闸门——两条适配器在事实物化前跑同一套冲突规则。

use std::collections::HashMap;

use serde_json::Value;

use crate::awareness::errors::AwarenessError;
use crate::awareness::information::{EventSemanticKind, InformationCapability};
use crate::awareness::trigger::model::{SignalOperator, TriggerCondition};

use super::{
    event_leaf_id, java_double, java_operator_name, java_type_name, render_scalar,
    time_window_leaf_id,
};

/// 能力感知的语义校验器（Java `ConditionSemanticValidator`）。
///
/// 持有对能力目录的引用（Java 同为引用持有；Rust 引用不可空，构造侧的
/// NPE 分支不再可表达）。
pub struct ConditionSemanticValidator<'a> {
    capability: &'a InformationCapability,
}

impl<'a> ConditionSemanticValidator<'a> {
    pub fn new(capability: &'a InformationCapability) -> Self {
        Self { capability }
    }

    /// 校验顶层条件；`TimeWindow` / `Once` / `FixedInterval` /
    /// `Calendar` 顶层无能力依赖（Java 注释照搬）。
    pub fn validate(&self, condition: &TriggerCondition) -> Result<(), AwarenessError> {
        match condition {
            TriggerCondition::AllOf { conditions, .. } => self.validate_all_of(conditions),
            TriggerCondition::AnyOf { conditions, .. } => self.validate_any_of(conditions),
            TriggerCondition::Event { event_type, .. } => self.require_known_event(event_type),
            TriggerCondition::SignalThreshold { signal_uri, .. } => {
                self.require_known_signal(signal_uri)
            }
            _ => Ok(()),
        }
    }

    fn validate_all_of(&self, leaves: &[TriggerCondition]) -> Result<(), AwarenessError> {
        let event_count = leaves
            .iter()
            .filter(|c| matches!(c, TriggerCondition::Event { .. }))
            .count();
        let signal_count = leaves
            .iter()
            .filter(|c| matches!(c, TriggerCondition::SignalThreshold { .. }))
            .count();
        let window_count = leaves
            .iter()
            .filter(|c| matches!(c, TriggerCondition::TimeWindow { .. }))
            .count();

        if event_count == 0 && signal_count == 0 {
            return Err(AwarenessError::InvalidContract(
                "AllOfCondition must contain at least one event or signal condition".into(),
            ));
        }
        if window_count > 1 {
            return Err(AwarenessError::InvalidContract(format!(
                "AllOfCondition may contain at most one TimeWindowCondition, found {window_count}",
            )));
        }
        for leaf in leaves {
            match leaf {
                TriggerCondition::AnyOf { conditions, .. } => self.validate_any_of(conditions)?,
                _ => Self::require_supported_leaf(leaf)?,
            }
        }
        for leaf in leaves {
            match leaf {
                TriggerCondition::Event { event_type, .. } => {
                    self.require_known_event(event_type)?
                }
                TriggerCondition::SignalThreshold { signal_uri, .. } => {
                    self.require_known_signal(signal_uri)?
                }
                _ => {}
            }
        }
        Self::reject_duplicate_leaves(leaves)?;
        self.reject_conflicting_state_transitions(leaves)?;
        self.reject_empty_signal_ranges(leaves)?;
        Ok(())
    }

    fn validate_any_of(&self, leaves: &[TriggerCondition]) -> Result<(), AwarenessError> {
        let mut event_or_signal_count = 0;
        for leaf in leaves {
            Self::require_supported_leaf(leaf)?;
            if matches!(
                leaf,
                TriggerCondition::Event { .. } | TriggerCondition::SignalThreshold { .. }
            ) {
                event_or_signal_count += 1;
            }
        }
        if event_or_signal_count == 0 {
            return Err(AwarenessError::InvalidContract(
                "AnyOfCondition must have at least one EventCondition or \
SignalThresholdCondition"
                    .into(),
            ));
        }
        for leaf in leaves {
            match leaf {
                TriggerCondition::Event { event_type, .. } => {
                    self.require_known_event(event_type)?
                }
                TriggerCondition::SignalThreshold { signal_uri, .. } => {
                    self.require_known_signal(signal_uri)?
                }
                _ => {}
            }
        }
        Self::reject_duplicate_leaves(leaves)
    }

    /// 叶子类型闸门：AllOf / AnyOf 内只允许 Event / SignalThreshold /
    /// TimeWindow（嵌套的 AnyOf 由调用方先行递归）。
    fn require_supported_leaf(leaf: &TriggerCondition) -> Result<(), AwarenessError> {
        if matches!(
            leaf,
            TriggerCondition::Event { .. }
                | TriggerCondition::SignalThreshold { .. }
                | TriggerCondition::TimeWindow { .. }
        ) {
            return Ok(());
        }
        Err(AwarenessError::InvalidContract(format!(
            "unsupported leaf type in AllOfCondition: {}",
            java_type_name(leaf),
        )))
    }

    fn require_known_event(&self, event_type: &str) -> Result<(), AwarenessError> {
        if self
            .capability
            .event_capabilities()
            .contains_key(event_type)
        {
            return Ok(());
        }
        Err(AwarenessError::InvalidContract(format!(
            "unknown event type: {event_type}",
        )))
    }

    fn require_known_signal(&self, signal_uri: &str) -> Result<(), AwarenessError> {
        if self.capability.query_signals().contains_key(signal_uri) {
            return Ok(());
        }
        Err(AwarenessError::InvalidContract(format!(
            "unknown signal URI: {signal_uri}",
        )))
    }

    fn reject_duplicate_leaves(leaves: &[TriggerCondition]) -> Result<(), AwarenessError> {
        let mut seen: Vec<String> = Vec::new();
        for leaf in leaves {
            let id = leaf_id(leaf);
            if seen.contains(&id) {
                return Err(AwarenessError::InvalidContract(format!(
                    "duplicate condition leaf: {id}",
                )));
            }
            seen.push(id);
        }
        Ok(())
    }

    fn reject_conflicting_state_transitions(
        &self,
        leaves: &[TriggerCondition],
    ) -> Result<(), AwarenessError> {
        // stateKey → (要求值, 首个 eventType)；首见者胜（Java 双 LinkedHashMap）。
        let mut state_by_key: HashMap<String, Value> = HashMap::new();
        let mut event_type_by_key: HashMap<String, String> = HashMap::new();
        for leaf in leaves {
            let TriggerCondition::Event { event_type, .. } = leaf else {
                continue;
            };
            let Some(cap) = self.capability.event_capabilities().get(event_type) else {
                continue;
            };
            if cap.kind() != EventSemanticKind::StateTransition {
                continue;
            }
            let Some(state_key) = cap.state_key() else {
                continue;
            };
            let required = cap.state_value().cloned().unwrap_or(Value::Null);
            match state_by_key.get(state_key) {
                None => {
                    state_by_key.insert(state_key.to_owned(), required);
                    event_type_by_key.insert(state_key.to_owned(), event_type.clone());
                }
                Some(existing) if existing != &required => {
                    return Err(AwarenessError::InvalidContract(format!(
                        "state event conflict on stateKey '{state_key}': {} requires {}, \
{event_type} requires {}",
                        event_type_by_key
                            .get(state_key)
                            .map(String::as_str)
                            .unwrap_or("null"),
                        render_scalar(existing),
                        render_scalar(&required),
                    )));
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn reject_empty_signal_ranges(
        &self,
        leaves: &[TriggerCondition],
    ) -> Result<(), AwarenessError> {
        let mut by_uri: HashMap<&str, Vec<&TriggerCondition>> = HashMap::new();
        for leaf in leaves {
            if let TriggerCondition::SignalThreshold { signal_uri, .. } = leaf {
                by_uri.entry(signal_uri.as_str()).or_default().push(leaf);
            }
        }
        for (uri, thresholds) in by_uri {
            if thresholds.len() < 2 {
                continue;
            }
            Self::validate_range(uri, &thresholds)?;
        }
        Ok(())
    }

    /// 同 URI 多阈值的区间收敛检查（Java `validateRange` 逐分支照搬，
    /// 含其边界更新条件的原样语义）。
    fn validate_range(uri: &str, thresholds: &[&TriggerCondition]) -> Result<(), AwarenessError> {
        let mut lower: Option<f64> = None;
        let mut lower_inclusive = false;
        let mut upper: Option<f64> = None;
        let mut upper_inclusive = false;
        let mut equalities: Vec<f64> = Vec::new();

        for leaf in thresholds {
            let TriggerCondition::SignalThreshold {
                operator,
                threshold,
                ..
            } = leaf
            else {
                continue;
            };
            let value = *threshold;
            match operator {
                SignalOperator::Gt => {
                    if lower.is_none()
                        || value > lower.unwrap()
                        || (value == lower.unwrap() && !lower_inclusive)
                    {
                        lower = Some(value);
                        lower_inclusive = false;
                    }
                }
                SignalOperator::Ge => {
                    if lower.is_none()
                        || value > lower.unwrap()
                        || (value == lower.unwrap() && !lower_inclusive)
                    {
                        lower = Some(value);
                        lower_inclusive = true;
                    }
                }
                SignalOperator::Lt => {
                    if upper.is_none()
                        || value < upper.unwrap()
                        || (value == upper.unwrap() && !upper_inclusive)
                    {
                        upper = Some(value);
                        upper_inclusive = false;
                    }
                }
                SignalOperator::Le => {
                    if upper.is_none()
                        || value < upper.unwrap()
                        || (value == upper.unwrap() && !upper_inclusive)
                    {
                        upper = Some(value);
                        upper_inclusive = true;
                    }
                }
                SignalOperator::Eq => equalities.push(value),
            }
        }

        if let (Some(lower_bound), Some(upper_bound)) = (lower, upper) {
            if lower_bound > upper_bound {
                return Err(empty_range(uri));
            }
            if lower_bound == upper_bound && (!lower_inclusive || !upper_inclusive) {
                return Err(empty_range(uri));
            }
        }
        if !equalities.is_empty() {
            let reference = equalities[0];
            for eq in &equalities {
                if *eq != reference {
                    return Err(AwarenessError::InvalidContract(format!(
                        "signal equality conflict for {uri}: {} vs {}",
                        java_double(reference),
                        java_double(*eq),
                    )));
                }
            }
            if let Some(lower_bound) = lower {
                if reference < lower_bound || (reference == lower_bound && !lower_inclusive) {
                    return Err(AwarenessError::InvalidContract(format!(
                        "signal equality {} below lower bound {} for {uri}",
                        java_double(reference),
                        java_double(lower_bound),
                    )));
                }
            }
            if let Some(upper_bound) = upper {
                if reference > upper_bound || (reference == upper_bound && !upper_inclusive) {
                    return Err(AwarenessError::InvalidContract(format!(
                        "signal equality {} above upper bound {} for {uri}",
                        java_double(reference),
                        java_double(upper_bound),
                    )));
                }
            }
        }
        Ok(())
    }
}

fn empty_range(uri: &str) -> AwarenessError {
    AwarenessError::InvalidContract(format!("empty signal range for {uri}"))
}

/// 校验器侧 leaf id（Java `ConditionSemanticValidator.leafId`）。
///
/// 注意与求值器侧格式的差异：signal 叶带 `signalUri=` 前缀（Java 两处
/// 私有实现即如此）。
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
            "SignalThresholdCondition[signalUri={signal_uri} {} {}]",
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
    use crate::awareness::information::EventCapability;
    use crate::awareness::information::QuerySignalCapability;
    use crate::awareness::trigger::model::{CalendarSchedule, SignalExecutionStrategy, TimeScope};
    use chrono::NaiveTime;
    use chrono_tz::Tz;
    use serde_json::json;

    const URI_SEAT_DETECT: &str = "car://Vehicle/Cabin/Seat/DetectStatus/Row1/Pos1";
    const URI_WEATHER_CONDITION: &str = "car://Vehicle/Body/Weather/Condition";
    const URI_INTERIOR_TEMP: &str = "car://Vehicle/Cabin/Climate/InteriorTemperature";
    const URI_SPEED: &str = "car://Vehicle/Body/Speed";
    const URI_PM25: &str = "car://Vehicle/Cabin/Climate/InteriorPM25";
    const URI_UNKNOWN: &str = "car://Vehicle/Unknown/Signal";
    const SHANGHAI: Tz = Tz::Asia__Shanghai;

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
            "driving.started".to_owned(),
            state_cap(
                "driving.started",
                "vehicle.motion",
                json!("moving"),
                None,
                None,
            ),
        );
        events.insert(
            "driving.stopped".to_owned(),
            state_cap(
                "driving.stopped",
                "vehicle.motion",
                json!("stopped"),
                None,
                None,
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
            "weather.fog".to_owned(),
            state_cap(
                "weather.fog",
                "outside.weather",
                json!("fog"),
                Some(URI_WEATHER_CONDITION),
                Some(json!(2)),
            ),
        );
        events.insert(
            "weather.hail".to_owned(),
            state_cap(
                "weather.hail",
                "outside.weather",
                json!("hail"),
                Some(URI_WEATHER_CONDITION),
                Some(json!(3)),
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
        for uri in [URI_SEAT_DETECT, URI_INTERIOR_TEMP, URI_SPEED, URI_PM25] {
            signals.insert(
                uri.to_owned(),
                QuerySignalCapability::new(uri, 1000, 5000).expect("valid signal capability"),
            );
        }
        InformationCapability::new(events, signals)
    }

    use std::sync::LazyLock;

    static CAPABILITY: LazyLock<InformationCapability> = LazyLock::new(sample_capability);

    fn validator() -> ConditionSemanticValidator<'static> {
        ConditionSemanticValidator::new(&CAPABILITY)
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

    fn any_of(conditions: Vec<TriggerCondition>) -> TriggerCondition {
        TriggerCondition::any_of(conditions).expect("valid any-of")
    }

    fn err_message(result: Result<(), AwarenessError>) -> String {
        result.expect_err("must be rejected").to_string()
    }

    // ---------- 冲突状态事件 ----------

    #[test]
    fn rejects_conflicting_state_transitions_on_same_state_key() {
        let message = err_message(
            validator().validate(&all_of(vec![event("driver.entered"), event("driver.left")])),
        );
        assert!(message.contains("cabin.occupancy"));
        assert!(message.contains("present"));
        assert!(message.contains("absent"));
    }

    #[test]
    fn rejects_conflicting_weather_states_on_same_state_key() {
        let message = err_message(
            validator().validate(&all_of(vec![event("weather.rain"), event("weather.clear")])),
        );
        assert!(message.contains("outside.weather"));
        assert!(message.contains("rain"));
        assert!(message.contains("clear"));
    }

    #[test]
    fn rejects_conflicting_driving_states_on_same_state_key() {
        let message = err_message(validator().validate(&all_of(vec![
            event("driving.started"),
            event("driving.stopped"),
        ])));
        assert!(message.contains("vehicle.motion"));
        assert!(message.contains("moving"));
        assert!(message.contains("stopped"));
    }

    // ---------- 合法多事件组合 ----------

    #[test]
    fn accepts_legal_multi_event_composite_with_distinct_state_keys() {
        assert!(validator()
            .validate(&all_of(vec![
                event("driver.entered"),
                event("weather.rain")
            ]))
            .is_ok());
    }

    #[test]
    fn accepts_legal_occurrence_and_state_event_composite() {
        assert!(validator()
            .validate(&all_of(vec![
                event("navigation.arrived"),
                event("driver.entered"),
            ]))
            .is_ok());
    }

    // ---------- 未知事件 / 未知 signal ----------

    #[test]
    fn rejects_unknown_event_type() {
        let message = err_message(validator().validate(&all_of(vec![
            event("unknown.event"),
            event("driver.entered"),
        ])));
        assert!(message.contains("unknown.event"));
    }

    #[test]
    fn rejects_unknown_signal_uri() {
        let message = err_message(validator().validate(&all_of(vec![
            signal(URI_UNKNOWN, SignalOperator::Gt, 30.0),
            signal(URI_INTERIOR_TEMP, SignalOperator::Gt, 28.0),
        ])));
        assert!(message.contains(URI_UNKNOWN));
    }

    #[test]
    fn rejects_top_level_unknown_event() {
        let message = err_message(validator().validate(&event("unknown.event")));
        assert!(message.contains("unknown.event"));
    }

    #[test]
    fn rejects_top_level_unknown_signal_uri() {
        let message =
            err_message(validator().validate(&signal(URI_UNKNOWN, SignalOperator::Gt, 30.0)));
        assert!(message.contains(URI_UNKNOWN));
    }

    // ---------- 重复等价叶子 ----------

    #[test]
    fn rejects_duplicate_event_leaf() {
        let message = err_message(validator().validate(&all_of(vec![
            event("driver.entered"),
            event("driver.entered"),
        ])));
        assert!(message.contains("duplicate"));
        assert!(message.contains("driver.entered"));
    }

    #[test]
    fn rejects_duplicate_signal_leaf() {
        let message = err_message(validator().validate(&all_of(vec![
            signal(URI_INTERIOR_TEMP, SignalOperator::Gt, 28.0),
            signal(URI_INTERIOR_TEMP, SignalOperator::Gt, 28.0),
        ])));
        assert!(message.contains("duplicate"));
        assert!(message.contains(URI_INTERIOR_TEMP));
    }

    // ---------- 信号区间冲突 ----------

    #[test]
    fn rejects_empty_signal_range_from_exclusive_bounds() {
        let message = err_message(validator().validate(&all_of(vec![
            signal(URI_INTERIOR_TEMP, SignalOperator::Gt, 30.0),
            signal(URI_INTERIOR_TEMP, SignalOperator::Lt, 20.0),
        ])));
        assert!(message.contains(URI_INTERIOR_TEMP));
        assert!(message.contains("empty"));
    }

    #[test]
    fn rejects_empty_signal_range_when_lower_equals_upper_and_one_exclusive() {
        let message = err_message(validator().validate(&all_of(vec![
            signal(URI_INTERIOR_TEMP, SignalOperator::Gt, 30.0),
            signal(URI_INTERIOR_TEMP, SignalOperator::Le, 30.0),
        ])));
        assert!(message.contains(URI_INTERIOR_TEMP));
        assert!(message.contains("empty"));
    }

    #[test]
    fn rejects_conflicting_equalities_on_same_signal() {
        let message = err_message(validator().validate(&all_of(vec![
            signal(URI_INTERIOR_TEMP, SignalOperator::Eq, 30.0),
            signal(URI_INTERIOR_TEMP, SignalOperator::Eq, 25.0),
        ])));
        assert!(message.contains(URI_INTERIOR_TEMP));
        assert!(message.contains("30.0"));
        assert!(message.contains("25.0"));
    }

    #[test]
    fn accepts_compatible_signal_bounds() {
        assert!(validator()
            .validate(&all_of(vec![
                signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 20.0),
                signal(URI_INTERIOR_TEMP, SignalOperator::Le, 30.0),
            ]))
            .is_ok());
    }

    #[test]
    fn accepts_legal_multi_signal_composite_across_distinct_uris() {
        assert!(validator()
            .validate(&all_of(vec![
                signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
                signal(URI_PM25, SignalOperator::Gt, 30.0),
            ]))
            .is_ok());
    }

    #[test]
    fn accepts_equality_within_compatible_bounds() {
        assert!(validator()
            .validate(&all_of(vec![
                signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 20.0),
                signal(URI_INTERIOR_TEMP, SignalOperator::Le, 30.0),
                signal(URI_INTERIOR_TEMP, SignalOperator::Eq, 25.0),
            ]))
            .is_ok());
    }

    #[test]
    fn rejects_equality_outside_bounds() {
        let message = err_message(validator().validate(&all_of(vec![
            signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
            signal(URI_INTERIOR_TEMP, SignalOperator::Eq, 20.0),
        ])));
        assert!(message.contains(URI_INTERIOR_TEMP));
        assert!(message.contains("20.0"));
    }

    // ---------- AllOf 结构语义 ----------

    #[test]
    fn rejects_all_of_with_multiple_time_windows() {
        let message = err_message(validator().validate(&all_of(vec![
            daily_window(),
            TriggerCondition::time_window(
                TimeScope::Daily,
                NaiveTime::from_hms_opt(22, 0, 0).expect("valid time"),
                None,
                None,
                SHANGHAI,
            )
            .expect("valid time window"),
            event("driver.entered"),
        ])));
        assert!(message.contains("TimeWindow"));
    }

    #[test]
    fn rejects_all_of_without_event_or_signal_driver() {
        let message = err_message(validator().validate(&all_of(vec![daily_window()])));
        assert!(message.contains("event"));
        assert!(message.contains("signal"));
    }

    #[test]
    fn rejects_all_of_with_unsupported_leaf_type() {
        let calendar = TriggerCondition::Calendar {
            schedule: CalendarSchedule::new_daily(
                NaiveTime::from_hms_opt(20, 0, 0).expect("valid time"),
                SHANGHAI,
            )
            .expect("valid daily schedule"),
        };
        let message =
            err_message(validator().validate(&all_of(vec![calendar, event("driver.entered")])));
        assert!(message.contains("CalendarScheduleCondition"));
    }

    // ---------- 顶层 / 边界 ----------

    #[test]
    fn accepts_top_level_known_event() {
        assert!(validator().validate(&event("driver.entered")).is_ok());
    }

    #[test]
    fn accepts_top_level_known_signal() {
        assert!(validator()
            .validate(&signal(URI_INTERIOR_TEMP, SignalOperator::Gt, 30.0))
            .is_ok());
    }

    #[test]
    fn accepts_top_level_time_window_without_capability_check() {
        assert!(validator().validate(&daily_window()).is_ok());
    }

    // Java rejectsNullCondition / rejectsNullCapabilityInConstructor 的 NPE
    // 用例在 Rust 引用类型下不可表达（引用不可空）。

    #[test]
    fn accepts_legal_mixed_event_and_signal_composite() {
        assert!(validator()
            .validate(&all_of(vec![
                event("driver.entered"),
                signal(URI_INTERIOR_TEMP, SignalOperator::Ge, 28.0),
                signal(URI_PM25, SignalOperator::Gt, 30.0),
                daily_window(),
            ]))
            .is_ok());
    }

    // ---------- AnyOfCondition ----------

    #[test]
    fn validates_any_of_with_known_signal_leaves() {
        assert!(validator()
            .validate(&any_of(vec![
                signal(URI_INTERIOR_TEMP, SignalOperator::Gt, 35.0),
                signal(URI_PM25, SignalOperator::Gt, 30.0),
            ]))
            .is_ok());
    }

    #[test]
    fn validates_any_of_with_known_event_leaf() {
        assert!(validator()
            .validate(&any_of(vec![event("driver.entered")]))
            .is_ok());
    }

    #[test]
    fn validates_all_of_containing_any_of_with_known_signals() {
        assert!(validator()
            .validate(&all_of(vec![
                event("weather.rain"),
                any_of(vec![
                    signal(URI_INTERIOR_TEMP, SignalOperator::Gt, 35.0),
                    signal(URI_PM25, SignalOperator::Gt, 30.0),
                ]),
            ]))
            .is_ok());
    }

    #[test]
    fn rejects_any_of_with_unknown_signal_uri() {
        let message = err_message(validator().validate(&any_of(vec![signal(
            URI_UNKNOWN,
            SignalOperator::Gt,
            0.0,
        )])));
        assert!(message.contains("unknown signal URI"));
    }

    #[test]
    fn rejects_any_of_with_only_time_window_children() {
        let message = err_message(validator().validate(&any_of(vec![daily_window()])));
        assert!(message.contains("at least one EventCondition or SignalThresholdCondition"));
    }

    #[test]
    fn rejects_all_of_containing_any_of_with_unknown_signal() {
        let message = err_message(validator().validate(&all_of(vec![
            event("weather.rain"),
            any_of(vec![signal(URI_UNKNOWN, SignalOperator::Gt, 0.0)]),
        ])));
        assert!(message.contains("unknown signal URI"));
    }
}
