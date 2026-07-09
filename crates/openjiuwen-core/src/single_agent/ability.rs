use std::collections::HashMap;
use std::sync::Arc;
use async_trait::async_trait;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::foundation::llm::message::ToolMessage;
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::tool::base::{Tool, ToolCard};
use crate::foundation::tool::schema::ToolInfo;
use crate::runner::runner::Runner;
use crate::session::session::Session;
use crate::single_agent::rail::AgentCallbackContext;

/// Ability type — a union of tool, workflow, or agent cards.
#[derive(Debug, Clone)]
pub enum Ability {
    Tool(ToolCard),
    Workflow(serde_json::Value), // Placeholder for WorkflowCard
    Agent(crate::single_agent::card::AgentCard),
}

/// AbilityManager — manages tools and abilities for an agent.
///
/// Responsibilities:
/// - Store available ability cards (metadata only, no instances)
/// - Convert cards to ToolInfo for LLM usage
/// - Execute tool calls (get instances from ResourceManager)
pub struct AbilityManager {
    tools: HashMap<String, ToolCard>,
    tool_instances: HashMap<String, Arc<dyn Tool>>,
}

impl AbilityManager {
    pub fn new() -> Self {
        Self {
            tools: HashMap::new(),
            tool_instances: HashMap::new(),
        }
    }

    /// Add a tool card to the manager.
    pub fn add(&mut self, card: ToolCard) -> AddAbilityResult {
        let name = card.name().to_string();
        if self.tools.contains_key(&name) {
            AddAbilityResult { name, added: false, reason: "already exists".to_string() }
        } else {
            self.tools.insert(name.clone(), card);
            AddAbilityResult { name, added: true, reason: String::new() }
        }
    }

    /// Register a tool instance (both card and executable).
    pub fn add_tool(&mut self, tool: Arc<dyn Tool>) -> AddAbilityResult {
        let card = tool.card().clone();
        let name = card.name().to_string();
        self.tools.insert(name.clone(), card);
        self.tool_instances.insert(name.clone(), tool);
        AddAbilityResult { name, added: true, reason: String::new() }
    }

    /// Remove a tool by name.
    pub fn remove(&mut self, name: &str) -> bool {
        self.tools.remove(name).is_some() | self.tool_instances.remove(name).is_some()
    }

    /// List all tool info for LLM.
    pub fn list_tool_info(&self) -> Vec<ToolInfo> {
        self.tools.values().map(|c| c.tool_info()).collect()
    }

    /// List all ability names.
    pub fn list(&self) -> Vec<&String> {
        self.tools.keys().collect()
    }

    /// Execute tool calls.
    pub async fn execute(
        &self,
        tool_calls: &[ToolCall],
        _session: Option<&Session>,
    ) -> Vec<(serde_json::Value, Option<ToolMessage>)> {
        let mut results = Vec::new();

        for tc in tool_calls {
            let tool_name = &tc.name;

            let args: serde_json::Value = if tc.arguments.is_empty() {
                serde_json::Value::Object(serde_json::Map::new())
            } else {
                match serde_json::from_str(&tc.arguments) {
                    Ok(v) => v,
                    Err(_) => serde_json::Value::Object(serde_json::Map::new()),
                }
            };

            // Resolve the tool instance: try per-agent tool_instances first,
            // then fall back to the process-global Runner::global() registry.
            // This mirrors the Python/Java cores where `Runner.resource_mgr` is
            // the tool-instance repository and agents look tools up by name at
            // execute time. jiuwen_sa registers instances via
            // `Runner.resource_mgr.add_tool(tool)` (global) and only metadata
            // via `agent.ability_manager.add(tool.card)` (per-agent), so the
            // fallback is the path that actually finds the instance.
            //
            // per-agent stores `Box<dyn Tool>`, global registry stores
            // `Arc<dyn Tool>`; we unify on `Arc<dyn Tool>` here so the invoke
            // path is single-trunk.
            let tool: Option<Arc<dyn Tool>> = if let Some(t) = self.tool_instances.get(tool_name) {
                Some(Arc::clone(t))
            } else {
                // Hold the read guard only long enough to clone the Arc, then
                // drop it before invoking (never await while holding the lock).
                let mgr = Runner::global();
                let guard = mgr.read().await;
                guard.get_tool(tool_name)
            };

            if let Some(tool) = tool {
                match tool.invoke(args).await {
                    Ok(result) => {
                        let tool_msg = ToolMessage::new(
                            tc.id.as_deref().unwrap_or(""),
                            &serde_json::to_string(&result).unwrap_or_default(),
                        );
                        results.push((result, Some(tool_msg)));
                    }
                    Err(e) => {
                        let error_msg = format!("Tool '{}' execution error: {}", tool_name, e.message());
                        let tool_msg = ToolMessage::new(
                            tc.id.as_deref().unwrap_or(""),
                            &error_msg,
                        );
                        results.push((serde_json::json!({"error": error_msg}), Some(tool_msg)));
                    }
                }
            } else {
                let error_msg = format!("Tool '{}' not found", tool_name);
                let tool_msg = ToolMessage::new(
                    tc.id.as_deref().unwrap_or(""),
                    &error_msg,
                );
                results.push((serde_json::json!({"error": error_msg}), Some(tool_msg)));
            }
        }

        results
    }

