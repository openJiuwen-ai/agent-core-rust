//! Legacy ReAct agent wrapper. Mirrors Java
//! `com.openjiuwen.core.singleagent.legacy.LegacyReActAgent`.
//!
//! Composes [`LegacyBaseAgent`] (shared state) and the modern
//! [`ModernReActAgent`] delegate. The ctor converts the legacy config to a
//! modern [`ReActAgentConfig`] ([`LegacyReActAgent::to_modern_config`]) and
//! configures the delegate.
//!
//! **Divergences:**
//! - **`invoke` session bypassed:** java `invoke(inputs, session)` creates an
//!   `AgentSessionApi` and passes it to `delegate.invoke`. Rust's modern
//!   `ReActAgent::invoke` takes `Option<Session>` (a struct), and
//!   `AgentSessionApi` does not convert to `Session` - so the legacy session is
//!   accepted but not forwarded; `None` is passed and the modern invoke creates
//!   its own `Session` from `conversation_id`.
//! - **`stream` stub:** the modern `ReActAgent::stream` consumes `Box<Self>`,
//!   incompatible with the non-consuming legacy stream API. [`Self::stream`]
//!   returns an empty stream + log-warn.
//! - **`call_model` stub:** depends on `MessageUtils` (`addUserMessage`/
//!   `getChatHistory`/`addAiMessage`) and `Runner.resourceMgr().getToolInfos`,
//!   neither sunk to rust. [`Self::call_model`] returns an error + log-warn.
//! - **`HashUtil.generateKey` not sunk:** the model-client `client_id` uses a
//!   deterministic `api_key|api_base|provider` concat placeholder (same
//!   reuse semantics) in [`Self::to_modern_config`] / [`Self::get_llm`].

use std::collections::HashMap;
use std::sync::Arc;

use futures::Stream;
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::context_engine::context_engine_config::ContextEngineConfig;
use crate::foundation::llm::message::AssistantMessage;
use crate::foundation::llm::model::Model;
use crate::foundation::llm::model_request_config::{ModelClientConfig, ModelRequestConfig};
use crate::foundation::tool::tool_card::Tool;
use crate::session::agent_session::AgentSessionApi;
use crate::session::stream::OutputSchema;
use crate::single_agent::agent_card::AgentCard;
use crate::single_agent::base::BaseAgent;
use crate::single_agent::legacy::base_agent::{LegacyBaseAgent, WorkflowItem};
use crate::single_agent::legacy::config::LegacyReActAgentConfig;
use crate::single_agent::react_agent::ReActAgent as ModernReActAgent;
use crate::single_agent::react_agent_config::ReActAgentConfig;

/// Build a [`LegacyReActAgentConfig`] (java static
/// `LegacyReActAgent.createReActAgentConfig`).
///
/// Mirrors the java builder: sets `id`/`version`/`description`/`model`/
/// `prompt_template` on a default config. The defaults supply
/// `controller_type = ReactController`, `prompt_template_name =
/// "react_system_prompt"`, and the default `ConstrainConfig` (matching the
/// java `@SuperBuilder` baseline).
pub fn create_react_agent_config(
    agent_id: &str,
    agent_version: &str,
    description: &str,
    model: crate::foundation::llm::model_config::ModelConfig,
    prompt_template: Option<Vec<HashMap<String, String>>>,
) -> LegacyReActAgentConfig {
    let mut cfg = LegacyReActAgentConfig::default();
    cfg.base.id = agent_id.to_string();
    cfg.base.version = agent_version.to_string();
    cfg.base.description = description.to_string();
    cfg.base.model = Some(model);
    // java: promptTemplate != null ? promptTemplate : List.of()
    cfg.prompt_template = prompt_template.unwrap_or_default();
    cfg
}

/// Legacy ReAct agent wrapper (deprecated).
///
/// Mirrors Java `com.openjiuwen.core.singleagent.legacy.LegacyReActAgent`
/// (extends `BaseAgent`). Wraps the modern [`ModernReActAgent`] delegate.
pub struct LegacyReActAgent {
    /// Shared legacy base state (config, tools, workflows, context engine).
    pub base: LegacyBaseAgent<LegacyReActAgentConfig>,
    delegate: ModernReActAgent,
    llm: Option<Model>,
}

