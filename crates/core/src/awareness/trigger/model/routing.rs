//! 路由辅助类型（Java `ResourceRef` / `ActionStep` / `IntentSnapshot` /
//! `RiskContext` / `ExecutionPlanSummary` / `FallbackReason`）。
//!
//! 围绕 [`super::TriggerAction`] 的载荷与路由决策：`ResourceRef` 是
//! `ToolAction` 的工具资源引用（`approved` / `resolved` 双形态的 resolved
//! 侧）；`ActionStep` 是 `ActionPlanAction` 的计划步骤；其余四类描述
//! `RoutedAction` 的路由上下文（意图快照 / 风险 / 执行计划摘要 / 降级原因）。
//!
//! 校验收敛模式与 condition 一致：紧凑构造器校验 → `Result` 构造 helper
//! + `validate()` 作为 serde / codec 路径的统一校验入口（T10 codec 在
//! `from_value` 后调用）。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::model::action::{AgentAction, ToolAction};

/// 工具资源引用（Java `ResourceRef` record）。
///
/// 紧凑构造器校验：`server_id` / `name` 非空非 blank（Java null → NPE、
/// blank → IllegalArgumentException，Rust 入参为 `&str`，null 用例由空串
/// 承担同一「必填非空」语义）；`version` / `tags` 可缺省。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceRef {
    server_id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    tags: HashMap<String, String>,
}

impl ResourceRef {
    /// 全参校验构造（Java canonical 构造器）。
    pub fn new(
        server_id: &str,
        name: &str,
        version: Option<String>,
        tags: HashMap<String, String>,
    ) -> Result<Self, AwarenessError> {
        if server_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "ResourceRef serverId must be non-blank".into(),
            ));
        }
        if name.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "ResourceRef name must be non-blank".into(),
            ));
        }
        Ok(Self {
            server_id: server_id.to_owned(),
            name: name.to_owned(),
            version,
            tags,
        })
    }

    /// 双参便捷构造（Java `ResourceRef(serverId, name)`：version null、tags 空）。
    pub fn new_simple(server_id: &str, name: &str) -> Result<Self, AwarenessError> {
        Self::new(server_id, name, None, HashMap::new())
    }

    /// serde / codec 路径的统一校验入口。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        if self.server_id.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "ResourceRef serverId must be non-blank".into(),
            ));
        }
        if self.name.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "ResourceRef name must be non-blank".into(),
            ));
        }
        Ok(())
    }

    pub fn server_id(&self) -> &str {
        &self.server_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    pub fn tags(&self) -> &HashMap<String, String> {
        &self.tags
    }
}

/// 计划步骤（Java `ActionStep` record；`ActionPlanAction` 的组成单元）。
///
/// 紧凑构造器校验：`tool_name` 非空非 blank；`arguments` 可缺省（空集）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionStep {
    tool_name: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    arguments: HashMap<String, serde_json::Value>,
}

impl ActionStep {
    /// 校验构造（Java 紧凑构造器：`IllegalArgumentException` → `Err`）。
    pub fn new(
        tool_name: &str,
        arguments: HashMap<String, serde_json::Value>,
    ) -> Result<Self, AwarenessError> {
        if tool_name.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "toolName must be non-blank".into(),
            ));
        }
        Ok(Self {
            tool_name: tool_name.to_owned(),
            arguments,
        })
    }

    /// serde / codec 路径的统一校验入口。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        if self.tool_name.trim().is_empty() {
            return Err(AwarenessError::InvalidContract(
                "toolName must be non-blank".into(),
            ));
        }
        Ok(())
    }

    pub fn tool_name(&self) -> &str {
        &self.tool_name
    }

    pub fn arguments(&self) -> &HashMap<String, serde_json::Value> {
        &self.arguments
    }
}

/// 意图快照（Java `IntentSnapshot` record；无构造校验，
/// `arguments` 允许缺省——Java null → `Map.of()`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntentSnapshot {
    text: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    arguments: HashMap<String, serde_json::Value>,
    ambiguous: bool,
}

impl IntentSnapshot {
    pub fn new(text: &str, arguments: HashMap<String, serde_json::Value>, ambiguous: bool) -> Self {
        Self {
            text: text.to_owned(),
            arguments,
            ambiguous,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn arguments(&self) -> &HashMap<String, serde_json::Value> {
        &self.arguments
    }

    pub fn ambiguous(&self) -> bool {
        self.ambiguous
    }
}

/// 路由风险上下文（Java `RiskContext` record；单一布尔标志）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RiskContext {
    high_risk_action: bool,
}

impl RiskContext {
    pub fn new(high_risk_action: bool) -> Self {
        Self { high_risk_action }
    }

    /// Java `RiskContext.lowRisk()`。
    pub fn low_risk() -> Self {
        Self {
            high_risk_action: false,
        }
    }

    /// Java `RiskContext.highRisk()`。
    pub fn high_risk() -> Self {
        Self {
            high_risk_action: true,
        }
    }

    pub fn high_risk_action(&self) -> bool {
        self.high_risk_action
    }
}

/// 执行计划摘要（Java `ExecutionPlanSummary` sealed 层次）。
///
/// 路由决策的产物：直连工具或仅 single agent。serde 形状与动作树一致
/// （`kind` tag + camelCase）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ExecutionPlanSummary {
    /// 直连工具（Java `ExecutionPlanSummary.DirectTool`）。
    DirectTool(ToolAction),
    /// 仅 single agent（Java `ExecutionPlanSummary.SaOnly`）。
    SaOnly(AgentAction),
}

