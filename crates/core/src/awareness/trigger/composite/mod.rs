//! 组合条件求值（Java `com.openjiuwen.core.awareness.trigger.composite` 包）。
//!
//! Java composite 包 5 文件中的 `AggregateExecutionPolicy` 已随 T04 作为
//! model 伴生数据落在 `trigger/model/aggregate_policy.rs`（`AllOf` /
//! `AnyOf` 默认构造依赖）；本模块承载其余 4 件：
//!
//! - [`fact_set`]：`ConditionFactSet`——不可变事实快照（state / signal /
//!   occurrence 三类事实 + builder）
//! - [`evaluation`]：`CompositeEvaluation`——三值逻辑（TRUE / FALSE /
//!   UNKNOWN）求值结果与 matched-leaves 语义
//! - [`evaluator`]：`CompositeConditionEvaluator`——无状态求值器
//!   （`evaluate` / `evaluate_any` / `evaluate_any_of`）
//! - [`validator`]：`ConditionSemanticValidator`——能力感知的语义一致性
//!   校验（事件/信号能力存在性、状态键冲突、空信号区间）
//!
//! Java 的 `IllegalArgumentException`（`evaluateAny` 不支持的复合类型、
//! validator 的全部拒绝分支）在此收敛为
//! [`AwarenessError::InvalidContract`](crate::awareness::errors::AwarenessError)
//! + `Result`；`NullPointerException` 分支由 Rust 引用不可空直接消除，
//! 对应 Java 测试以注释标注不再可表达。
//!
//! 诊断字符串（leaf id / reason / 错误消息）逐字对齐 Java 的字符串拼接
//! 产物，包括 Java 特有的标量 / `Map` / `Duration` / `LocalTime` /
//! `Instant` / 枚举名渲染——由本文件底部的私有渲染 helper 统一承载，
//! 供 evaluator 与 validator 共用。注意 evaluator 与 validator 的
//! signal leaf id 格式有意不同（Java 两处私有 `leafId` 实现即如此）。

mod evaluation;
mod evaluator;
mod fact_set;
mod validator;

pub use evaluation::{CompositeEvaluation, Truth};
pub use evaluator::CompositeConditionEvaluator;
pub use fact_set::{Builder, ConditionFactSet, OccurrenceFact, SignalFact, StateFact};
pub use validator::ConditionSemanticValidator;

use chrono::{DateTime, NaiveDate, NaiveTime, Timelike, Utc};
use chrono_tz::Tz;
use serde_json::Value;
use std::collections::HashMap;

use crate::awareness::trigger::model::{SignalOperator, TimeScope, TriggerCondition};

/// Rust enum 变体 → Java 类简单名（对齐 `getClass().getSimpleName()`）。
/// `pub(crate)`：store 的 unsupported-condition 错误消息也复用（T11）。
pub(crate) fn java_type_name(condition: &TriggerCondition) -> &'static str {
    match condition {
        TriggerCondition::Once { .. } => "OnceCondition",
        TriggerCondition::FixedInterval { .. } => "FixedIntervalCondition",
        TriggerCondition::Calendar { .. } => "CalendarScheduleCondition",
        TriggerCondition::Event { .. } => "EventCondition",
        TriggerCondition::SignalThreshold { .. } => "SignalThresholdCondition",
        TriggerCondition::TimeWindow { .. } => "TimeWindowCondition",
        TriggerCondition::AllOf { .. } => "AllOfCondition",
        TriggerCondition::AnyOf { .. } => "AnyOfCondition",
    }
}

