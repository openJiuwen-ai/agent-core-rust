//! 触发器定义（Java `TriggerDefinition` / `TriggerDefinitionMetadata`）。
//!
//! `TriggerDefinition` 本体无构造校验（Java record 与 Builder 均不抛），
//! 不变式由条件 / 动作 / metadata 各自的 `validate()` 承担；Builder 的
//! Java 默认值（revision=1、enabled=true、metadata=empty、metadata null
//! → empty）原样平移。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::model::{TriggerAction, TriggerCondition};

/// 定义元数据（Java `TriggerDefinitionMetadata` record）。
///
/// 紧凑构造器校验：三个键均可缺省，但**出现时必须非 blank**。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerDefinitionMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    automation_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    candidate_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    idempotency_key: Option<String>,
}

impl TriggerDefinitionMetadata {
    /// 校验构造（Java 紧凑构造器的 `IllegalArgumentException` → `Err`）。
    pub fn new(
        automation_key: Option<String>,
        candidate_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<Self, AwarenessError> {
        let meta = Self {
            automation_key,
            candidate_id,
            idempotency_key,
        };
        meta.validate()?;
        Ok(meta)
    }

    /// Java `TriggerDefinitionMetadata.empty()`。
    pub fn empty() -> Self {
        Self {
            automation_key: None,
            candidate_id: None,
            idempotency_key: None,
        }
    }

    /// serde / codec 路径的统一校验入口。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        validate_optional_non_blank(&self.automation_key, "automationKey")?;
        validate_optional_non_blank(&self.candidate_id, "candidateId")?;
        validate_optional_non_blank(&self.idempotency_key, "idempotencyKey")?;
        Ok(())
    }

    pub fn automation_key(&self) -> Option<&str> {
        self.automation_key.as_deref()
    }

    pub fn candidate_id(&self) -> Option<&str> {
        self.candidate_id.as_deref()
    }

    pub fn idempotency_key(&self) -> Option<&str> {
        self.idempotency_key.as_deref()
    }
}

/// Java `TriggerDefinitionMetadata` 的私有校验 helper（保留原错误消息）。
fn validate_optional_non_blank(value: &Option<String>, field: &str) -> Result<(), AwarenessError> {
    if value.as_deref().is_some_and(|v| v.trim().is_empty()) {
        return Err(AwarenessError::InvalidContract(format!(
            "{field} must be non-blank when present"
        )));
    }
    Ok(())
}

fn default_revision() -> i64 {
    1
}

fn default_enabled() -> bool {
    true
}

/// 触发器定义（Java `TriggerDefinition` record；本体无构造校验）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerDefinition {
    trigger_id: String,
    owner_id: String,
    device_id: String,
    session_id: String,
    interaction_id: String,
    created_by: String,
    delivery_key: String,
    name: String,
    condition: TriggerCondition,
    action: TriggerAction,
    #[serde(default = "default_revision")]
    revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_fire_at: Option<DateTime<Utc>>,
    #[serde(default = "default_enabled")]
    enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated_at: Option<DateTime<Utc>>,
    #[serde(default = "TriggerDefinitionMetadata::empty")]
    metadata: TriggerDefinitionMetadata,
}

