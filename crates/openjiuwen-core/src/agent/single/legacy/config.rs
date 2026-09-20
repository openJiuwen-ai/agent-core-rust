//! Legacy configuration POJOs. Mirrors Java
//! `com.openjiuwen.core.singleagent.legacy.config` (9 classes).
//!
//! Pure data contracts (Lombok `@Data`/`@Builder`/`@SuperBuilder` in java);
//! ported as serde structs. Java inheritance (`LegacyReActAgentConfig extends
//! AgentConfig`, `WorkflowAgentConfig extends AgentConfig`) is modeled with
//! `#[serde(flatten)]` on a `base: AgentConfig` field - the flattened base
//! fields serialize at the top level, matching the java JSON shape. The
//! subclass `controller_type` default override (java redeclares the field) is
//! applied in each subclass's `Default` impl.
//!
//! **Divergence - `AgentMemoryConfig`:** java
//! `LegacyReActAgentConfig.agentMemoryConfig` is typed
//! `com.openjiuwen.core.memory.config.AgentMemoryConfig`. The memory module is
//! not yet ported to rust, so the field is an opaque `serde_json::Value`
//! placeholder here (wired when the memory module sinks).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::common::constants::ControllerType;
use crate::foundation::llm::model_config::ModelConfig;
use crate::foundation::llm::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::agent::single::legacy::schema::{PluginSchema, WorkflowSchema};

/// Legacy agent configuration (base). Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.config.AgentConfig`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub controller_type: ControllerType,
    /// Workflow list - accepts both `WorkflowSchema` and `WorkflowCard` (java
    /// `List<Object>`); rust carries them as opaque `Value` until the workflow
    /// runtime module sinks (matches Step 2 `Ability::Workflow(Value)`).
    #[serde(default)]
    pub workflows: Vec<serde_json::Value>,
    #[serde(default)]
    pub model: Option<ModelConfig>,
    #[serde(default)]
    pub tools: Vec<String>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            version: String::new(),
            description: String::new(),
            controller_type: ControllerType::Undefined,
            workflows: Vec::new(),
            model: None,
            tools: Vec::new(),
        }
    }
}

