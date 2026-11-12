//! 触发器定义校验器（Java
//! `com.openjiuwen.core.awareness.trigger.validation.TriggerDefinitionValidator`，
//! 单文件包）。
//!
//! 校验入口 [`TriggerDefinitionValidator::validate`]：身份三键非空
//! （triggerId / ownerId / deviceId）→ 条件树（与 `nextFireAt` 的相容性）
//! → 动作树。Java 的 `IllegalArgumentException` 全数 → `Result`
//! `AwarenessError::InvalidContract`，**消息文本逐字对齐 Java 拼接格式**
//! （`Instant` 的 `toString()` ISO 形状由 `DateTime<Utc>` 的 `{:?}`
//! 承担；`Duration.toString()` 的 `PT#H#M#.#S` 形状由
//! [`format_java_duration_ms`] 复刻）。
//!
//! # Java → Rust 的类型层面消除（不可表达清单）
//!
//! Java 校验器里一大类 null / 不可达分支在 Rust 由类型系统消除（编译期
//! 保证，运行期检查成为死代码故不落）：
//!
//! - `condition must not be null` / `action must not be null` ——枚举字段
//!   非 `Option`；
//! - `condition timezone must be explicit and non-null`（`requireTimezone`）
//!   ——各条件变体的 `timezone: Tz` 非 `Option`；
//! - `Once runAt must not be null` / `FixedInterval interval must not be
//!   null`（Duration 侧）/ `ActionStep arguments must not be null` ——同上；
//! - `unsupported condition type: …` / `unsupported action type: …` ——enum
//!   穷尽匹配，无 else 分支可言。
//!
//! 保留的运行期检查（serde 直构可绕过校验构造 helper，本 validator 是
//! codec 之外的统一防线）：blank 字符串、`scheduleAnchor` / `maxIterations`
//! / `nextFireAt` 的 `Option` 语义、复合条件的驱动叶子与嵌套约束。

use chrono::{DateTime, Timelike, Utc};

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::model::{
    ActionPlanAction, CalendarSchedule, ToolAction, TriggerAction, TriggerCondition,
    TriggerDefinition,
};
use crate::awareness::trigger::source::Clock;

/// Java `MIN_INTERVAL = Duration.ofSeconds(60)`（毫秒形态）。
const MIN_INTERVAL_MS: i64 = 60_000;

/// 触发器定义校验器（Java `TriggerDefinitionValidator`；构造注入时钟）。
///
/// 泛型参数承载注入的 [`Clock`]（Java 构造器的
/// `Objects.requireNonNull(clock, "clock")` 由泛型值语义承担）。
pub struct TriggerDefinitionValidator<C> {
    clock: C,
}

impl<C: Clock> TriggerDefinitionValidator<C> {
    /// Java `TriggerDefinitionValidator(Clock clock)`。
    pub fn new(clock: C) -> Self {
        Self { clock }
    }

    /// Java `validate(TriggerDefinition)`：身份三键 → 条件（携带
    /// `nextFireAt` 相容性）→ 动作。
    pub fn validate(&self, definition: &TriggerDefinition) -> Result<(), AwarenessError> {
        require_non_blank(definition.trigger_id(), "triggerId")?;
        require_non_blank(definition.owner_id(), "ownerId")?;
        require_non_blank(definition.device_id(), "deviceId")?;
        self.validate_condition(definition.condition(), definition.next_fire_at())?;
        self.validate_action(definition.action())?;
        Ok(())
    }

    /// Java `validateCondition(TriggerCondition, Instant)`。
    fn validate_condition(
        &self,
        condition: &TriggerCondition,
        next_fire_at: Option<&DateTime<Utc>>,
    ) -> Result<(), AwarenessError> {
        // Java 的 null-condition 检查与 "unsupported condition type" else
        // 分支由 enum 穷尽匹配消除（见模块文档「不可表达清单」）。
        match condition {
            TriggerCondition::Once { run_at, .. } => self.validate_once(*run_at),
            TriggerCondition::FixedInterval {
                interval_ms,
                schedule_anchor,
                max_iterations,
                ..
            } => self.validate_fixed_interval(
                *interval_ms,
                schedule_anchor.as_ref(),
                *max_iterations,
            ),
            TriggerCondition::Calendar { schedule } => {
                self.validate_calendar(schedule, next_fire_at)
            }
            TriggerCondition::Event { .. } => Ok(()),
            TriggerCondition::TimeWindow { .. } => self.validate_time_window(next_fire_at),
            TriggerCondition::SignalThreshold { .. } => {
                self.validate_signal_threshold(next_fire_at)
            }
            TriggerCondition::AllOf { conditions, .. } => {
                self.validate_all_of(conditions, next_fire_at)
            }
            TriggerCondition::AnyOf { conditions, .. } => {
                self.validate_any_of(conditions, next_fire_at)
            }
        }
    }

    /// Java `validateTimeWindow`（requireTimezone 由非 Option `Tz` 承担）。
    fn validate_time_window(
        &self,
        next_fire_at: Option<&DateTime<Utc>>,
    ) -> Result<(), AwarenessError> {
        if let Some(at) = next_fire_at {
            return Err(AwarenessError::InvalidContract(format!(
                "TimeWindowCondition is event-driven and must not carry a nextFireAt: {at:?}"
            )));
        }
        Ok(())
    }

