//! 触发条件树（Java `TriggerCondition` sealed interface 及其 8 实现）。
//!
//! Java 的类层次收敛为一个 tagged enum：多态 → `#[serde(tag = "kind")]`，
//! 各 record 的紧凑构造器校验收敛为 `validate()`（任意来源——含 serde
//! 反序列化——的实例都能跑）+ 校验构造 helper（`event` / `signal_threshold`
//! / `time_window` / `all_of` / `any_of`，返回 `Result`）。serde 直反序列化
//! 不经校验/归一化——由 codec 层（change T10）在 `from_value` 后统一跑
//! `validate()`，与 Java「jackson 走紧凑构造器」的不变式对齐。
//!
//! Java 各 record 的语义方法（`TimeWindowCondition.isWithin` /
//! `SignalThresholdCondition.evaluate`）在此以 `TriggerCondition` 的
//! 分发方法 + 模块内自由函数落地。

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Timelike, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::model::aggregate_policy::{
    AggregateExecutionPolicy, AggregateStrategy,
};
use crate::awareness::trigger::model::calendar::CalendarSchedule;

/// 信号阈值比较算子（Java `SignalThresholdCondition.Operator`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SignalOperator {
    Gt,
    Lt,
    Ge,
    Le,
    Eq,
}

/// 轮询信号的触发策略（Java `SignalThresholdCondition.ExecutionStrategy`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SignalExecutionStrategy {
    /// false→true 迁移触发一次（可选 `sustained_for_ms` 去抖）。
    Edge,
    /// 保持 true 期间重复触发（`cooldown_ms` 节流，必填）。
    Periodic,
}

/// 时间窗范围（Java `TimeWindowCondition.TimeScope`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TimeScope {
    /// 每天重复的窗口。
    Daily,
    /// 仅匹配单个日历日。
    OneDate,
}

/// 触发条件（Java `TriggerCondition` sealed 层次：
/// `Once` / `FixedInterval` / `CalendarSchedule` / `Event` / `TimeWindow` /
/// `AllOf` / `SignalThreshold` / `AnyOf`）。
///
/// `Once` / `FixedInterval` 在 Java 侧无构造校验（纯数据），变体字段
/// 直接公开（Rust enum 变体天然如此）；其余变体的不变式见
/// [`TriggerCondition::validate`]。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TriggerCondition {
    /// 一次性时刻触发（Java `OnceCondition`）。
    Once { run_at: DateTime<Utc>, timezone: Tz },
    /// 固定间隔触发（Java `FixedIntervalCondition`）。
    FixedInterval {
        interval_ms: i64,
        timezone: Tz,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schedule_anchor: Option<DateTime<Utc>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_iterations: Option<i64>,
    },
    /// 日历计划触发（Java `CalendarScheduleCondition` 族）。
    Calendar { schedule: CalendarSchedule },
    /// 感知事件触发（Java `EventCondition`）。
    Event {
        event_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subject: Option<String>,
        #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
        attributes: std::collections::HashMap<String, serde_json::Value>,
        #[serde(default)]
        once_per_driving_cycle: bool,
        #[serde(default = "default_event_priority")]
        priority: i32,
    },
    /// 信号阈值条件（Java `SignalThresholdCondition`；guard / 触发源双角色，
    /// 详见 Java 类 javadoc 的两角色说明）。
    SignalThreshold {
        signal_uri: String,
        operator: SignalOperator,
        threshold: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sustained_for_ms: Option<i64>,
        execution_strategy: SignalExecutionStrategy,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cooldown_ms: Option<i64>,
    },
    /// 时间窗守卫（Java `TimeWindowCondition`；半开区间
    /// `[start_time, end_time)`，分钟精度，开放端 = 到当日末尾）。
    TimeWindow {
        scope: TimeScope,
        start_time: NaiveTime,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_time: Option<NaiveTime>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        date: Option<NaiveDate>,
        timezone: Tz,
    },
    /// 复合 AND（Java `AllOfCondition`；不许嵌套 `AllOf`）。
    AllOf {
        conditions: Vec<TriggerCondition>,
        #[serde(default = "AggregateExecutionPolicy::immediate_edge_default")]
        execution_policy: AggregateExecutionPolicy,
    },
    /// 复合 OR（Java `AnyOfCondition`；不许嵌套 `AllOf` / `AnyOf`）。
    AnyOf {
        conditions: Vec<TriggerCondition>,
        #[serde(default = "AggregateExecutionPolicy::immediate_edge_default")]
        execution_policy: AggregateExecutionPolicy,
    },
}

/// Java `EventCondition` 紧凑构造器的 priority 归一化默认值。
fn default_event_priority() -> i32 {
    100
}