impl AgentConfig {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Legacy constraint configuration. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.config.ConstrainConfig`.
///
/// **Divergence - validation:** java's `@Builder` and explicit setters throw
/// `IllegalArgumentException` for values <= 0. Rust mirrors this by panicking
/// in [`ConstrainConfig::new`] and the setters (same fail-fast effect for the
/// legacy compat path). Serde field-level deserialization does NOT validate
/// (matching Lombok `@Data`'s generated setters, which also skip validation).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConstrainConfig {
    #[serde(default = "default_reserved_max_chat_rounds")]
    pub reserved_max_chat_rounds: u32,
    #[serde(default = "default_max_iteration")]
    pub max_iteration: u32,
}

fn default_reserved_max_chat_rounds() -> u32 {
    ConstrainConfig::DEFAULT_RESERVED_MAX_CHAT_ROUNDS
}
fn default_max_iteration() -> u32 {
    ConstrainConfig::DEFAULT_MAX_ITERATION
}

impl ConstrainConfig {
    pub const DEFAULT_RESERVED_MAX_CHAT_ROUNDS: u32 = 10;
    pub const DEFAULT_MAX_ITERATION: u32 = 5;

    /// Builder ctor (java `@Builder`). `None` args fall back to the defaults;
    /// non-`None` values must be > 0 (panics otherwise, matching java's
    /// `IllegalArgumentException`).
    pub fn new(reserved_max_chat_rounds: Option<u32>, max_iteration: Option<u32>) -> Self {
        Self {
            reserved_max_chat_rounds: Self::validate_positive(
                reserved_max_chat_rounds.unwrap_or(Self::DEFAULT_RESERVED_MAX_CHAT_ROUNDS),
            ),
            max_iteration: Self::validate_positive(
                max_iteration.unwrap_or(Self::DEFAULT_MAX_ITERATION),
            ),
        }
    }

    pub fn set_reserved_max_chat_rounds(&mut self, reserved_max_chat_rounds: u32) {
        self.reserved_max_chat_rounds = Self::validate_positive(reserved_max_chat_rounds);
    }

    pub fn set_max_iteration(&mut self, max_iteration: u32) {
        self.max_iteration = Self::validate_positive(max_iteration);
    }

    fn validate_positive(value: u32) -> u32 {
        if value == 0 {
            panic!(
                "Input should be greater than 0 [type=greater_than, input_value={}, input_type=int]",
                value
            );
        }
        value
    }
}

impl Default for ConstrainConfig {
    fn default() -> Self {
        Self::new(None, None)
    }
}

/// Default response configuration. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.config.DefaultResponse`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DefaultResponse {
    #[serde(rename = "type", default = "default_response_type")]
    pub response_type: String,
    #[serde(default)]
    pub text: Option<String>,
}

fn default_response_type() -> String {
    "text".to_string()
}

impl Default for DefaultResponse {
    fn default() -> Self {
        Self {
            response_type: default_response_type(),
            text: None,
        }
    }
}

impl DefaultResponse {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Legacy intent-detection configuration. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.config.IntentDetectionConfig`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IntentDetectionConfig {
    #[serde(default)]
    pub intent_detection_template: Vec<HashMap<String, String>>,
    #[serde(default = "default_intent_default_class")]
    pub default_class: String,
    #[serde(default = "default_true")]
    pub enable_input: bool,
    #[serde(default)]
    pub enable_history: bool,
    #[serde(default = "default_chat_history_max_turn")]
    pub chat_history_max_turn: i32,
    #[serde(default)]
    pub category_list: Vec<String>,
    #[serde(default)]
    pub user_prompt: String,
    #[serde(default)]
    pub example_content: Vec<String>,
}

fn default_intent_default_class() -> String {
    "分类1".to_string()
}
fn default_true() -> bool {
    true
}
fn default_chat_history_max_turn() -> i32 {
    5
}

impl Default for IntentDetectionConfig {
    fn default() -> Self {
        Self {
            intent_detection_template: Vec::new(),
            default_class: default_intent_default_class(),
            enable_input: true,
            enable_history: false,
            chat_history_max_turn: 5,
            category_list: Vec::new(),
            user_prompt: String::new(),
            example_content: Vec::new(),
        }
    }
}

impl IntentDetectionConfig {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Legacy LLM-call configuration. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.config.LLMCallConfig`.
///
/// **No `PartialEq`:** `model`/`model_client` are `ModelRequestConfig` /
/// `ModelClientConfig`, which the foundation layer does not derive `PartialEq`
/// for (they carry flattened `extra_fields: Value` maps compared by identity
/// only in java). Skipped here rather than touching foundation derives.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LLMCallConfig {
    #[serde(default)]
    pub model: Option<ModelRequestConfig>,
    #[serde(default)]
    pub model_client: Option<ModelClientConfig>,
    #[serde(default)]
    pub system_prompt: Vec<HashMap<String, String>>,
    #[serde(default)]
    pub user_prompt: Vec<HashMap<String, String>>,
    #[serde(default)]
    pub freeze_system_prompt: bool,
    #[serde(default = "default_true")]
    pub freeze_user_prompt: bool,
}

impl Default for LLMCallConfig {
    fn default() -> Self {
        Self {
            model: None,
            model_client: None,
            system_prompt: Vec::new(),
            user_prompt: Vec::new(),
            freeze_system_prompt: false,
            freeze_user_prompt: true,
        }
    }
}

impl LLMCallConfig {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Legacy memory configuration. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.config.MemoryConfig`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MemoryConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub config: HashMap<String, serde_json::Value>,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            scope: String::new(),
            config: HashMap::new(),
        }
    }
}

impl MemoryConfig {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Legacy ReAct agent configuration. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.config.LegacyReActAgentConfig`
/// (extends `AgentConfig`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LegacyReActAgentConfig {
    #[serde(flatten)]
    pub base: AgentConfig,
    #[serde(default = "default_prompt_template_name")]
    pub prompt_template_name: String,
    #[serde(default)]
    pub prompt_template: Vec<HashMap<String, String>>,
    #[serde(default)]
    pub constrain: ConstrainConfig,
    #[serde(default)]
    pub plugins: Vec<PluginSchema>,
    #[serde(default)]
    pub memory_scope_id: String,
    /// Opaque placeholder (java `AgentMemoryConfig`); memory module not yet
    /// ported. See module docs.
    #[serde(default)]
    pub agent_memory_config: serde_json::Value,
}

fn default_prompt_template_name() -> String {
    "react_system_prompt".to_string()
}

impl Default for LegacyReActAgentConfig {
    fn default() -> Self {
        let mut base = AgentConfig::default();
        // java redeclares controllerType = REACT_CONTROLLER (shadows base).
        base.controller_type = ControllerType::ReactController;
        Self {
            base,
            prompt_template_name: default_prompt_template_name(),
            prompt_template: Vec::new(),
            constrain: ConstrainConfig::default(),
            plugins: Vec::new(),
            memory_scope_id: String::new(),
            agent_memory_config: serde_json::Value::Null,
        }
    }
}

impl LegacyReActAgentConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// Context-window limit derived from the constrain config (java
    /// `getContextWindowLimit()`). Falls back to 10 when constrain is absent
    /// (it never is - `constrain` defaults).
    pub fn get_context_window_limit(&self) -> u32 {
        self.constrain.reserved_max_chat_rounds
    }