    /// Set context engine reference (for reloader tool).
    pub fn set_context_engine(&mut self, _engine: Option<crate::context_engine::engine::ContextEngine>) {}
}

/// Result of adding an ability.
#[derive(Debug, Clone)]
pub struct AddAbilityResult {
    pub name: String,
    pub added: bool,
    pub reason: String,
}

impl Default for AbilityManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::tool::base::ToolCard;
    use crate::foundation::tool::function::LocalFunction;

    #[test]
    fn ability_manager_add() {
        let mut mgr = AbilityManager::new();
        let card = ToolCard::new("t1", "search", "search the web");
        let result = mgr.add(card);
        assert!(result.added);
        assert_eq!(result.name, "search");
    }

    #[test]
    fn ability_manager_add_duplicate() {
        let mut mgr = AbilityManager::new();
        let card1 = ToolCard::new("t1", "search", "search");
        let card2 = ToolCard::new("t2", "search", "another search");
        mgr.add(card1);
        let result = mgr.add(card2);
        assert!(!result.added);
        assert_eq!(result.reason, "already exists");
    }

    #[test]
    fn ability_manager_remove() {
        let mut mgr = AbilityManager::new();
        let card = ToolCard::new("t1", "search", "search");
        mgr.add(card);
        assert!(mgr.remove("search"));
    }

    #[test]
    fn ability_manager_list_tool_info() {
        let mut mgr = AbilityManager::new();
        let card = ToolCard::new("t1", "calc", "do math")
            .with_params(serde_json::json!({"type": "object"}));
        mgr.add(card);
        let infos = mgr.list_tool_info();
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].name, "calc");
    }

    #[test]
    fn ability_manager_list() {
        let mut mgr = AbilityManager::new();
        mgr.add(ToolCard::new("t1", "a", ""));
        mgr.add(ToolCard::new("t2", "b", ""));
        let names = mgr.list();
        assert_eq!(names.len(), 2);
    }

    #[tokio::test]
    async fn ability_manager_execute_tool_found() {
        let mut mgr = AbilityManager::new();
        let card = ToolCard::new("echo", "echo", "returns input");
        let func = LocalFunction::new(card, |inputs| Ok(inputs));
        mgr.add_tool(std::sync::Arc::new(func));

        let tc = ToolCall::new("tc1", "echo", "{\"msg\": \"hello\"}");
        let results = mgr.execute(&[tc], None).await;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0["msg"], "hello");
    }

    #[tokio::test]
    async fn ability_manager_execute_tool_not_found() {
        let mgr = AbilityManager::new();
        let tc = ToolCall::new("tc1", "missing", "{}");
        let results = mgr.execute(&[tc], None).await;
        assert_eq!(results.len(), 1);
        assert!(results[0].0["error"].is_string());
    }

    /// Verify the global-registry fallback: a tool registered only in the
    /// process-global `Runner::global()` (not in the per-agent
    /// `tool_instances`) is still found by `execute` and invoked. This is the
    /// path jiuwen_sa's `Runner.resource_mgr.add_tool(tool)` +
    /// `agent.ability_manager.add(tool.card)` (metadata only) relies on.
    #[tokio::test]
    async fn ability_manager_execute_fallback_to_global_registry() {
        // Unique name to avoid collisions with other tests sharing the global singleton.
        let tool_name = "fallback_echo_test_unique";
        let card = ToolCard::new("fb1", tool_name, "echo via global fallback");
        let func = LocalFunction::new(card, |inputs| Ok(inputs));

        // Register ONLY in the global registry (mimics Runner.resource_mgr.add_tool)
        let mgr = Runner::global();
        {
            let mut guard = mgr.write().await;
            guard.add_tool(std::sync::Arc::new(func), false);
        }

        // Per-agent AbilityManager has NO tool_instances entry for this name
        // (mimics agent.ability_manager.add(tool.card) — metadata only).
        let agent_mgr = AbilityManager::new();

        let tc = ToolCall::new("tc1", tool_name, "{\"msg\": \"from_global\"}");
        let results = agent_mgr.execute(&[tc], None).await;
        assert_eq!(results.len(), 1);
        // Fallback hit: result is the echoed inputs, NOT a "not found" error
        assert_eq!(results[0].0["msg"], "from_global", "fallback should invoke the tool");
    }
}
