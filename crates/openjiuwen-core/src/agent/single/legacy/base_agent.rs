//! Legacy single-agent base. Mirrors Java
//! `com.openjiuwen.core.singleagent.legacy.BaseAgent`.
//!
//! **Design - composition over inheritance:** java `BaseAgent` is an abstract
//! class holding shared state (`agentConfig`, `tools`, `workflows`,
//! `contextEngine`) + shared methods, with abstract `invoke`/`stream`. Rust
//! has no field inheritance, so this is ported as a generic concrete struct
//! [`LegacyBaseAgent<C>`] that subclasses ([`crate::agent::single::legacy::legacy_react_agent`],
//! controller agent) compose by value. The abstract `invoke`/`stream` live on
//! each subclass (no polymorphic rust consumer; the legacy package is a
//! deprecated java-only-consumer shim).
//!
//! **Design - typed accessors replace reflection:** java's `addPrompt`/
//! `addPlugins`/`createContextEngine` use reflection to read subclass-only
//! fields (`getPromptTemplate`, `getPlugins`, `getConstrain`) off the base
//! `AgentConfig` type, logging "has no X field" when absent. Rust replaces
//! this with the [`LegacyConfig`] trait: implementors that carry the field
//! return `Some` from `prompt_template_mut`/`plugins_mut` (functional append),
//! the base [`AgentConfig`] returns `None` (matching java's log-warn no-op
//! path). No reflection, same observable behavior.
//!
//! **Divergence - workflow ops stubbed:** java `addWorkflows`/`addWorkflowItems`/
//! `removeWorkflows` register workflows with `Runner.resourceMgr()`. The
//! `Workflow` runtime and `WorkflowCard` stay java (sysop/workflow thin shell
//! per the sink scope) and rust `ResourceMgr` exposes no `add_workflow`/
//! `remove_workflow`, so these are no-op stubs that log a warning. Tool
//! management is real ([`LegacyBaseAgent::add_tools`]).

use std::any::type_name;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::context_engine::context_engine_config::ContextEngineConfig;
use crate::context_engine::engine::ContextEngine;
use crate::foundation::tool::tool_card::Tool;
use crate::runner::runner::Runner;
use crate::agent::single::legacy::config::{AgentConfig, LegacyReActAgentConfig};
use crate::agent::single::legacy::schema::PluginSchema;
use crate::agent::single::legacy::workflow_factory::WorkflowFactory;

/// Config accessor trait for legacy agents.
///
/// Exposes the base [`AgentConfig`] fields plus optional subclass fields that
/// java reads reflectively. Replaces java's reflection with typed optional
/// accessors - `Some` for configs that carry the field, `None` (default) for
/// the base `AgentConfig`, matching java's "has no X field" log-warn path.
pub trait LegacyConfig: Send + Sync {
    fn id(&self) -> &str;
    fn tools(&self) -> &Vec<String>;
    fn tools_mut(&mut self) -> &mut Vec<String>;
    fn workflows(&self) -> &Vec<serde_json::Value>;
    fn workflows_mut(&mut self) -> &mut Vec<serde_json::Value>;
    /// Base [`AgentConfig`] view (for the [`Config`] wrapper / java
    /// `config().getAgentConfig()`).
    fn as_base(&self) -> &AgentConfig;
    /// Subclass `prompt_template` field (None on base `AgentConfig`).
    fn prompt_template_mut(&mut self) -> Option<&mut Vec<HashMap<String, String>>> {
        None
    }
    /// Subclass `plugins` field (None on base `AgentConfig`).
    fn plugins_mut(&mut self) -> Option<&mut Vec<PluginSchema>> {
        None
    }
    /// Constrain-derived reserved max chat rounds (java
    /// `getConstrain().getReservedMaxChatRounds()`; 10 default on base).
    fn reserved_max_chat_rounds(&self) -> u32 {
        10
    }
}