impl TriggerDefinition {
    /// Java 16 参构造器重载（metadata 缺省 empty）。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        trigger_id: &str,
        owner_id: &str,
        device_id: &str,
        session_id: &str,
        interaction_id: &str,
        created_by: &str,
        delivery_key: &str,
        name: &str,
        condition: TriggerCondition,
        action: TriggerAction,
        revision: i64,
        next_fire_at: Option<DateTime<Utc>>,
        enabled: bool,
        created_at: Option<DateTime<Utc>>,
        updated_at: Option<DateTime<Utc>>,
    ) -> Self {
        Self {
            trigger_id: trigger_id.to_owned(),
            owner_id: owner_id.to_owned(),
            device_id: device_id.to_owned(),
            session_id: session_id.to_owned(),
            interaction_id: interaction_id.to_owned(),
            created_by: created_by.to_owned(),
            delivery_key: delivery_key.to_owned(),
            name: name.to_owned(),
            condition,
            action,
            revision,
            next_fire_at,
            enabled,
            created_at,
            updated_at,
            metadata: TriggerDefinitionMetadata::empty(),
        }
    }

    /// Java `TriggerDefinition.builder()`。
    pub fn builder() -> TriggerDefinitionBuilder {
        TriggerDefinitionBuilder::default()
    }

    /// Java `withRevision(newRevision, updatedAt)`。
    pub fn with_revision(&self, new_revision: i64, updated_at: DateTime<Utc>) -> Self {
        let mut next = self.clone();
        next.revision = new_revision;
        next.updated_at = Some(updated_at);
        next
    }

    /// Java `withEnabled(enabled, updatedAt)`。
    pub fn with_enabled(&self, enabled: bool, updated_at: DateTime<Utc>) -> Self {
        let mut next = self.clone();
        next.enabled = enabled;
        next.updated_at = Some(updated_at);
        next
    }

    /// 全量不变式校验（serde / codec 路径的统一校验入口；递归
    /// condition / action / metadata）。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        self.condition.validate()?;
        self.action.validate()?;
        self.metadata.validate()?;
        Ok(())
    }

    pub fn trigger_id(&self) -> &str {
        &self.trigger_id
    }

    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn interaction_id(&self) -> &str {
        &self.interaction_id
    }

    pub fn created_by(&self) -> &str {
        &self.created_by
    }

    pub fn delivery_key(&self) -> &str {
        &self.delivery_key
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn condition(&self) -> &TriggerCondition {
        &self.condition
    }

    pub fn action(&self) -> &TriggerAction {
        &self.action
    }

    pub fn revision(&self) -> i64 {
        self.revision
    }

    pub fn next_fire_at(&self) -> Option<&DateTime<Utc>> {
        self.next_fire_at.as_ref()
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn created_at(&self) -> Option<&DateTime<Utc>> {
        self.created_at.as_ref()
    }

    pub fn updated_at(&self) -> Option<&DateTime<Utc>> {
        self.updated_at.as_ref()
    }

    pub fn metadata(&self) -> &TriggerDefinitionMetadata {
        &self.metadata
    }
}

/// `TriggerDefinition` 的 Builder（Java `TriggerDefinition.Builder`）。
///
/// 默认值照 Java：`revision = 1`、`enabled = true`、
/// `metadata = empty()`（传 `None` 亦归一为 empty）。
#[derive(Debug)]
pub struct TriggerDefinitionBuilder {
    trigger_id: String,
    owner_id: String,
    device_id: String,
    session_id: String,
    interaction_id: String,
    created_by: String,
    delivery_key: String,
    name: String,
    condition: Option<TriggerCondition>,
    action: Option<TriggerAction>,
    revision: i64,
    next_fire_at: Option<DateTime<Utc>>,
    enabled: bool,
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
    metadata: TriggerDefinitionMetadata,
}

impl Default for TriggerDefinitionBuilder {
    fn default() -> Self {
        Self {
            trigger_id: String::new(),
            owner_id: String::new(),
            device_id: String::new(),
            session_id: String::new(),
            interaction_id: String::new(),
            created_by: String::new(),
            delivery_key: String::new(),
            name: String::new(),
            condition: None,
            action: None,
            revision: 1,
            next_fire_at: None,
            enabled: true,
            created_at: None,
            updated_at: None,
            metadata: TriggerDefinitionMetadata::empty(),
        }
    }
}

impl TriggerDefinitionBuilder {
    pub fn trigger_id(mut self, trigger_id: impl Into<String>) -> Self {
        self.trigger_id = trigger_id.into();
        self
    }

    pub fn owner_id(mut self, owner_id: impl Into<String>) -> Self {
        self.owner_id = owner_id.into();
        self
    }

    pub fn device_id(mut self, device_id: impl Into<String>) -> Self {
        self.device_id = device_id.into();
        self
    }

    pub fn session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = session_id.into();
        self
    }

    pub fn interaction_id(mut self, interaction_id: impl Into<String>) -> Self {
        self.interaction_id = interaction_id.into();
        self
    }

    pub fn created_by(mut self, created_by: impl Into<String>) -> Self {
        self.created_by = created_by.into();
        self
    }

    pub fn delivery_key(mut self, delivery_key: impl Into<String>) -> Self {
        self.delivery_key = delivery_key.into();
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn condition(mut self, condition: TriggerCondition) -> Self {
        self.condition = Some(condition);
        self
    }

    pub fn action(mut self, action: TriggerAction) -> Self {
        self.action = Some(action);
        self
    }

    pub fn revision(mut self, revision: i64) -> Self {
        self.revision = revision;
        self
    }

    pub fn next_fire_at(mut self, next_fire_at: Option<DateTime<Utc>>) -> Self {
        self.next_fire_at = next_fire_at;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn created_at(mut self, created_at: Option<DateTime<Utc>>) -> Self {
        self.created_at = created_at;
        self
    }

    pub fn updated_at(mut self, updated_at: Option<DateTime<Utc>>) -> Self {
        self.updated_at = updated_at;
        self
    }

    /// Java Builder：`metadata == null` → `empty()`。
    pub fn metadata(mut self, metadata: Option<TriggerDefinitionMetadata>) -> Self {
        self.metadata = metadata.unwrap_or_default();
        self
    }

    /// 构造（condition / action 缺失视为调用方 bug，panic——对齐 Java
    /// Builder 直接引用 null 的 NPE 语义）。
    pub fn build(self) -> TriggerDefinition {
        TriggerDefinition {
            trigger_id: self.trigger_id,
            owner_id: self.owner_id,
            device_id: self.device_id,
            session_id: self.session_id,
            interaction_id: self.interaction_id,
            created_by: self.created_by,
            delivery_key: self.delivery_key,
            name: self.name,
            condition: self.condition.expect("condition is required"),
            action: self.action.expect("action is required"),
            revision: self.revision,
            next_fire_at: self.next_fire_at,
            enabled: self.enabled,
            created_at: self.created_at,
            updated_at: self.updated_at,
            metadata: self.metadata,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::trigger::model::action::{ActionPlanAction, AgentAction, ToolAction};
    use crate::awareness::trigger::model::routing::ActionStep;
    use crate::awareness::trigger::model::{SignalExecutionStrategy, SignalOperator};
    use chrono::TimeZone;
    use chrono_tz::Tz;
    use std::collections::HashMap;

    fn instant(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_785_000_000 + secs, 0).unwrap()
    }

    fn valid_once_definition() -> TriggerDefinition {
        // Java validOnceDefinition：RUN_AT = NOW + 300s，Asia/Shanghai。
        let run_at = instant(300);
        TriggerDefinition::builder()
            .trigger_id("trigger-1")
            .owner_id("person-1")
            .device_id("car-1")
            .session_id("session-1")
            .interaction_id("interaction-1")
            .created_by("user-1")
            .delivery_key("person-1:car-1")
            .condition(TriggerCondition::Once {
                run_at,
                timezone: Tz::Asia__Shanghai,
            })
            .action(TriggerAction::Tool(ToolAction::approved(
                "echo",
                HashMap::new(),
            )))
            .next_fire_at(Some(run_at))
            .build()
    }

    fn plan_action() -> TriggerAction {
        let step = ActionStep::new("set_hvac_power", HashMap::new()).expect("valid step");
        TriggerAction::ActionPlan(ActionPlanAction::new(vec![step]).expect("valid plan"))
    }

    fn signal_condition() -> TriggerCondition {
        TriggerCondition::signal_threshold(
            "car://Temp",
            SignalOperator::Gt,
            35.0,
            None,
            SignalExecutionStrategy::Edge,
            None,
        )
        .expect("valid signal")
    }

    // ---------- TriggerDefinition（Java TriggerDefinitionTest） ----------

    #[test]
    fn definition_keeps_durable_and_correlation_identity_separate() {
        // Java: definitionKeepsDurableAndCorrelationIdentitySeparate
        let definition = valid_once_definition();
        assert_eq!(definition.owner_id(), "person-1");
        assert_eq!(definition.device_id(), "car-1");
        assert_eq!(definition.session_id(), "session-1");
        assert_eq!(definition.interaction_id(), "interaction-1");
        assert_eq!(definition.created_by(), "user-1");
        assert_eq!(definition.delivery_key(), "person-1:car-1");
        assert_eq!(definition.revision(), 1);
    }

    #[test]
    fn once_condition_keeps_run_at_and_timezone() {
        // Java: onceConditionKeepsRunAtAndTimezone
        let run_at = instant(300);
        let condition = TriggerCondition::Once {
            run_at,
            timezone: Tz::Asia__Shanghai,
        };
        let TriggerCondition::Once {
            run_at: at,
            timezone,
        } = condition
        else {
            panic!("not once");
        };
        assert_eq!(at, run_at);
        assert_eq!(timezone, Tz::Asia__Shanghai);
    }

    #[test]
    fn fixed_interval_condition_keeps_interval_and_anchor() {
        // Java: fixedIntervalConditionKeepsIntervalAndAnchor（5 分钟间隔、
        // anchor=NOW、maxIterations=10）
        let condition = TriggerCondition::FixedInterval {
            interval_ms: 5 * 60 * 1000,
            timezone: Tz::Asia__Shanghai,
            schedule_anchor: Some(instant(0)),
            max_iterations: Some(10),
        };
        let TriggerCondition::FixedInterval {
            interval_ms,
            timezone,
            schedule_anchor,
            max_iterations,
        } = condition
        else {
            panic!("not fixed interval");
        };
        assert_eq!(interval_ms, 5 * 60 * 1000);
        assert_eq!(timezone, Tz::Asia__Shanghai);
        assert_eq!(schedule_anchor, Some(instant(0)));
        assert_eq!(max_iterations, Some(10));
    }

    #[test]
    fn with_revision_produces_independent_copy() {
        // Java: withRevisionProducesIndependentCopy —— Rust 值语义天然独立。
        let definition = valid_once_definition();
        let updated = definition.with_revision(2, instant(1));
        assert_eq!(updated.revision(), 2);
        assert_eq!(definition.revision(), 1);
        assert_eq!(updated.trigger_id(), definition.trigger_id());
    }

    // ---------- Metadata（Java TriggerDefinitionMetadataTest） ----------

    #[test]
    fn empty_metadata_has_all_none() {
        // Java: emptyMetadataHasAllNulls
        let empty = TriggerDefinitionMetadata::empty();
        assert_eq!(empty.automation_key(), None);
        assert_eq!(empty.candidate_id(), None);
        assert_eq!(empty.idempotency_key(), None);
    }

    #[test]
    fn rejects_blank_automation_key() {
        // Java: rejectsBlankAutomationKey
        let err = TriggerDefinitionMetadata::new(
            Some("  ".into()),
            Some("c-1".into()),
            Some("i-1".into()),
        )
        .expect_err("must reject");
        assert!(err.to_string().contains("automationKey"));
    }

    #[test]
    fn rejects_blank_candidate_id() {
        // Java: rejectsBlankCandidateId
        let err = TriggerDefinitionMetadata::new(
            Some("key-1".into()),
            Some("  ".into()),
            Some("i-1".into()),
        )
        .expect_err("must reject");
        assert!(err.to_string().contains("candidateId"));
    }

    #[test]
    fn rejects_blank_idempotency_key() {
        // Java: rejectsBlankIdempotencyKey
        let err = TriggerDefinitionMetadata::new(
            Some("key-1".into()),
            Some("c-1".into()),
            Some("  ".into()),
        )
        .expect_err("must reject");
        assert!(err.to_string().contains("idempotencyKey"));
    }

    #[test]
    fn allows_all_none() {
        // Java: allowsAllNulls
        let meta = TriggerDefinitionMetadata::new(None, None, None).expect("valid");
        assert_eq!(meta.automation_key(), None);
    }

    #[test]
    fn trigger_definition_defaults_to_empty_metadata() {
        // Java: triggerDefinitionDefaultsToEmptyMetadata
        let def = TriggerDefinition::builder()
            .trigger_id("t-1")
            .owner_id("o-1")
            .device_id("d-1")
            .condition(TriggerCondition::all_of(vec![signal_condition()]).expect("valid all-of"))
            .action(plan_action())
            .created_at(Some(instant(0)))
            .updated_at(Some(instant(0)))
            .build();
        assert_eq!(def.metadata(), &TriggerDefinitionMetadata::empty());
    }

    #[test]
    fn trigger_definition_preserves_metadata_through_with_revision() {
        // Java: triggerDefinitionPreservesMetadataThroughWithRevision
        let meta = TriggerDefinitionMetadata::new(
            Some("high-temp-cooling-auto".into()),
            Some("cand-1".into()),
            Some("high-temp-cooling-auto:cand-1".into()),
        )
        .expect("valid metadata");
        let def = TriggerDefinition::builder()
            .trigger_id("t-1")
            .owner_id("o-1")
            .device_id("d-1")
            .condition(TriggerCondition::all_of(vec![signal_condition()]).expect("valid all-of"))
            .action(plan_action())
            .metadata(Some(meta.clone()))
            .created_at(Some(instant(0)))
            .updated_at(Some(instant(0)))
            .build();
        let revised = def.with_revision(2, instant(0));
        assert_eq!(revised.metadata(), &meta);
    }

    #[test]
    fn trigger_definition_preserves_metadata_through_with_enabled() {
        // Java: triggerDefinitionPreservesMetadataThroughWithEnabled
        let meta = TriggerDefinitionMetadata::new(
            Some("high-temp-cooling-auto".into()),
            Some("cand-1".into()),
            Some("key-1".into()),
        )
        .expect("valid metadata");
        let def = TriggerDefinition::builder()
            .trigger_id("t-1")
            .owner_id("o-1")
            .device_id("d-1")
            .condition(TriggerCondition::all_of(vec![signal_condition()]).expect("valid all-of"))
            .action(plan_action())
            .metadata(Some(meta.clone()))
            .created_at(Some(instant(0)))
            .updated_at(Some(instant(0)))
            .build();
        let disabled = def.with_enabled(false, instant(0));
        assert_eq!(disabled.metadata(), &meta);
        assert!(!disabled.enabled());
    }

    #[test]
    fn null_metadata_in_builder_defaults_to_empty() {
        // Java: nullMetadataInBuilderDefaultsToEmpty
        let def = TriggerDefinition::builder()
            .trigger_id("t-1")
            .owner_id("o-1")
            .device_id("d-1")
            .condition(TriggerCondition::all_of(vec![signal_condition()]).expect("valid all-of"))
            .action(plan_action())
            .metadata(None)
            .created_at(Some(instant(0)))
            .updated_at(Some(instant(0)))
            .build();
        assert_eq!(def.metadata(), &TriggerDefinitionMetadata::empty());
    }

    // ---------- serde 形状 ----------

    #[test]
    fn definition_round_trips_with_camel_case_fields() {
        let def = valid_once_definition();
        let json = serde_json::to_value(&def).expect("serialize");
        // 字段名 camelCase + 嵌套 condition / action 的 kind tag。
        assert_eq!(
            json.get("triggerId").and_then(|v| v.as_str()),
            Some("trigger-1")
        );
        assert_eq!(
            json.get("condition")
                .and_then(|c| c.get("kind"))
                .and_then(|k| k.as_str()),
            Some("once")
        );
        assert_eq!(
            json.get("action")
                .and_then(|a| a.get("kind"))
                .and_then(|k| k.as_str()),
            Some("tool")
        );
        let back: TriggerDefinition = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back, def);
    }

    #[test]
    fn definition_serde_defaults_revision_enabled_metadata() {
        // serde 缺省 revision / enabled / metadata → builder 默认值。
        let json = serde_json::json!({
            "triggerId": "t-1",
            "ownerId": "o-1",
            "deviceId": "d-1",
            "sessionId": "s-1",
            "interactionId": "i-1",
            "createdBy": "u-1",
            "deliveryKey": "o-1:d-1",
            "name": "n",
            "condition": {"kind": "event", "eventType": "driver.entered"},
            "action": {"kind": "agent", "agentTarget": "sa://assistant"}
        });
        let back: TriggerDefinition = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back.revision(), 1);
        assert!(back.enabled());
        assert_eq!(back.metadata(), &TriggerDefinitionMetadata::empty());
        assert!(back.validate().is_ok());
        // AgentAction 无不变式；TimeWindow 缺省不涉及。
        let TriggerAction::Agent(agent) = back.action() else {
            panic!("not agent");
        };
        assert_eq!(agent.agent_target(), "sa://assistant");
    }

    #[test]
    fn definition_validate_cascades_into_metadata() {
        // serde 直构 blank automationKey → validate 级联拒绝。
        let json = serde_json::json!({
            "triggerId": "t-1",
            "ownerId": "o-1",
            "deviceId": "d-1",
            "sessionId": "s-1",
            "interactionId": "i-1",
            "createdBy": "u-1",
            "deliveryKey": "o-1:d-1",
            "name": "n",
            "condition": {"kind": "event", "eventType": "driver.entered"},
            "action": {"kind": "agent", "agentTarget": "sa://x"},
            "metadata": {"automationKey": "  "}
        });
        let back: TriggerDefinition = serde_json::from_value(json).expect("deserialize");
        assert!(back.validate().is_err());
    }

    #[test]
    fn builder_defaults_match_java() {
        // Java Builder 默认值：revision=1、enabled=true、metadata=empty。
        let def = TriggerDefinition::builder()
            .trigger_id("t-1")
            .owner_id("o-1")
            .device_id("d-1")
            .session_id("s-1")
            .interaction_id("i-1")
            .created_by("u-1")
            .delivery_key("o-1:d-1")
            .name("n")
            .condition(TriggerCondition::Once {
                run_at: instant(0),
                timezone: Tz::Asia__Shanghai,
            })
            .action(TriggerAction::Agent(AgentAction::new(
                "sa://x",
                HashMap::new(),
            )))
            .build();
        assert_eq!(def.revision(), 1);
        assert!(def.enabled());
        assert_eq!(def.metadata(), &TriggerDefinitionMetadata::empty());
        assert!(def.next_fire_at().is_none());
    }
}