impl LegacyReActAgent {
    /// Full constructor (java `LegacyReActAgent(agentConfig, workflows, tools)`).
    ///
    /// Builds the modern delegate from the config's id/description, configures
    /// it with the converted modern config, then registers tools/workflows on
    /// both the base and the delegate's ability manager.
    pub async fn new(
        agent_config: LegacyReActAgentConfig,
        workflows: Vec<Value>,
        tools: Vec<Arc<dyn Tool>>,
    ) -> Result<Self, BaseError> {
        let mut base = LegacyBaseAgent::new(agent_config);
        let id = base.agent_config.base.id.clone();
        let description = base.agent_config.base.description.clone();
        let card = AgentCard::new(&id, &id, &description);
        let modern_config = Self::to_modern_config(&base.agent_config);
        let mut delegate = ModernReActAgent::new(card);
        delegate.configure(modern_config);
        let mut agent = Self {
            base,
            delegate,
            llm: None,
        };
        if !tools.is_empty() {
            agent.add_tools(tools).await;
        }
        if !workflows.is_empty() {
            agent.add_workflows(workflows);
        }
        Ok(agent)
    }

    /// Shorthand constructor (java `LegacyReActAgent(agentConfig)`).
    pub async fn with_config(agent_config: LegacyReActAgentConfig) -> Result<Self, BaseError> {
        Self::new(agent_config, Vec::new(), Vec::new()).await
    }

    /// Convert a legacy config to a modern [`ReActAgentConfig`] (java private
    /// static `toModernConfig`). Maps constrain -> `max_iterations` +
    /// `context_engine_config`, prompt template, memory scope, and model
    /// provider/client/request config.
    pub fn to_modern_config(legacy: &LegacyReActAgentConfig) -> ReActAgentConfig {
        let max_iter = legacy.constrain.max_iteration;
        let reserved_rounds = legacy.constrain.reserved_max_chat_rounds;
        let context_engine_config = ContextEngineConfig {
            default_window_round_num: Some(reserved_rounds),
            max_context_message_num: reserved_rounds * 2,
            ..ContextEngineConfig::new()
        };
        // java: promptTemplate (List<Map<String,String>>) -> rust Vec<Value>.
        let prompt_template = legacy
            .prompt_template
            .iter()
            .map(|m| serde_json::to_value(m).unwrap_or(Value::Null))
            .collect();
        let mut config = ReActAgentConfig {
            mem_scope_id: legacy.memory_scope_id.clone(),
            prompt_template_name: legacy.prompt_template_name.clone(),
            prompt_template,
            max_iterations: max_iter,
            context_engine_config,
            ..ReActAgentConfig::new()
        };
        if let Some(model) = &legacy.base.model {
            let info = &model.model_info;
            let api_key = info.api_key.clone();
            let api_base = info.api_base.clone().unwrap_or_default();
            let provider = model.model_provider.clone();
            config.model_provider = provider.clone();
            config.model_name = info.model_name.clone();
            config.api_key = api_key.clone();
            config.api_base = api_base.clone();
            // ModelClientConfig with a deterministic client_id (java uses
            // HashUtil.generateKey - not sunk; concat placeholder preserves
            // same-inputs-same-id reuse semantics).
            let mut mcc = ModelClientConfig::new(&provider, &api_key, &api_base);
            mcc.client_id = format!("{}|{}|{}", api_key, api_base, provider);
            mcc.verify_ssl = false;
            config.model_client_config = Some(mcc);
            let mut mrc = ModelRequestConfig::new(&info.model_name);
            mrc.temperature = info.temperature;
            mrc.top_p = info.top_p;
            mrc.extra_fields = if info.extra_fields.is_null() {
                None
            } else {
                Some(info.extra_fields.clone())
            };
            config.model_config_obj = Some(mrc);
        }
        config
    }