    /// Java `validateAllOf`。
    fn validate_all_of(
        &self,
        conditions: &[TriggerCondition],
        next_fire_at: Option<&DateTime<Utc>>,
    ) -> Result<(), AwarenessError> {
        if let Some(at) = next_fire_at {
            return Err(AwarenessError::InvalidContract(format!(
                "AllOfCondition is event/poll-driven and must not carry a nextFireAt: {at:?}"
            )));
        }
        let event_count = conditions
            .iter()
            .filter(|c| matches!(c, TriggerCondition::Event { .. }))
            .count();
        let signal_count = conditions
            .iter()
            .filter(|c| matches!(c, TriggerCondition::SignalThreshold { .. }))
            .count();
        let window_count = conditions
            .iter()
            .filter(|c| matches!(c, TriggerCondition::TimeWindow { .. }))
            .count();
        if window_count > 1 {
            return Err(AwarenessError::InvalidContract(format!(
                "AllOfCondition may contain at most one TimeWindowCondition, found {window_count}"
            )));
        }
        if event_count == 0 && signal_count == 0 {
            return Err(AwarenessError::InvalidContract(
                "AllOfCondition must contain at least one event condition or one signal-threshold condition as the trigger driver, found none"
                    .into(),
            ));
        }
        for nested in conditions {
            self.validate_condition(nested, next_fire_at)?;
        }
        Ok(())
    }

    /// Java `validateAnyOf`。
    fn validate_any_of(
        &self,
        conditions: &[TriggerCondition],
        next_fire_at: Option<&DateTime<Utc>>,
    ) -> Result<(), AwarenessError> {
        if let Some(_) = next_fire_at {
            return Err(AwarenessError::InvalidContract(
                "AnyOfCondition is event/polling driven, nextFireAt must be null".into(),
            ));
        }
        for leaf in conditions {
            if matches!(
                leaf,
                TriggerCondition::AllOf { .. } | TriggerCondition::AnyOf { .. }
            ) {
                return Err(AwarenessError::InvalidContract(
                    "AnyOfCondition cannot contain AllOf or AnyOf".into(),
                ));
            }
            self.validate_condition(leaf, next_fire_at)?;
        }
        Ok(())
    }

    /// Java `validateSignalThreshold`（无其他不变式——字段校验在模型层）。
    fn validate_signal_threshold(
        &self,
        next_fire_at: Option<&DateTime<Utc>>,
    ) -> Result<(), AwarenessError> {
        if let Some(at) = next_fire_at {
            return Err(AwarenessError::InvalidContract(format!(
                "SignalThresholdCondition is poll/event-driven and must not carry a nextFireAt: {at:?}"
            )));
        }
        Ok(())
    }

    /// Java `validateCalendar`（requireTimezone 由非 Option `Tz` 承担）。
    fn validate_calendar(
        &self,
        schedule: &CalendarSchedule,
        next_fire_at: Option<&DateTime<Utc>>,
    ) -> Result<(), AwarenessError> {
        let local_time = schedule.local_time();
        if local_time.second() != 0 || local_time.nanosecond() != 0 {
            return Err(AwarenessError::InvalidContract(
                "calendar time must have minute precision".into(),
            ));
        }
        let now = self.clock.now();
        let Some(next_fire_at) = next_fire_at else {
            return Err(AwarenessError::InvalidContract(
                "calendar nextFireAt must not be null".into(),
            ));
        };
        if next_fire_at <= &now {
            return Err(AwarenessError::InvalidContract(format!(
                "calendar nextFireAt must be strictly after now: nextFireAt={next_fire_at:?}, now={now:?}"
            )));
        }
        let expected = schedule.next_occurrence(&now);
        if Some(next_fire_at) != expected.as_ref() {
            // Java：nextFireAt.equals(expected)——expected 为 null 时
            // equals 返回 false、同样落进本分支。
            return Err(AwarenessError::InvalidContract(format!(
                "calendar nextFireAt must be the schedule's next occurrence: expected {expected:?}, got {next_fire_at:?}"
            )));
        }
        Ok(())
    }

    /// Java `validateOnce`（requireTimezone / runAt null 由类型承担）。
    fn validate_once(&self, run_at: DateTime<Utc>) -> Result<(), AwarenessError> {
        let now = self.clock.now();
        if run_at <= now {
            return Err(AwarenessError::InvalidContract(format!(
                "Once runAt must be strictly after now: runAt={run_at:?}, now={now:?}"
            )));
        }
        Ok(())
    }

    /// Java `validateFixedInterval`（requireTimezone / interval null 由类型承担）。
    fn validate_fixed_interval(
        &self,
        interval_ms: i64,
        schedule_anchor: Option<&DateTime<Utc>>,
        max_iterations: Option<i64>,
    ) -> Result<(), AwarenessError> {
        if interval_ms < MIN_INTERVAL_MS {
            return Err(AwarenessError::InvalidContract(format!(
                "FixedInterval interval must be at least 60 seconds: {}",
                format_java_duration_ms(interval_ms)
            )));
        }
        if schedule_anchor.is_none() {
            return Err(AwarenessError::InvalidContract(
                "FixedInterval scheduleAnchor must not be null".into(),
            ));
        }
        if let Some(max_iterations) = max_iterations {
            if max_iterations <= 0 {
                return Err(AwarenessError::InvalidContract(format!(
                    "FixedInterval maxIterations must be positive: {max_iterations}"
                )));
            }
        }
        Ok(())
    }