impl TriggerCondition {
    /// 事件条件校验构造（Java `EventCondition` 紧凑构造器：
    /// eventType 必填非 blank；`priority <= 0` 静默归一为 100）。
    pub fn event(
        event_type: &str,
        subject: Option<String>,
        attributes: std::collections::HashMap<String, serde_json::Value>,
        once_per_driving_cycle: bool,
        priority: i32,
    ) -> Result<Self, AwarenessError> {
        if event_type.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "eventType is required".into(),
            ));
        }
        Ok(TriggerCondition::Event {
            event_type: event_type.to_owned(),
            subject,
            attributes,
            once_per_driving_cycle,
            priority: if priority <= 0 { 100 } else { priority },
        })
    }

    /// 信号阈值条件校验构造（Java `SignalThresholdCondition` 紧凑构造器）。
    #[allow(clippy::too_many_arguments)]
    pub fn signal_threshold(
        signal_uri: &str,
        operator: SignalOperator,
        threshold: f64,
        sustained_for_ms: Option<i64>,
        execution_strategy: SignalExecutionStrategy,
        cooldown_ms: Option<i64>,
    ) -> Result<Self, AwarenessError> {
        let condition = TriggerCondition::SignalThreshold {
            signal_uri: signal_uri.to_owned(),
            operator,
            threshold,
            sustained_for_ms,
            execution_strategy,
            cooldown_ms,
        };
        validate_signal_threshold(&condition)?;
        Ok(condition)
    }

    /// 时间窗条件校验构造（Java `TimeWindowCondition` 紧凑构造器）。
    pub fn time_window(
        scope: TimeScope,
        start_time: NaiveTime,
        end_time: Option<NaiveTime>,
        date: Option<NaiveDate>,
        timezone: Tz,
    ) -> Result<Self, AwarenessError> {
        let condition = TriggerCondition::TimeWindow {
            scope,
            start_time,
            end_time,
            date,
            timezone,
        };
        validate_time_window(&condition)?;
        Ok(condition)
    }

    /// 复合 AND 校验构造（单参重载：默认 immediate-edge 策略）。
    pub fn all_of(conditions: Vec<TriggerCondition>) -> Result<Self, AwarenessError> {
        Self::all_of_with_policy(conditions, None)
    }

    /// 复合 AND 校验构造（Java 双参构造器；`policy == None` → immediate
    /// edge，对应 Java null 被紧凑构造器补默认）。
    pub fn all_of_with_policy(
        conditions: Vec<TriggerCondition>,
        policy: Option<AggregateExecutionPolicy>,
    ) -> Result<Self, AwarenessError> {
        if conditions.is_empty() {
            return Err(AwarenessError::InvalidContract(
                "conditions must not be empty".into(),
            ));
        }
        if conditions
            .iter()
            .any(|c| matches!(c, TriggerCondition::AllOf { .. }))
        {
            return Err(AwarenessError::InvalidContract(
                "AllOfCondition must not nest another AllOfCondition".into(),
            ));
        }
        Ok(TriggerCondition::AllOf {
            conditions,
            execution_policy: policy.unwrap_or_default(),
        })
    }

    /// 复合 OR 校验构造（单参重载：默认 immediate-edge 策略）。
    pub fn any_of(conditions: Vec<TriggerCondition>) -> Result<Self, AwarenessError> {
        Self::any_of_with_policy(conditions, None)
    }

    /// 复合 OR 校验构造（Java 双参构造器；`policy == None` → immediate edge）。
    pub fn any_of_with_policy(
        conditions: Vec<TriggerCondition>,
        policy: Option<AggregateExecutionPolicy>,
    ) -> Result<Self, AwarenessError> {
        if conditions.is_empty() {
            return Err(AwarenessError::InvalidContract(
                "conditions must not be non-empty".into(),
            ));
        }
        for leaf in &conditions {
            match leaf {
                TriggerCondition::AllOf { .. } => {
                    return Err(AwarenessError::InvalidContract(
                        "AnyOfCondition cannot contain AllOfCondition".into(),
                    ));
                }
                TriggerCondition::AnyOf { .. } => {
                    return Err(AwarenessError::InvalidContract(
                        "AnyOfCondition cannot contain AnyOfCondition".into(),
                    ));
                }
                _ => {}
            }
        }
        Ok(TriggerCondition::AnyOf {
            conditions,
            execution_policy: policy.unwrap_or_default(),
        })
    }

    /// 全量不变式校验（serde / codec 路径的统一校验入口；递归覆盖子条件）。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        match self {
            TriggerCondition::Once { .. } | TriggerCondition::FixedInterval { .. } => Ok(()),
            TriggerCondition::Calendar { schedule } => {
                require_minute_precision(schedule.local_time())
            }
            TriggerCondition::Event { event_type, .. } => {
                if event_type.trim().is_empty() {
                    return Err(AwarenessError::InvalidContract(
                        "eventType is required".into(),
                    ));
                }
                Ok(())
            }
            TriggerCondition::SignalThreshold { .. } => validate_signal_threshold(self),
            TriggerCondition::TimeWindow { .. } => validate_time_window(self),
            TriggerCondition::AllOf {
                conditions,
                execution_policy,
            } => {
                if conditions.is_empty() {
                    return Err(AwarenessError::InvalidContract(
                        "conditions must not be empty".into(),
                    ));
                }
                if conditions
                    .iter()
                    .any(|c| matches!(c, TriggerCondition::AllOf { .. }))
                {
                    return Err(AwarenessError::InvalidContract(
                        "AllOfCondition must not nest another AllOfCondition".into(),
                    ));
                }
                validate_policy(execution_policy)?;
                for child in conditions {
                    child.validate()?;
                }
                Ok(())
            }
            TriggerCondition::AnyOf {
                conditions,
                execution_policy,
            } => {
                if conditions.is_empty() {
                    return Err(AwarenessError::InvalidContract(
                        "conditions must not be non-empty".into(),
                    ));
                }
                for leaf in conditions {
                    match leaf {
                        TriggerCondition::AllOf { .. } => {
                            return Err(AwarenessError::InvalidContract(
                                "AnyOfCondition cannot contain AllOfCondition".into(),
                            ));
                        }
                        TriggerCondition::AnyOf { .. } => {
                            return Err(AwarenessError::InvalidContract(
                                "AnyOfCondition cannot contain AnyOfCondition".into(),
                            ));
                        }
                        _ => {}
                    }
                }
                validate_policy(execution_policy)?;
                for child in conditions {
                    child.validate()?;
                }
                Ok(())
            }
        }
    }

    /// Java `TimeWindowCondition.isWithin(Instant)` 的分发入口：
    /// 非时间窗条件返回 `None`。
    pub fn is_within_time_window(&self, instant: &DateTime<Utc>) -> Option<bool> {
        match self {
            TriggerCondition::TimeWindow {
                scope,
                start_time,
                end_time,
                date,
                timezone,
            } => Some(time_window_is_within(
                *scope,
                *start_time,
                *end_time,
                *date,
                *timezone,
                instant,
            )),
            _ => None,
        }
    }

    /// Java `SignalThresholdCondition.evaluate(double)` 的分发入口：
    /// 非信号阈值条件返回 `None`。
    pub fn evaluate_signal_threshold(&self, current_value: f64) -> Option<bool> {
        match self {
            TriggerCondition::SignalThreshold {
                operator,
                threshold,
                ..
            } => Some(signal_evaluate(*operator, *threshold, current_value)),
            _ => None,
        }
    }

    /// Java `CalendarScheduleCondition.nextOccurrence(Instant)` 的分发入口：
    /// 非日历条件返回 `None`。
    pub fn next_calendar_occurrence(&self, after: &DateTime<Utc>) -> Option<Option<DateTime<Utc>>> {
        match self {
            TriggerCondition::Calendar { schedule } => Some(schedule.next_occurrence(after)),
            _ => None,
        }
    }
}