impl LegacyConfig for AgentConfig {
    fn id(&self) -> &str {
        &self.id
    }
    fn tools(&self) -> &Vec<String> {
        &self.tools
    }
    fn tools_mut(&mut self) -> &mut Vec<String> {
        &mut self.tools
    }
    fn workflows(&self) -> &Vec<serde_json::Value> {
        &self.workflows
    }
    fn workflows_mut(&mut self) -> &mut Vec<serde_json::Value> {
        &mut self.workflows
    }
    fn as_base(&self) -> &AgentConfig {
        self
    }
}

impl LegacyConfig for LegacyReActAgentConfig {
    fn id(&self) -> &str {
        &self.base.id
    }
    fn tools(&self) -> &Vec<String> {
        &self.base.tools
    }
    fn tools_mut(&mut self) -> &mut Vec<String> {
        &mut self.base.tools
    }
    fn workflows(&self) -> &Vec<serde_json::Value> {
        &self.base.workflows
    }
    fn workflows_mut(&mut self) -> &mut Vec<serde_json::Value> {
        &mut self.base.workflows
    }
    fn as_base(&self) -> &AgentConfig {
        &self.base
    }
    fn prompt_template_mut(&mut self) -> Option<&mut Vec<HashMap<String, String>>> {
        Some(&mut self.prompt_template)
    }
    fn plugins_mut(&mut self) -> Option<&mut Vec<PluginSchema>> {
        Some(&mut self.plugins)
    }
    fn reserved_max_chat_rounds(&self) -> u32 {
        self.constrain.reserved_max_chat_rounds
    }
}

/// Heterogeneous workflow-item carrier (java `addWorkflowItems(List<?>)`).
/// The `Workflow` runtime stays java, so items are opaque placeholders.
#[derive(Clone)]
pub enum WorkflowItem {
    /// `WorkflowFactory` provider (java `Supplier<Workflow>` with a `card()`).
    Factory(WorkflowFactory),
    /// Bare workflow instance (opaque `Value` placeholder for java `Workflow`).
    Workflow(serde_json::Value),
    /// Generic supplier of workflow instances.
    Supplier(Arc<dyn Fn() -> serde_json::Value + Send + Sync>),
}

/// Lightweight config wrapper (java `BaseAgent.Config` static class). Mirrors
/// Python's `agent.config().get_agent_config()` call chain - a borrowed view
/// of the base [`AgentConfig`].
pub struct Config<'a> {
    agent_config: &'a AgentConfig,
}

impl<'a> Config<'a> {
    pub fn new(agent_config: &'a AgentConfig) -> Self {
        Self { agent_config }
    }

    /// Backward-compatible accessor (java `getAgentConfig`).
    pub fn get_agent_config(&self) -> &AgentConfig {
        self.agent_config
    }
}

/// Legacy single-agent base (generic over the config type).
///
/// Mirrors Java `com.openjiuwen.core.singleagent.legacy.BaseAgent`. Holds the
/// shared agent state (config, tools, workflows, context engine) and provides
/// the shared management methods. Subclasses compose this by value.
pub struct LegacyBaseAgent<C: LegacyConfig> {
    pub agent_config: C,
    pub tools: Vec<Arc<dyn Tool>>,
    /// Workflow instances (opaque `Value` placeholders - the `Workflow`
    /// runtime stays java).
    pub workflows: Vec<serde_json::Value>,
    /// Shared context engine. Held behind `Arc<Mutex<..>>` so a
    /// [`crate::controller::legacy::BaseController`] (legacy controller agent)
    /// can share the same engine via
    /// [`BaseController::setup_from_agent`] - mirrors java's shared
    /// `contextEngine` reference (rust `ContextEngine` is not `Clone`).
    pub context_engine: Arc<Mutex<ContextEngine>>,
}

impl<C: LegacyConfig> LegacyBaseAgent<C> {
    /// Construct the base (java `BaseAgent(agentConfig)`). Creates the context
    /// engine from the config's constrain-derived reserved max chat rounds.
    pub fn new(agent_config: C) -> Self {
        let context_engine = Self::create_context_engine(&agent_config);
        Self {
            agent_config,
            tools: Vec::new(),
            workflows: Vec::new(),
            context_engine,
        }
    }