    /// Java `validateAction`（null 检查与 unsupported 分支由 enum 承担）。
    fn validate_action(&self, action: &TriggerAction) -> Result<(), AwarenessError> {
        match action {
            TriggerAction::Tool(tool) => self.validate_tool_action(tool),
            TriggerAction::Agent(agent) => {
                if agent.agent_target().trim().is_empty() {
                    return Err(AwarenessError::InvalidContract(
                        "AgentAction target must be non-blank".into(),
                    ));
                }
                Ok(())
            }
            TriggerAction::Routed(routed) => {
                self.validate_action(routed.primary_action())?;
                if routed
                    .sa_fallback()
                    .map_or(true, |fallback| fallback.agent_target().trim().is_empty())
                {
                    return Err(AwarenessError::InvalidContract(
                        "RoutedAction SA fallback target must be non-blank".into(),
                    ));
                }
                Ok(())
            }
            TriggerAction::ActionPlan(plan) => self.validate_action_plan(plan),
        }
    }

    /// Java `validateAction` 的 ToolAction 分支。
    fn validate_tool_action(&self, tool: &ToolAction) -> Result<(), AwarenessError> {
        if tool.resource().is_none() && is_blank(tool.approved_target()) {
            return Err(AwarenessError::InvalidContract(
                "ToolAction must carry a resolved ResourceRef or an application-approved target"
                    .into(),
            ));
        }
        Ok(())
    }

    /// Java `validateActionPlan`（arguments null 由非 Option HashMap 承担）。
    fn validate_action_plan(&self, plan: &ActionPlanAction) -> Result<(), AwarenessError> {
        if plan.steps().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "ActionPlanAction must have at least one step".into(),
            ));
        }
        for step in plan.steps() {
            if step.tool_name().trim().is_empty() {
                return Err(AwarenessError::InvalidContract(
                    "ActionStep toolName must be non-blank".into(),
                ));
            }
        }
        Ok(())
    }
}

/// Java `requireNonBlank(value, field)`。
fn require_non_blank(value: &str, field: &str) -> Result<(), AwarenessError> {
    if value.trim().is_empty() {
        return Err(AwarenessError::InvalidContract(format!(
            "{field} must be non-blank"
        )));
    }
    Ok(())
}

/// Java `isBlank(String)`（null 或全空白）。
fn is_blank(value: Option<&str>) -> bool {
    value.map_or(true, |v| v.trim().is_empty())
}

