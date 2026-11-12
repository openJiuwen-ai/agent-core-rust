//! 触发动作（Java `TriggerAction` sealed interface 及其 4 实现）。
//!
//! Java 类层次 → [`TriggerAction`] tagged enum（design D5）。与条件树不同，
//! 各 record 实现保留为独立 struct、变体取 newtype 形态：`RoutedAction`
//! 的 `sa_fallback` 字段与 [`ExecutionPlanSummary`] 都要引用**具体**动作
//! 类型（`AgentAction` / `ToolAction`），扁平变体无法表达。serde
//! internally-tagged 下 newtype variant 内的 struct 字段会 flatten 进
//! tag 所在 map，wire 形状仍为 `{kind:"agent", agentTarget:…, …}`。
//!
//! `RoutedAction.primary_action` 引起递归，需 `Box` 承载。
//!
//! 校验收敛模式与 condition 一致：校验构造 helper 返回 `Result` +
//! `validate()` 作为 serde / codec 路径的统一校验入口（T10 codec 在
//! `from_value` 后调用）。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::awareness::errors::AwarenessError;
use crate::awareness::trigger::model::routing::{
    ExecutionPlanSummary, IntentSnapshot, ResourceRef, RiskContext,
};

/// 触发动作（Java `TriggerAction` sealed 层次：`ToolAction` /
/// `AgentAction` / `RoutedAction` / `ActionPlanAction`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TriggerAction {
    /// 直达 single agent（Java `AgentAction`；无构造校验）。
    Agent(AgentAction),
    /// 工具调用（Java `ToolAction`；`approved` / `resolved` 双形态，
    /// 由 `resource` / `approved_target` 哪侧非空区分）。
    Tool(ToolAction),
    /// 顺序执行计划（Java `ActionPlanAction`；至少一步）。
    ActionPlan(ActionPlanAction),
    /// 路由包装（Java `RoutedAction`；primary 动作 + 可选 SA 降级 +
    /// 路由上下文）。
    Routed(RoutedAction),
}

impl TriggerAction {
    /// 全量不变式校验（serde / codec 路径的统一校验入口；递归覆盖）。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        match self {
            // AgentAction 紧凑构造器仅做 input null 归一，无不变式。
            TriggerAction::Agent(_) => Ok(()),
            TriggerAction::Tool(action) => action.validate(),
            TriggerAction::ActionPlan(action) => action.validate(),
            TriggerAction::Routed(action) => action.validate(),
        }
    }
}

/// 直达 single agent 的动作（Java `AgentAction` record；无构造校验，
/// `input` 允许缺省——Java null → `Map.of()`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAction {
    agent_target: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    input: HashMap<String, serde_json::Value>,
}

impl AgentAction {
    pub fn new(agent_target: &str, input: HashMap<String, serde_json::Value>) -> Self {
        Self {
            agent_target: agent_target.to_owned(),
            input,
        }
    }

    pub fn agent_target(&self) -> &str {
        &self.agent_target
    }

    pub fn input(&self) -> &HashMap<String, serde_json::Value> {
        &self.input
    }
}

/// 工具调用动作（Java `ToolAction` record；无构造校验）。
///
/// 两种解析形态：`approved`（预授权目标，无 `ResourceRef`）与
/// `resolved`（已解析资源引用，无 `approvedTarget`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resource: Option<ResourceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    approved_target: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    arguments: HashMap<String, serde_json::Value>,
}

impl ToolAction {
    /// canonical 构造器（Java record 全参形态；null → `None`）。
    pub fn new(
        resource: Option<ResourceRef>,
        approved_target: Option<String>,
        arguments: HashMap<String, serde_json::Value>,
    ) -> Self {
        Self {
            resource,
            approved_target,
            arguments,
        }
    }

    /// Java `ToolAction.approved(approvedTarget, arguments)`——预授权目标。
    pub fn approved(approved_target: &str, arguments: HashMap<String, serde_json::Value>) -> Self {
        Self {
            resource: None,
            approved_target: Some(approved_target.to_owned()),
            arguments,
        }
    }

    /// Java `ToolAction.resolved(resource, arguments)`——已解析资源引用。
    pub fn resolved(resource: ResourceRef, arguments: HashMap<String, serde_json::Value>) -> Self {
        Self {
            resource: Some(resource),
            approved_target: None,
            arguments,
        }
    }

    /// serde / codec 路径的统一校验入口（递归到 `resource`）。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        if let Some(resource) = &self.resource {
            resource.validate()?;
        }
        Ok(())
    }

    pub fn resource(&self) -> Option<&ResourceRef> {
        self.resource.as_ref()
    }

    pub fn approved_target(&self) -> Option<&str> {
        self.approved_target.as_deref()
    }

    pub fn arguments(&self) -> &HashMap<String, serde_json::Value> {
        &self.arguments
    }
}

