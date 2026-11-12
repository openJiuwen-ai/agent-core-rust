//! 行内 JSON 编解码（Java `SqliteCodec`）——条件/动作树在 SQLite 行内
//! 的持久化格式。
//!
//! Java 版用 jackson `ObjectMapper` 手写 Map 拼装：`"type":"ONCE"` 判别式
//! + epoch-millis 时间戳 + 手工逐 record 构造。Rust 版按 design D5 改走
//! model 层 serde derive 的 tagged 格式：`"kind":"once"` + camelCase +
//! RFC3339 时间戳（`Duration` 仍为 `*_ms` 整数毫秒）——**新库新格式，
//! 不读 Java 旧库（已锁定）**。由此带来的口径差异：
//!
//! - Java 的 legacy 迁移路径（`migrateLegacyAllOf`：把无 `executionPolicy`
//!   行里**单个** SignalThreshold 叶子的 sustainedFor/cooldown/PERIODIC
//!   上提为聚合策略）**不移植**——那种行只存在于 Java 旧库；Rust 库从
//!   第一行起 `AllOf`/`AnyOf` 就带 `executionPolicy`（serde 序列化恒写），
//!   叶子时序字段留在叶子上。缺 `executionPolicy` 键 → serde default →
//!   immediate edge，与 Java「无 policy 解码为 immediateEdge」语义一致；
//! - jackson 多态类名格式不移植（design §6），tag 词表 = `kind` +
//!   camelCase 变体名；
//! - `Instant` 不再存 epoch-millis 而是 chrono 的 RFC3339 串；`ZoneId`
//!   为 IANA 名（Java `ZoneOffset.UTC` 的 "Z" → `Etc/UTC`，D7）。
//!
//! 校验契约（对齐 Java「jackson 直构 record 紧凑构造器」）：serde 反序列化
//! 不经校验，codec 在 `from_str` 后统一跑 `validate()`，失败与 JSON 形状
//! 错误一样收敛为 [`TriggerStoreError::Codec`]（Java 侧是解码期
//! `IllegalArgumentException`）。
//!
//! Java 的 `decodeCondition(null)` → null 防御分支在 Rust 不可表达（无
//! null）；`condition_data` / `action_data` 列均 `NOT NULL`，空白串按数据
//! 损坏处理 → `Codec` 错误。

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::awareness::errors::{AwarenessError, TriggerStoreError};
use crate::awareness::trigger::model::{TriggerAction, TriggerCondition};

/// Java `SqliteCodec`（final class + static 方法 + 私有构造器）——关联
/// 函数承载的零尺寸单元结构。
pub(super) struct SqliteCodec;

impl SqliteCodec {
    /// Java `encodeCondition(TriggerCondition)`。
    pub(super) fn encode_condition(
        condition: &TriggerCondition,
    ) -> Result<String, TriggerStoreError> {
        encode(condition)
    }

    /// Java `decodeCondition(String)`（空白 → `Codec`，见模块文档）。
    pub(super) fn decode_condition(json: &str) -> Result<TriggerCondition, TriggerStoreError> {
        let condition: TriggerCondition = decode(json)?;
        condition.validate().map_err(invalid_contract)?;
        Ok(condition)
    }

    /// Java `encodeAction(TriggerAction)`。
    pub(super) fn encode_action(action: &TriggerAction) -> Result<String, TriggerStoreError> {
        encode(action)
    }

    /// Java `decodeAction(String)`（Java 手写的 ACTION_PLAN 步骤校验由
    /// `validate()` 承担）。
    pub(super) fn decode_action(json: &str) -> Result<TriggerAction, TriggerStoreError> {
        let action: TriggerAction = decode(json)?;
        action.validate().map_err(invalid_contract)?;
        Ok(action)
    }
}

/// Java `write(Map)` 的 `IllegalStateException` 对应物（serde 序列化这些
/// 纯数据模型实际不会失败，防线为完备性）。
fn encode<T: Serialize + ?Sized>(value: &T) -> Result<String, TriggerStoreError> {
    serde_json::to_string(value)
        .map_err(|err| TriggerStoreError::Codec(format!("failed to encode trigger value: {err}")))
}

/// Java `read(String)` 的 `IllegalStateException` 对应物；空白串先行拒绝。
fn decode<T: DeserializeOwned>(json: &str) -> Result<T, TriggerStoreError> {
    let trimmed = json.trim();
    if trimmed.is_empty() {
        return Err(TriggerStoreError::Codec(
            "trigger value json is blank".to_owned(),
        ));
    }
    serde_json::from_str(trimmed).map_err(|err| {
        TriggerStoreError::Codec(format!("failed to decode trigger value: {json}: {err}"))
    })
}

/// 解码期校验失败（Java record 紧凑构造器的 `IllegalArgumentException`）
/// → `Codec`；`Store` 不出自 `validate()`，防御性透传。
fn invalid_contract(err: AwarenessError) -> TriggerStoreError {
    match err {
        AwarenessError::InvalidContract(msg) => TriggerStoreError::Codec(msg),
        AwarenessError::Store(err) => err,
    }
}

#[cfg(all(test, feature = "awareness-sqlite"))]
mod tests {
    use super::*;
    use chrono::{NaiveDate, NaiveTime, TimeZone, Utc};
    use chrono_tz::Tz;
    use std::collections::HashMap;

    use crate::awareness::trigger::model::{
        ActionPlanAction, ActionStep, AgentAction, AggregateExecutionPolicy, AggregateStrategy,
        CalendarSchedule, ExecutionPlanSummary, IntentSnapshot, ResourceRef, RiskContext,
        RoutedAction, SignalExecutionStrategy, SignalOperator, TimeScope, ToolAction,
    };