/// Java `Duration.toString()` 形状（`PT#H#M#.#S`）的毫秒粒度复刻。
///
/// 诊断消息逐字对齐的组成部分：Java validator 把 `Duration` 直接拼进
/// `IllegalArgumentException` 消息（`"… at least 60 seconds: " + interval`）。
/// 分解规则照 JDK：时/分/秒向零截断、毫秒补数（`-500ms` → `PT-0.5S`）、
/// 小数 3 位去尾零（`PT0.5S` / `PT0.01S` / `PT0.001S`）。
fn format_java_duration_ms(ms: i64) -> String {
    // Duration.ofMillis 归一：secs 向下、毫秒部分总为正。
    let secs_total = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);

    let hours = secs_total / 3_600;
    let minutes = (secs_total % 3_600) / 60;
    let secs = secs_total % 60;

    let mut buf = String::from("PT");
    if hours != 0 {
        buf.push_str(&format!("{hours}H"));
    }
    if minutes != 0 {
        buf.push_str(&format!("{minutes}M"));
    }
    if secs != 0 || millis != 0 {
        if secs < 0 && millis != 0 {
            if secs == -1 {
                buf.push_str("-0");
            } else {
                buf.push_str(&(secs + 1).to_string());
            }
        } else {
            buf.push_str(&secs.to_string());
        }
        if millis != 0 {
            let frac_ms = if secs < 0 { 1000 - millis } else { millis };
            buf.push('.');
            buf.push_str(&format!("{frac_ms:03}"));
            while buf.ends_with('0') {
                buf.pop();
            }
        }
        buf.push('S');
    } else if hours == 0 && minutes == 0 {
        buf.push_str("0S");
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::trigger::model::{
        ActionStep, AgentAction, ExecutionPlanSummary, IntentSnapshot, RiskContext, RoutedAction,
    };
    use crate::awareness::trigger::model::{
        AggregateExecutionPolicy, AggregateStrategy, SignalExecutionStrategy, SignalOperator,
        TimeScope, TriggerDefinitionBuilder,
    };
    use crate::awareness::trigger::source::{FixedClock, SystemClock};
    use chrono::{NaiveDate, NaiveTime, TimeZone};
    use chrono_tz::Tz;
    use std::collections::HashMap;

    // Java TriggerDefinitionValidatorTest / AllOfConditionValidationTest 共享的
    // 固定时钟锚点：NOW = 2026-08-20T10:00:00Z，TIMEZONE = Asia/Shanghai。
    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap()
    }

    fn validator() -> TriggerDefinitionValidator<FixedClock> {
        TriggerDefinitionValidator::new(FixedClock::new(now()))
    }

    fn plus_seconds(secs: i64) -> DateTime<Utc> {
        now() + chrono::Duration::seconds(secs)
    }

    fn utc(year: i32, month: u32, day: u32, hour: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, min, 0)
            .unwrap()
    }

    // ---------- 通用构造 helper（Java 两测试类的 builder 形状） ----------

    fn valid_once_definition_builder() -> TriggerDefinitionBuilder {
        TriggerDefinition::builder()
            .trigger_id("trigger-1")
            .owner_id("person-1")
            .device_id("car-1")
            .session_id("session-1")
            .condition(TriggerCondition::Once {
                run_at: plus_seconds(300),
                timezone: Tz::Asia__Shanghai,
            })
            .action(TriggerAction::Tool(ToolAction::approved(
                "echo",
                HashMap::new(),
            )))
            .next_fire_at(Some(plus_seconds(300)))
    }

    fn valid_once_definition() -> TriggerDefinition {
        valid_once_definition_builder().build()
    }

    fn interval_definition(interval_ms: i64) -> TriggerDefinition {
        interval_definition_with_max_iterations(interval_ms, None)
    }

    fn interval_definition_with_max_iterations(
        interval_ms: i64,
        max_iterations: Option<i64>,
    ) -> TriggerDefinition {
        TriggerDefinition::builder()
            .trigger_id("trigger-interval")
            .owner_id("person-1")
            .device_id("car-1")
            .condition(TriggerCondition::FixedInterval {
                interval_ms,
                timezone: Tz::Asia__Shanghai,
                schedule_anchor: Some(now()),
                max_iterations,
            })
            .action(TriggerAction::Tool(ToolAction::approved(
                "get_timestamp",
                HashMap::new(),
            )))
            .next_fire_at(Some(now()))
            .build()
    }

    // ---------- Java TriggerDefinitionValidatorTest（8 用例） ----------

    #[test]
    fn validator_rejects_past_once_and_intervals_below_sixty_seconds() {
        // Java: validatorRejectsPastOnceAndIntervalsBelowSixtySeconds
        let past = valid_once_definition_builder()
            .condition(TriggerCondition::Once {
                run_at: plus_seconds(-300),
                timezone: Tz::Asia__Shanghai,
            })
            .next_fire_at(Some(plus_seconds(-300)))
            .build();
        let err = validator().validate(&past).expect_err("past once");
        assert!(err.to_string().contains("runAt"));

        let err = validator()
            .validate(&interval_definition(59_000))
            .expect_err("59s interval");
        assert!(err.to_string().contains("60"));
    }

    #[test]
    fn validator_requires_explicit_timezone_and_action_target() {
        // Java: validatorRequiresExplicitTimezoneAndActionTarget —— 前半
        // （OnceCondition timezone null）由非 Option 的 `Tz` 字段在类型
        // 层面消除、不可表达；后半（ToolAction 无 resource 且
        // approvedTarget 全空白）照搬。
        let no_target = TriggerDefinition::builder()
            .trigger_id("trigger-notarget")
            .owner_id("person-1")
            .device_id("car-1")
            .condition(TriggerCondition::Once {
                run_at: plus_seconds(300),
                timezone: Tz::Asia__Shanghai,
            })
            .action(TriggerAction::Tool(ToolAction::new(
                None,
                Some("  ".into()),
                HashMap::new(),
            )))
            .build();
        assert!(validator().validate(&no_target).is_err());
    }

    #[test]
    fn validator_accepts_valid_once_and_interval_definitions() {
        // Java: validatorAcceptsValidOnceAndIntervalDefinitions
        assert!(validator().validate(&valid_once_definition()).is_ok());
        assert!(validator().validate(&interval_definition(60_000)).is_ok());
        assert!(validator()
            .validate(&interval_definition(5 * 60_000))
            .is_ok());
    }

    #[test]
    fn validator_accepts_calendar_conditions_and_rejects_missing_calendar_zone() {
        // Java: validatorAcceptsCalendarConditionsAndRejectsMissingCalendarZone
        // —— 后半（new DailySchedule(NOON, null) 抛错）由非 Option 的 `Tz`
        // 参数在类型层面消除、不可表达；12:00 上海的下一次出现 =
        // 2026-08-21T04:00:00Z（NOW 为上海 18:00，当日已过）。
        let noon = NaiveTime::from_hms_opt(12, 0, 0).unwrap();
        let valid = valid_once_definition_builder()
            .condition(TriggerCondition::Calendar {
                schedule: CalendarSchedule::new_daily(noon, Tz::Asia__Shanghai).unwrap(),
            })
            .next_fire_at(Some(utc(2026, 8, 21, 4, 0)))
            .build();
        assert!(validator().validate(&valid).is_ok());
    }

    fn calendar_definition(
        schedule: CalendarSchedule,
        next_fire_at: Option<DateTime<Utc>>,
    ) -> TriggerDefinition {
        valid_once_definition_builder()
            .condition(TriggerCondition::Calendar { schedule })
            .next_fire_at(next_fire_at)
            .build()
    }

    #[test]
    fn validator_requires_calendar_next_fire_at_to_be_future_and_the_next_scheduled_occurrence() {
        // Java: validatorRequiresCalendarNextFireAtToBeFutureAndTheNextScheduledOccurrence
        let noon = NaiveTime::from_hms_opt(12, 0, 0).unwrap();
        let schedule = CalendarSchedule::new_daily(noon, Tz::Asia__Shanghai).unwrap();

        let err = validator()
            .validate(&calendar_definition(schedule.clone(), None))
            .expect_err("null nextFireAt");
        assert!(err.to_string().contains("nextFireAt"));

        let err = validator()
            .validate(&calendar_definition(schedule.clone(), Some(now())))
            .expect_err("not strictly after now");
        assert!(err.to_string().contains("strictly after"));

        // 未来但非下一次出现（12:00 上海 = 04:00Z，12:00Z 已偏 8 小时）。
        let err = validator()
            .validate(&calendar_definition(
                schedule,
                Some(utc(2026, 8, 20, 12, 0)),
            ))
            .expect_err("not the next occurrence");
        assert!(err.to_string().contains("next occurrence"));
    }

    #[test]
    fn validator_rejects_blank_owner_id() {
        // Java: validatorRejectsBlankOwnerId
        let definition = valid_once_definition_builder().owner_id(" ").build();
        let err = validator()
            .validate(&definition)
            .expect_err("blank ownerId");
        assert!(err.to_string().contains("ownerId"));
    }

    // Java: validatorRejectsNullCondition —— builder.condition(null) 由非
    // Option 的 `TriggerCondition` 参数在类型层面消除、不可表达（模块文档
    // 「不可表达清单」），不设对应测试。

    #[test]
    fn validator_rejects_negative_max_iterations() {
        // Java: validatorRejectsNegativeMaxIterations（0 视为非正）
        let definition = interval_definition_with_max_iterations(5 * 60_000, Some(0));
        let err = validator()
            .validate(&definition)
            .expect_err("maxIterations 0");
        assert!(err.to_string().contains("maxIterations"));
    }

    // ---------- Java TriggerDefinitionValidatorActionPlanAnyOfTest（4 用例） ----------

    fn live_validator() -> TriggerDefinitionValidator<SystemClock> {
        TriggerDefinitionValidator::new(SystemClock)
    }

    fn signal(uri: &str, threshold: f64) -> TriggerCondition {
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

    fn noop_plan_action() -> TriggerAction {
        let step = ActionStep::new("noop", HashMap::new()).expect("valid step");
        TriggerAction::ActionPlan(ActionPlanAction::new(vec![step]).expect("valid plan"))
    }

    /// Java `invokeValidateAction`：完整定义 + 给定动作。
    fn invoke_validate_action(action: TriggerAction) -> Result<(), AwarenessError> {
        let def = TriggerDefinition::builder()
            .trigger_id("test-trigger")
            .owner_id("owner-1")
            .device_id("device-1")
            .condition(TriggerCondition::all_of(vec![signal("car://Temp", 35.0)]).unwrap())
            .action(action)
            .created_at(Some(now()))
            .updated_at(Some(now()))
            .build();
        live_validator().validate(&def)
    }

    /// Java `invokeValidateCondition`：完整定义 + 给定条件。
    fn invoke_validate_condition(condition: TriggerCondition) -> Result<(), AwarenessError> {
        let def = TriggerDefinition::builder()
            .trigger_id("test-trigger")
            .owner_id("owner-1")
            .device_id("device-1")
            .condition(condition)
            .action(noop_plan_action())
            .created_at(Some(now()))
            .updated_at(Some(now()))
            .build();
        live_validator().validate(&def)
    }

    #[test]
    fn validates_action_plan_action_with_valid_steps() {
        // Java: validatesActionPlanActionWithValidSteps
        let mut args = HashMap::new();
        args.insert("switch".to_owned(), serde_json::Value::String("On".into()));
        let step = ActionStep::new("set_hvac_power", args).expect("valid step");
        let plan = ActionPlanAction::new(vec![step]).expect("valid plan");
        assert!(invoke_validate_action(TriggerAction::ActionPlan(plan)).is_ok());
    }

    #[test]
    fn rejects_action_plan_with_blank_tool_name_in_step() {
        // Java: rejectsActionPlanWithBlankToolNameInStep —— Java 注释明言
        // ActionStep 紧凑构造器已拒 blank toolName，本用例验证 validator
        // 无需重复校验（合法 plan 直接通过）。Rust 侧 serde 直构可绕过
        // `ActionStep::new`（T04 确立的差异：validate() 兜底），补一例
        // 直构 blank 的 validator 拒绝——Java 走不到的路径。
        let step = ActionStep::new("set_hvac_power", HashMap::new()).expect("valid step");
        let plan = ActionPlanAction::new(vec![step]).expect("valid plan");
        assert!(invoke_validate_action(TriggerAction::ActionPlan(plan)).is_ok());

        let bad = serde_json::json!({"kind": "actionPlan", "steps": [{"toolName": "  "}]});
        let action: TriggerAction = serde_json::from_value(bad).expect("deserialize");
        assert!(invoke_validate_action(action).is_err());
    }

    #[test]
    fn validates_any_of_condition_with_leaf_children() {
        // Java: validatesAnyOfConditionWithLeafChildren
        let any_of =
            TriggerCondition::any_of(vec![signal("car://Win1", 0.0), signal("car://Win2", 0.0)])
                .expect("valid any-of");
        assert!(invoke_validate_condition(any_of).is_ok());
    }

    #[test]
    fn validates_all_of_containing_any_of() {
        // Java: validatesAllOfContainingAnyOf
        let rain = TriggerCondition::signal_threshold(
            "car://Weather",
            SignalOperator::Eq,
            1.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal");
        let any_of =
            TriggerCondition::any_of(vec![signal("car://Win1", 0.0), signal("car://Win2", 0.0)])
                .expect("valid any-of");
        let all_of = TriggerCondition::all_of(vec![rain, any_of]).expect("valid all-of");
        assert!(invoke_validate_condition(all_of).is_ok());
    }

    // ---------- Java AllOfConditionValidationTest（26 用例） ----------

    const INTERIOR_TEMP: &str = "car://Vehicle/Cabin/Climate/InteriorTemperature";
    const PM25: &str = "car://Vehicle/Cabin/Climate/InteriorPM25";

    fn daily_window(start_hour: u32) -> TriggerCondition {
        TriggerCondition::time_window(
            TimeScope::Daily,
            NaiveTime::from_hms_opt(start_hour, 0, 0).unwrap(),
            None,
            None,
            Tz::Asia__Shanghai,
        )
        .expect("valid window")
    }

    fn one_date_window() -> TriggerCondition {
        TriggerCondition::time_window(
            TimeScope::OneDate,
            NaiveTime::from_hms_opt(20, 0, 0).unwrap(),
            None,
            NaiveDate::from_ymd_opt(2026, 8, 31),
            Tz::Asia__Shanghai,
        )
        .expect("valid one-date window")
    }

    fn driver_entered() -> TriggerCondition {
        TriggerCondition::event("driver.entered", None, HashMap::new(), true, 100)
            .expect("valid event")
    }

    fn weather_rain() -> TriggerCondition {
        TriggerCondition::event("weather.rain", None, HashMap::new(), false, 100)
            .expect("valid event")
    }

    fn temp_signal(
        operator: SignalOperator,
        threshold: f64,
        strategy: SignalExecutionStrategy,
        cooldown_ms: Option<i64>,
    ) -> TriggerCondition {
        TriggerCondition::signal_threshold(
            INTERIOR_TEMP,
            operator,
            threshold,
            None,
            strategy,
            cooldown_ms,
        )
        .expect("valid signal")
    }

    fn definition(condition: TriggerCondition) -> TriggerDefinition {
        definition_at(condition, None)
    }

    fn definition_at(
        condition: TriggerCondition,
        next_fire_at: Option<DateTime<Utc>>,
    ) -> TriggerDefinition {
        TriggerDefinition::builder()
            .trigger_id("trigger-allof")
            .owner_id("person-1")
            .device_id("car-1")
            .condition(condition)
            .action(TriggerAction::Tool(ToolAction::approved(
                "get_timestamp",
                HashMap::new(),
            )))
            .next_fire_at(next_fire_at)
            .build()
    }

    #[test]
    fn accepts_all_of_with_one_time_window_and_one_event() {
        // Java: acceptsAllOfWithOneTimeWindowAndOneEvent
        let all = TriggerCondition::all_of(vec![daily_window(20), driver_entered()])
            .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    #[test]
    fn accepts_all_of_with_one_date_window_and_one_event() {
        // Java: acceptsAllOfWithOneDateWindowAndOneEvent
        let all = TriggerCondition::all_of(vec![one_date_window(), driver_entered()])
            .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    #[test]
    fn rejects_all_of_without_event_condition() {
        // Java: rejectsAllOfWithoutEventCondition —— 无 event / signal 驱动叶子。
        let all = TriggerCondition::all_of(vec![daily_window(20)]).expect("valid all-of");
        let err = validator()
            .validate(&definition(all))
            .expect_err("no driver");
        assert!(err.to_string().contains("event"));
    }

    #[test]
    fn accepts_all_of_with_multiple_events() {
        // Java: acceptsAllOfWithMultipleEvents
        let all =
            TriggerCondition::all_of(vec![daily_window(20), driver_entered(), weather_rain()])
                .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    #[test]
    fn rejects_all_of_with_multiple_time_window_conditions() {
        // Java: rejectsAllOfWithMultipleTimeWindowConditions
        let all =
            TriggerCondition::all_of(vec![daily_window(20), daily_window(22), driver_entered()])
                .expect("valid all-of");
        let err = validator()
            .validate(&definition(all))
            .expect_err("two windows");
        assert!(err.to_string().contains("TimeWindow"));
    }

    #[test]
    fn rejects_standalone_time_window_with_non_null_next_fire_at() {
        // Java: rejectsStandaloneTimeWindowWithNonNullNextFireAt
        let err = validator()
            .validate(&definition_at(daily_window(20), Some(plus_seconds(60))))
            .expect_err("window with nextFireAt");
        assert!(err.to_string().contains("nextFireAt"));
    }

    #[test]
    fn accepts_standalone_time_window_with_null_next_fire_at() {
        // Java: acceptsStandaloneTimeWindowWithNullNextFireAt
        assert!(validator().validate(&definition(daily_window(20))).is_ok());
    }

    // ---------- Signal-threshold driver / guard（Java Phase 2 分节） ----------

    #[test]
    fn accepts_standalone_signal_threshold_with_null_next_fire_at() {
        // Java: acceptsStandaloneSignalThresholdWithNullNextFireAt
        let signal = temp_signal(
            SignalOperator::Gt,
            30.0,
            SignalExecutionStrategy::Edge,
            None,
        );
        assert!(validator().validate(&definition(signal)).is_ok());
    }

    #[test]
    fn accepts_standalone_periodic_signal_threshold_with_cooldown() {
        // Java: acceptsStandalonePeriodicSignalThresholdWithCooldown
        let signal = temp_signal(
            SignalOperator::Gt,
            30.0,
            SignalExecutionStrategy::Periodic,
            Some(5 * 60_000),
        );
        assert!(validator().validate(&definition(signal)).is_ok());
    }

    #[test]
    fn rejects_standalone_signal_threshold_with_non_null_next_fire_at() {
        // Java: rejectsStandaloneSignalThresholdWithNonNullNextFireAt
        let signal = temp_signal(
            SignalOperator::Gt,
            30.0,
            SignalExecutionStrategy::Edge,
            None,
        );
        let err = validator()
            .validate(&definition_at(signal, Some(plus_seconds(60))))
            .expect_err("signal with nextFireAt");
        assert!(err.to_string().contains("nextFireAt"));
    }

    #[test]
    fn accepts_all_of_with_time_window_and_signal_poll_driven() {
        // Java: acceptsAllOfWithTimeWindowAndSignalPollDriven
        let all = TriggerCondition::all_of(vec![
            daily_window(20),
            temp_signal(
                SignalOperator::Gt,
                30.0,
                SignalExecutionStrategy::Periodic,
                Some(5 * 60_000),
            ),
        ])
        .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    #[test]
    fn accepts_all_of_three_way_time_window_event_signal_guard() {
        // Java: acceptsAllOfThreeWayTimeWindowEventSignalGuard
        let all = TriggerCondition::all_of(vec![
            daily_window(20),
            driver_entered(),
            temp_signal(
                SignalOperator::Gt,
                30.0,
                SignalExecutionStrategy::Edge,
                None,
            ),
        ])
        .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    #[test]
    fn accepts_all_of_with_single_signal_threshold_poll_driven() {
        // Java: acceptsAllOfWithSingleSignalThresholdPollDriven
        let all = TriggerCondition::all_of(vec![temp_signal(
            SignalOperator::Gt,
            30.0,
            SignalExecutionStrategy::Periodic,
            Some(2 * 60_000),
        )])
        .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    #[test]
    fn accepts_all_of_with_multiple_signal_threshold_conditions_across_uris() {
        // Java: acceptsAllOfWithMultipleSignalThresholdConditionsAcrossUris
        let pm25 = TriggerCondition::signal_threshold(
            PM25,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal");
        let all = TriggerCondition::all_of(vec![
            temp_signal(
                SignalOperator::Gt,
                30.0,
                SignalExecutionStrategy::Periodic,
                Some(2 * 60_000),
            ),
            pm25,
        ])
        .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    #[test]
    fn accepts_all_of_with_event_and_multiple_signals_across_uris() {
        // Java: acceptsAllOfWithEventAndMultipleSignalsAcrossUris
        let pm25 = TriggerCondition::signal_threshold(
            PM25,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal");
        let all = TriggerCondition::all_of(vec![
            driver_entered(),
            temp_signal(
                SignalOperator::Gt,
                30.0,
                SignalExecutionStrategy::Edge,
                None,
            ),
            pm25,
        ])
        .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    // ---------- AggregateExecutionPolicy（Java Task 3 分节） ----------

    #[test]
    fn accepts_all_of_with_explicit_edge_aggregate_execution_policy() {
        // Java: acceptsAllOfWithExplicitEdgeAggregateExecutionPolicy
        let pm25 = TriggerCondition::signal_threshold(
            PM25,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal");
        let policy =
            AggregateExecutionPolicy::new(Some(30_000), AggregateStrategy::Edge, Some(5 * 60_000))
                .expect("valid policy");
        let all = TriggerCondition::all_of_with_policy(
            vec![
                driver_entered(),
                weather_rain(),
                temp_signal(
                    SignalOperator::Gt,
                    28.0,
                    SignalExecutionStrategy::Edge,
                    None,
                ),
                pm25,
            ],
            Some(policy),
        )
        .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    #[test]
    fn accepts_all_of_with_periodic_aggregate_execution_policy() {
        // Java: acceptsAllOfWithPeriodicAggregateExecutionPolicy
        let pm25 = TriggerCondition::signal_threshold(
            PM25,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal");
        let policy =
            AggregateExecutionPolicy::new(None, AggregateStrategy::Periodic, Some(600_000))
                .expect("valid policy");
        let all = TriggerCondition::all_of_with_policy(
            vec![
                temp_signal(
                    SignalOperator::Gt,
                    28.0,
                    SignalExecutionStrategy::Edge,
                    None,
                ),
                pm25,
            ],
            Some(policy),
        )
        .expect("valid all-of");
        assert!(validator().validate(&definition(all)).is_ok());
    }

    #[test]
    fn all_of_carries_execution_policy_accessor() {
        // Java: allOfCarriesExecutionPolicyAccessor
        let policy =
            AggregateExecutionPolicy::new(Some(15_000), AggregateStrategy::Edge, Some(3 * 60_000))
                .expect("valid policy");
        let all =
            TriggerCondition::all_of_with_policy(vec![driver_entered()], Some(policy.clone()))
                .expect("valid all-of");
        let TriggerCondition::AllOf {
            execution_policy, ..
        } = &all
        else {
            panic!("not all-of");
        };
        assert_eq!(execution_policy, &policy);
    }

    #[test]
    fn all_of_defaults_to_immediate_edge_when_policy_omitted() {
        // Java: allOfDefaultsToImmediateEdgeWhenPolicyOmitted
        let all = TriggerCondition::all_of(vec![driver_entered()]).expect("valid all-of");
        let TriggerCondition::AllOf {
            execution_policy, ..
        } = &all
        else {
            panic!("not all-of");
        };
        assert_eq!(execution_policy.strategy(), AggregateStrategy::Edge);
        assert_eq!(execution_policy.sustained_for_ms(), None);
        assert_eq!(execution_policy.cooldown_ms(), None);
    }

    #[test]
    fn rejects_all_of_with_multiple_time_windows_and_policy() {
        // Java: rejectsAllOfWithMultipleTimeWindowsAndPolicy
        let policy =
            AggregateExecutionPolicy::new(Some(30_000), AggregateStrategy::Edge, Some(5 * 60_000))
                .expect("valid policy");
        let all = TriggerCondition::all_of_with_policy(
            vec![daily_window(20), daily_window(22), driver_entered()],
            Some(policy),
        )
        .expect("valid all-of");
        let err = validator()
            .validate(&definition(all))
            .expect_err("two windows with policy");
        assert!(err.to_string().contains("TimeWindow"));
    }

    #[test]
    fn rejects_all_of_without_driver_leaf_even_with_policy() {
        // Java: rejectsAllOfWithoutDriverLeafEvenWithPolicy —— 消息须同时
        // 含 "event" 与 "signal"（assertJ 链式 hasMessageContaining ×2）。
        let policy =
            AggregateExecutionPolicy::new(Some(30_000), AggregateStrategy::Edge, Some(5 * 60_000))
                .expect("valid policy");
        let all = TriggerCondition::all_of_with_policy(vec![daily_window(20)], Some(policy))
            .expect("valid all-of");
        let err = validator()
            .validate(&definition(all))
            .expect_err("no driver with policy");
        assert!(err.to_string().contains("event"));
        assert!(err.to_string().contains("signal"));
    }

    // Java: rejectsStandaloneSignalThresholdWithPeriodicStrategyMissingCooldownAtModelLevel
    // —— 模型级构造器校验已在 T04 落地（condition.rs
    // `signal_periodic_requires_cooldown`：PERIODIC 无 cooldown 被拒），不重复。
    //
    // Java: rejectsAggregatePeriodicPolicyWithoutCooldown /
    // rejectsAggregatePolicyWithNonPositiveSustainedFor /
    // rejectsAggregatePolicyWithNonPositiveCooldown —— 模型级构造器校验已在
    // T04 落地（aggregate_policy.rs `periodic_requires_cooldown` /
    // `non_positive_durations_are_rejected`），不重复。
    //
    // Java: rejectsAggregatePolicyWithNullStrategy —— `Strategy` 在 Rust 为
    // 非 Option 枚举参数，null 在类型层面不可表达（模块文档「不可表达清单」）。

    // ---------- Duration.toString() 形状（诊断消息对齐的组成部分） ----------

    #[test]
    fn java_duration_format_matches_java_to_string() {
        assert_eq!(format_java_duration_ms(0), "PT0S");
        assert_eq!(format_java_duration_ms(59_000), "PT59S");
        assert_eq!(format_java_duration_ms(60_000), "PT1M");
        assert_eq!(format_java_duration_ms(90_000), "PT1M30S");
        assert_eq!(format_java_duration_ms(3_600_000), "PT1H");
        assert_eq!(format_java_duration_ms(7_325_000), "PT2H2M5S");
        assert_eq!(format_java_duration_ms(500), "PT0.5S");
        assert_eq!(format_java_duration_ms(10), "PT0.01S");
        assert_eq!(format_java_duration_ms(1), "PT0.001S");
        assert_eq!(format_java_duration_ms(-59_000), "PT-59S");
        assert_eq!(format_java_duration_ms(-500), "PT-0.5S");
        assert_eq!(format_java_duration_ms(-1_500), "PT-1.5S");
        assert_eq!(format_java_duration_ms(-90_000), "PT-1M-30S");
        assert_eq!(format_java_duration_ms(-3_600_000), "PT-1H");
    }

    // ---------- validator 独有的 Rust 防线补测（serde 直构绕过构造器） ----------

    #[test]
    fn validator_rejects_serde_constructed_blank_identity_and_nested_any_of() {
        // serde 直构（Java jackson 走 record 紧凑构造器、无此路径）：
        // blank triggerId 与 AnyOf 嵌套 AllOf 由 validator 兜住。
        let blank_id = serde_json::json!({
            "triggerId": "  ",
            "ownerId": "o-1",
            "deviceId": "d-1",
            "sessionId": "s-1",
            "interactionId": "i-1",
            "createdBy": "u-1",
            "deliveryKey": "o-1:d-1",
            "name": "n",
            "condition": {"kind": "event", "eventType": "driver.entered"},
            "action": {"kind": "agent", "agentTarget": "sa://x"}
        });
        let back: TriggerDefinition = serde_json::from_value(blank_id).expect("deserialize");
        let err = validator().validate(&back).expect_err("blank triggerId");
        assert!(err.to_string().contains("triggerId"));

        let nested = serde_json::json!({
            "kind": "anyOf",
            "conditions": [
                {"kind": "allOf", "conditions": [
                    {"kind": "event", "eventType": "driver.entered"}
                ]}
            ]
        });
        let condition: TriggerCondition = serde_json::from_value(nested).expect("deserialize");
        let err = validator()
            .validate(&definition(condition))
            .expect_err("anyOf nesting allOf");
        assert!(err
            .to_string()
            .contains("AnyOfCondition cannot contain AllOf"));
    }

    #[test]
    fn validator_rejects_routed_action_with_blank_sa_fallback() {
        // Java validateAction 的 RoutedAction 分支：primary 合法但 SA
        // fallback target 全空白 → 拒绝（`AgentAction::new` 无构造校验，
        // 直构即可表达 Java 的 null/blank 字段形态）。
        let routed = RoutedAction::new(
            TriggerAction::Agent(AgentAction::new("sa://primary", HashMap::new())),
            Some(AgentAction::new("  ", HashMap::new())),
            IntentSnapshot::new("hi", HashMap::new(), false),
            RiskContext::low_risk(),
            ExecutionPlanSummary::SaOnly(AgentAction::new("sa://fallback", HashMap::new())),
        );
        let err =
            invoke_validate_action(TriggerAction::Routed(routed)).expect_err("blank fallback");
        assert!(err.to_string().contains("RoutedAction SA fallback"));
    }
}