    // ---- AgentConfig accessors (delegate to flattened base) ----

    pub fn id(&self) -> &str {
        &self.base.id
    }
    pub fn version(&self) -> &str {
        &self.base.version
    }
    pub fn description(&self) -> &str {
        &self.base.description
    }
    pub fn controller_type(&self) -> ControllerType {
        self.base.controller_type
    }
    pub fn model(&self) -> Option<&ModelConfig> {
        self.base.model.as_ref()
    }
    pub fn tools(&self) -> &Vec<String> {
        &self.base.tools
    }
    pub fn tools_mut(&mut self) -> &mut Vec<String> {
        &mut self.base.tools
    }
    pub fn workflows(&self) -> &Vec<serde_json::Value> {
        &self.base.workflows
    }
    pub fn workflows_mut(&mut self) -> &mut Vec<serde_json::Value> {
        &mut self.base.workflows
    }
}

/// Backward-compatible alias for [`LegacyReActAgentConfig`]. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.config.ReActAgentConfig` (extends
/// `LegacyReActAgentConfig`, `@Deprecated`).
///
/// **Divergence:** java's alias emits a deprecation warning in its constructor.
/// The rust type alias cannot run code on construction; the warning is dropped
/// (no live rust caller; the legacy package is a deprecated compat shim).
pub type ReActAgentConfig = LegacyReActAgentConfig;

/// Legacy workflow-agent configuration. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.config.WorkflowAgentConfig`
/// (extends `AgentConfig`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkflowAgentConfig {
    #[serde(flatten)]
    pub base: AgentConfig,
    #[serde(default)]
    pub start_workflow: WorkflowSchema,
    #[serde(default)]
    pub end_workflow: WorkflowSchema,
    #[serde(default)]
    pub global_variables: Vec<HashMap<String, serde_json::Value>>,
    #[serde(default)]
    pub global_params: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub constrain: ConstrainConfig,
    #[serde(default)]
    pub default_response: DefaultResponse,
}

impl Default for WorkflowAgentConfig {
    fn default() -> Self {
        let mut base = AgentConfig::default();
        // java redeclares controllerType = WORKFLOW_CONTROLLER (shadows base).
        base.controller_type = ControllerType::WorkflowController;
        Self {
            base,
            start_workflow: WorkflowSchema::default(),
            end_workflow: WorkflowSchema::default(),
            global_variables: Vec::new(),
            global_params: HashMap::new(),
            constrain: ConstrainConfig::default(),
            default_response: DefaultResponse::default(),
        }
    }
}