/// Java `String.valueOf(Object)` 语义的标量渲染：null → `"null"`、
/// 布尔/数字原样、字符串**不带引号**；非标量退回 serde_json 的 Display。
pub(super) fn render_scalar(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

/// Java `Map.toString()`：`{k=v, k2=v2}`（空 → `{}`）；值走
/// `String.valueOf`（HashMap 迭代序，与 Java `Map.of` 同为不定序）。
pub(super) fn render_java_map(map: &HashMap<String, Value>) -> String {
    if map.is_empty() {
        return "{}".to_owned();
    }
    let body = map
        .iter()
        .map(|(k, v)| format!("{k}={}", render_scalar(v)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{{{body}}}")
}

/// Java 枚举 `toString()`（enum 常量名）。
pub(super) fn java_operator_name(operator: SignalOperator) -> &'static str {
    match operator {
        SignalOperator::Gt => "GT",
        SignalOperator::Lt => "LT",
        SignalOperator::Ge => "GE",
        SignalOperator::Le => "LE",
        SignalOperator::Eq => "EQ",
    }
}

/// Java 枚举 `toString()`（enum 常量名）。
pub(super) fn java_scope_name(scope: TimeScope) -> &'static str {
    match scope {
        TimeScope::Daily => "DAILY",
        TimeScope::OneDate => "ONE_DATE",
    }
}

/// Java `Double.toString(double)`：始终带小数点（`28.0`）；`{:?}` 同形。
pub(super) fn java_double(value: f64) -> String {
    format!("{value:?}")
}

/// Java `LocalTime.toString()`：秒与纳秒为零时省略（`20:00`，否则
/// `20:00:05`）；时间窗经模型校验恒为分钟精度，恒走省略分支。
pub(super) fn java_local_time(time: NaiveTime) -> String {
    if time.second() == 0 && time.nanosecond() == 0 {
        time.format("%H:%M").to_string()
    } else {
        time.to_string()
    }
}

/// Java `Instant.toString()`：ISO-8601 + `Z` 后缀（秒精度）。
pub(super) fn java_instant(instant: &DateTime<Utc>) -> String {
    instant.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Java `Duration.toString()`：`PT30M` / `PT1M30S` / `PT0.5S`（全零 →
/// `PT0S`）。发生窗经 `EventCapability` 校验恒正，负输入不出现。
pub(super) fn java_duration_ms(ms: i64) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms % 3_600_000) / 60_000;
    let seconds = (ms % 60_000) / 1_000;
    let millis = ms % 1_000;
    let mut out = String::from("PT");
    if hours > 0 {
        out.push_str(&format!("{hours}H"));
    }
    if minutes > 0 {
        out.push_str(&format!("{minutes}M"));
    }
    if millis > 0 {
        // 不足整秒：秒的小数表示，尾零去除（500ms → 0.5S，50ms → 0.05S）。
        let fraction = format!("{millis:03}");
        let fraction = fraction.trim_end_matches('0');
        out.push_str(&format!("{seconds}.{fraction}S"));
    } else if seconds > 0 {
        out.push_str(&format!("{seconds}S"));
    }
    if out == "PT" {
        out.push_str("0S");
    }
    out
}

/// Java `EventCondition` 的 leaf id（evaluator 与 validator 共用同一格式）。
pub(super) fn event_leaf_id(
    event_type: &str,
    subject: Option<&str>,
    attributes: &HashMap<String, Value>,
    once_per_driving_cycle: bool,
    priority: i32,
) -> String {
    format!(
        "EventCondition[eventType={event_type}, subject={}, attributes={}, \
oncePerDrivingCycle={once_per_driving_cycle}, priority={priority}]",
        subject.unwrap_or("null"),
        render_java_map(attributes),
    )
}

/// Java `TimeWindowCondition` 的 leaf id（evaluator 与 validator 共用同一
/// 格式；`endTime` / `date` 为空渲染 `null`）。
pub(super) fn time_window_leaf_id(
    scope: TimeScope,
    start_time: NaiveTime,
    end_time: Option<NaiveTime>,
    date: Option<NaiveDate>,
    timezone: &Tz,
) -> String {
    format!(
        "TimeWindowCondition[scope={}, startTime={}, endTime={}, date={}, timezone={timezone}]",
        java_scope_name(scope),
        java_local_time(start_time),
        end_time
            .map(java_local_time)
            .unwrap_or_else(|| "null".into()),
        date.map(|d| d.to_string()).unwrap_or_else(|| "null".into()),
    )
}