    /// Lazily build/return the LLM `Model` from the config (java `getLlm`).
    /// Errors when no model is configured (java throws `IllegalStateException`).
    pub fn get_llm(&mut self) -> Result<&Model, BaseError> {
        if self.llm.is_none() {
            let legacy = &self.base.agent_config;
            let model_config = legacy.base.model.as_ref().ok_or_else(|| {
                build_error(
                    StatusCode::ConfigError,
                    "model is required for LegacyReActAgent",
                )
            })?;
            let info = &model_config.model_info;
            let api_key = info.api_key.clone();
            let api_base = info.api_base.clone().unwrap_or_default();
            let provider = model_config.model_provider.clone();
            let mut mcc = ModelClientConfig::new(&provider, &api_key, &api_base);
            mcc.client_id = format!("{}|{}|{}", api_key, api_base, provider);
            mcc.verify_ssl = false;
            let mut mrc = ModelRequestConfig::new(&info.model_name);
            mrc.temperature = info.temperature;
            mrc.top_p = info.top_p;
            mrc.extra_fields = if info.extra_fields.is_null() {
                None
            } else {
                Some(info.extra_fields.clone())
            };
            self.llm = Some(Model::new(mcc, Some(mrc))?);
        }
        Ok(self.llm.as_ref().unwrap())
    }

    /// Peek at the LLM model without lazy-building (java field access).
    pub fn peek_llm(&self) -> Option<&Model> {
        self.llm.as_ref()
    }

    /// Override `addTools` (java): registers tools on the base (resource mgr +
    /// config + local list) AND on the delegate's ability manager.
    pub async fn add_tools(&mut self, new_tools: Vec<Arc<dyn Tool>>) {
        // super.addTools (base: ResourceMgr registration + config.tools + base.tools).
        self.base.add_tools(new_tools.clone()).await;
        // delegate.getAbilityManager().add(tool.getCard()).
        for tool in new_tools {
            self.delegate.ability_manager_mut().add(tool.card().clone());
        }
    }

    /// Override `addWorkflows` (java): base registration (stubbed - workflow
    /// runtime stays java) + delegate ability manager.
    pub fn add_workflows(&mut self, new_workflows: Vec<Value>) {
        self.base.add_workflows(new_workflows.clone());
        for workflow in new_workflows {
            self.delegate.ability_manager_mut().add_workflow(workflow);
        }
    }

    /// Override `addWorkflowItems` (java): base registration (stubbed) + delegate
    /// ability manager (factory card / workflow value).
    pub fn add_workflow_items(&mut self, items: Vec<WorkflowItem>) {
        self.base.add_workflow_items(items.clone());
        for item in items {
            let card = match &item {
                WorkflowItem::Factory(f) => f.card().clone(),
                WorkflowItem::Workflow(v) => v.clone(),
                WorkflowItem::Supplier(_) => Value::Null,
            };
            self.delegate.ability_manager_mut().add_workflow(card);
        }
    }

    /// Batch invoke (java `invoke`). Delegates to the modern ReActAgent with
    /// `None` session (the legacy `AgentSessionApi` is not forwarded - see
    /// module docs).
    pub async fn invoke(
        &mut self,
        inputs: Value,
        _session: Option<Arc<AgentSessionApi>>,
    ) -> Result<Value, BaseError> {
        self.delegate.invoke(inputs, None).await
    }