fn validate_policy(policy: &AggregateExecutionPolicy) -> Result<(), AwarenessError> {
    if policy.sustained_for_ms().is_some_and(|ms| ms <= 0) {
        return Err(AwarenessError::InvalidContract(
            "sustainedFor must be positive".into(),
        ));
    }
    if policy.cooldown_ms().is_some_and(|ms| ms <= 0) {
        return Err(AwarenessError::InvalidContract(
            "cooldown must be positive".into(),
        ));
    }
    Ok(())
}

/// Java `SignalThresholdCondition` 紧凑构造器校验。
fn validate_signal_threshold(condition: &TriggerCondition) -> Result<(), AwarenessError> {
    let TriggerCondition::SignalThreshold {
        signal_uri,
        threshold,
        sustained_for_ms,
        execution_strategy,
        cooldown_ms,
        ..
    } = condition
    else {
        return Ok(());
    };
    if signal_uri.trim().is_empty() {
        return Err(AwarenessError::InvalidContract(
            "signalUri is required".into(),
        ));
    }
    if !threshold.is_finite() {
        return Err(AwarenessError::InvalidContract(format!(
            "threshold must be finite: {threshold}"
        )));
    }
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
    if *execution_strategy == SignalExecutionStrategy::Periodic && cooldown_ms.is_none() {
        return Err(AwarenessError::InvalidContract(
            "cooldown is required for PERIODIC executionStrategy".into(),
        ));
    }
    Ok(())
}

/// Java `TimeWindowCondition` 紧凑构造器校验。
fn validate_time_window(condition: &TriggerCondition) -> Result<(), AwarenessError> {
    let TriggerCondition::TimeWindow {
        scope,
        start_time,
        end_time,
        date,
        ..
    } = condition
    else {
        return Ok(());
    };
    require_minute_precision(*start_time)?;
    if let Some(end) = end_time {
        require_minute_precision(*end)?;
        if end <= start_time {
            return Err(AwarenessError::InvalidContract(
                "endTime must be strictly after startTime".into(),
            ));
        }
    }
    match scope {
        TimeScope::Daily => {
            if date.is_some() {
                return Err(AwarenessError::InvalidContract(
                    "date must be null for DAILY scope".into(),
                ));
            }
        }
        TimeScope::OneDate => {
            if date.is_none() {
                return Err(AwarenessError::InvalidContract(
                    "date is required for ONE_DATE scope".into(),
                ));
            }
        }
    }
    Ok(())
}

fn require_minute_precision(time: NaiveTime) -> Result<(), AwarenessError> {
    if time.second() != 0 || time.nanosecond() != 0 {
        return Err(AwarenessError::InvalidContract(
            "time must have minute precision".into(),
        ));
    }
    Ok(())
}

/// Java `TimeWindowCondition.isWithin`：instant 按显式时区的墙钟解读；
/// 半开区间 `[start, end)`，`end == None` = 到当日末尾；`ONE_DATE`
/// 只匹配指定日历日。
pub(crate) fn time_window_is_within(
    scope: TimeScope,
    start_time: NaiveTime,
    end_time: Option<NaiveTime>,
    date: Option<NaiveDate>,
    timezone: Tz,
    instant: &DateTime<Utc>,
) -> bool {
    let local = instant.with_timezone(&timezone);
    let local_date = local.date_naive();
    if scope == TimeScope::OneDate && date != Some(local_date) {
        return false;
    }
    let event_time = local.time();
    if event_time < start_time {
        return false;
    }
    if let Some(end) = end_time {
        if event_time >= end {
            return false;
        }
    }
    true
}