impl WorkflowAgentConfig {
    pub fn new() -> Self {
        Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constrain_config_defaults_match_java() {
        let c = ConstrainConfig::default();
        assert_eq!(
            c.reserved_max_chat_rounds,
            ConstrainConfig::DEFAULT_RESERVED_MAX_CHAT_ROUNDS
        );
        assert_eq!(c.max_iteration, ConstrainConfig::DEFAULT_MAX_ITERATION);
        assert_eq!(c.reserved_max_chat_rounds, 10);
        assert_eq!(c.max_iteration, 5);
    }

    #[test]
    fn constrain_config_builder_overrides() {
        let c = ConstrainConfig::new(Some(20), Some(3));
        assert_eq!(c.reserved_max_chat_rounds, 20);
        assert_eq!(c.max_iteration, 3);
    }

    #[test]
    #[should_panic(expected = "Input should be greater than 0")]
    fn constrain_config_builder_rejects_zero_reserved() {
        let _ = ConstrainConfig::new(Some(0), None);
    }

    #[test]
    #[should_panic(expected = "Input should be greater than 0")]
    fn constrain_config_builder_rejects_zero_max_iteration() {
        let _ = ConstrainConfig::new(None, Some(0));
    }

    #[test]
    #[should_panic(expected = "Input should be greater than 0")]
    fn constrain_config_setter_rejects_zero() {
        let mut c = ConstrainConfig::default();
        c.set_max_iteration(0);
    }

    #[test]
    fn constrain_config_serde_roundtrip_preserves_values() {
        let c = ConstrainConfig::new(Some(7), Some(2));
        let json = serde_json::to_string(&c).unwrap();
        let back: ConstrainConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn constrain_config_serde_omitted_fields_use_defaults() {
        // java @Builder.build() with no args -> defaults 10/5; serde "{}"
        // (Lombok @Data setter path, no validation) must agree on defaults.
        let c: ConstrainConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(c.reserved_max_chat_rounds, 10);
        assert_eq!(c.max_iteration, 5);
    }

    #[test]
    fn agent_config_default_controller_type_undefined() {
        let c = AgentConfig::default();
        assert_eq!(c.controller_type, ControllerType::Undefined);
        assert!(c.model.is_none());
        assert!(c.workflows.is_empty());
        assert!(c.tools.is_empty());
    }

    #[test]
    fn legacy_react_agent_config_default_controller_type_react() {
        let c = LegacyReActAgentConfig::default();
        // java redeclares controllerType = REACT_CONTROLLER (shadows base).
        assert_eq!(c.controller_type(), ControllerType::ReactController);
        assert_eq!(c.base.controller_type, ControllerType::ReactController);
        assert_eq!(c.prompt_template_name, "react_system_prompt");
    }

    #[test]
    fn legacy_react_agent_config_context_window_limit_defaults_to_10() {
        let c = LegacyReActAgentConfig::default();
        // java getContextWindowLimit() returns constrain.reservedMaxChatRounds
        // (default 10) when constrain is present.
        assert_eq!(c.get_context_window_limit(), 10);
    }

    #[test]
    fn legacy_react_agent_config_context_window_limit_follows_constrain() {
        let mut c = LegacyReActAgentConfig::default();
        c.constrain = ConstrainConfig::new(Some(42), None);
        assert_eq!(c.get_context_window_limit(), 42);
    }

    #[test]
    fn workflow_agent_config_default_controller_type_workflow() {
        let c = WorkflowAgentConfig::default();
        assert_eq!(c.base.controller_type, ControllerType::WorkflowController);
        assert_eq!(c.default_response.response_type, "text");
    }

    #[test]
    fn legacy_react_agent_config_serde_flatten_roundtrip_preserves_controller_type() {
        // flatten must serialize base fields (incl. controller_type) at the
        // top level and deserialize back with the ReactController override
        // intact - matching the java @SuperBuilder JSON shape.
        let c = LegacyReActAgentConfig::default();
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains("\"controller_type\":\"react\""), "{}", json);
        let back: LegacyReActAgentConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.controller_type(), ControllerType::ReactController);
        assert_eq!(back, c);
    }

    #[test]
    fn workflow_agent_config_serde_flatten_roundtrip_preserves_controller_type() {
        let c = WorkflowAgentConfig::default();
        let json = serde_json::to_string(&c).unwrap();
        assert!(
            json.contains("\"controller_type\":\"workflow\""),
            "{}",
            json
        );
        let back: WorkflowAgentConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn default_response_serde_uses_type_key() {
        let json = r#"{"type":"text","text":"hi"}"#;
        let dr: DefaultResponse = serde_json::from_str(json).unwrap();
        assert_eq!(dr.response_type, "text");
        assert_eq!(dr.text.as_deref(), Some("hi"));
    }

    #[test]
    fn intent_detection_config_defaults_match_java() {
        let c = IntentDetectionConfig::default();
        assert_eq!(c.default_class, "分类1");
        assert!(c.enable_input);
        assert!(!c.enable_history);
        assert_eq!(c.chat_history_max_turn, 5);
    }

    #[test]
    fn memory_config_defaults_match_java() {
        let c = MemoryConfig::default();
        assert!(c.enabled);
        assert!(c.scope.is_empty());
        assert!(c.config.is_empty());
    }

    #[test]
    fn react_agent_config_is_type_alias_for_legacy() {
        // ReActAgentConfig is a deprecated alias for LegacyReActAgentConfig.
        let c: ReActAgentConfig = ReActAgentConfig::default();
        assert_eq!(c.controller_type(), ControllerType::ReactController);
    }
}