/// 顺序执行计划（Java `ActionPlanAction` record）。
///
/// 紧凑构造器校验：`steps` 至少一步（Java null / 空列表同报
/// `steps must have at least one step`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionPlanAction {
    steps: Vec<crate::awareness::trigger::model::routing::ActionStep>,
}

impl ActionPlanAction {
    /// 校验构造（Java 紧凑构造器的 `IllegalArgumentException` → `Err`）。
    pub fn new(
        steps: Vec<crate::awareness::trigger::model::routing::ActionStep>,
    ) -> Result<Self, AwarenessError> {
        if steps.is_empty() {
            return Err(AwarenessError::InvalidContract(
                "steps must have at least one step".into(),
            ));
        }
        Ok(Self { steps })
    }

    /// serde / codec 路径的统一校验入口（非空 + 每步 `tool_name`）。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        if self.steps.is_empty() {
            return Err(AwarenessError::InvalidContract(
                "steps must have at least one step".into(),
            ));
        }
        for step in &self.steps {
            step.validate()?;
        }
        Ok(())
    }

    pub fn steps(&self) -> &[crate::awareness::trigger::model::routing::ActionStep] {
        &self.steps
    }
}

/// 路由包装动作（Java `RoutedAction` record）。
///
/// Java 紧凑构造器对 `primaryAction` / `intentSnapshot` / `riskContext` /
/// `executionPlan` 做 `requireNonNull`——Rust 由非 Option 类型承担（编译期
/// 保证），无需运行期校验；`saFallback` 允许缺省。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutedAction {
    primary_action: Box<TriggerAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sa_fallback: Option<AgentAction>,
    intent_snapshot: IntentSnapshot,
    risk_context: RiskContext,
    execution_plan: ExecutionPlanSummary,
}

impl RoutedAction {
    pub fn new(
        primary_action: TriggerAction,
        sa_fallback: Option<AgentAction>,
        intent_snapshot: IntentSnapshot,
        risk_context: RiskContext,
        execution_plan: ExecutionPlanSummary,
    ) -> Self {
        Self {
            primary_action: Box::new(primary_action),
            sa_fallback,
            intent_snapshot,
            risk_context,
            execution_plan,
        }
    }

    /// serde / codec 路径的统一校验入口（递归 primary / fallback / 计划）。
    pub fn validate(&self) -> Result<(), AwarenessError> {
        self.primary_action.validate()?;
        self.execution_plan.validate()?;
        Ok(())
    }

    pub fn primary_action(&self) -> &TriggerAction {
        &self.primary_action
    }

    pub fn sa_fallback(&self) -> Option<&AgentAction> {
        self.sa_fallback.as_ref()
    }

    pub fn intent_snapshot(&self) -> &IntentSnapshot {
        &self.intent_snapshot
    }

    pub fn risk_context(&self) -> &RiskContext {
        &self.risk_context
    }