/// Java `SignalThresholdCondition.evaluate`。
pub(crate) fn signal_evaluate(
    operator: SignalOperator,
    threshold: f64,
    current_value: f64,
) -> bool {
    match operator {
        SignalOperator::Gt => current_value > threshold,
        SignalOperator::Lt => current_value < threshold,
        SignalOperator::Ge => current_value >= threshold,
        SignalOperator::Le => current_value <= threshold,
        SignalOperator::Eq => current_value == threshold,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::collections::HashMap;

    const SHANGHAI: Tz = Tz::Asia__Shanghai;
    const EIGHT_PM: NaiveTime = NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    const TEN_PM: NaiveTime = NaiveTime::from_hms_opt(22, 0, 0).unwrap();

    fn daily_window() -> TriggerCondition {
        TriggerCondition::time_window(TimeScope::Daily, EIGHT_PM, None, None, SHANGHAI)
            .expect("valid window")
    }

    fn driver_entered() -> TriggerCondition {
        TriggerCondition::event("driver.entered", None, HashMap::new(), true, 100)
            .expect("valid event")
    }

    fn utc_at(hh: i64, mm: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 8, 31, ((hh - 8 + 24) % 24) as u32, mm, 0)
            .unwrap()
    }

    // ---------- AllOf（Java AllOfConditionTest） ----------

    #[test]
    fn all_of_retains_conditions_in_order() {
        let all =
            TriggerCondition::all_of(vec![daily_window(), driver_entered()]).expect("valid all-of");
        let TriggerCondition::AllOf { conditions, .. } = &all else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 2);
        assert!(matches!(conditions[0], TriggerCondition::TimeWindow { .. }));
        assert!(matches!(conditions[1], TriggerCondition::Event { .. }));
    }

    #[test]
    fn all_of_value_semantics_isolates_caller_list() {
        // Java: conditionsAreCopiedIntoAnImmutableList —— 修改入参列表不影响内部。
        let mut caller = vec![daily_window()];
        let all = TriggerCondition::all_of(caller.clone()).expect("valid all-of");
        caller.push(driver_entered());
        let TriggerCondition::AllOf { conditions, .. } = &all else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 1);
    }

    #[test]
    fn all_of_rejects_empty_conditions() {
        assert!(TriggerCondition::all_of(vec![]).is_err());
    }

    #[test]
    fn all_of_rejects_nested_all_of() {
        let inner = TriggerCondition::all_of(vec![daily_window(), driver_entered()]).unwrap();
        let err = TriggerCondition::all_of(vec![inner, driver_entered()])
            .expect_err("must reject nested");
        assert!(err.to_string().contains("AllOfCondition"));
    }

    #[test]
    fn all_of_accepts_one_date_window_and_event() {
        let one_date = TriggerCondition::time_window(
            TimeScope::OneDate,
            EIGHT_PM,
            None,
            NaiveDate::from_ymd_opt(2026, 8, 31),
            SHANGHAI,
        )
        .expect("valid one-date window");
        let all = TriggerCondition::all_of(vec![one_date, driver_entered()]).unwrap();
        let TriggerCondition::AllOf { conditions, .. } = &all else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 2);
    }

    #[test]
    fn all_of_single_condition_is_allowed() {
        let all = TriggerCondition::all_of(vec![driver_entered()]).unwrap();
        let TriggerCondition::AllOf { conditions, .. } = &all else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 1);
    }

    // ---------- AnyOf（Java AnyOfConditionTest） ----------

    fn signal_leaf(uri: &str, threshold: f64) -> TriggerCondition {
        TriggerCondition::signal_threshold(
            uri,
            SignalOperator::Gt,
            threshold,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal leaf")
    }

    #[test]
    fn any_of_creates_with_leaf_conditions() {
        let any = TriggerCondition::any_of(vec![
            signal_leaf("car://Window/Row1/Left", 0.0),
            signal_leaf("car://Window/Row1/Right", 0.0),
        ])
        .expect("valid any-of");
        let TriggerCondition::AnyOf { conditions, .. } = &any else {
            panic!("not any-of");
        };
        assert_eq!(conditions.len(), 2);
    }

    #[test]
    fn any_of_rejects_empty_conditions() {
        assert!(TriggerCondition::any_of(vec![]).is_err());
    }

    #[test]
    fn any_of_rejects_nested_all_of() {
        let all_of = TriggerCondition::all_of(vec![signal_leaf("car://Temp", 35.0)]).unwrap();
        let err = TriggerCondition::any_of(vec![all_of]).expect_err("must reject");
        assert!(err
            .to_string()
            .contains("AnyOfCondition cannot contain AllOf"));
    }

    #[test]
    fn any_of_rejects_nested_any_of() {
        let inner = TriggerCondition::any_of(vec![signal_leaf("car://Temp", 35.0)]).unwrap();
        let err = TriggerCondition::any_of(vec![inner]).expect_err("must reject");
        assert!(err
            .to_string()
            .contains("AnyOfCondition cannot contain AnyOf"));
    }

    #[test]
    fn all_of_can_contain_any_of() {
        let any_of =
            TriggerCondition::any_of(vec![signal_leaf("car://Window/Row1/Left", 0.0)]).unwrap();
        let all_of =
            TriggerCondition::all_of(vec![signal_leaf("car://Temp", 35.0), any_of]).expect("valid");
        let TriggerCondition::AllOf { conditions, .. } = &all_of else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 2);
        assert!(matches!(conditions[1], TriggerCondition::AnyOf { .. }));
    }

    #[test]
    fn any_of_single_arg_defaults_to_immediate_edge() {
        let any = TriggerCondition::any_of(vec![signal_leaf("car://x", 1.0)]).unwrap();
        let TriggerCondition::AnyOf {
            execution_policy, ..
        } = &any
        else {
            panic!("not any-of");
        };
        assert_eq!(
            *execution_policy,
            AggregateExecutionPolicy::immediate_edge()
        );
    }

    #[test]
    fn any_of_two_arg_preserves_execution_policy() {
        let policy =
            AggregateExecutionPolicy::new(Some(2_000), AggregateStrategy::Edge, None).unwrap();
        let any = TriggerCondition::any_of_with_policy(
            vec![signal_leaf("car://x", 1.0)],
            Some(policy.clone()),
        )
        .unwrap();
        let TriggerCondition::AnyOf {
            execution_policy, ..
        } = &any
        else {
            panic!("not any-of");
        };
        assert_eq!(*execution_policy, policy);
    }

    #[test]
    fn any_of_null_policy_coerced_to_immediate_edge() {
        let any =
            TriggerCondition::any_of_with_policy(vec![signal_leaf("car://x", 1.0)], None).unwrap();
        let TriggerCondition::AnyOf {
            execution_policy, ..
        } = &any
        else {
            panic!("not any-of");
        };
        assert_eq!(
            *execution_policy,
            AggregateExecutionPolicy::immediate_edge()
        );
    }

    // ---------- Event（Java EventConditionTest） ----------

    #[test]
    fn event_requires_non_blank_event_type() {
        // Java null/""/blank 三用例 → Rust 空串/空白承担同一「必填非空」语义。
        assert!(TriggerCondition::event("", None, HashMap::new(), false, 100).is_err());
        assert!(TriggerCondition::event("  ", None, HashMap::new(), false, 100).is_err());
    }

    #[test]
    fn event_attributes_default_to_empty() {
        let cond =
            TriggerCondition::event("driving.started", None, HashMap::new(), false, 100).unwrap();
        let TriggerCondition::Event { attributes, .. } = &cond else {
            panic!("not event");
        };
        assert!(attributes.is_empty());
    }

    #[test]
    fn event_attributes_are_isolated_from_caller() {
        let mut attrs = HashMap::new();
        attrs.insert(
            "deviceId".to_owned(),
            serde_json::Value::String("dev-1".into()),
        );
        let cond =
            TriggerCondition::event("driving.started", None, attrs.clone(), true, 50).unwrap();
        attrs.insert("leaked".to_owned(), serde_json::Value::Bool(true));
        let TriggerCondition::Event { attributes, .. } = &cond else {
            panic!("not event");
        };
        assert!(!attributes.contains_key("leaked"));
    }

    #[test]
    fn event_priority_defaults_to_100_when_zero_or_negative() {
        let cond = TriggerCondition::event("type", None, HashMap::new(), false, 0).unwrap();
        let TriggerCondition::Event { priority, .. } = &cond else {
            panic!("not event");
        };
        assert_eq!(*priority, 100);
        let cond = TriggerCondition::event("type", None, HashMap::new(), false, -5).unwrap();
        let TriggerCondition::Event { priority, .. } = &cond else {
            panic!("not event");
        };
        assert_eq!(*priority, 100);
    }

    #[test]
    fn event_priority_retained_when_positive() {
        let cond = TriggerCondition::event("type", None, HashMap::new(), false, 50).unwrap();
        let TriggerCondition::Event { priority, .. } = &cond else {
            panic!("not event");
        };
        assert_eq!(*priority, 50);
    }

    #[test]
    fn event_subject_may_be_absent_and_once_flag_stored() {
        let cond = TriggerCondition::event("type", None, HashMap::new(), false, 100).unwrap();
        let TriggerCondition::Event { subject, .. } = &cond else {
            panic!("not event");
        };
        assert!(subject.is_none());

        let cond = TriggerCondition::event("type", Some("subj".into()), HashMap::new(), true, 100)
            .unwrap();
        let TriggerCondition::Event {
            subject,
            once_per_driving_cycle,
            ..
        } = &cond
        else {
            panic!("not event");
        };
        assert_eq!(subject.as_deref(), Some("subj"));
        assert!(*once_per_driving_cycle);
    }

    // ---------- SignalThreshold（Java SignalThresholdConditionTest） ----------

    const INTERIOR_TEMP: &str = "car://Vehicle/Cabin/Climate/InteriorTemperature";

    fn signal(
        uri: &str,
        operator: SignalOperator,
        threshold: f64,
        sustained: Option<i64>,
        strategy: SignalExecutionStrategy,
        cooldown: Option<i64>,
    ) -> Result<TriggerCondition, AwarenessError> {
        TriggerCondition::signal_threshold(uri, operator, threshold, sustained, strategy, cooldown)
    }

    #[test]
    fn signal_edge_minimal_fields_accepted() {
        let cond = signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .unwrap();
        let TriggerCondition::SignalThreshold {
            signal_uri,
            operator,
            threshold,
            sustained_for_ms,
            execution_strategy,
            cooldown_ms,
        } = &cond
        else {
            panic!("not signal");
        };
        assert_eq!(signal_uri, INTERIOR_TEMP);
        assert_eq!(*operator, SignalOperator::Gt);
        assert_eq!(*threshold, 30.0);
        assert_eq!(*sustained_for_ms, None);
        assert_eq!(*execution_strategy, SignalExecutionStrategy::Edge);
        assert_eq!(*cooldown_ms, None);
    }

    #[test]
    fn signal_edge_with_debounce_and_rearm_keeps_durations() {
        let cond = signal(
            INTERIOR_TEMP,
            SignalOperator::Ge,
            30.0,
            Some(3_000),
            SignalExecutionStrategy::Edge,
            Some(60_000),
        )
        .unwrap();
        let TriggerCondition::SignalThreshold {
            sustained_for_ms,
            cooldown_ms,
            ..
        } = &cond
        else {
            panic!("not signal");
        };
        assert_eq!(*sustained_for_ms, Some(3_000));
        assert_eq!(*cooldown_ms, Some(60_000));
    }

    #[test]
    fn signal_periodic_requires_cooldown() {
        let cond = signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Periodic,
            Some(300_000),
        )
        .unwrap();
        let TriggerCondition::SignalThreshold {
            execution_strategy,
            cooldown_ms,
            ..
        } = &cond
        else {
            panic!("not signal");
        };
        assert_eq!(*execution_strategy, SignalExecutionStrategy::Periodic);
        assert_eq!(*cooldown_ms, Some(300_000));

        assert!(signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Periodic,
            None
        )
        .is_err());
    }

    #[test]
    fn signal_accepts_negative_threshold() {
        let cond = signal(
            "car://Vehicle/Body/Speed",
            SignalOperator::Lt,
            -5.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .unwrap();
        let TriggerCondition::SignalThreshold { threshold, .. } = &cond else {
            panic!("not signal");
        };
        assert_eq!(*threshold, -5.0);
    }

    #[test]
    fn signal_rejects_blank_uri() {
        assert!(signal(
            "  ",
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Edge,
            None
        )
        .is_err());
        // Java null uri → Rust 空串承担同一必填语义。
        assert!(signal(
            "",
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Edge,
            None
        )
        .is_err());
    }

    #[test]
    fn signal_rejects_non_finite_threshold() {
        for bad in [f64::NAN, f64::INFINITY] {
            assert!(signal(
                INTERIOR_TEMP,
                SignalOperator::Gt,
                bad,
                None,
                SignalExecutionStrategy::Edge,
                None
            )
            .is_err());
        }
    }

    #[test]
    fn signal_rejects_non_positive_durations() {
        assert!(signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            Some(0),
            SignalExecutionStrategy::Edge,
            None
        )
        .is_err());
        assert!(signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            Some(-1_000),
            SignalExecutionStrategy::Edge,
            None
        )
        .is_err());
        assert!(signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Periodic,
            Some(0)
        )
        .is_err());
        assert!(signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Periodic,
            Some(-60_000)
        )
        .is_err());
    }

    #[test]
    fn signal_evaluate_operators() {
        let cases: [(SignalOperator, f64, f64, f64, f64, f64, bool); 5] = [
            // (operator, threshold, eq_val, gt_val, lt_val, near_val, eq_expected)
            (SignalOperator::Gt, 30.0, 30.0, 30.1, 29.9, 30.0001, false),
            (SignalOperator::Lt, 30.0, 30.0, 30.1, 29.9, 29.9999, false),
            (SignalOperator::Ge, 30.0, 30.0, 30.1, 29.9, 30.0001, true),
            (SignalOperator::Le, 30.0, 30.0, 30.1, 29.9, 29.9999, true),
            (SignalOperator::Eq, 30.0, 30.0, 30.1, 29.9, 30.0001, true),
        ];
        for (operator, threshold, eq_v, gt_v, lt_v, near_v, eq_expected) in cases {
            let cond = signal(
                INTERIOR_TEMP,
                operator,
                threshold,
                None,
                SignalExecutionStrategy::Edge,
                None,
            )
            .unwrap();
            assert_eq!(
                cond.evaluate_signal_threshold(eq_v),
                Some(eq_expected),
                "{operator:?} @ {threshold} vs {eq_v}"
            );
            assert_eq!(
                cond.evaluate_signal_threshold(gt_v),
                Some(matches!(operator, SignalOperator::Gt | SignalOperator::Ge)),
                "{operator:?} @ {threshold} vs {gt_v}"
            );
            assert_eq!(
                cond.evaluate_signal_threshold(lt_v),
                Some(matches!(operator, SignalOperator::Lt | SignalOperator::Le)),
                "{operator:?} @ {threshold} vs {lt_v}"
            );
            // EQ 的 ±0.0001 都不匹配（除 GE/LE 依赖符号）。
            let near_expected = match operator {
                SignalOperator::Eq => false,
                SignalOperator::Gt | SignalOperator::Ge => near_v > threshold,
                SignalOperator::Lt | SignalOperator::Le => near_v < threshold,
            };
            assert_eq!(
                cond.evaluate_signal_threshold(near_v),
                Some(near_expected),
                "{operator:?} @ {threshold} vs {near_v}"
            );
        }
    }

    #[test]
    fn signal_evaluate_handles_negative_threshold() {
        let cond = signal(
            "car://Vehicle/Body/Speed",
            SignalOperator::Lt,
            -5.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .unwrap();
        assert_eq!(cond.evaluate_signal_threshold(-6.0), Some(true));
        assert_eq!(cond.evaluate_signal_threshold(-5.0), Some(false));
        assert_eq!(cond.evaluate_signal_threshold(-4.0), Some(false));
    }

    // ---------- TimeWindow（Java TimeWindowConditionTest） ----------

    #[test]
    fn time_window_daily_open_end_keeps_fields() {
        let cond = TriggerCondition::time_window(
            TimeScope::Daily,
            EIGHT_PM,
            None,
            None,
            Tz::Asia__Shanghai,
        )
        .unwrap();
        let TriggerCondition::TimeWindow {
            scope,
            start_time,
            end_time,
            date,
            timezone,
        } = &cond
        else {
            panic!("not time window");
        };
        assert_eq!(*scope, TimeScope::Daily);
        assert_eq!(*start_time, EIGHT_PM);
        assert_eq!(*end_time, None);
        assert_eq!(*date, None);
        assert_eq!(*timezone, Tz::Asia__Shanghai);
    }

    #[test]
    fn time_window_bounded_end_keeps_end_time() {
        let cond =
            TriggerCondition::time_window(TimeScope::Daily, EIGHT_PM, Some(TEN_PM), None, SHANGHAI)
                .unwrap();
        let TriggerCondition::TimeWindow { end_time, .. } = &cond else {
            panic!("not time window");
        };
        assert_eq!(*end_time, Some(TEN_PM));
    }

    #[test]
    fn time_window_one_date_requires_date() {
        let cond = TriggerCondition::time_window(
            TimeScope::OneDate,
            EIGHT_PM,
            None,
            NaiveDate::from_ymd_opt(2026, 8, 31),
            SHANGHAI,
        )
        .unwrap();
        let TriggerCondition::TimeWindow { scope, date, .. } = &cond else {
            panic!("not time window");
        };
        assert_eq!(*scope, TimeScope::OneDate);
        assert!(date.is_some());

        // Java rejectsMissingDateOnOneDateScope：ONE_DATE 无 date。
        assert!(
            TriggerCondition::time_window(TimeScope::OneDate, EIGHT_PM, None, None, SHANGHAI)
                .is_err()
        );
    }

    #[test]
    fn time_window_rejects_non_minute_precision() {
        let with_seconds = NaiveTime::from_hms_opt(20, 0, 5).unwrap();
        let with_nanos = NaiveTime::from_hms_nano_opt(22, 0, 30, 1).unwrap();
        assert!(TriggerCondition::time_window(
            TimeScope::Daily,
            with_seconds,
            None,
            None,
            SHANGHAI
        )
        .is_err());
        assert!(TriggerCondition::time_window(
            TimeScope::Daily,
            EIGHT_PM,
            Some(with_nanos),
            None,
            SHANGHAI
        )
        .is_err());
    }

    #[test]
    fn time_window_rejects_end_not_after_start() {
        assert!(TriggerCondition::time_window(
            TimeScope::Daily,
            EIGHT_PM,
            Some(EIGHT_PM),
            None,
            SHANGHAI
        )
        .is_err());
        assert!(TriggerCondition::time_window(
            TimeScope::Daily,
            TEN_PM,
            Some(EIGHT_PM),
            None,
            SHANGHAI
        )
        .is_err());
    }

    #[test]
    fn time_window_rejects_date_on_daily_scope() {
        assert!(TriggerCondition::time_window(
            TimeScope::Daily,
            EIGHT_PM,
            None,
            NaiveDate::from_ymd_opt(2026, 8, 31),
            SHANGHAI
        )
        .is_err());
    }

    #[test]
    fn time_window_supports_utc_timezone() {
        let cond =
            TriggerCondition::time_window(TimeScope::Daily, EIGHT_PM, None, None, Tz::Etc__UTC)
                .unwrap();
        let TriggerCondition::TimeWindow { timezone, .. } = &cond else {
            panic!("not time window");
        };
        assert_eq!(*timezone, Tz::Etc__UTC);
    }

    #[test]
    fn time_window_bounded_includes_start_excludes_end() {
        let cond =
            TriggerCondition::time_window(TimeScope::Daily, EIGHT_PM, Some(TEN_PM), None, SHANGHAI)
                .unwrap();
        assert_eq!(cond.is_within_time_window(&utc_at(20, 0)), Some(true));
        assert_eq!(cond.is_within_time_window(&utc_at(20, 1)), Some(true));
        assert_eq!(cond.is_within_time_window(&utc_at(21, 59)), Some(true));
        assert_eq!(cond.is_within_time_window(&utc_at(22, 0)), Some(false));
        assert_eq!(cond.is_within_time_window(&utc_at(19, 59)), Some(false));
    }

    #[test]
    fn time_window_open_end_extends_to_end_of_day() {
        let cond = TriggerCondition::time_window(TimeScope::Daily, EIGHT_PM, None, None, SHANGHAI)
            .unwrap();
        assert_eq!(cond.is_within_time_window(&utc_at(20, 0)), Some(true));
        assert_eq!(cond.is_within_time_window(&utc_at(23, 59)), Some(true));
        assert_eq!(cond.is_within_time_window(&utc_at(19, 59)), Some(false));
    }

    #[test]
    fn time_window_daily_applies_every_day() {
        let cond = TriggerCondition::time_window(TimeScope::Daily, EIGHT_PM, None, None, SHANGHAI)
            .unwrap();
        let on_aug_31 = utc_at(20, 30);
        let on_sep_1 = utc_at(20, 30) + chrono::Duration::days(1);
        assert_eq!(cond.is_within_time_window(&on_aug_31), Some(true));
        assert_eq!(cond.is_within_time_window(&on_sep_1), Some(true));
    }

    #[test]
    fn time_window_one_date_matches_only_that_date() {
        let cond = TriggerCondition::time_window(
            TimeScope::OneDate,
            EIGHT_PM,
            None,
            NaiveDate::from_ymd_opt(2026, 8, 31),
            SHANGHAI,
        )
        .unwrap();
        assert_eq!(cond.is_within_time_window(&utc_at(20, 30)), Some(true));
        let next_day = utc_at(20, 30) + chrono::Duration::days(1);
        assert_eq!(cond.is_within_time_window(&next_day), Some(false));
    }

    #[test]
    fn time_window_uses_wall_clock_of_configured_timezone() {
        let shanghai_window =
            TriggerCondition::time_window(TimeScope::Daily, EIGHT_PM, Some(TEN_PM), None, SHANGHAI)
                .unwrap();
        let utc_window = TriggerCondition::time_window(
            TimeScope::Daily,
            EIGHT_PM,
            Some(TEN_PM),
            None,
            Tz::Etc__UTC,
        )
        .unwrap();
        let twelve_thirty_utc = utc_at(20, 30); // 12:30 UTC
        assert_eq!(
            shanghai_window.is_within_time_window(&twelve_thirty_utc),
            Some(true)
        );
        assert_eq!(
            utc_window.is_within_time_window(&twelve_thirty_utc),
            Some(false)
        );
    }

    #[test]
    fn time_window_midnight_start_matches_all_day() {
        let midnight = NaiveTime::from_hms_opt(0, 0, 0).unwrap();
        let cond = TriggerCondition::time_window(TimeScope::Daily, midnight, None, None, SHANGHAI)
            .unwrap();
        assert_eq!(cond.is_within_time_window(&utc_at(0, 0)), Some(true));
        assert_eq!(cond.is_within_time_window(&utc_at(12, 0)), Some(true));
        assert_eq!(cond.is_within_time_window(&utc_at(23, 59)), Some(true));
    }

    #[test]
    fn time_window_midnight_to_2359_covers_full_day() {
        let midnight = NaiveTime::from_hms_opt(0, 0, 0).unwrap();
        let before_midnight = NaiveTime::from_hms_opt(23, 59, 0).unwrap();
        let cond = TriggerCondition::time_window(
            TimeScope::Daily,
            midnight,
            Some(before_midnight),
            None,
            SHANGHAI,
        )
        .unwrap();
        assert_eq!(cond.is_within_time_window(&utc_at(0, 0)), Some(true));
        assert_eq!(cond.is_within_time_window(&utc_at(23, 58)), Some(true));
        assert_eq!(cond.is_within_time_window(&utc_at(23, 59)), Some(false));
    }

    // ---------- serde 形状 ----------

    #[test]
    fn condition_round_trips_through_tagged_json() {
        let all = TriggerCondition::all_of(vec![daily_window(), driver_entered()]).unwrap();
        let json = serde_json::to_value(&all).expect("serialize");
        assert_eq!(
            json.get("kind").and_then(|k| k.as_str()),
            Some("allOf"),
            "tag 形状：{{kind:\"allOf\",...}}"
        );
        let back: TriggerCondition = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back, all);
    }

    #[test]
    fn all_of_missing_policy_defaults_to_immediate_edge() {
        let json = serde_json::json!({
            "kind": "allOf",
            "conditions": [
                {"kind": "once", "runAt": "2026-08-31T12:00:00Z", "timezone": "UTC"}
            ]
        });
        let back: TriggerCondition = serde_json::from_value(json).expect("deserialize");
        let TriggerCondition::AllOf {
            execution_policy, ..
        } = &back
        else {
            panic!("not all-of");
        };
        assert_eq!(
            *execution_policy,
            AggregateExecutionPolicy::immediate_edge()
        );
    }

    #[test]
    fn validate_catches_serde_constructed_violations() {
        // serde 直构非法 Event（空 eventType）→ validate 必须拒绝（codec 路径的
        // 统一校验入口，T10 消费）。
        let bad = serde_json::json!({
            "kind": "event",
            "eventType": "",
            "priority": 100
        });
        let back: TriggerCondition = serde_json::from_value(bad).expect("deserialize");
        assert!(back.validate().is_err());

        // serde 缺省 priority → 默认 100（default_event_priority）。
        let ok = serde_json::json!({
            "kind": "event",
            "eventType": "driver.entered"
        });
        let back: TriggerCondition = serde_json::from_value(ok).expect("deserialize");
        let TriggerCondition::Event { priority, .. } = &back else {
            panic!("not event");
        };
        assert_eq!(*priority, 100);
        assert!(back.validate().is_ok());
    }
}