    /// Create the default shared [`ContextEngine`] from config (java
    /// `createContextEngine`). `max_context_message_num = reserved_max_chat_rounds * 2`.
    fn create_context_engine(config: &C) -> Arc<Mutex<ContextEngine>> {
        let max_rounds = config.reserved_max_chat_rounds();
        Arc::new(Mutex::new(ContextEngine::new(ContextEngineConfig {
            max_context_message_num: max_rounds * 2,
            ..ContextEngineConfig::new()
        })))
    }

    /// The agent config (java `getAgentConfig`).
    pub fn get_agent_config(&self) -> &C {
        &self.agent_config
    }

    /// Config wrapper (java `config()` -> Python-compat `Config`).
    pub fn config(&self) -> Config<'_> {
        Config::new(self.agent_config.as_base())
    }

    /// The shared context engine (java `getContextEngine`). Returns a cloned
    /// `Arc` handle; callers `lock().await` to use.
    pub fn get_context_engine(&self) -> Arc<Mutex<ContextEngine>> {
        self.context_engine.clone()
    }

    /// Add tools (java `addTools`). Appends to the local tool list, registers
    /// each with the global resource manager (tagged with the agent id, mirroring
    /// java `Runner.resourceMgr().addTool(tool, agentId)`), and records the tool
    /// name in `config.tools` (deduplicated).
    ///
    /// **Divergence - async:** java `addTools` is synchronous; rust
    /// `Runner::resource_mgr()` is a `tokio::sync::RwLock`, so acquiring the
    /// write guard is `async`. The `LegacyReActAgent` constructor is already
    /// `async` (it awaits `ReActAgent::configure`), so this propagates cleanly.
    pub async fn add_tools(&mut self, new_tools: Vec<Arc<dyn Tool>>) {
        if new_tools.is_empty() {
            return;
        }
        let agent_id = self.agent_config.id().to_string();
        // Bind the Arc so it outlives the write guard (the guard borrows the
        // lock inside the Arc; a temporary Arc would be dropped too early).
        let resource_mgr = Runner::resource_mgr();
        // Acquire the write guard once; `add_tool_with_tag` is synchronous, so
        // the guard is not held across an `.await` (no re-entrancy / deadlock).
        let mut mgr = resource_mgr.write().await;
        for tool in new_tools {
            let name = tool.card().name().to_string();
            // Register with the global resource manager (java
            // Runner.resourceMgr().addTool(tool, agentConfig.getId())).
            mgr.add_tool_with_tag(tool.clone(), &agent_id);
            // Track the name in config.tools (java: !getTools().contains(name)).
            if !self.agent_config.tools().contains(&name) {
                self.agent_config.tools_mut().push(name);
            }
            self.tools.push(tool);
        }
    }

    /// Add prompt-template entries (java `addPrompt`). Appends to the config's
    /// `prompt_template` when present (subclass config); no-op + log-warn on
    /// the base `AgentConfig` (matching java's "has no promptTemplate field").
    pub fn add_prompt(&mut self, prompt_template: Vec<HashMap<String, String>>) {
        if prompt_template.is_empty() {
            return;
        }
        match self.agent_config.prompt_template_mut() {
            Some(existing) => existing.extend(prompt_template),
            None => log::warn!(
                "{} has no promptTemplate field, addPrompt operation ignored",
                type_name::<C>()
            ),
        }
    }

    /// Add plugin schemas (java `addPlugins`). Deduplicates by plugin name and
    /// appends to the config's `plugins` when present; no-op + log-warn on the
    /// base `AgentConfig`.
    pub fn add_plugins(&mut self, plugins: Vec<PluginSchema>) {
        if plugins.is_empty() {
            return;
        }
        match self.agent_config.plugins_mut() {
            Some(existing) => {
                let mut names: HashSet<String> = existing.iter().map(|p| p.name.clone()).collect();
                for plugin in plugins {
                    if !names.contains(&plugin.name) {
                        names.insert(plugin.name.clone());
                        existing.push(plugin);
                    }
                }
            }
            None => log::warn!(
                "{} has no plugins field, addPlugins operation ignored",
                type_name::<C>()
            ),
        }
    }

    /// Add workflows (java `addWorkflows`).
    ///
    /// **Stub:** the `Workflow` runtime + `ResourceMgr.addWorkflow` stay java;
    /// workflows are not registered in rust.
    pub fn add_workflows(&mut self, _new_workflows: Vec<serde_json::Value>) {
        log::warn!(
            "LegacyBaseAgent.add_workflows is a stub: the Workflow runtime and \
             ResourceMgr.addWorkflow stay java (sysop/workflow thin shell); \
             workflows are not registered."
        );
    }

    /// Add heterogeneous workflow items (java `addWorkflowItems`).
    ///
    /// **Stub:** see [`Self::add_workflows`].
    pub fn add_workflow_items(&mut self, _items: Vec<WorkflowItem>) {
        log::warn!(
            "LegacyBaseAgent.add_workflow_items is a stub: the Workflow runtime \
             stays java; workflow items are not registered."
        );
    }

    /// Remove workflows by `[id, version]` pairs (java `removeWorkflows`).
    ///
    /// **Stub:** rust `ResourceMgr` exposes no `removeWorkflow`; no-op + log-warn.
    pub fn remove_workflows(&mut self, _workflow_keys: Vec<(String, String)>) {
        log::warn!(
            "LegacyBaseAgent.remove_workflows is a stub: ResourceMgr.removeWorkflow \
             is not surfaced in rust core; workflows are not removed."
        );
    }

    /// Bind workflows - alias for [`Self::add_workflows`] (java `bindWorkflows`).
    pub fn bind_workflows(&mut self, new_workflows: Vec<serde_json::Value>) {
        self.add_workflows(new_workflows);
    }

    /// Bind heterogeneous workflow items - alias for
    /// [`Self::add_workflow_items`] (java `bindWorkflowItems`).
    pub fn bind_workflow_items(&mut self, items: Vec<WorkflowItem>) {
        self.add_workflow_items(items);
    }

    /// Release session resources (java `clearSession` -> `Runner.release`).
    ///
    /// **Stub:** rust `Runner` exposes no `release` (session-resource release
    /// is handled via `AgentSessionApi` / `SessionStreamRefRegistry`); no-op +
    /// log-warn.
    pub fn clear_session(&self, _session_id: &str) {
        log::warn!(
            "LegacyBaseAgent.clear_session is a stub: Runner.release() is not \
             surfaced in rust core; use AgentSessionApi release paths directly."
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::constants::ControllerType;
    use crate::common::exception::BaseError;
    use crate::foundation::tool::tool_card::ToolCard;
    use async_trait::async_trait;

    /// Minimal `Tool` impl for tests.
    struct MockTool {
        card: ToolCard,
    }

    impl MockTool {
        fn new(id: &str, name: &str) -> Self {
            Self {
                card: ToolCard::new(id, name, "mock tool"),
            }
        }
    }

    #[async_trait]
    impl Tool for MockTool {
        fn card(&self) -> &ToolCard {
            &self.card
        }
        async fn invoke(&self, _inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
            Ok(serde_json::json!({}))
        }
    }

    #[test]
    fn base_agent_with_react_config_builds_context_engine() {
        let cfg = LegacyReActAgentConfig::default();
        let agent: LegacyBaseAgent<LegacyReActAgentConfig> = LegacyBaseAgent::new(cfg);
        // reserved_max_chat_rounds defaults to 10 -> max_context_message_num 20.
        // ContextEngine.config is private; assert construction succeeded +
        // get_agent_config returns the typed config.
        assert_eq!(
            agent.get_agent_config().base.controller_type,
            ControllerType::ReactController
        );
        assert_eq!(agent.get_agent_config().reserved_max_chat_rounds(), 10);
        assert!(agent.tools.is_empty());
        assert!(agent.workflows.is_empty());
    }

    #[test]
    fn base_agent_with_base_config_defaults_rounds_to_10() {
        let cfg = AgentConfig::default();
        let agent: LegacyBaseAgent<AgentConfig> = LegacyBaseAgent::new(cfg);
        // Base AgentConfig has no constrain -> reserved_max_chat_rounds() = 10.
        assert_eq!(agent.get_agent_config().reserved_max_chat_rounds(), 10);
    }

    #[tokio::test]
    async fn add_tools_appends_and_records_name() {
        let cfg = LegacyReActAgentConfig::default();
        let mut agent: LegacyBaseAgent<LegacyReActAgentConfig> = LegacyBaseAgent::new(cfg);
        let tool: Arc<dyn Tool> = Arc::new(MockTool::new("t-1", "legacy-mock-tool-1"));
        agent.add_tools(vec![tool]).await;
        assert_eq!(agent.tools.len(), 1);
        // config.tools records the name (deduplicated).
        assert!(agent
            .get_agent_config()
            .base
            .tools
            .contains(&"legacy-mock-tool-1".to_string()));
        // Adding the same name again does not duplicate the config entry.
        let dup: Arc<dyn Tool> = Arc::new(MockTool::new("t-1b", "legacy-mock-tool-1"));
        agent.add_tools(vec![dup]).await;
        assert_eq!(
            agent
                .get_agent_config()
                .base
                .tools
                .iter()
                .filter(|n| *n == "legacy-mock-tool-1")
                .count(),
            1
        );
        // Both tool instances are in the local list (java adds both too).
        assert_eq!(agent.tools.len(), 2);
    }

    #[test]
    fn add_prompt_appends_on_react_config() {
        let cfg = LegacyReActAgentConfig::default();
        let mut agent: LegacyBaseAgent<LegacyReActAgentConfig> = LegacyBaseAgent::new(cfg);
        let mut entry = HashMap::new();
        entry.insert("role".to_string(), "system".to_string());
        agent.add_prompt(vec![entry]);
        assert_eq!(agent.get_agent_config().prompt_template.len(), 1);
    }

    #[test]
    fn add_prompt_noop_on_base_config() {
        let cfg = AgentConfig::default();
        let mut agent: LegacyBaseAgent<AgentConfig> = LegacyBaseAgent::new(cfg);
        let mut entry = HashMap::new();
        entry.insert("role".to_string(), "system".to_string());
        // Base AgentConfig has no prompt_template -> no-op (no panic).
        agent.add_prompt(vec![entry]);
        // Nothing to assert structurally; the test verifies no panic + the
        // log-warn path runs.
    }

    #[test]
    fn add_plugins_dedups_by_name() {
        let cfg = LegacyReActAgentConfig::default();
        let mut agent: LegacyBaseAgent<LegacyReActAgentConfig> = LegacyBaseAgent::new(cfg);
        let mk = |name: &str| PluginSchema {
            name: name.to_string(),
            ..PluginSchema::default()
        };
        agent.add_plugins(vec![mk("p1"), mk("p2")]);
        assert_eq!(agent.get_agent_config().plugins.len(), 2);
        // Duplicate name is dropped.
        agent.add_plugins(vec![mk("p1"), mk("p3")]);
        assert_eq!(agent.get_agent_config().plugins.len(), 3);
    }

    #[test]
    fn workflow_ops_are_stubs_that_do_not_panic() {
        let cfg = LegacyReActAgentConfig::default();
        let mut agent: LegacyBaseAgent<LegacyReActAgentConfig> = LegacyBaseAgent::new(cfg);
        agent.add_workflows(vec![serde_json::json!({"id": "wf"})]);
        agent.bind_workflows(vec![serde_json::json!({"id": "wf2"})]);
        agent.remove_workflows(vec![("wf".to_string(), "1.0".to_string())]);
        agent.add_workflow_items(vec![WorkflowItem::Workflow(serde_json::json!({}))]);
        agent.bind_workflow_items(vec![WorkflowItem::Workflow(serde_json::json!({}))]);
        agent.clear_session("sess-1");
        // No workflows registered (stub).
        assert!(agent.workflows.is_empty());
    }

    #[test]
    fn config_wrapper_exposes_base_agent_config() {
        let mut cfg = LegacyReActAgentConfig::default();
        cfg.base.id = "agent-x".to_string();
        let agent: LegacyBaseAgent<LegacyReActAgentConfig> = LegacyBaseAgent::new(cfg);
        let config = agent.config();
        assert_eq!(config.get_agent_config().id, "agent-x");
    }
}