    pub fn execution_plan(&self) -> &ExecutionPlanSummary {
        &self.execution_plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::awareness::trigger::model::routing::ActionStep;

    fn one_step() -> ActionStep {
        let mut args = HashMap::new();
        args.insert("switch".to_owned(), serde_json::Value::String("On".into()));
        ActionStep::new("set_hvac_power", args).expect("valid step")
    }

    // ---------- ActionPlanAction（Java ActionPlanActionTest） ----------

    #[test]
    fn action_plan_creates_with_one_step() {
        // Java: createsWithOneStep
        let plan = ActionPlanAction::new(vec![one_step()]).expect("valid plan");
        assert_eq!(plan.steps().len(), 1);
        assert_eq!(plan.steps()[0].tool_name(), "set_hvac_power");
        assert_eq!(
            plan.steps()[0].arguments().get("switch"),
            Some(&serde_json::Value::String("On".into()))
        );
    }

    #[test]
    fn action_plan_creates_with_multiple_steps_preserving_order() {
        // Java: createsWithMultipleStepsPreservingOrder
        let s1 = one_step();
        let s2 = ActionStep::new("set_hvac_temperature", HashMap::new()).expect("valid step");
        let plan = ActionPlanAction::new(vec![s1.clone(), s2.clone()]).expect("valid plan");
        assert_eq!(plan.steps(), &[s1, s2]);
    }

    #[test]
    fn action_plan_rejects_empty_steps() {
        // Java: rejectsEmptySteps + rejectsNullSteps —— null 与空列表在 Rust
        // 由同一空 vec 承担（Java 两者同报 "steps must have at least one step"）。
        let err = ActionPlanAction::new(vec![]).expect_err("must reject empty");
        assert!(err
            .to_string()
            .contains("steps must have at least one step"));
    }

    #[test]
    fn action_plan_steps_are_isolated_from_caller() {
        // Java: stepsAreUnmodifiable（不可变列表）→ Rust 值语义：构造后
        // 修改入参 vec 不影响内部副本。
        let mut caller = vec![one_step()];
        let plan = ActionPlanAction::new(caller.clone()).expect("valid plan");
        caller.push(ActionStep::new("noop", HashMap::new()).expect("valid step"));
        assert_eq!(plan.steps().len(), 1);
    }

    // ---------- ToolAction（Java TriggerDefinitionTest.toolAction…） ----------

    #[test]
    fn tool_action_carries_approved_target_and_arguments() {
        // Java: toolActionCarriesApprovedTargetAndImmutableArguments
        let mut args = HashMap::new();
        args.insert("text".to_owned(), serde_json::Value::String("hi".into()));
        let action = ToolAction::approved("echo", args);
        assert_eq!(action.approved_target(), Some("echo"));
        assert!(action.resource().is_none());
        assert_eq!(
            action.arguments().get("text"),
            Some(&serde_json::Value::String("hi".into()))
        );
    }

    #[test]
    fn tool_action_arguments_are_isolated_from_caller() {
        // Java: toolActionArgumentsAreDefensivelyCopied —— 修改入参 map
        // 不影响内部副本。
        let mut args = HashMap::new();
        args.insert("k".to_owned(), serde_json::Value::String("v".into()));
        let action = ToolAction::approved("echo", args.clone());
        args.clear();
        assert_eq!(
            action.arguments().get("k"),
            Some(&serde_json::Value::String("v".into()))
        );
    }

    #[test]
    fn tool_action_resolved_carries_resource_without_approved_target() {
        // Java `ToolAction.resolved(...)` 工厂（TriggerDefinitionTest 未覆盖，
        // 冒烟补齐双形态的另一侧）。
        let resource = ResourceRef::new_simple("srv", "echo").expect("valid resource");
        let action = ToolAction::resolved(resource.clone(), HashMap::new());
        assert_eq!(action.resource(), Some(&resource));
        assert_eq!(action.approved_target(), None);
    }

    // ---------- AgentAction ----------

    #[test]
    fn agent_action_keeps_target_and_input() {
        let mut input = HashMap::new();
        input.insert("goal".to_owned(), serde_json::Value::String("cool".into()));
        let action = AgentAction::new("sa://assistant", input.clone());
        assert_eq!(action.agent_target(), "sa://assistant");
        assert_eq!(action.input(), &input);
        // serde 缺省 input → 空集（Java null → Map.of()）。
        let json = serde_json::json!({"agentTarget": "sa://assistant"});
        let back: AgentAction = serde_json::from_value(json).expect("deserialize");
        assert!(back.input().is_empty());
    }

    // ---------- RoutedAction + serde 形状 ----------

    #[test]
    fn routed_action_keeps_routing_context() {
        let primary = ToolAction::approved("echo", HashMap::new());
        let fallback = AgentAction::new("sa://assistant", HashMap::new());
        let routed = RoutedAction::new(
            TriggerAction::Tool(primary),
            Some(fallback.clone()),
            IntentSnapshot::new("hi", HashMap::new(), false),
            RiskContext::low_risk(),
            ExecutionPlanSummary::SaOnly(fallback),
        );
        assert!(matches!(routed.primary_action(), TriggerAction::Tool(_)));
        assert!(routed.sa_fallback().is_some());
        assert!(matches!(
            routed.execution_plan(),
            ExecutionPlanSummary::SaOnly(_)
        ));
        assert!(routed.validate().is_ok());
    }

    #[test]
    fn action_round_trips_through_tagged_json() {
        let plan = ActionPlanAction::new(vec![one_step()]).expect("valid plan");
        let action = TriggerAction::ActionPlan(plan);
        let json = serde_json::to_value(&action).expect("serialize");
        assert_eq!(
            json.get("kind").and_then(|k| k.as_str()),
            Some("actionPlan"),
            "tag 形状：{{kind:\"actionPlan\",...}}"
        );
        let back: TriggerAction = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back, action);
    }

    #[test]
    fn validate_catches_serde_constructed_violations() {
        // serde 直构空 steps 的 ActionPlan → validate 拒绝（codec 路径的
        // 统一校验入口，T10 消费）。
        let bad = serde_json::json!({
            "kind": "actionPlan",
            "steps": []
        });
        let back: TriggerAction = serde_json::from_value(bad).expect("deserialize");
        assert!(back.validate().is_err());

        // serde 直构嵌套非法 ResourceRef（空 serverId）的 Tool → 递归拒绝。
        let bad_tool = serde_json::json!({
            "kind": "tool",
            "resource": {"serverId": "", "name": "echo"}
        });
        let back: TriggerAction = serde_json::from_value(bad_tool).expect("deserialize");
        assert!(back.validate().is_err());
    }
}