    const SHANGHAI: Tz = Tz::Asia__Shanghai;
    const UTC: Tz = Tz::Etc__UTC;
    const EIGHT_PM: NaiveTime = NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    const TEN_PM: NaiveTime = NaiveTime::from_hms_opt(22, 0, 0).unwrap();
    const INTERIOR_TEMP: &str = "car://Vehicle/Cabin/Climate/InteriorTemperature";
    const PM25: &str = "car://Vehicle/Cabin/Climate/InteriorPM25";

    fn args(entries: &[(&str, serde_json::Value)]) -> HashMap<String, serde_json::Value> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect()
    }

    fn event(
        event_type: &str,
        subject: Option<&str>,
        attributes: HashMap<String, serde_json::Value>,
        once_per_cycle: bool,
        priority: i32,
    ) -> TriggerCondition {
        TriggerCondition::event(
            event_type,
            subject.map(str::to_owned),
            attributes,
            once_per_cycle,
            priority,
        )
        .expect("valid event")
    }

    fn window(
        scope: TimeScope,
        start: NaiveTime,
        end: Option<NaiveTime>,
        date: Option<NaiveDate>,
        timezone: Tz,
    ) -> TriggerCondition {
        TriggerCondition::time_window(scope, start, end, date, timezone).expect("valid window")
    }

    fn signal(
        uri: &str,
        operator: SignalOperator,
        threshold: f64,
        sustained: Option<i64>,
        strategy: SignalExecutionStrategy,
        cooldown: Option<i64>,
    ) -> TriggerCondition {
        TriggerCondition::signal_threshold(uri, operator, threshold, sustained, strategy, cooldown)
            .expect("valid signal")
    }

    fn driver_entered() -> TriggerCondition {
        event("driver.entered", None, HashMap::new(), true, 100)
    }

    // ---------- RoutedActionSqliteRoundTripTest ----------

    #[test]
    fn routed_action_round_trips_all_routing_contracts() {
        let primary = ToolAction::resolved(
            ResourceRef::new(
                "local-general-mcp",
                "echo",
                Some("1".to_owned()),
                args(&[("region", serde_json::Value::String("cn".into()))])
                    .into_iter()
                    .map(|(k, v)| (k, v.as_str().unwrap().to_owned()))
                    .collect(),
            )
            .expect("valid resource"),
            args(&[("message", serde_json::Value::String("hello".into()))]),
        );
        let fallback = AgentAction::new(
            "future-act-agent",
            args(&[("text", serde_json::Value::String("hello".into()))]),
        );
        let action = TriggerAction::Routed(RoutedAction::new(
            TriggerAction::Tool(primary.clone()),
            Some(fallback.clone()),
            IntentSnapshot::new(
                "echo hello",
                args(&[("message", serde_json::Value::String("hello".into()))]),
                false,
            ),
            RiskContext::low_risk(),
            ExecutionPlanSummary::DirectTool(primary.clone()),
        ));

        let decoded =
            SqliteCodec::decode_action(&SqliteCodec::encode_action(&action).unwrap()).unwrap();

        let TriggerAction::Routed(routed) = decoded else {
            panic!("not routed");
        };
        assert_eq!(routed.primary_action(), &TriggerAction::Tool(primary));
        assert_eq!(routed.sa_fallback(), Some(&fallback));
        assert_eq!(routed.intent_snapshot().text(), "echo hello");
        assert_eq!(
            routed.intent_snapshot().arguments().get("message"),
            Some(&serde_json::Value::String("hello".into()))
        );
        assert_eq!(*routed.risk_context(), RiskContext::low_risk());
        assert!(matches!(
            routed.execution_plan(),
            ExecutionPlanSummary::DirectTool(_)
        ));
    }

    // ---------- SqliteEventConditionRoundTripTest ----------

    #[test]
    fn round_trip_preserves_all_fields() {
        // Java: roundTripPreservesAllFields
        let original = event(
            "driving.started",
            Some("car://Vehicle/Body/Speed"),
            args(&[(
                "deviceId",
                serde_json::Value::String("demo-device-001".into()),
            )]),
            true,
            50,
        );
        let json = SqliteCodec::encode_condition(&original).unwrap();
        let decoded = SqliteCodec::decode_condition(&json).unwrap();

        let TriggerCondition::Event {
            event_type,
            subject,
            attributes,
            once_per_driving_cycle,
            priority,
        } = decoded
        else {
            panic!("not event");
        };
        assert_eq!(event_type, "driving.started");
        assert_eq!(subject.as_deref(), Some("car://Vehicle/Body/Speed"));
        assert_eq!(
            attributes.get("deviceId"),
            Some(&serde_json::Value::String("demo-device-001".into()))
        );
        assert!(once_per_driving_cycle);
        assert_eq!(priority, 50);
    }

    #[test]
    fn round_trip_with_absent_subject_and_empty_attributes() {
        // Java: roundTripWithNullSubjectAndEmptyAttributes（null subject →
        // serde skip 键 → 解码回 None）
        let original = event("driver.entered", None, HashMap::new(), false, 100);
        let json = SqliteCodec::encode_condition(&original).unwrap();
        let decoded = SqliteCodec::decode_condition(&json).unwrap();

        let TriggerCondition::Event {
            subject,
            attributes,
            once_per_driving_cycle,
            priority,
            ..
        } = decoded
        else {
            panic!("not event");
        };
        assert_eq!(subject, None);
        assert!(attributes.is_empty());
        assert!(!once_per_driving_cycle);
        assert_eq!(priority, 100);
    }

    #[test]
    fn event_condition_encoded_with_event_tag() {
        // Java: eventConditionEncodedAsEventType（"type":"EVENT" → 新格式
        // "kind":"event"，D5）
        let json = SqliteCodec::encode_condition(&driver_entered()).unwrap();
        assert!(json.contains(r#""kind":"event""#));
    }

    #[test]
    fn decode_blank_json_is_rejected() {
        // Java: decodeNullReturnsNull —— Java 对 null/"" 回 null；Rust 无
        // null，列又为 NOT NULL，空白按数据损坏显式报错（模块文档）。
        assert!(SqliteCodec::decode_condition("").is_err());
        assert!(SqliteCodec::decode_action("").is_err());
    }

    #[test]
    fn does_not_affect_existing_conditions() {
        // Java: doesNotAffectExistingConditions —— Event 之外的既有条件不受
        // codec 影响。
        let once = TriggerCondition::Once {
            run_at: Utc::now(),
            timezone: SHANGHAI,
        };
        let json = SqliteCodec::encode_condition(&once).unwrap();
        assert!(matches!(
            SqliteCodec::decode_condition(&json).unwrap(),
            TriggerCondition::Once { .. }
        ));
    }

    // ---------- SqliteSignalThresholdConditionRoundTripTest ----------

    #[test]
    fn edge_immediate_encodes_to_stable_json_and_round_trips() {
        // Java: edgeImmediateEncodesToStableJsonAndRoundTrips —— 字节稳定
        // 断言按新格式（None 字段省略而非写 null，D5）。
        let condition = signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        );
        let json = SqliteCodec::encode_condition(&condition).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"signalThreshold","signalUri":"car://Vehicle/Cabin/Climate/InteriorTemperature","operator":"GT","threshold":30.0,"executionStrategy":"EDGE"}"#
        );
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), condition);
    }

    #[test]
    fn edge_with_debounce_and_rearm_cooldown_round_trips() {
        // Java: edgeWithDebounceAndRearmCooldownRoundTrips
        let condition = signal(
            INTERIOR_TEMP,
            SignalOperator::Ge,
            30.0,
            Some(3_000),
            SignalExecutionStrategy::Edge,
            Some(60_000),
        );
        let json = SqliteCodec::encode_condition(&condition).unwrap();
        assert!(json.contains(r#""sustainedForMs":3000"#));
        assert!(json.contains(r#""cooldownMs":60000"#));
        assert!(json.contains(r#""operator":"GE""#));
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), condition);
    }

    #[test]
    fn periodic_with_cooldown_round_trips() {
        // Java: periodicWithCooldownRoundTrips —— Java 断言
        // "sustainedForMs":null；新格式 None 键省略。
        let condition = signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Periodic,
            Some(300_000),
        );
        let json = SqliteCodec::encode_condition(&condition).unwrap();
        assert!(json.contains(r#""executionStrategy":"PERIODIC""#));
        assert!(json.contains(r#""cooldownMs":300000"#));
        assert!(!json.contains("sustainedForMs"));
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), condition);
    }

    #[test]
    fn negative_threshold_round_trips() {
        // Java: negativeThresholdRoundTrips
        let condition = signal(
            "car://Vehicle/Body/Speed",
            SignalOperator::Lt,
            -5.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        );
        let json = SqliteCodec::encode_condition(&condition).unwrap();
        assert!(json.contains(r#""threshold":-5.0"#));
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), condition);
    }

    #[test]
    fn all_of_with_single_nested_signal_threshold_round_trips() {
        // Java: allOfWithSingleNestedSignalThresholdRoundTrips —— 叶子的
        // PERIODIC + cooldown 原样保留（新格式语义；Java legacy 路径会把它
        // 上提为聚合策略，见 signal_leaf_timing_stays_on_leaf_in_new_format）。
        let leaf = signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Periodic,
            Some(120_000),
        );
        let all = TriggerCondition::all_of(vec![leaf.clone()]).unwrap();

        let decoded =
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap();

        let TriggerCondition::AllOf { conditions, .. } = decoded else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 1);
        assert_eq!(conditions[0], leaf);
    }

    #[test]
    fn all_of_three_way_time_window_event_signal_round_trips() {
        // Java: allOfThreeWayTimeWindowEventSignalRoundTrips
        let time_window = window(TimeScope::Daily, EIGHT_PM, None, None, SHANGHAI);
        let entered = driver_entered();
        let temp = signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        );
        let all = TriggerCondition::all_of(vec![time_window, entered, temp]).unwrap();

        let decoded =
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap();

        let TriggerCondition::AllOf { conditions, .. } = decoded else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 3);
        assert!(matches!(conditions[0], TriggerCondition::TimeWindow { .. }));
        assert!(matches!(conditions[1], TriggerCondition::Event { .. }));
        assert!(matches!(
            conditions[2],
            TriggerCondition::SignalThreshold { .. }
        ));
    }

    #[test]
    fn decode_rejects_missing_signal_uri() {
        // Java: decodeRejectsMissingSignalUri —— Java 显式判空报
        // "SignalThresholdCondition signalUri must not be null"；Rust 由
        // serde missing field 承担（消息仍含 signalUri）。
        let err = SqliteCodec::decode_condition(
            r#"{"kind":"signalThreshold","operator":"GT","threshold":30.0,"executionStrategy":"EDGE"}"#,
        )
        .expect_err("must reject");
        assert!(err.to_string().contains("signalUri"), "got: {err}");
    }

    #[test]
    fn decode_rejects_missing_operator() {
        // Java: decodeRejectsMissingOperator
        let err = SqliteCodec::decode_condition(
            r#"{"kind":"signalThreshold","signalUri":"car://x","threshold":30.0,"executionStrategy":"EDGE"}"#,
        )
        .expect_err("must reject");
        assert!(err.to_string().contains("operator"), "got: {err}");
    }

    #[test]
    fn decode_rejects_missing_execution_strategy() {
        // Java: decodeRejectsMissingExecutionStrategy
        let err = SqliteCodec::decode_condition(
            r#"{"kind":"signalThreshold","signalUri":"car://x","operator":"GT","threshold":30.0}"#,
        )
        .expect_err("must reject");
        assert!(err.to_string().contains("executionStrategy"), "got: {err}");
    }

    #[test]
    fn decode_rejects_unknown_operator() {
        // Java: decodeRejectsUnknownOperator —— 只断言被拒（Java 同）。
        assert!(SqliteCodec::decode_condition(
            r#"{"kind":"signalThreshold","signalUri":"car://x","operator":"BOGUS","threshold":30.0,"executionStrategy":"EDGE"}"#
        )
        .is_err());
    }

    // ---------- SqliteCodecActionPlanAnyOfTest ----------

    #[test]
    fn action_plan_round_trips_with_stable_json() {
        // Java: actionPlanRoundTripsWithStableJson
        let s1 = ActionStep::new(
            "set_hvac_power",
            args(&[("switch", serde_json::Value::String("On".into()))]),
        )
        .unwrap();
        let s2 = ActionStep::new(
            "set_hvac_temperature",
            args(&[
                ("function", serde_json::Value::String("set".into())),
                ("temperature", serde_json::Value::from(22)),
                ("position", serde_json::json!(["MainDrive", "Co-pilot"])),
            ]),
        )
        .unwrap();
        let plan = TriggerAction::ActionPlan(ActionPlanAction::new(vec![s1, s2]).unwrap());

        let decoded =
            SqliteCodec::decode_action(&SqliteCodec::encode_action(&plan).unwrap()).unwrap();

        let TriggerAction::ActionPlan(back) = decoded else {
            panic!("not action plan");
        };
        assert_eq!(back.steps().len(), 2);
        assert_eq!(back.steps()[0].tool_name(), "set_hvac_power");
        assert_eq!(
            back.steps()[0].arguments().get("switch"),
            Some(&serde_json::Value::String("On".into()))
        );
        assert_eq!(back.steps()[1].tool_name(), "set_hvac_temperature");
        assert_eq!(
            back.steps()[1].arguments().get("temperature"),
            Some(&serde_json::Value::from(22))
        );
        assert_eq!(
            back.steps()[1].arguments().get("position"),
            Some(&serde_json::json!(["MainDrive", "Co-pilot"]))
        );
    }

    #[test]
    fn action_plan_json_has_kind_field() {
        // Java: actionPlanJsonHasTypeField —— "type":"ACTION_PLAN" → 新格式
        // "kind":"actionPlan"（D5）。
        let plan = TriggerAction::ActionPlan(
            ActionPlanAction::new(vec![ActionStep::new(
                "set_hvac_power",
                args(&[("switch", serde_json::Value::String("On".into()))]),
            )
            .unwrap()])
            .unwrap(),
        );
        let json = SqliteCodec::encode_action(&plan).unwrap();
        assert!(json.contains(r#""kind":"actionPlan""#));
        assert!(json.contains(r#""steps""#));
        assert!(json.contains(r#""toolName":"set_hvac_power""#));
    }

    #[test]
    fn any_of_condition_round_trips_with_stable_json() {
        // Java: anyOfConditionRoundTripsWithStableJson
        let any_of = TriggerCondition::any_of(vec![
            signal(
                "car://Vehicle/Body/Window/OpenPercent/Row1/Left",
                SignalOperator::Gt,
                0.0,
                None,
                SignalExecutionStrategy::Edge,
                None,
            ),
            signal(
                "car://Vehicle/Body/Window/OpenPercent/Row1/Right",
                SignalOperator::Gt,
                0.0,
                None,
                SignalExecutionStrategy::Edge,
                None,
            ),
        ])
        .unwrap();

        let json = SqliteCodec::encode_condition(&any_of).unwrap();
        let decoded = SqliteCodec::decode_condition(&json).unwrap();

        let TriggerCondition::AnyOf { conditions, .. } = decoded else {
            panic!("not any-of");
        };
        assert_eq!(conditions.len(), 2);
    }

    #[test]
    fn any_of_condition_json_has_kind_field() {
        // Java: anyOfConditionJsonHasTypeField —— "type":"ANY_OF" → 新格式
        // "kind":"anyOf"（D5）。
        let any_of = TriggerCondition::any_of(vec![signal(
            "car://Temp",
            SignalOperator::Gt,
            35.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )])
        .unwrap();
        let json = SqliteCodec::encode_condition(&any_of).unwrap();
        assert!(json.contains(r#""kind":"anyOf""#));
        assert!(json.contains(r#""conditions""#));
    }

    #[test]
    fn all_of_containing_any_of_round_trips() {
        // Java: allOfContainingAnyOfRoundTrips
        let rain = signal(
            "car://Vehicle/Body/Weather/Condition",
            SignalOperator::Eq,
            1.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        );
        let any_of = TriggerCondition::any_of(vec![
            signal(
                "car://Window/Row1/Left",
                SignalOperator::Gt,
                0.0,
                None,
                SignalExecutionStrategy::Edge,
                None,
            ),
            signal(
                "car://Window/Row1/Right",
                SignalOperator::Gt,
                0.0,
                None,
                SignalExecutionStrategy::Edge,
                None,
            ),
        ])
        .unwrap();
        let all_of = TriggerCondition::all_of(vec![rain, any_of]).unwrap();

        let json = SqliteCodec::encode_condition(&all_of).unwrap();
        let decoded = SqliteCodec::decode_condition(&json).unwrap();

        let TriggerCondition::AllOf { conditions, .. } = decoded else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 2);
        assert!(matches!(
            conditions[0],
            TriggerCondition::SignalThreshold { .. }
        ));
        let TriggerCondition::AnyOf {
            conditions: inner, ..
        } = &conditions[1]
        else {
            panic!("not any-of");
        };
        assert_eq!(inner.len(), 2);
    }

    #[test]
    fn decode_action_plan_rejects_missing_tool_name() {
        // Java: decodeActionPlanRejectsMissingToolName —— serde missing
        // field 消息含 toolName。
        let err = SqliteCodec::decode_action(r#"{"kind":"actionPlan","steps":[{"arguments":{}}]}"#)
            .expect_err("must reject");
        assert!(err.to_string().contains("toolName"), "got: {err}");
    }

    #[test]
    fn decode_action_plan_rejects_blank_tool_name() {
        // Java: decodeActionPlanRejectsBlankToolName —— 经 validate() 拒绝。
        let err =
            SqliteCodec::decode_action(r#"{"kind":"actionPlan","steps":[{"toolName":"  "}]}"#)
                .expect_err("must reject");
        assert!(err.to_string().contains("toolName"), "got: {err}");
    }

    #[test]
    fn decode_action_plan_rejects_non_string_tool_name() {
        // Java: decodeActionPlanRejectsNonStringToolName —— Java 手写分支
        // 报 "action step toolName must be a non-string..."（消息含
        // toolName）；Rust 由 serde 类型检查承担，错误消息是
        // "invalid type: integer …"（不含 toolName）——语义同为拒绝，消息
        // 形状差异在此标注。
        assert!(
            SqliteCodec::decode_action(r#"{"kind":"actionPlan","steps":[{"toolName":123}]}"#)
                .is_err()
        );
    }

    #[test]
    fn decode_action_plan_rejects_empty_steps() {
        // Java 解码分支 "ACTION_PLAN must have non-empty steps" 的 codec 面
        // （构造器面已在 action.rs 覆盖）：serde 接受空数组，validate() 兜住。
        let err = SqliteCodec::decode_action(r#"{"kind":"actionPlan","steps":[]}"#)
            .expect_err("must reject");
        assert!(
            err.to_string()
                .contains("steps must have at least one step"),
            "got: {err}"
        );
    }

    #[test]
    fn any_of_condition_round_trips_with_execution_policy() {
        // Java: anyOfConditionRoundTripsWithExecutionPolicy
        let leaf = signal(
            "car://Temp",
            SignalOperator::Gt,
            35.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        );
        let policy =
            AggregateExecutionPolicy::new(Some(3_000), AggregateStrategy::Edge, None).unwrap();
        let any_of =
            TriggerCondition::any_of_with_policy(vec![leaf], Some(policy.clone())).unwrap();

        let json = SqliteCodec::encode_condition(&any_of).unwrap();
        let decoded = SqliteCodec::decode_condition(&json).unwrap();

        let TriggerCondition::AnyOf {
            execution_policy, ..
        } = decoded
        else {
            panic!("not any-of");
        };
        assert_eq!(execution_policy, policy);
    }

    #[test]
    fn any_of_without_execution_policy_decodes_to_immediate_edge() {
        // Java: anyOfConditionLegacyJsonWithoutExecutionPolicyDecodesTo
        // ImmediateEdge —— 「缺 executionPolicy 键 → immediateEdge」的语义
        // 平移到新格式（serde default；Java 的 legacy 行框架不复存在）。
        let json = concat!(
            r#"{"kind":"anyOf","conditions":[{"kind":"signalThreshold","signalUri":"car://Temp","#,
            r#""operator":"GT","threshold":35.0,"executionStrategy":"EDGE"}]}"#
        );
        let decoded = SqliteCodec::decode_condition(json).unwrap();
        let TriggerCondition::AnyOf {
            execution_policy, ..
        } = decoded
        else {
            panic!("not any-of");
        };
        assert_eq!(execution_policy, AggregateExecutionPolicy::immediate_edge());
    }

    // ---------- SqliteAllOfConditionRoundTripTest ----------

    #[test]
    fn time_window_daily_open_end_encodes_to_stable_json_and_round_trips() {
        // Java: timeWindowDailyOpenEndEncodesToStableJsonAndRoundTrips ——
        // 字节稳定断言按新格式（endTime/date 为 None 时省略；时间带秒）。
        let condition = window(TimeScope::Daily, EIGHT_PM, None, None, SHANGHAI);
        let json = SqliteCodec::encode_condition(&condition).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"timeWindow","scope":"DAILY","startTime":"20:00:00","timezone":"Asia/Shanghai"}"#
        );
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), condition);
    }

    #[test]
    fn time_window_daily_bounded_end_round_trips() {
        // Java: timeWindowDailyBoundedEndRoundTrips（"22:00" → "22:00:00"）
        let condition = window(TimeScope::Daily, EIGHT_PM, Some(TEN_PM), None, SHANGHAI);
        let json = SqliteCodec::encode_condition(&condition).unwrap();
        assert!(json.contains(r#""endTime":"22:00:00""#));
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), condition);
    }

    #[test]
    fn time_window_one_date_round_trips() {
        // Java: timeWindowOneDateRoundTrips
        let condition = window(
            TimeScope::OneDate,
            EIGHT_PM,
            None,
            Some(NaiveDate::from_ymd_opt(2026, 8, 31).unwrap()),
            SHANGHAI,
        );
        let json = SqliteCodec::encode_condition(&condition).unwrap();
        assert!(json.contains(r#""scope":"ONE_DATE""#));
        assert!(json.contains(r#""date":"2026-08-31""#));
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), condition);
    }

    #[test]
    fn time_window_supports_utc_timezone() {
        // Java: timeWindowSupportsUtcTimezone —— Java ZoneOffset.UTC 序列化
        // 为 "Z"；Rust 用 chrono-tz 的 Etc/UTC（D7），序列化为 "Etc/UTC"。
        let condition = window(TimeScope::Daily, EIGHT_PM, None, None, UTC);
        let json = SqliteCodec::encode_condition(&condition).unwrap();
        assert!(json.contains(r#""timezone":"Etc/UTC""#));
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), condition);
    }

    #[test]
    fn all_of_encodes_to_stable_json_with_nested_conditions_and_round_trips() {
        // Java: allOfEncodesToStableJsonWithNestedConditionsAndRoundTrips
        let all = TriggerCondition::all_of(vec![
            window(TimeScope::Daily, EIGHT_PM, None, None, SHANGHAI),
            driver_entered(),
        ])
        .unwrap();
        let json = SqliteCodec::encode_condition(&all).unwrap();
        assert_eq!(
            json,
            concat!(
                r#"{"kind":"allOf","conditions":["#,
                r#"{"kind":"timeWindow","scope":"DAILY","startTime":"20:00:00","timezone":"Asia/Shanghai"},"#,
                r#"{"kind":"event","eventType":"driver.entered","oncePerDrivingCycle":true,"priority":100}],"#,
                r#""executionPolicy":{"strategy":"EDGE"}}"#
            )
        );
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), all);
    }

    #[test]
    fn decoded_all_of_restores_nested_event_condition_fields() {
        // Java: decodedAllOfRestoresNestedEventConditionFields
        let all = TriggerCondition::all_of(vec![
            window(TimeScope::Daily, EIGHT_PM, Some(TEN_PM), None, SHANGHAI),
            event(
                "driving.started",
                Some("car://Vehicle/Body/Speed"),
                args(&[("deviceId", serde_json::Value::String("demo-1".into()))]),
                true,
                50,
            ),
        ])
        .unwrap();

        let decoded =
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap();

        let TriggerCondition::AllOf { conditions, .. } = decoded else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 2);
        assert!(matches!(conditions[0], TriggerCondition::TimeWindow { .. }));
        let TriggerCondition::Event {
            event_type,
            subject,
            attributes,
            once_per_driving_cycle,
            priority,
        } = &conditions[1]
        else {
            panic!("not event");
        };
        assert_eq!(event_type, "driving.started");
        assert_eq!(subject.as_deref(), Some("car://Vehicle/Body/Speed"));
        assert_eq!(
            attributes.get("deviceId"),
            Some(&serde_json::Value::String("demo-1".into()))
        );
        assert!(*once_per_driving_cycle);
        assert_eq!(*priority, 50);
    }

    #[test]
    fn all_of_preserves_nested_condition_order() {
        // Java: allOfPreservesNestedConditionOrder
        let all = TriggerCondition::all_of(vec![
            driver_entered(),
            window(TimeScope::Daily, EIGHT_PM, None, None, SHANGHAI),
        ])
        .unwrap();

        let restored =
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap();

        let TriggerCondition::AllOf { conditions, .. } = restored else {
            panic!("not all-of");
        };
        assert!(matches!(conditions[0], TriggerCondition::Event { .. }));
        assert!(matches!(conditions[1], TriggerCondition::TimeWindow { .. }));
    }

    #[test]
    fn decode_blank_json_returns_codec_error() {
        // Java: decodeNullAndBlankReturnNull —— null/""/blank 回 null 的防御
        // 分支；Rust 无 null，空白 → Codec 错误（模块文档），且错误可区分。
        for blank in ["", "   "] {
            let err = SqliteCodec::decode_condition(blank).expect_err("must reject");
            assert!(err.to_string().contains("json is blank"), "got: {err}");
        }
    }

    #[test]
    fn decode_all_of_rejects_missing_conditions_array() {
        // Java: decodeAllOfRejectsMissingConditionsArray —— Java 手写判空
        // "AllOfCondition requires a non-null conditions array"；Rust 由
        // serde missing field 承担（消息仍含 conditions）。
        let err = SqliteCodec::decode_condition(r#"{"kind":"allOf"}"#).expect_err("must reject");
        assert!(err.to_string().contains("conditions"), "got: {err}");
    }

    #[test]
    fn decode_time_window_rejects_missing_scope() {
        // Java: decodeTimeWindowRejectsMissingScope
        let err = SqliteCodec::decode_condition(
            r#"{"kind":"timeWindow","startTime":"20:00:00","timezone":"Asia/Shanghai"}"#,
        )
        .expect_err("must reject");
        assert!(err.to_string().contains("scope"), "got: {err}");
    }

    #[test]
    fn once_condition_encoding_is_byte_stable() {
        // Java: existingOnceConditionEncodingIsByteStable —— epoch-millis →
        // RFC3339（D5 新格式）；Java "Z" 时区 → "Etc/UTC"（D7）。
        let once = TriggerCondition::Once {
            run_at: Utc.timestamp_millis_opt(1_700_000_000_000).unwrap(),
            timezone: UTC,
        };
        let json = SqliteCodec::encode_condition(&once).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"once","runAt":"2023-11-14T22:13:20Z","timezone":"Etc/UTC"}"#
        );
        assert_eq!(SqliteCodec::decode_condition(&json).unwrap(), once);
    }

    #[test]
    fn event_condition_encoding_is_byte_stable() {
        // Java: existingEventConditionEncodingIsByteStable —— Java 写出
        // subject:null/attributes:{}；新格式 None/空集键省略（D5）。
        let json = SqliteCodec::encode_condition(&driver_entered()).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"event","eventType":"driver.entered","oncePerDrivingCycle":true,"priority":100}"#
        );
        assert_eq!(
            SqliteCodec::decode_condition(&json).unwrap(),
            driver_entered()
        );
    }

    #[test]
    fn daily_and_fixed_interval_encoding_is_byte_stable() {
        // Java: existingDailyAndFixedIntervalEncodingIsByteStable —— Daily
        // 收进 calendar tag（D5）；maxIterations null → 键省略。
        let daily = TriggerCondition::Calendar {
            schedule: CalendarSchedule::Daily {
                local_time: NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
                timezone: UTC,
            },
        };
        assert_eq!(
            SqliteCodec::encode_condition(&daily).unwrap(),
            r#"{"kind":"calendar","schedule":{"cadence":"daily","localTime":"09:30:00","timezone":"Etc/UTC"}}"#
        );

        let interval = TriggerCondition::FixedInterval {
            interval_ms: 60_000,
            timezone: UTC,
            schedule_anchor: Some(Utc.timestamp_millis_opt(1_700_000_000_000).unwrap()),
            max_iterations: None,
        };
        assert_eq!(
            SqliteCodec::encode_condition(&interval).unwrap(),
            r#"{"kind":"fixedInterval","intervalMs":60000,"timezone":"Etc/UTC","scheduleAnchor":"2023-11-14T22:13:20Z"}"#
        );
        assert_eq!(
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&interval).unwrap())
                .unwrap(),
            interval
        );
    }

    #[test]
    fn all_of_with_single_nested_condition_round_trips() {
        // Java: allOfWithSingleNestedConditionRoundTrips
        let all =
            TriggerCondition::all_of(vec![event("driver.left", None, HashMap::new(), false, 100)])
                .unwrap();
        assert_eq!(
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap(),
            all
        );
    }

    #[test]
    fn all_of_with_explicit_edge_policy_round_trips() {
        // Java: allOfWithExplicitEdgePolicyRoundTrips
        let policy =
            AggregateExecutionPolicy::new(Some(30_000), AggregateStrategy::Edge, Some(300_000))
                .unwrap();
        let all = TriggerCondition::all_of_with_policy(
            vec![
                driver_entered(),
                signal(
                    INTERIOR_TEMP,
                    SignalOperator::Gt,
                    28.0,
                    None,
                    SignalExecutionStrategy::Edge,
                    None,
                ),
            ],
            Some(policy.clone()),
        )
        .unwrap();

        let decoded =
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap();

        assert_eq!(decoded, all);
        let TriggerCondition::AllOf {
            execution_policy, ..
        } = &decoded
        else {
            panic!("not all-of");
        };
        assert_eq!(*execution_policy, policy);
    }

    #[test]
    fn all_of_with_periodic_policy_round_trips() {
        // Java: allOfWithPeriodicPolicyRoundTrips
        let all = TriggerCondition::all_of_with_policy(
            vec![
                signal(
                    INTERIOR_TEMP,
                    SignalOperator::Gt,
                    28.0,
                    None,
                    SignalExecutionStrategy::Edge,
                    None,
                ),
                signal(
                    PM25,
                    SignalOperator::Gt,
                    30.0,
                    None,
                    SignalExecutionStrategy::Edge,
                    None,
                ),
            ],
            Some(
                AggregateExecutionPolicy::new(None, AggregateStrategy::Periodic, Some(600_000))
                    .unwrap(),
            ),
        )
        .unwrap();

        let restored =
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap();

        assert_eq!(restored, all);
        let TriggerCondition::AllOf {
            execution_policy, ..
        } = &restored
        else {
            panic!("not all-of");
        };
        assert_eq!(execution_policy.strategy(), AggregateStrategy::Periodic);
        assert_eq!(execution_policy.cooldown_ms(), Some(600_000));
        assert_eq!(execution_policy.sustained_for_ms(), None);
    }

    #[test]
    fn all_of_with_multiple_events_round_trips() {
        // Java: allOfWithMultipleEventsRoundTrips
        let all = TriggerCondition::all_of_with_policy(
            vec![
                driver_entered(),
                event(
                    "weather.rain",
                    None,
                    args(&[("source", serde_json::Value::String("radar".into()))]),
                    false,
                    50,
                ),
            ],
            Some(
                AggregateExecutionPolicy::new(Some(15_000), AggregateStrategy::Edge, None).unwrap(),
            ),
        )
        .unwrap();

        let restored =
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap();

        assert_eq!(restored, all);
        let TriggerCondition::AllOf { conditions, .. } = &restored else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 2);
        assert!(matches!(conditions[0], TriggerCondition::Event { .. }));
        assert!(matches!(conditions[1], TriggerCondition::Event { .. }));
    }

    #[test]
    fn all_of_with_multiple_signals_round_trips() {
        // Java: allOfWithMultipleSignalsRoundTrips
        let all = TriggerCondition::all_of_with_policy(
            vec![
                signal(
                    INTERIOR_TEMP,
                    SignalOperator::Ge,
                    28.0,
                    None,
                    SignalExecutionStrategy::Edge,
                    None,
                ),
                signal(
                    PM25,
                    SignalOperator::Gt,
                    30.0,
                    None,
                    SignalExecutionStrategy::Edge,
                    None,
                ),
            ],
            Some(
                AggregateExecutionPolicy::new(Some(30_000), AggregateStrategy::Edge, Some(300_000))
                    .unwrap(),
            ),
        )
        .unwrap();

        let restored =
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap();

        assert_eq!(restored, all);
        let TriggerCondition::AllOf { conditions, .. } = &restored else {
            panic!("not all-of");
        };
        assert_eq!(
            conditions
                .iter()
                .filter(|c| matches!(c, TriggerCondition::SignalThreshold { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn all_of_with_mixed_event_and_signals_round_trips() {
        // Java: allOfWithMixedEventAndSignalsRoundTrips
        let all = TriggerCondition::all_of_with_policy(
            vec![
                driver_entered(),
                event("weather.rain", None, HashMap::new(), false, 100),
                signal(
                    INTERIOR_TEMP,
                    SignalOperator::Gt,
                    28.0,
                    None,
                    SignalExecutionStrategy::Edge,
                    None,
                ),
                signal(
                    PM25,
                    SignalOperator::Gt,
                    30.0,
                    None,
                    SignalExecutionStrategy::Edge,
                    None,
                ),
                window(TimeScope::Daily, EIGHT_PM, None, None, SHANGHAI),
            ],
            Some(
                AggregateExecutionPolicy::new(Some(30_000), AggregateStrategy::Edge, Some(300_000))
                    .unwrap(),
            ),
        )
        .unwrap();

        let restored =
            SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&all).unwrap()).unwrap();

        assert_eq!(restored, all);
        let TriggerCondition::AllOf {
            conditions,
            execution_policy,
        } = &restored
        else {
            panic!("not all-of");
        };
        assert_eq!(conditions.len(), 5);
        assert_eq!(execution_policy.strategy(), AggregateStrategy::Edge);
    }

    #[test]
    fn all_of_encodes_execution_policy_as_nested_object_after_conditions() {
        // Java: allOfEncodesExecutionPolicyAsNestedObjectAfterConditions ——
        // policy 跟在 conditions 之后（字段序）。
        let all = TriggerCondition::all_of_with_policy(
            vec![driver_entered()],
            Some(
                AggregateExecutionPolicy::new(Some(30_000), AggregateStrategy::Edge, Some(300_000))
                    .unwrap(),
            ),
        )
        .unwrap();

        let json = SqliteCodec::encode_condition(&all).unwrap();

        assert!(json.contains(
            r#""executionPolicy":{"sustainedForMs":30000,"strategy":"EDGE","cooldownMs":300000}"#
        ));
        assert!(json.ends_with('}'));
    }

    #[test]
    fn decode_all_of_without_policy_defaults_to_immediate_edge() {
        // Java: decodeLegacyAllOfWithoutPolicyDefaultsToImmediateEdge ——
        // 「缺 executionPolicy 键 → immediateEdge」语义平移到新格式。
        let json = concat!(
            r#"{"kind":"allOf","conditions":["#,
            r#"{"kind":"timeWindow","scope":"DAILY","startTime":"20:00:00","timezone":"Asia/Shanghai"},"#,
            r#"{"kind":"event","eventType":"driver.entered","oncePerDrivingCycle":true,"priority":100}]}"#
        );

        let restored = SqliteCodec::decode_condition(json).unwrap();

        let TriggerCondition::AllOf {
            execution_policy, ..
        } = restored
        else {
            panic!("not all-of");
        };
        assert_eq!(execution_policy.strategy(), AggregateStrategy::Edge);
        assert_eq!(execution_policy.sustained_for_ms(), None);
        assert_eq!(execution_policy.cooldown_ms(), None);
    }

    // Java 家族的 4 个 legacy hoisting 用例
    // （decodeLegacySingleSignalAllOfMigratesLeafTimingToAggregatePolicy /
    // decodeLegacySingleSignalAllOfWithEdgeLeafDefaultsToEdgeAggregate /
    // decodeLegacyEventPlusSignalAllOfMigratesSignalLeafTiming /
    // reEncodingMigratedSingleSignalAllOfProducesCanonicalPolicyJson）依赖
    // Java 旧库的「无 executionPolicy + 叶子携带时序」行格式——D5 锁定新库
    // 新格式、不读 Java 旧库，`migrateLegacyAllOf` 路径不移植（模块文档）。
    // 新格式的对应语义：叶子时序留在叶子、聚合策略独立；重编码字节稳定。
    #[test]
    fn signal_leaf_timing_stays_on_leaf_in_new_format() {
        let hot = signal(
            INTERIOR_TEMP,
            SignalOperator::Gt,
            30.0,
            Some(60_000),
            SignalExecutionStrategy::Periodic,
            Some(300_000),
        );
        // 单信号 AllOf（Java migrateLeafTiming 的输入形状）。
        let single = TriggerCondition::all_of(vec![hot.clone()]).unwrap();
        let json = SqliteCodec::encode_condition(&single).unwrap();
        let restored = SqliteCodec::decode_condition(&json).unwrap();

        let TriggerCondition::AllOf {
            conditions,
            execution_policy,
        } = &restored
        else {
            panic!("not all-of");
        };
        assert_eq!(conditions[0], hot);
        assert_eq!(
            *execution_policy,
            AggregateExecutionPolicy::immediate_edge()
        );

        // event+signal 组合（Java eventPlusSignal 变体的输入形状）。
        let mixed = TriggerCondition::all_of(vec![driver_entered(), hot.clone()]).unwrap();
        let TriggerCondition::AllOf {
            conditions,
            execution_policy,
        } = SqliteCodec::decode_condition(&SqliteCodec::encode_condition(&mixed).unwrap()).unwrap()
        else {
            panic!("not all-of");
        };
        assert_eq!(conditions[0], driver_entered());
        assert_eq!(conditions[1], hot);
        assert_eq!(execution_policy, AggregateExecutionPolicy::immediate_edge());

        // reEncodingMigrated… 的语义半边：编码 → 解码 → 再编码字节稳定，
        // 再解码等值（canonical policy JSON 的对应物）。
        let reencoded = SqliteCodec::encode_condition(&restored).unwrap();
        assert_eq!(reencoded, json);
        assert_eq!(SqliteCodec::decode_condition(&reencoded).unwrap(), restored);
    }
}