impl ExecutionPlanSummary {
    /// serde / codec 路径的统一校验入口（递归到内嵌动作）。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        match self {
            ExecutionPlanSummary::DirectTool(action) => action.validate(),
            // AgentAction 无不变式（Java 紧凑构造器仅做 input null 归一）。
            ExecutionPlanSummary::SaOnly(_) => Ok(()),
        }
    }
}

/// 路由降级原因（Java `FallbackReason` enum；wire 名保持 Java enum 名）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FallbackReason {
    /// 资源暂不可用。
    ResourceUnavailable,
    /// 资源不存在。
    ResourceNotFound,
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---------- ResourceRef（Java TriggerDefinitionTest.resourceRef…） ----------

    #[test]
    fn resource_ref_requires_non_blank_identity() {
        // Java: resourceRefRequiresNonBlankIdentity —— null serverId 与
        // blank name 两用例；Rust 空串承担 null 语义。
        assert!(ResourceRef::new("", "echo", None, HashMap::new()).is_err());
        assert!(ResourceRef::new("srv", " ", None, HashMap::new()).is_err());
    }

    #[test]
    fn resource_ref_keeps_identity_version_and_tags() {
        let mut tags = HashMap::new();
        tags.insert("scope".to_owned(), "vehicle".to_owned());
        let r = ResourceRef::new("srv", "echo", Some("v2".into()), tags.clone())
            .expect("valid resource ref");
        assert_eq!(r.server_id(), "srv");
        assert_eq!(r.name(), "echo");
        assert_eq!(r.version(), Some("v2"));
        assert_eq!(r.tags(), &tags);
        // 双参便捷构造：version 缺省、tags 空。
        let simple = ResourceRef::new_simple("srv", "echo").expect("valid");
        assert_eq!(simple.version(), None);
        assert!(simple.tags().is_empty());
    }

    #[test]
    fn resource_ref_validate_rejects_serde_constructed_blank() {
        // serde 直构非法 ResourceRef（空 serverId）→ validate 拒绝。
        let bad = serde_json::json!({
            "serverId": "",
            "name": "echo"
        });
        let back: ResourceRef = serde_json::from_value(bad).expect("deserialize");
        assert!(back.validate().is_err());
    }

    // ---------- ActionStep（Java ActionPlanActionTest） ----------

    #[test]
    fn action_step_rejects_blank_tool_name() {
        // Java: rejectsBlankToolName —— " " 传入被拒；null 由空串承担。
        assert!(ActionStep::new("  ", HashMap::new()).is_err());
        assert!(ActionStep::new("", HashMap::new()).is_err());
    }

    #[test]
    fn action_step_missing_arguments_behave_like_java_null_to_empty() {
        // Java: nullArgumentsBecomesEmptyMap —— serde 缺省 arguments → 空集。
        let json = serde_json::json!({"toolName": "set_hvac_power"});
        let back: ActionStep = serde_json::from_value(json).expect("deserialize");
        assert!(back.arguments().is_empty());
    }

    #[test]
    fn action_step_arguments_are_isolated_from_caller() {
        // Java: argumentsAreUnmodifiable（不可变 map）→ Rust 值语义：
        // 构造后修改入参 map 不影响内部副本。
        let mut args = HashMap::new();
        args.insert("switch".to_owned(), serde_json::Value::String("On".into()));
        let step = ActionStep::new("set_hvac_power", args.clone()).expect("valid step");
        args.insert("leaked".to_owned(), serde_json::Value::Bool(true));
        assert!(!step.arguments().contains_key("leaked"));
        assert_eq!(
            step.arguments().get("switch"),
            Some(&serde_json::Value::String("On".into()))
        );
    }

    // ---------- 路由上下文 ----------

    #[test]
    fn risk_context_factories_and_wire_shape() {
        assert!(!RiskContext::low_risk().high_risk_action());
        assert!(RiskContext::high_risk().high_risk_action());
        // wire 形状：字段名 camelCase。
        let json = serde_json::to_value(RiskContext::high_risk()).expect("serialize");
        assert_eq!(json, serde_json::json!({"highRiskAction": true}));
    }

    #[test]
    fn execution_plan_summary_is_tagged_and_validates_nested_tool() {
        let tool = ToolAction::approved("echo", HashMap::new());
        let plan = ExecutionPlanSummary::DirectTool(tool);
        assert!(plan.validate().is_ok());
        let json = serde_json::to_value(&plan).expect("serialize");
        assert_eq!(
            json.get("kind").and_then(|k| k.as_str()),
            Some("directTool"),
            "tag 形状：{{kind:\"directTool\",...}}"
        );
        let back: ExecutionPlanSummary = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back, plan);
    }

    #[test]
    fn fallback_reason_wire_names_match_java() {
        assert_eq!(
            serde_json::to_value(FallbackReason::ResourceUnavailable).expect("serialize"),
            serde_json::json!("RESOURCE_UNAVAILABLE")
        );
        assert_eq!(
            serde_json::to_value(FallbackReason::ResourceNotFound).expect("serialize"),
            serde_json::json!("RESOURCE_NOT_FOUND")
        );
    }

    #[test]
    fn intent_snapshot_keeps_fields_and_defaults_arguments() {
        let mut args = HashMap::new();
        args.insert("k".to_owned(), serde_json::Value::from(1));
        let snapshot = IntentSnapshot::new("开空调", args.clone(), true);
        assert_eq!(snapshot.text(), "开空调");
        assert_eq!(snapshot.arguments(), &args);
        assert!(snapshot.ambiguous());
        // serde 缺省 arguments → 空集。
        let json = serde_json::json!({"text": "hi", "ambiguous": false});
        let back: IntentSnapshot = serde_json::from_value(json).expect("deserialize");
        assert!(back.arguments().is_empty());
        assert!(!back.ambiguous());
    }
}