    /// Streaming invoke (java `stream`).
    ///
    /// **Stub (empty stream):** the modern `ReActAgent::stream` consumes
    /// `Box<Self>`, incompatible with the non-consuming legacy API. Returns an
    /// empty stream + log-warn.
    pub fn stream(
        &mut self,
        _inputs: Value,
        _session: Option<Arc<AgentSessionApi>>,
    ) -> std::pin::Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
        log::warn!(
            "LegacyReActAgent.stream is a stub (empty stream): modern \
             ReActAgent::stream consumes Box<Self>, incompatible with the \
             non-consuming legacy stream API."
        );
        Box::pin(futures::stream::empty())
    }

    /// Call the LLM for a single reasoning step (java `callModel`).
    ///
    /// **Stub:** depends on `MessageUtils` (`addUserMessage`/`getChatHistory`/
    /// `addAiMessage`) and `Runner.resourceMgr().getToolInfos`, neither sunk to
    /// rust. Returns an error + log-warn.
    pub async fn call_model(
        &mut self,
        _user_input: &str,
        _session: Option<Arc<AgentSessionApi>>,
        _is_first_call: bool,
    ) -> Result<AssistantMessage, BaseError> {
        log::warn!(
            "LegacyReActAgent.call_model is a stub: MessageUtils \
             (addUserMessage/getChatHistory/addAiMessage) and \
             Runner.resourceMgr().getToolInfos are not sunk to rust."
        );
        Err(build_error(
            StatusCode::AgentToolExecutionError,
            "LegacyReActAgent.call_model is not implemented (MessageUtils + getToolInfos not sunk)",
        ))
    }

    /// The modern delegate (java field access for `delegate`).
    pub fn delegate(&self) -> &ModernReActAgent {
        &self.delegate
    }

    /// Static factory (java `LegacyReActAgent.createReActAgentConfig`).
    /// Delegates to [`create_react_agent_config`].
    pub fn create_react_agent_config(
        agent_id: &str,
        agent_version: &str,
        description: &str,
        model: crate::foundation::llm::model_config::ModelConfig,
        prompt_template: Option<Vec<HashMap<String, String>>>,
    ) -> LegacyReActAgentConfig {
        create_react_agent_config(agent_id, agent_version, description, model, prompt_template)
    }
}

/// Backward-compatible alias for [`LegacyReActAgent`]. Mirrors Java
/// `com.openjiuwen.core.singleagent.legacy.ReActAgent` (extends
/// `LegacyReActAgent`, `@Deprecated`).
///
/// **Divergence:** java's alias is a subclass whose constructors delegate to
/// `super`. Rust uses a type alias (the legacy package is a deprecated
/// java-only-consumer shim; the subclass carries no extra behavior).
pub type ReActAgent = LegacyReActAgent;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::constants::ControllerType;
    use crate::single_agent::ability::AbilityManager;

    #[test]
    fn create_react_agent_config_sets_fields_and_defaults() {
        let model = crate::foundation::llm::model_config::ModelConfig::new("OpenAI");
        let mut entry = HashMap::new();
        entry.insert("role".to_string(), "system".to_string());
        let cfg =
            create_react_agent_config("agent-1", "0.1", "demo agent", model, Some(vec![entry]));
        assert_eq!(cfg.base.id, "agent-1");
        assert_eq!(cfg.base.version, "0.1");
        assert_eq!(cfg.base.description, "demo agent");
        assert!(cfg.base.model.is_some());
        assert_eq!(cfg.prompt_template.len(), 1);
        assert_eq!(cfg.base.controller_type, ControllerType::ReactController);
        assert_eq!(cfg.prompt_template_name, "react_system_prompt");
        assert_eq!(cfg.get_context_window_limit(), 10);
    }

    #[test]
    fn create_react_agent_config_null_prompt_template_defaults_empty() {
        let cfg = create_react_agent_config(
            "a",
            "v",
            "d",
            crate::foundation::llm::model_config::ModelConfig::new("DashScope"),
            None,
        );
        assert!(cfg.prompt_template.is_empty());
    }

    #[test]
    fn to_modern_config_maps_constrain_and_prompt_template() {
        let mut legacy = LegacyReActAgentConfig::default();
        legacy.constrain =
            crate::single_agent::legacy::config::ConstrainConfig::new(Some(7), Some(3));
        let mut entry = HashMap::new();
        entry.insert("role".to_string(), "system".to_string());
        legacy.prompt_template = vec![entry];
        let modern = LegacyReActAgent::to_modern_config(&legacy);
        assert_eq!(modern.max_iterations, 3);
        assert_eq!(
            modern.context_engine_config.default_window_round_num,
            Some(7)
        );
        assert_eq!(modern.context_engine_config.max_context_message_num, 14);
        assert_eq!(modern.prompt_template.len(), 1);
        assert!(modern.prompt_template[0].is_object());
    }

    #[test]
    fn to_modern_config_maps_model_fields() {
        use crate::foundation::llm::base_model_info::BaseModelInfo;
        let mut legacy = LegacyReActAgentConfig::default();
        let info = BaseModelInfo {
            api_key: "sk-1".to_string(),
            api_base: Some("https://api.x".to_string()),
            model_name: "gpt-4".to_string(),
            temperature: 0.5,
            top_p: 0.2,
            ..BaseModelInfo::default()
        };
        legacy.base.model =
            Some(crate::foundation::llm::model_config::ModelConfig::with_info("OpenAI", info));
        let modern = LegacyReActAgent::to_modern_config(&legacy);
        assert_eq!(modern.model_provider, "OpenAI");
        assert_eq!(modern.model_name, "gpt-4");
        assert_eq!(modern.api_key, "sk-1");
        assert_eq!(modern.api_base, "https://api.x");
        let mcc = modern.model_client_config.expect("model_client_config set");
        assert_eq!(mcc.client_provider, "OpenAI");
        // Deterministic client_id placeholder (HashUtil.generateKey not sunk).
        assert_eq!(mcc.client_id, "sk-1|https://api.x|OpenAI");
        assert!(!mcc.verify_ssl);
        let mrc = modern.model_config_obj.expect("model_config_obj set");
        assert_eq!(mrc.model_name, "gpt-4");
        assert_eq!(mrc.temperature, 0.5);
        assert_eq!(mrc.top_p, 0.2);
    }

    #[tokio::test]
    async fn new_without_model_configures_delegate() {
        // No model configured -> to_modern_config skips model fields (no panic).
        let cfg = LegacyReActAgentConfig::default();
        let agent = LegacyReActAgent::with_config(cfg).await.unwrap();
        assert!(agent.peek_llm().is_none());
    }

    #[tokio::test]
    async fn get_llm_errors_without_model() {
        let cfg = LegacyReActAgentConfig::default();
        let mut agent = LegacyReActAgent::with_config(cfg).await.unwrap();
        // `.err().unwrap()` (not `unwrap_err()`): `Model` doesn't derive `Debug`.
        let err = agent.get_llm().err().unwrap();
        assert_eq!(err.status(), StatusCode::ConfigError);
    }

    #[tokio::test]
    async fn call_model_returns_stub_error() {
        let cfg = LegacyReActAgentConfig::default();
        let mut agent = LegacyReActAgent::with_config(cfg).await.unwrap();
        // `.err().unwrap()` (not `unwrap_err()`): `AssistantMessage` doesn't
        // derive `Debug`.
        let err = agent.call_model("hi", None, true).await.err().unwrap();
        assert_eq!(err.status(), StatusCode::AgentToolExecutionError);
    }

    #[tokio::test]
    async fn stream_returns_empty_stub() {
        use futures::StreamExt;
        let cfg = LegacyReActAgentConfig::default();
        let mut agent = LegacyReActAgent::with_config(cfg).await.unwrap();
        let mut s = agent.stream(serde_json::json!({}), None);
        assert!(s.next().await.is_none());
    }

    #[tokio::test]
    async fn add_tools_registers_on_delegate_ability_manager() {
        use crate::foundation::tool::tool_card::ToolCard;
        use async_trait::async_trait;

        struct MockTool {
            card: ToolCard,
        }
        #[async_trait]
        impl Tool for MockTool {
            fn card(&self) -> &ToolCard {
                &self.card
            }
            async fn invoke(
                &self,
                _inputs: serde_json::Value,
            ) -> Result<serde_json::Value, BaseError> {
                Ok(serde_json::json!({}))
            }
        }

        let cfg = LegacyReActAgentConfig::default();
        let mut agent = LegacyReActAgent::with_config(cfg).await.unwrap();
        let tool: Arc<dyn Tool> = Arc::new(MockTool {
            card: ToolCard::new("t-1", "legacy-react-mock-tool", "mock"),
        });
        agent.add_tools(vec![tool]).await;
        // Delegate ability manager now has the tool card.
        let tool_infos = agent.delegate().ability_manager().list_tool_info();
        assert!(tool_infos
            .iter()
            .any(|t| t.name == "legacy-react-mock-tool"));
        // Base also recorded the name in config.tools.
        assert!(agent
            .base
            .get_agent_config()
            .base
            .tools
            .contains(&"legacy-react-mock-tool".to_string()));
    }

    #[test]
    fn react_agent_alias_is_legacy_react_agent() {
        // ReActAgent is a deprecated alias for LegacyReActAgent.
        fn _accept(_a: &ReActAgent) {}
    }
}
