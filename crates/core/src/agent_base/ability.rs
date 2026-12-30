use async_trait::async_trait;
use indexmap::IndexMap;
use std::collections::HashMap;
use std::sync::Arc;

use crate::agent_base::ability_execution_error::AbilityExecutionError;
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::rail::AgentCallbackContext;
use crate::common::exception::{build_error, build_error_full, BaseError, StatusCode};
use crate::models::message::ToolMessage;
use crate::models::tool_call::ToolCall;
use crate::operator::tool_call::{ToolExecutionResult, ToolExecutor, ToolRegistry};
use crate::session::session::Session;
use crate::session::session_api::SessionApi;
use crate::tools::tool_card::{Tool, ToolCard};
use crate::tools::tool_info::ToolInfo;

/// Ability type — a union of tool, workflow, agent, or mcp-server cards.
///
/// Mirrors the four java ability kinds (`ToolCard`/`WorkflowCard`/`AgentCard`/
/// `McpServerConfig`). `Workflow` and `Mcp` are carried as opaque
/// `serde_json::Value` placeholders: rust has no `WorkflowCard` (only the
/// operator framework's `WorkflowSpec`) and `McpServerConfig` is its own
/// foundation struct that this crate does not yet re-export in ability form.
/// The values round-trip through serde at the JSON boundary, preserving the
/// java `Object ability` erasure.
#[derive(Debug, Clone)]
pub enum Ability {
    Tool(ToolCard),
    /// Opaque workflow descriptor (java `WorkflowCard`).
    Workflow(serde_json::Value),
    Agent(AgentCard),
    /// Opaque MCP server config (java `McpServerConfig`).
    Mcp(serde_json::Value),
}

impl Ability {
    /// The registry key for this ability. Mirrors java `addSingle`: prefer
    /// `name`, fall back to `id` when name is blank/absent. `Workflow`/`Mcp`
    /// (carried as `Value`) read `name`/`id`/`serverName` from the JSON.
    pub fn key(&self) -> Option<String> {
        match self {
            Ability::Tool(c) => Some(ability_key(c.id(), c.name())),
            Ability::Agent(c) => Some(ability_key(c.id(), c.name())),
            Ability::Workflow(v) => ability_key_from_value(v),
            Ability::Mcp(v) => v
                .get("serverName")
                .or_else(|| v.get("server_name"))
                .and_then(|s| s.as_str())
                .map(|s| s.to_string()),
        }
    }

    /// The `ToolInfo` projection (java `toolInfo()`). `Tool`/`Agent` have real
    /// projections; `Workflow`/`Mcp` return `None` (their tool infos are
    /// resolved lazily via the global registry in java — not ported here).
    pub fn tool_info(&self) -> Option<ToolInfo> {
        match self {
            Ability::Tool(c) => Some(c.tool_info()),
            Ability::Agent(c) => Some(c.tool_info()),
            Ability::Workflow(_) | Ability::Mcp(_) => None,
        }
    }
}

/// Compute the registry key from an (id, name) pair: prefer `name`, fall back
/// to `id` when name is blank. Mirrors java
/// `(name == null || name.isBlank()) ? id : name`.
fn ability_key(id: &str, name: &str) -> String {
    if name.trim().is_empty() {
        id.to_string()
    } else {
        name.to_string()
    }
}

/// Read `name`/`id` from a JSON workflow/mcp value to compute the registry
/// key (mirrors `WorkflowCard.getName()` / `getId()` fallback).
fn ability_key_from_value(v: &serde_json::Value) -> Option<String> {
    let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let id = v.get("id").and_then(|i| i.as_str()).unwrap_or("");
    if name.trim().is_empty() && id.trim().is_empty() {
        None
    } else {
        Some(ability_key(id, name))
    }
}

/// `AbilityManager` - the polymorphic ability-manager contract.
///
/// ReAct 通过该接口查询和派发工具。注册能力使用 [`BaseAbilityManager`] 的具体方法。
/// 双工会话使用基础管理器中的工具卡和实例，由会话运行时负责派发。
#[async_trait]
pub trait AbilityManager: Send + Sync {
    /// 允许宿主将管理器引用向下转换为具体实现。
    fn as_any(&self) -> &dyn std::any::Any;

    /// Mutable type-erased self. Same seam as [`AbilityManager::as_any`], for a
    /// host that keeps the manager *behind* the trait object and must register
    /// abilities on it after construction — the `ReActAgent` `tool_dispatch`
    /// injection point (multi_agent's `SupervisorAgent` registers sub-agent
    /// cards on a manager it moved into the loop). Each impl returns `self`.
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;

    /// List all tool info for the LLM (java `listToolInfo()`).
    fn list_tool_info(&self) -> Vec<ToolInfo>;

    /// 按实际派发目标返回（是否可并行，互斥资源键）。默认可并行且无资源限制。
    /// 实现方应优先读取工具卡，再按参数解析动态资源键。回调改写目标后会重新查询。
    ///
    /// # Errors
    /// 无法安全判定资源时返回错误，本批未开始的调用停止派发。
    fn tool_policy(&self, _call: &ToolCall) -> Result<(bool, Option<String>), BaseError> {
        Ok((true, None))
    }

    /// Execute one or more tool calls within a rail callback context.
    ///
    /// 基础实现按名称查找工具，有会话时将会话通道传入工具。需要判断执行阶段的
    /// 调用方请使用 [`Self::execute_detailed`]。
    async fn execute(
        &self,
        ctx: &AgentCallbackContext<'_>,
        tool_calls: &[ToolCall],
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Vec<ToolExecutionEntry>;

    /// 返回显式执行状态。旧派发器返回的条目视为正常业务结果，不按字段名推断异常。
    /// 需要向回调传递失败阶段或实际派发状态的实现可覆盖此方法。
    async fn execute_detailed(
        &self,
        ctx: &AgentCallbackContext<'_>,
        tool_calls: &[ToolCall],
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Vec<ToolExecutionOutcome> {
        self.execute(ctx, tool_calls, session, tag)
            .await
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// 派发单次调用，沿用旧版错误格式。
    ///
    /// # Errors
    /// 未找到工具或执行失败时返回含工具消息的错误。
    async fn execute_single_tool_call(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Result<ToolExecutionEntry, AbilityExecutionError>;
}

/// BaseAbilityManager - the concrete base ability manager (java `AbilityManager`
/// sans subclass). Manages tools and abilities for an agent.

/// AbilityManager — manages tools and abilities for an agent.
///
/// Responsibilities:
/// - Store available ability cards (metadata only, no instances)
/// - Convert cards to ToolInfo for LLM usage
/// - Execute tool calls (get instances from ResourceManager)
#[derive(Clone)]
pub struct BaseAbilityManager {
    tools: IndexMap<String, ToolCard>,
    allow_global_tools: bool,
    inject_host_tool_call_id: bool,
    tool_instances: HashMap<String, Arc<dyn Tool>>,
    /// Workflow descriptors (java `WorkflowCard`). Stored as opaque `Value`
    /// pending a rust `WorkflowCard`; the workflow-execute branch dispatches
    /// via `Runner::run_workflow` keyed by the workflow id.
    workflows: HashMap<String, serde_json::Value>,
    /// Sub-agent cards (java `AgentCard`).
    agents: IndexMap<String, AgentCard>,
    /// MCP server configs (java `McpServerConfig`), opaque `Value`.
    mcp_servers: HashMap<String, serde_json::Value>,
}

/// ReAct rail registration may temporarily replace a tool with the same name.
/// Keep both halves together so the owning agent can restore the previous
/// registration when that rail is removed.
#[derive(Clone, Default)]
pub(crate) struct ToolRegistrationState {
    card: Option<ToolCard>,
    instance: Option<Arc<dyn Tool>>,
}

impl BaseAbilityManager {
    pub fn new() -> Self {
        Self {
            tools: IndexMap::new(),
            allow_global_tools: true,
            inject_host_tool_call_id: true,
            tool_instances: HashMap::new(),
            workflows: HashMap::new(),
            agents: IndexMap::new(),
            mcp_servers: HashMap::new(),
        }
    }

    /// Existing managers retain global-tool fallback; isolated coding sessions disable it explicitly.
    pub fn allow_global_tools(&mut self, allow: bool) {
        self.allow_global_tools = allow;
    }

    #[cfg(feature = "duplex_core")]
    pub(crate) fn tool_cards(&self) -> impl Iterator<Item = &ToolCard> {
        self.tools.values()
    }

    #[cfg(feature = "duplex_core")]
    pub(crate) fn local_tool(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tool_instances.get(name).cloned()
    }

    #[cfg(feature = "duplex_core")]
    pub(crate) fn allows_global_tools(&self) -> bool {
        self.allow_global_tools
    }

    /// Legacy host adapters consume the call id as an internal argument.
    /// Disable this for Python-compatible tools with strict input schemas.
    pub fn inject_host_tool_call_id(&mut self, inject: bool) {
        self.inject_host_tool_call_id = inject;
    }

    /// Whether the manager injects `_ojw_host_tool_call_id` into tool args.
    /// 双工会话根据此设置注入宿主调用标识。
    pub(crate) fn inject_host_tool_call_id_enabled(&self) -> bool {
        self.inject_host_tool_call_id
    }

    /// Add a tool card to the manager.
    pub fn add(&mut self, card: ToolCard) -> AddAbilityResult {
        let name = card.name().to_string();
        if self.tools.contains_key(&name) {
            AddAbilityResult {
                name,
                added: false,
                reason: "already exists".to_string(),
            }
        } else {
            self.tools.insert(name.clone(), card);
            AddAbilityResult {
                name,
                added: true,
                reason: String::new(),
            }
        }
    }

    /// Register a tool instance (both card and executable).
    pub fn add_tool(&mut self, tool: Arc<dyn Tool>) -> AddAbilityResult {
        let card = tool.card().clone();
        let name = card.name().to_string();
        self.tools.insert(name.clone(), card);
        self.tool_instances.insert(name.clone(), tool);
        AddAbilityResult {
            name,
            added: true,
            reason: String::new(),
        }
    }

    pub(crate) fn tool_registration_state(&self, name: &str) -> ToolRegistrationState {
        ToolRegistrationState {
            card: self.tools.get(name).cloned(),
            instance: self.tool_instances.get(name).cloned(),
        }
    }

    pub(crate) fn set_tool_registration_state(
        &mut self,
        name: &str,
        state: &ToolRegistrationState,
    ) {
        match &state.card {
            Some(card) => {
                self.tools.insert(name.to_owned(), card.clone());
            }
            None => {
                self.tools.shift_remove(name);
            }
        }
        match &state.instance {
            Some(instance) => {
                self.tool_instances
                    .insert(name.to_owned(), Arc::clone(instance));
            }
            None => {
                self.tool_instances.remove(name);
            }
        }
    }

    /// Add an ability of any kind. Mirrors java `add(Object ability)` — the
    /// value is a typed [`Ability`] enum (java dispatches by `instanceof`).
    pub fn add_ability(&mut self, ability: Ability) -> AddAbilityResult {
        let key = match ability.key() {
            Some(k) => k,
            None => {
                return AddAbilityResult {
                    name: String::new(),
                    added: false,
                    reason: "ability has no name or id".to_string(),
                };
            }
        };
        match ability {
            Ability::Tool(card) => {
                self.tools.insert(key.clone(), card);
            }
            Ability::Workflow(v) => {
                self.workflows.insert(key.clone(), v);
            }
            Ability::Agent(card) => {
                self.agents.insert(key.clone(), card);
            }
            Ability::Mcp(v) => {
                self.mcp_servers.insert(key.clone(), v);
            }
        }
        AddAbilityResult {
            name: key,
            added: true,
            reason: String::new(),
        }
    }

    /// Add a workflow descriptor (java `WorkflowCard`).
    pub fn add_workflow(&mut self, workflow: serde_json::Value) -> AddAbilityResult {
        self.add_ability(Ability::Workflow(workflow))
    }

    /// Add a sub-agent card.
    pub fn add_agent(&mut self, card: AgentCard) -> AddAbilityResult {
        self.add_ability(Ability::Agent(card))
    }

    /// 批量与单次调用共用远程 Agent 卡片的派发路径。
    ///
    /// `None` = the name is not a sub-agent card, or the card id is not in
    /// the process-wide remote-agent registry — the caller falls through to
    /// local tool resolution. `Some(Ok(entry))` = the direct A2A batch
    /// invoke succeeded (photo extraction happens inside
    /// `A2aRemoteClient::invoke`, so the photo_url hint rides the result).
    /// `Some(Err(e))` = the remote invocation failed.
    #[cfg(feature = "a2a_remote")]
    async fn dispatch_remote_agent_card(
        &self,
        tool_call: &ToolCall,
        args: &serde_json::Value,
        session: Option<&Session>,
    ) -> Option<Result<ToolExecutionEntry, AbilityExecutionError>> {
        let card = match self.get_ability(&tool_call.name) {
            Some(Ability::Agent(card)) => card,
            _ => return None,
        };
        let agent = resolve_remote_agent_by_card(&card)?;
        let mut inputs: std::collections::HashMap<String, serde_json::Value> = args
            .as_object()
            .map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        apply_remote_invoke_defaults(&mut inputs, tool_call, session);
        // 0.0 selects the client's default timeout (Java `null`).
        let result_map = match agent.invoke(inputs, 0.0).await {
            Ok(map) => map,
            Err(e) => {
                let message = format!("Remote A2A agent invocation failed: {}", e.message());
                return Some(Err(remote_invocation_error(tool_call, e, &message)));
            }
        };
        let result = serde_json::Value::Object(result_map.into_iter().collect());
        let content = result.to_string();
        let tool_message = ToolMessage::new(tool_call.id.as_deref().unwrap_or(""), &content);
        Some(Ok(ToolExecutionEntry {
            result,
            tool_message: Some(tool_message),
        }))
    }

    /// Add an MCP server config (java `McpServerConfig`).
    pub fn add_mcp_server(&mut self, config: serde_json::Value) -> AddAbilityResult {
        self.add_ability(Ability::Mcp(config))
    }

    /// Remove a tool by name.
    pub fn remove(&mut self, name: &str) -> bool {
        self.tools.shift_remove(name).is_some() | self.tool_instances.remove(name).is_some()
    }

    /// Remove an ability by name across all four maps. Mirrors java
    /// `remove(String name) -> Object` (returns whether something was removed;
    /// the rust caller rarely needs the removed value, so `bool` suffices).
    pub fn remove_ability(&mut self, name: &str) -> bool {
        if self.tools.shift_remove(name).is_some()
            || self.workflows.remove(name).is_some()
            || self.agents.shift_remove(name).is_some()
            || self.mcp_servers.remove(name).is_some()
        {
            // Also drop any tool_instance registered under the same name.
            self.tool_instances.remove(name);
            true
        } else {
            false
        }
    }

    /// Get an ability by name. Mirrors java `get(String name) -> Object`. The
    /// returned [`Ability`] enum is the rust analogue of java's `Object`
    /// (caller matches on variant).
    pub fn get_ability(&self, name: &str) -> Option<Ability> {
        if let Some(c) = self.tools.get(name) {
            return Some(Ability::Tool(c.clone()));
        }
        if let Some(v) = self.workflows.get(name) {
            return Some(Ability::Workflow(v.clone()));
        }
        if let Some(c) = self.agents.get(name) {
            return Some(Ability::Agent(c.clone()));
        }
        if let Some(v) = self.mcp_servers.get(name) {
            return Some(Ability::Mcp(v.clone()));
        }
        None
    }

    /// List all ability names.
    pub fn list(&self) -> Vec<&String> {
        self.tools.keys().collect()
    }

    /// List every ability across all four maps. Mirrors java `list()`.
    pub fn list_all(&self) -> Vec<Ability> {
        let mut out = Vec::new();
        for c in self.tools.values() {
            out.push(Ability::Tool(c.clone()));
        }
        for v in self.workflows.values() {
            out.push(Ability::Workflow(v.clone()));
        }
        for c in self.agents.values() {
            out.push(Ability::Agent(c.clone()));
        }
        for v in self.mcp_servers.values() {
            out.push(Ability::Mcp(v.clone()));
        }
        out
    }

    /// Override a registered tool's description in memory. Mirrors java
    /// `setToolDescription`. **Documented divergence:** `ToolCard` fields are
    /// immutable in the rust port (no `set_description` setter — the card is
    /// a value type rebuilt via `with_*` builders), so this is a no-op. A
    /// future mutable `ToolCard` variant would implement it; for now the
    /// `ToolRegistry::set_tool_description` contract is satisfied trivially.
    pub fn set_tool_description(&self, _tool_name: &str, _description: &str) {}

    /// Set context engine reference (for reloader tool).
    pub fn set_context_engine(
        &mut self,
        _engine: Option<crate::context::context_engine::ContextEngine>,
    ) {
    }
}

#[async_trait]
impl AbilityManager for BaseAbilityManager {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn tool_policy(&self, call: &ToolCall) -> Result<(bool, Option<String>), BaseError> {
        let declared = self.tools.get(&call.name);
        if let Some(tool) = self.tool_instances.get(&call.name) {
            return Ok(resolved_tool_policy(declared, Some(tool.card())));
        }
        if self.allow_global_tools {
            return Ok(global_tool_policy(&call.name, declared));
        }
        Ok(resolved_tool_policy(declared, None))
    }

    /// List tool definitions in registration order. Re-registering an existing
    /// tool updates its card in place; removing and registering it again moves
    /// it to the end. This order is preserved when building the model request.
    fn list_tool_info(&self) -> Vec<ToolInfo> {
        let mut tools: Vec<ToolInfo> = self.tools.values().map(ToolCard::tool_info).collect();
        // Sub-agent cards: exposed remote capabilities live in
        // the agents map and must be visible to the LLM the same way the
        // duplex inbox cards are — a card invisible here can never be
        // selected. A same-name local tool wins (matching get_ability's
        // tools-first lookup order and the dispatch fall-through).
        for (key, card) in &self.agents {
            if !self.tools.contains_key(key) {
                tools.push(card.tool_info());
            }
        }
        tools
    }

    /// Execute tool calls.
    async fn execute(
        &self,
        ctx: &AgentCallbackContext<'_>,
        tool_calls: &[ToolCall],
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Vec<ToolExecutionEntry> {
        self.execute_detailed(ctx, tool_calls, session, tag)
            .await
            .into_iter()
            .map(ToolExecutionOutcome::into_legacy_tool_entry)
            .collect()
    }

    async fn execute_detailed(
        &self,
        _ctx: &AgentCallbackContext<'_>,
        tool_calls: &[ToolCall],
        _session: Option<&Session>,
        _tag: Option<&str>,
    ) -> Vec<ToolExecutionOutcome> {
        let mut results = Vec::new();

        for tc in tool_calls {
            let tool_name = &tc.name;

            let mut args = if self.allow_global_tools {
                serde_json::from_str(&tc.arguments).unwrap_or_else(|_| serde_json::json!({}))
            } else {
                match checked_tool_args(&tc.arguments) {
                    Some(args) => args,
                    None => {
                        let message = "Tool arguments must be a JSON object";
                        let err = build_error_full(
                            StatusCode::AgentToolExecutionError,
                            message,
                            HashMap::new(),
                            Some(serde_json::json!({
                                TOOL_STAGE_KEY: TOOL_STAGE_VALIDATION,
                                TOOL_DISPATCHED_KEY: false,
                            })),
                        );
                        results.push(ToolExecutionOutcome::failed(
                            serde_json::json!({"error": message}),
                            Some(ToolMessage::new(tc.id.as_deref().unwrap_or(""), message)),
                            Arc::new(err),
                            false,
                        ));
                        continue;
                    }
                }
            };
            // 宿主按调用 ID 关联本地工具或远端应答。
            if let Some(id) = tc
                .id
                .as_deref()
                .filter(|s| self.inject_host_tool_call_id && !s.trim().is_empty())
            {
                if let Some(obj) = args.as_object_mut() {
                    obj.insert(
                        "_ojw_host_tool_call_id".to_string(),
                        serde_json::Value::String(id.to_string()),
                    );
                }
            }

            // Resolve the tool instance: try per-agent tool_instances first,
            // then fall back to the process-global Runner::global() registry.
            // This mirrors the Python/Java cores where `Runner.resource_mgr` is
            // the tool-instance repository and agents look tools up by name at
            // execute time. jiuwen_sa registers instances via
            // `Runner.resource_mgr.add_tool(tool)` (global) and only metadata
            // via `agent.ability_manager.add(tool.card)` (per-agent), so the
            // fallback is the path that actually finds the instance.
            //
            // Remote-agent card dispatch: runs
            // BEFORE local tool resolution — the react loop drives the batch
            // `execute` (not `execute_single_tool_call`), so an exposed
            // remote capability must be dispatchable on this path too. A
            // registry miss returns None and falls through to the local
            // resolution below (same-name local tool still wins).
            #[cfg(feature = "a2a_remote")]
            if let Some(outcome) = self.dispatch_remote_agent_card(tc, &args, _session).await {
                match outcome {
                    Ok(entry) => results.push(entry.into()),
                    Err(e) => {
                        let message = e.inner().message().to_string();
                        let dispatched = tool_error_dispatched(e.inner());
                        results.push(ToolExecutionOutcome::failed(
                            serde_json::json!({"error": message}),
                            Some(e.tool_message),
                            Arc::new(e.inner),
                            dispatched,
                        ));
                    }
                }
                continue;
            }

            // per-agent stores `Box<dyn Tool>`, global registry stores
            // `Arc<dyn Tool>`; we unify on `Arc<dyn Tool>` here so the invoke
            // path is single-trunk.
            let tool: Option<Arc<dyn Tool>> = if let Some(t) = self.tool_instances.get(tool_name) {
                Some(Arc::clone(t))
            } else if self.allow_global_tools {
                // `None` = no runner started yet — Python's `Runner.resource_mgr`
                // unset. Same shape as "tool not in the registry": fall through
                // to the caller's "Tool '<name>' not found" branch.
                match crate::global_tool_registry::global() {
                    Some(mgr) => {
                        // Hold the read guard only long enough to clone the Arc,
                        // then drop it before invoking (never await under the lock).
                        let guard = mgr.read().await;
                        guard.get_tool(tool_name)
                    }
                    None => None,
                }
            } else {
                None
            };

            if let Some(tool) = tool {
                let invocation = match _session {
                    Some(session) => tool.invoke_with_channel(session, args).await,
                    None => tool.invoke(args).await,
                };
                match invocation {
                    Ok(result) => {
                        let content = result
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| result.to_string());
                        let tool_msg = ToolMessage::new(tc.id.as_deref().unwrap_or(""), &content);
                        results.push(ToolExecutionOutcome::ok(result, Some(tool_msg), true));
                    }
                    Err(e) => {
                        let dispatched = tool_error_dispatched(&e);
                        let stage = tool_error_stage(&e);
                        let error_msg =
                            format!("Tool '{}' execution error: {}", tool_name, e.message());
                        let result_value = if stage == Some(TOOL_STAGE_RESULT_CONVERSION) {
                            e.details()
                                .and_then(|d| d.get("raw_result"))
                                .cloned()
                                .unwrap_or_else(|| serde_json::json!({"error": error_msg}))
                        } else {
                            serde_json::json!({"error": error_msg})
                        };
                        let tool_msg = ToolMessage::new(tc.id.as_deref().unwrap_or(""), &error_msg);
                        results.push(ToolExecutionOutcome::failed(
                            result_value,
                            Some(tool_msg),
                            Arc::new(e),
                            dispatched,
                        ));
                    }
                }
            } else {
                let error_msg = format!("Tool '{}' not found", tool_name);
                let tool_msg = ToolMessage::new(tc.id.as_deref().unwrap_or(""), &error_msg);
                let err = build_error_full(
                    StatusCode::AgentToolExecutionError,
                    error_msg.clone(),
                    HashMap::new(),
                    Some(serde_json::json!({
                        TOOL_STAGE_KEY: TOOL_STAGE_NOT_FOUND,
                        TOOL_DISPATCHED_KEY: false,
                    })),
                );
                results.push(ToolExecutionOutcome::failed(
                    serde_json::json!({"error": error_msg}),
                    Some(tool_msg),
                    Arc::new(err),
                    false,
                ));
            }
        }

        results
    }

    /// Execute a single tool call by dispatching to the appropriate handler.
    ///
    /// Rust port of java `executeSingleToolCall(toolCall, session, tag)`.
    /// Dispatch order: per-agent `tool_instances` → global `Runner::global()`
    /// tool registry → not-found error. The workflow/agent/mcp branches in
    /// java dispatch to `Runner.runWorkflow` / `Runner.runAgent` /
    /// `Runner.resource_mgr().getMcpTool`; those Runner entrypoints are
    /// async-shape-different in the rust port (`run_agent` returns an
    /// `Arc<dyn RResult<...>>`, and `run_workflow` is not yet sunk), so this
    /// structural-parity port keeps the **tool** branch live (the path the
    /// ReAct loop and demo actually exercise) and routes workflow/agent/mcp
    /// names through the same tool-resolution fallback (a tool registered
    /// globally under the workflow/agent/mcp name still resolves). Full
    /// workflow/agent/mcp dispatch is deferred to when those Runner paths
    /// settle — documented in `.plan-singleagent-step2.md`.
    ///
    /// Errors are wrapped in [`AbilityExecutionError`] (carrying a
    /// `ToolMessage` for the LLM context), matching java's
    /// `buildExecutionError` + `AbilityExecutionError` shape.
    async fn execute_single_tool_call(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Result<ToolExecutionEntry, AbilityExecutionError> {
        self.execute_single_tool_call_detailed(tool_call, session, tag)
            .await
            .map_err(legacy_execution_error)
    }
}

impl BaseAbilityManager {
    // 详细派发保留 A2A 原始错误，供取消和重试决策使用。
    pub(crate) async fn execute_single_tool_call_detailed(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Result<ToolExecutionEntry, AbilityExecutionError> {
        let tool_name = &tool_call.name;
        let mut args = if self.allow_global_tools {
            parse_tool_args(&tool_call.arguments)
        } else {
            checked_tool_args(&tool_call.arguments).ok_or_else(|| {
                build_execution_error(tool_call, "Tool arguments must be a JSON object")
            })?
        };
        if let Some(id) = tool_call
            .id
            .as_deref()
            .filter(|s| self.inject_host_tool_call_id && !s.trim().is_empty())
        {
            if let Some(obj) = args.as_object_mut() {
                obj.insert(
                    "_ojw_host_tool_call_id".to_string(),
                    serde_json::Value::String(id.to_string()),
                );
            }
        }

        // Remote-agent card dispatch: see
        // [`Self::dispatch_remote_agent_card`] — a registry miss falls
        // through to the tool resolution below, so a local tool registered
        // under the same name still wins and a plain (non-remote) sub-agent
        // card keeps the not-found error.
        #[cfg(feature = "a2a_remote")]
        if let Some(outcome) = self
            .dispatch_remote_agent_card(tool_call, &args, session)
            .await
        {
            return outcome;
        }

        // Resolve the tool instance: per-agent first, then global registry.
        let tool: Option<Arc<dyn Tool>> = if let Some(t) = self.tool_instances.get(tool_name) {
            Some(Arc::clone(t))
        } else if self.allow_global_tools {
            // `None` = no runner started yet; same as "not registered", so the
            // caller's `Ability not found in resource_mgr` error below covers it.
            match crate::global_tool_registry::global() {
                Some(mgr) => {
                    let guard = mgr.read().await;
                    // java honors a `tag` for tagged lookups; the rust ResourceMgr
                    // `get_tool` is name-only (tag dispatch not sunk), so the tag is
                    // documented-ignored here.
                    let _ = tag;
                    guard.get_tool(tool_name)
                }
                None => None,
            }
        } else {
            None
        };

        let tool = tool.ok_or_else(|| {
            build_execution_error(
                tool_call,
                &format!("Ability not found in resource_mgr: {}", tool_name),
            )
        })?;

        let invocation = match session {
            Some(session) => tool.invoke_with_channel(session, args).await,
            None => tool.invoke(args).await,
        };
        let result = match invocation {
            Ok(v) => v,
            Err(e) => {
                let msg = format!("Tool execution error: {}", e.message());
                log::info!("Tool result: None");
                return Err(build_execution_error(tool_call, &msg));
            }
        };

        let content = result.to_string();
        let tool_message = ToolMessage::new(tool_call.id.as_deref().unwrap_or(""), &content);
        // session is currently unused on the rust invoke path (the global
        // registry's `Tool::invoke` takes only args); the java path threads
        // it via `SessionContextHolder`. Documented-unused.
        let _ = session;
        Ok(ToolExecutionEntry {
            result,
            tool_message: Some(tool_message),
        })
    }
}

// 仅注册工具卡的 Agent 也可能通过全局注册表执行。同步策略查询不能阻塞异步运行时。
pub(crate) fn global_tool_policy(
    name: &str,
    declared: Option<&ToolCard>,
) -> (bool, Option<String>) {
    let Some(registry) = crate::global_tool_registry::global() else {
        return resolved_tool_policy(declared, None);
    };
    let tool = match registry.try_read() {
        Ok(guard) => guard.get_tool(name),
        Err(_) => return (false, None),
    };
    resolved_tool_policy(declared, tool.as_ref().map(|tool| tool.card()))
}

fn resolved_tool_policy(
    declared: Option<&ToolCard>,
    actual: Option<&ToolCard>,
) -> (bool, Option<String>) {
    // 明确不存在的工具名可能是回调别名。允许并发准备，改写后由调度器再次查询。
    // 任一侧要求独占都必须遵守。两个不同资源无法用单个互斥键表达，整次调用串行。
    let parallel = actual.is_none_or(ToolCard::is_parallel_safe)
        && declared.is_none_or(ToolCard::is_parallel_safe);
    match (
        declared.and_then(ToolCard::resource_key),
        actual.and_then(ToolCard::resource_key),
    ) {
        (Some(a), Some(b)) if a != b => (false, None),
        (a, b) => (parallel, a.or(b).map(str::to_owned)),
    }
}

fn checked_tool_args(raw: &str) -> Option<serde_json::Value> {
    if raw.trim().is_empty() {
        return Some(serde_json::json!({}));
    }
    serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .filter(|v| v.is_object())
}

/// 远程 Agent 优先使用卡片 ID，空 ID 回退到卡片名称。
#[cfg(feature = "a2a_remote")]
pub(crate) fn remote_agent_id_for_card(card: &AgentCard) -> &str {
    if !card.id().trim().is_empty() {
        card.id()
    } else {
        card.name()
    }
}

/// Resolve the process-wide remote-agent facade for a sub-agent card, if one
/// is attached under the card's agent id. A miss is the caller's cue to fall
/// through to local tool resolution.
#[cfg(feature = "a2a_remote")]
pub(crate) fn resolve_remote_agent_by_card(
    card: &AgentCard,
) -> Option<std::sync::Arc<dyn crate::remote_agent_access::A2aCapableRemoteAgent>> {
    crate::remote_agent_access::get_remote_agent(remote_agent_id_for_card(card))
}

/// Fill missing remote-agent invoke args shared by every dispatch path:
/// `conversation_id` as "<session_id>:<tool_call_id>" so multi-turn
/// remote conversations stay sticky. Mirrors Java `RemoteA2aToolExecutor`'s
/// `putIfAbsent("conversation_id", sessionId:callId)`; a Java null call id
/// concats as the literal "null".
#[cfg(feature = "a2a_remote")]
pub(crate) fn apply_remote_invoke_defaults(
    inputs: &mut std::collections::HashMap<String, serde_json::Value>,
    tool_call: &ToolCall,
    session: Option<&Session>,
) {
    let has_conversation_id = inputs
        .get("conversation_id")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if has_conversation_id {
        return;
    }
    if let Some(session_id) = session
        .map(|s| s.get_session_id().to_string())
        .filter(|s| !s.trim().is_empty())
    {
        let call_id = tool_call.id.as_deref().unwrap_or("null");
        inputs.insert(
            "conversation_id".to_string(),
            serde_json::Value::String(format!("{session_id}:{call_id}")),
        );
    }
}

/// Parse a tool-call arguments string into a JSON value. Mirrors java
/// `parseToolArgs`: try direct JSON parse, fall back to a normalized
/// "python-like json" parse (None/True/False → null/true/false, single quotes
/// → double quotes), finally empty object on total failure.
pub fn parse_tool_args(raw: &str) -> serde_json::Value {
    if raw.trim().is_empty() {
        return serde_json::Value::Object(serde_json::Map::new());
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
        return v;
    }
    let normalized = normalize_python_like_json(raw);
    if !normalized.trim().is_empty() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&normalized) {
            return v;
        }
    }
    serde_json::Value::Object(serde_json::Map::new())
}

/// Normalize a python-like JSON literal into strict JSON. Mirrors java
/// `normalizePythonLikeJson`: `None`→`null`, `True`→`true`, `False`→`false`,
/// single quotes → double quotes.
pub fn normalize_python_like_json(raw: &str) -> String {
    let text = raw.trim();
    if text.is_empty() {
        return String::new();
    }
    text.replace("None", "null")
        .replace("True", "true")
        .replace("False", "false")
        .replace('\'', "\"")
}

/// Build an [`AbilityExecutionError`] carrying a `ToolMessage` whose content is
/// the error message and whose `tool_call_id` matches the call. Mirrors
/// java `buildExecutionError(toolCall, message)`.
fn build_execution_error(tool_call: &ToolCall, message: &str) -> AbilityExecutionError {
    let tool_message = ToolMessage::new(tool_call.id.as_deref().unwrap_or(""), message);
    AbilityExecutionError::new(StatusCode::AgentToolExecutionError, message, tool_message)
}

// 单次调用的既有契约要求统一错误码，并与已包装的工具消息保持一致。
pub(crate) fn legacy_execution_error(error: AbilityExecutionError) -> AbilityExecutionError {
    let message = error
        .tool_message
        .content
        .as_str()
        .unwrap_or_else(|| error.inner.message());
    AbilityExecutionError::new(
        StatusCode::AgentToolExecutionError,
        message.to_owned(),
        error.tool_message,
    )
}

/// Result of adding an ability.
#[derive(Debug, Clone)]
pub struct AddAbilityResult {
    pub name: String,
    pub added: bool,
    pub reason: String,
}

/// `BaseError.details` 键：工具执行阶段标记。
pub const TOOL_STAGE_KEY: &str = "tool_stage";
/// `BaseError.details` 键：工具业务函数体是否已开始派发执行。
pub const TOOL_DISPATCHED_KEY: &str = "dispatched";
/// 工具执行阶段：输入转换失败（未派发）。
pub const TOOL_STAGE_INPUT_CONVERSION: &str = "input_conversion";
/// 工具执行阶段：参数/Schema/签名校验失败（未派发）。
pub const TOOL_STAGE_VALIDATION: &str = "validation";
/// 工具执行阶段：工具不存在或未授权（未派发）。
pub const TOOL_STAGE_NOT_FOUND: &str = "not_found";
/// 工具执行阶段：工具已执行，结果转换失败（已派发）。
pub const TOOL_STAGE_RESULT_CONVERSION: &str = "result_conversion";
/// 工具执行阶段：用户取消。
pub const TOOL_STAGE_CANCELLED: &str = "cancelled";

/// `BaseError.details` 键：Rail 回调错误来源分类。
pub const RAIL_ERROR_KIND_KEY: &str = "rail_error_kind";
/// Rail 业务主动拒绝（如 `AbortError`）。
pub const RAIL_ERROR_KIND_ABORT: &str = "abort";
/// 用户取消信号。
pub const RAIL_ERROR_KIND_CANCELLED: &str = "cancelled";

/// `ctx.extra` 键：向 `OnToolException` / `AfterToolCall` 透出当次工具派发状态。
pub const EXTRA_TOOL_DISPATCHED_KEY: &str = "openjiuwen.tool_dispatched";
/// `ctx.extra` 键：向 `OnToolException` / `AfterToolCall` 透出当次工具阶段。
pub const EXTRA_TOOL_STAGE_KEY: &str = "openjiuwen.tool_stage";

/// 从 `BaseError.details` 解析工具阶段标记。
pub(crate) fn tool_error_stage(err: &BaseError) -> Option<&str> {
    err.details()
        .and_then(|d| d.get(TOOL_STAGE_KEY))
        .and_then(|v| v.as_str())
}

/// 判定工具执行错误发生时是否已进入工具业务函数体。
pub(crate) fn tool_error_dispatched(err: &BaseError) -> bool {
    if let Some(flag) = err
        .details()
        .and_then(|d| d.get(TOOL_DISPATCHED_KEY))
        .and_then(|v| v.as_bool())
    {
        return flag;
    }
    if let Some(stage) = tool_error_stage(err) {
        if matches!(
            stage,
            TOOL_STAGE_INPUT_CONVERSION | TOOL_STAGE_VALIDATION | TOOL_STAGE_NOT_FOUND
        ) {
            return false;
        }
    }
    !matches!(err, BaseError::Validation { .. })
}

/// 已尝试派发但无法确认远端是否执行，禁止据此重放。
pub(crate) const TOOL_STAGE_DISPATCH_UNKNOWN: &str = "dispatch_unknown";

// A2A 已进入远端调用，传输失败不能证明远端没有执行。保留主动取消和明确的派发前错误。
#[cfg(feature = "a2a_remote")]
pub(crate) fn remote_invocation_error(
    call: &ToolCall,
    error: BaseError,
    message: &str,
) -> AbilityExecutionError {
    let inner = if is_cancelled_error(&error) || !tool_error_dispatched(&error) {
        error
    } else {
        remote_dispatch_error(message, true)
    };
    AbilityExecutionError::from_base_error(
        inner,
        ToolMessage::new(call.id.as_deref().unwrap_or(""), message),
    )
}

pub(crate) fn remote_dispatch_error(message: &str, dispatched: bool) -> BaseError {
    let stage = if dispatched {
        TOOL_STAGE_DISPATCH_UNKNOWN
    } else {
        TOOL_STAGE_NOT_FOUND
    };
    build_error_full(
        StatusCode::AgentToolExecutionError,
        message,
        HashMap::new(),
        Some(serde_json::json!({ TOOL_STAGE_KEY: stage, TOOL_DISPATCHED_KEY: dispatched })),
    )
}

/// 仅识别明确标记的调用、回调或工具取消。普通控制流终止不代表用户取消。
pub fn is_cancelled_error(err: &BaseError) -> bool {
    // 终止错误没有 details，协作式取消将同一标记放在 params 中。
    let kind = if err.is_termination() {
        err.params().get(RAIL_ERROR_KIND_KEY)
    } else {
        err.details().and_then(|d| d.get(RAIL_ERROR_KIND_KEY))
    };
    kind.and_then(serde_json::Value::as_str) == Some(RAIL_ERROR_KIND_CANCELLED)
        || tool_error_stage(err) == Some(TOOL_STAGE_CANCELLED)
}

/// 判定 Rail 错误是否为业务主动拒绝（`AbortError`）。
#[cfg(feature = "react_agent")]
pub(crate) fn is_abort_rail_error(err: &BaseError) -> bool {
    err.details()
        .and_then(|d| d.get(RAIL_ERROR_KIND_KEY))
        .and_then(|v| v.as_str())
        == Some(RAIL_ERROR_KIND_ABORT)
}

/// 工具调用的原始结果和供模型读取的消息。
#[derive(Debug, Clone)]
pub struct ToolExecutionEntry {
    pub result: serde_json::Value,
    pub tool_message: Option<ToolMessage>,
}

impl From<ToolExecutionOutcome> for ToolExecutionEntry {
    fn from(outcome: ToolExecutionOutcome) -> Self {
        Self {
            result: outcome.result,
            tool_message: outcome.tool_message,
        }
    }
}

impl From<ToolExecutionEntry> for ToolExecutionOutcome {
    fn from(entry: ToolExecutionEntry) -> Self {
        Self::ok(entry.result, entry.tool_message, true)
    }
}

/// 包含执行状态的详细结果。调用方可区分业务数据中的 error 字段与执行异常。
#[derive(Debug, Clone)]
pub struct ToolExecutionOutcome {
    pub result: serde_json::Value,
    pub tool_message: Option<ToolMessage>,
    /// 工具执行层本身是否失败（Err(BaseError) / 工具不存在 / 非法参数）。
    /// 正常返回 Ok(Value) 时恒为 None，严禁通过 result["error"] 推断异常。
    pub execution_error: Option<Arc<BaseError>>,
    /// 是否已进入工具业务函数体。仅进入 invoke 包装层不算派发。
    /// 机器人动作是否已派发由 Symbiosis 独立记录。
    pub dispatched: bool,
}

impl ToolExecutionOutcome {
    // 旧批量工具接口按 JSON 编码字符串，执行失败时只返回错误对象。
    pub(crate) fn into_legacy_tool_entry(mut self) -> ToolExecutionEntry {
        if let Some(message) = &mut self.tool_message {
            if self.execution_error.is_some() {
                self.result = serde_json::json!({"error": message.content});
            } else if self.result.is_string() {
                message.content = self.result.to_string().into();
            }
        }
        self.into()
    }

    /// 构造正常返回的工具执行条目（`execution_error = None`）。
    pub(crate) fn ok(
        result: serde_json::Value,
        tool_message: Option<ToolMessage>,
        dispatched: bool,
    ) -> Self {
        Self {
            result,
            tool_message,
            execution_error: None,
            dispatched,
        }
    }

    /// 构造被 `BeforeToolCall` 快捷结果跳过的条目（`execution_error = None`, `dispatched = false`）。
    pub(crate) fn skipped(result: serde_json::Value, tool_message: Option<ToolMessage>) -> Self {
        Self {
            result,
            tool_message,
            execution_error: None,
            dispatched: false,
        }
    }

    /// 构造执行层失败的工具条目，显式携带异常与派发状态。
    pub(crate) fn failed(
        result: serde_json::Value,
        tool_message: Option<ToolMessage>,
        error: Arc<BaseError>,
        dispatched: bool,
    ) -> Self {
        Self {
            result,
            tool_message,
            execution_error: Some(error),
            dispatched,
        }
    }
}

impl Default for BaseAbilityManager {
    fn default() -> Self {
        Self::new()
    }
}

/// `impl ToolRegistry for AbilityManager` — mirrors java
/// `AbilityManager implements ToolRegistry`. The operator-framework contract
/// is satisfied trivially: `get_tool_defs` serializes each registered
/// `ToolCard`, `get_tools` returns the per-agent instances (falling back to
/// the global registry where an instance is not per-agent-registered), and
/// `set_tool_description` is the documented no-op (immutable `ToolCard`).
impl ToolRegistry for BaseAbilityManager {
    fn get_tool_defs(&self) -> Vec<serde_json::Value> {
        self.tools
            .values()
            .map(|c| serde_json::to_value(c).unwrap_or(serde_json::Value::Null))
            .collect()
    }

    fn get_tools(&self) -> HashMap<String, Arc<dyn Tool>> {
        // The per-agent instances are the only ones we can return synchronously
        // (the global registry is behind an async `RwLock`). Callers needing
        // global tools resolve them via `execute_single_tool_call`'s fallback.
        self.tool_instances.clone()
    }

    fn set_tool_description(&self, tool_name: &str, description: &str) {
        // Delegate to the documented no-op (immutable ToolCard).
        BaseAbilityManager::set_tool_description(self, tool_name, description);
    }
}

/// `impl ToolExecutor for AbilityManager` — mirrors java
/// `executeAsToolExecutor(toolCallObj, session)`. The operator-framework
/// `ToolExecutor::execute` takes a `Value` tool call (java `Object`) and a
/// `&dyn SessionApi`; this adapter deserializes the value into a `ToolCall`
/// and delegates to `execute_single_tool_call`. Errors are bridged from
/// `AbilityExecutionError` to `BaseError` (the operator contract's error
/// type) via the `From<AbilityExecutionError> for BaseError` impl.
#[async_trait]
impl ToolExecutor for BaseAbilityManager {
    async fn execute(
        &self,
        tool_call: serde_json::Value,
        session: &dyn SessionApi,
    ) -> Result<ToolExecutionResult, BaseError> {
        let tc: ToolCall = serde_json::from_value(tool_call).map_err(|e| {
            build_error(
                StatusCode::AgentToolExecutionError,
                format!("Invalid tool_call value: {}", e),
            )
        })?;
        // The `SessionApi` is a trait object the session layer hands the
        // operator; `execute_single_tool_call` currently takes `Option<&Session>`
        // (the concrete struct) for the documented-unused session thread. We
        // cannot upcast `&dyn SessionApi` to `&Session` generically, so pass
        // `None` — the rust invoke path does not read the session (see the
        // `let _ = session;` in `execute_single_tool_call`).
        let entry = self
            .execute_single_tool_call(&tc, None, None)
            .await
            .map_err(|e| {
                let msg = e.inner().message().to_string();
                build_error(e.inner().status(), msg)
            })?;
        Ok(ToolExecutionResult::new(
            entry.result,
            entry
                .tool_message
                .unwrap_or_else(|| ToolMessage::new("", "")),
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::runner::Runner;

    use super::*;
    use crate::tools::function::LocalFunction;
    use crate::tools::tool_card::ToolCard;

    #[test]
    fn ability_manager_add() {
        let mut mgr = BaseAbilityManager::new();
        let card = ToolCard::new("t1", "search", "search the web");
        let result = mgr.add(card);
        assert!(result.added);
        assert_eq!(result.name, "search");
    }

    #[test]
    fn ability_manager_add_duplicate() {
        let mut mgr = BaseAbilityManager::new();
        let card1 = ToolCard::new("t1", "search", "search");
        let card2 = ToolCard::new("t2", "search", "another search");
        mgr.add(card1);
        let result = mgr.add(card2);
        assert!(!result.added);
        assert_eq!(result.reason, "already exists");
    }

    #[test]
    fn ability_manager_remove() {
        let mut mgr = BaseAbilityManager::new();
        let card = ToolCard::new("t1", "search", "search");
        mgr.add(card);
        assert!(mgr.remove("search"));
    }

    #[test]
    fn ability_manager_list_tool_info() {
        let mut mgr = BaseAbilityManager::new();
        let card = ToolCard::new("t1", "calc", "do math")
            .with_params(serde_json::json!({"type": "object"}));
        mgr.add(card);
        let infos = mgr.list_tool_info();
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].name, "calc");
    }

    #[test]
    fn ability_manager_list() {
        let mut mgr = BaseAbilityManager::new();
        mgr.add(ToolCard::new("t1", "a", ""));
        mgr.add(ToolCard::new("t2", "b", ""));
        let names = mgr.list();
        assert_eq!(names.len(), 2);
    }

    #[tokio::test]
    async fn ability_manager_execute_tool_found() {
        let mut mgr = BaseAbilityManager::new();
        let card = ToolCard::new("echo", "echo", "returns input");
        let func = LocalFunction::new(card, |inputs| Ok(inputs));
        mgr.add_tool(std::sync::Arc::new(func));

        let tc = ToolCall::new("tc1", "echo", "{\"msg\": \"hello\"}");
        let ctx = AgentCallbackContext::new();
        let results = AbilityManager::execute(&mgr, &ctx, &[tc], None, None).await;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].result["msg"], "hello");
    }

    /// Batch-path fall-through: the react loop drives
    /// the batch `execute`, so the remote-card dispatch must fall through on
    /// a registry miss there too — same not-found error as the single-call
    /// path, never silently swallowed.
    #[tokio::test]
    async fn execute_batch_remote_card_registry_miss_falls_through() {
        Runner::global();
        let mut mgr = BaseAbilityManager::new();
        mgr.add_agent(AgentCard::new("a2a-test-remote-miss", "a2a-test-agent", ""));
        let tc = ToolCall::new("tc3", "a2a-test-agent", "{}");
        let ctx = AgentCallbackContext::new();
        let results = AbilityManager::execute(&mgr, &ctx, &[tc], None, None).await;
        assert_eq!(results.len(), 1);
        let error = results[0]
            .result
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or_default();
        assert!(error.contains("not found"), "got: {error}");
    }

    #[tokio::test]
    async fn ability_manager_execute_tool_not_found() {
        // 全局工具注册表为显式初始化（不再随 Runner::global() 惰性创建），
        // 本测试走全局兜底分支，须先初始化。
        Runner::global();
        let mgr = BaseAbilityManager::new();
        let tc = ToolCall::new("tc1", "missing", "{}");
        let ctx = AgentCallbackContext::new();
        let results = AbilityManager::execute(&mgr, &ctx, &[tc], None, None).await;
        assert_eq!(results.len(), 1);
        assert!(results[0].result["error"].is_string());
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
        let mut agent_mgr = BaseAbilityManager::new();
        agent_mgr.add(ToolCard::new("fb1", tool_name, "registered metadata"));

        let tc = ToolCall::new("tc1", tool_name, "{\"msg\": \"from_global\"}");
        let ctx = AgentCallbackContext::new();
        agent_mgr.allow_global_tools(false);
        let denied =
            AbilityManager::execute(&agent_mgr, &ctx, std::slice::from_ref(&tc), None, None).await;
        assert!(
            denied[0].result.get("error").is_some(),
            "isolated manager must not resolve another session's tool"
        );
        agent_mgr.allow_global_tools(true);
        let results = AbilityManager::execute(&agent_mgr, &ctx, &[tc], None, None).await;
        assert_eq!(results.len(), 1);
        // Fallback hit: result is the echoed inputs, NOT a "not found" error
        assert_eq!(
            results[0].result["msg"], "from_global",
            "fallback should invoke the tool"
        );
    }

    #[cfg(feature = "a2a_remote")]
    #[tokio::test]
    async fn remote_failures_preserve_dispatch_and_cancellation_in_both_modes() {
        use crate::remote_agent_access::{
            register_remote_agent, unregister_remote_agent, A2aCapableRemoteAgent,
            RemoteStreamFrame,
        };
        use serde_json::Value;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct Remote {
            calls: AtomicUsize,
        }

        #[async_trait::async_trait]
        impl A2aCapableRemoteAgent for Remote {
            fn agent_id(&self) -> &str {
                "duplex-unconfirmed-action"
            }
            fn is_streaming_enabled(&self) -> bool {
                true
            }
            async fn invoke(
                &self,
                inputs: HashMap<String, Value>,
                _: f64,
            ) -> Result<HashMap<String, Value>, BaseError> {
                self.calls.fetch_add(1, Ordering::SeqCst);
                if inputs.contains_key("cancel") {
                    return Err(build_error_full(
                        StatusCode::ToolExecutionError,
                        "cancelled",
                        HashMap::new(),
                        Some(serde_json::json!({RAIL_ERROR_KIND_KEY: RAIL_ERROR_KIND_CANCELLED})),
                    ));
                }
                if inputs.contains_key("reject") {
                    return Err(build_error_full(
                        StatusCode::ToolExecutionError,
                        "bad input",
                        HashMap::new(),
                        Some(serde_json::json!({"tool_stage": "validation"})),
                    ));
                }
                Err(build_error(
                    StatusCode::AgentToolExecutionError,
                    "response lost",
                ))
            }
            async fn invoke_streaming(
                &self,
                inputs: HashMap<String, Value>,
                _: futures::channel::mpsc::Sender<RemoteStreamFrame>,
            ) -> Result<HashMap<String, Value>, BaseError> {
                self.invoke(inputs, 0.0).await
            }
            async fn cancel_remote_task(&self, _: &str) -> Result<bool, BaseError> {
                Ok(false)
            }
            async fn stop(&self) -> Result<(), BaseError> {
                Ok(())
            }
        }

        let remote = Arc::new(Remote {
            calls: AtomicUsize::new(0),
        });
        let id = remote.agent_id();
        let mut manager = BaseAbilityManager::new();
        manager.add_agent(AgentCard::new(id, id, ""));
        register_remote_agent(id, remote.clone());
        for (args, detail) in [
            ("{}", "response lost"),
            (r#"{"cancel":true}"#, "cancelled"),
            (r#"{"reject":true}"#, "bad input"),
        ] {
            let call = ToolCall::new("call", id, args);
            let calls = std::slice::from_ref(&call);
            let ctx = AgentCallbackContext::new();
            let before = remote.calls.load(Ordering::SeqCst);
            let entries = manager.execute_detailed(&ctx, calls, None, None).await;
            assert_eq!(remote.calls.load(Ordering::SeqCst), before + 1);
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].dispatched, detail != "bad input");
            let error = entries[0].execution_error.as_deref().unwrap();
            assert_eq!(is_cancelled_error(error), detail == "cancelled");
            if detail == "response lost" {
                assert_eq!(tool_error_stage(error), Some(TOOL_STAGE_DISPATCH_UNKNOWN));
            } else {
                assert_eq!(error.status(), StatusCode::ToolExecutionError);
                assert_eq!(error.message(), detail);
            }

            let legacy = manager
                .execute_single_tool_call(&call, None, None)
                .await
                .unwrap_err();
            let expected = format!("Remote A2A agent invocation failed: {detail}");
            let legacy_entries = AbilityManager::execute(&manager, &ctx, calls, None, None).await;
            assert_eq!(
                legacy_entries[0].result,
                serde_json::json!({"error": expected})
            );

            // 基础管理器只走普通调用，流式消费者单独校验相同的远端错误转换。
            let (tx, _rx) = futures::channel::mpsc::channel(1);
            let stream_error = remote
                .invoke_streaming(serde_json::from_str(args).unwrap(), tx)
                .await
                .unwrap_err();
            let stream_message = format!("Agent execution error: {}", stream_error.message());
            let streamed = remote_invocation_error(&call, stream_error, &stream_message);
            assert_eq!(
                tool_error_dispatched(&streamed.inner),
                entries[0].dispatched
            );
            assert_eq!(is_cancelled_error(&streamed.inner), detail == "cancelled");
            assert_eq!(tool_error_stage(&streamed.inner), tool_error_stage(error));
            assert_eq!(streamed.inner.status(), error.status());
            if detail != "response lost" {
                assert_eq!(streamed.inner.message(), detail);
            }
            for (failure, message) in [
                (legacy, expected),
                (
                    legacy_execution_error(streamed),
                    format!("Agent execution error: {detail}"),
                ),
            ] {
                assert_eq!(failure.inner.status(), StatusCode::AgentToolExecutionError);
                assert_eq!(failure.inner.message(), message);
                assert!(failure.inner.details().is_none());
                assert_eq!(failure.tool_message.content, message);
                assert_eq!(failure.tool_message.tool_call_id, "call");
            }
            assert_eq!(remote.calls.load(Ordering::SeqCst), before + 4);
        }
        unregister_remote_agent(id);
    }

    #[tokio::test]
    async fn resolved_failure_cannot_be_treated_as_an_unstarted_tool() {
        let mut manager = BaseAbilityManager::new();
        manager.allow_global_tools(false);
        let card = ToolCard::new("action", "action", "fails after dispatch");
        manager.add_tool(Arc::new(LocalFunction::new(card, |args| {
            if args["remote"] == true {
                Err(remote_dispatch_error("no response", true))
            } else {
                Err(build_error(StatusCode::ToolExecutionError, "no response"))
            }
        })));
        let calls = [
            ToolCall::new("local", "action", "{}"),
            ToolCall::new("remote", "action", r#"{"remote":true}"#),
            ToolCall::new("missing", "missing", "{}"),
        ];
        let entries = manager
            .execute_detailed(&AgentCallbackContext::new(), &calls, None, None)
            .await;
        let [local, remote, missing] = entries.as_slice() else {
            panic!("expected one outcome per call");
        };
        assert!(local.dispatched);
        assert_eq!(
            local.execution_error.as_ref().unwrap().message(),
            "no response"
        );
        assert!(remote.dispatched);
        assert_eq!(
            remote.execution_error.as_deref().and_then(tool_error_stage),
            Some(TOOL_STAGE_DISPATCH_UNKNOWN)
        );
        assert!(!missing.dispatched);
        assert_eq!(
            missing
                .execution_error
                .as_deref()
                .and_then(tool_error_stage),
            Some(TOOL_STAGE_NOT_FOUND)
        );
    }

    #[tokio::test]
    async fn tool_policy_observes_global_instances_for_direct_and_late_registration() {
        let id = "duplex_policy_registry_id";
        let mut actual = ToolCard::new(id, id, "");
        actual.properties = serde_json::json!({"parallel_safe": false});
        let registry = Runner::global();
        registry
            .write()
            .await
            .add_tool(Arc::new(LocalFunction::new(actual, Ok)), false);
        let mut manager = BaseAbilityManager::new();
        let by_id = ToolCall::new("one", id, "{}");
        assert!(!manager.tool_policy(&by_id).unwrap().0);
        manager.add(ToolCard::new(id, "late_alias", ""));
        let Some(Ability::Tool(alias)) = manager.get_ability("late_alias") else {
            panic!("missing registered alias");
        };
        // 双工工具按卡片 ID 解析实际实例，后注册的别名不能放宽该实例的并行约束。
        assert!(!global_tool_policy(alias.id(), Some(&alias)).0);
        registry
            .write()
            .await
            .remove_tool(id, &[], crate::common::TagMatchStrategy::All, true)
            .unwrap();
    }

    #[tokio::test]
    async fn tool_policy_does_not_relax_global_or_local_restrictions() {
        let name = "global_tool_policy_test";
        let mut card = ToolCard::new(name, name, "");
        card.properties = serde_json::json!({"parallel_safe": false, "resource_key": "camera"});
        let call = ToolCall::new("id", name, "{}");
        let mut manager = BaseAbilityManager::new();
        let registry = Runner::global();
        let mut guard = registry.write().await;
        guard.add_tool(Arc::new(LocalFunction::new(card, Ok)), false);
        // 同步策略查询不能等待注册表写锁，查询失败时也不能放行并行。
        assert_eq!(manager.tool_policy(&call).unwrap(), (false, None));
        drop(guard);

        manager.add(ToolCard::new(name, name, ""));
        assert!(!manager.tool_policy(&call).unwrap().0);
        manager.allow_global_tools(false);
        assert_eq!(manager.tool_policy(&call).unwrap(), (true, None));
        let mut local = ToolCard::new(name, name, "");
        local.properties = serde_json::json!({"resource_key": "local"});
        manager.add_tool(Arc::new(LocalFunction::new(local, Ok)));
        manager.allow_global_tools(true);
        assert_eq!(
            manager.tool_policy(&call).unwrap(),
            (true, Some("local".into()))
        );
    }

    // -----------------------------------------------------------------------
    // New Step-2 tests: multi-ability maps, parse_tool_args, execute_single.
    // -----------------------------------------------------------------------

    #[test]
    fn add_ability_workflow_and_mcp_store_opaque_values() {
        let mut mgr = BaseAbilityManager::new();
        let wf = serde_json::json!({"id": "wf1", "name": "my_workflow"});
        let mcp = serde_json::json!({"serverName": "github", "serverId": "gh1"});
        let r1 = mgr.add_workflow(wf);
        let r2 = mgr.add_mcp_server(mcp);
        assert!(r1.added);
        assert_eq!(r1.name, "my_workflow");
        assert!(r2.added);
        assert_eq!(r2.name, "github");
        // get_ability round-trips the opaque values.
        assert!(matches!(
            mgr.get_ability("my_workflow"),
            Some(Ability::Workflow(_))
        ));
        assert!(matches!(mgr.get_ability("github"), Some(Ability::Mcp(_))));
    }

    /// Sub-agent cards must surface in the LLM tool list: an
    /// exposed remote capability invisible to `list_tool_info` can never be
    /// selected — this is the base counterpart of the duplex inbox listing.
    #[test]
    fn list_tool_info_includes_agent_cards() {
        let mut mgr = BaseAbilityManager::new();
        mgr.add(ToolCard::new("t1", "local_tool", "a local tool"));
        mgr.add_agent(AgentCard::new(
            "a1",
            "remote-agent-x",
            "a remote capability",
        ));
        let infos = AbilityManager::list_tool_info(&mgr);
        let names: Vec<&str> = infos.iter().map(|i| i.name.as_str()).collect();
        assert!(
            names.contains(&"local_tool"),
            "local tool listed: {names:?}"
        );
        assert!(
            names.contains(&"remote-agent-x"),
            "agent card listed: {names:?}"
        );
    }

    /// A same-name local tool shadows the agent card in the listing —
    /// matching `get_ability`'s tools-first lookup and the dispatch
    /// fall-through semantics.
    #[test]
    fn list_tool_info_same_name_local_tool_wins() {
        let mut mgr = BaseAbilityManager::new();
        mgr.add(ToolCard::new("x", "clash", "local"));
        mgr.add_agent(AgentCard::new("a1", "clash", "remote"));
        let infos = AbilityManager::list_tool_info(&mgr);
        assert_eq!(infos.len(), 1, "same name listed once: {infos:?}");
        assert_eq!(infos[0].description, "local");
    }

    #[test]
    fn add_agent_card_round_trips() {
        let mut mgr = BaseAbilityManager::new();
        let card = AgentCard::new("a1", "sub_agent", "a sub-agent");
        let r = mgr.add_agent(card);
        assert!(r.added);
        assert_eq!(r.name, "sub_agent");
        assert!(matches!(
            mgr.get_ability("sub_agent"),
            Some(Ability::Agent(_))
        ));
    }

    #[test]
    fn remove_ability_across_all_maps() {
        let mut mgr = BaseAbilityManager::new();
        mgr.add(ToolCard::new("t1", "tool_a", ""));
        mgr.add_workflow(serde_json::json!({"name": "wf_a"}));
        mgr.add_agent(AgentCard::new("a1", "agent_a", ""));
        mgr.add_mcp_server(serde_json::json!({"serverName": "mcp_a"}));

        assert!(mgr.remove_ability("tool_a"));
        assert!(mgr.remove_ability("wf_a"));
        assert!(mgr.remove_ability("agent_a"));
        assert!(mgr.remove_ability("mcp_a"));
        assert!(!mgr.remove_ability("missing"));
    }

    #[test]
    fn list_all_returns_every_kind() {
        let mut mgr = BaseAbilityManager::new();
        mgr.add(ToolCard::new("t1", "tool_a", ""));
        mgr.add_workflow(serde_json::json!({"name": "wf_a"}));
        mgr.add_agent(AgentCard::new("a1", "agent_a", ""));
        mgr.add_mcp_server(serde_json::json!({"serverName": "mcp_a"}));
        let all = mgr.list_all();
        assert_eq!(all.len(), 4);
        // At least one of each kind.
        assert!(all.iter().any(|a| matches!(a, Ability::Tool(_))));
        assert!(all.iter().any(|a| matches!(a, Ability::Workflow(_))));
        assert!(all.iter().any(|a| matches!(a, Ability::Agent(_))));
        assert!(all.iter().any(|a| matches!(a, Ability::Mcp(_))));
    }

    #[test]
    fn parse_tool_args_handles_strict_json() {
        let v = parse_tool_args(r#"{"a": 1, "b": "x"}"#);
        assert_eq!(v["a"], 1);
        assert_eq!(v["b"], "x");
    }

    #[test]
    fn parse_tool_args_normalizes_python_literals() {
        // Python-like: None/True/False + single quotes.
        let v = parse_tool_args("{'a': None, 'b': True, 'c': False}");
        assert_eq!(v["a"], serde_json::Value::Null);
        assert_eq!(v["b"], true);
        assert_eq!(v["c"], false);
    }

    #[test]
    fn parse_tool_args_empty_returns_empty_object() {
        let v = parse_tool_args("");
        assert!(v.as_object().map(|m| m.is_empty()).unwrap_or(false));
        let v = parse_tool_args("   ");
        assert!(v.as_object().map(|m| m.is_empty()).unwrap_or(false));
    }

    #[test]
    fn normalize_python_like_json_substitutes_literals() {
        let n = normalize_python_like_json("{'a': None, 'b': True}");
        assert_eq!(n, r#"{"a": null, "b": true}"#);
    }

    #[tokio::test]
    async fn execute_single_tool_call_invokes_per_agent_instance() {
        let mut mgr = BaseAbilityManager::new();
        let card = ToolCard::new("echo", "echo", "returns input");
        let func = LocalFunction::new(card, |inputs| Ok(inputs));
        mgr.add_tool(std::sync::Arc::new(func));

        let tc = ToolCall::new("tc1", "echo", r#"{"msg": "hi"}"#);
        let entry = mgr.execute_single_tool_call(&tc, None, None).await.unwrap();
        assert_eq!(entry.result["msg"], "hi");
        assert_eq!(entry.tool_message.unwrap().tool_call_id, "tc1");
    }

    #[tokio::test]
    async fn legacy_results_use_json_and_detailed_results_keep_plain_text() {
        let mut manager = BaseAbilityManager::new();
        let card = ToolCard::new("echo", "echo", "returns plain text");
        manager.add_tool(Arc::new(LocalFunction::new(card, |_| Ok("hello".into()))));
        let call = ToolCall::new("id", "echo", "{}");
        let single = manager
            .execute_single_tool_call(&call, None, None)
            .await
            .unwrap();
        let ctx = AgentCallbackContext::new();
        let mut batch =
            AbilityManager::execute(&manager, &ctx, std::slice::from_ref(&call), None, None).await;
        for entry in [single, batch.pop().unwrap()] {
            assert_eq!(entry.result, "hello");
            assert_eq!(entry.tool_message.unwrap().content, r#""hello""#);
        }
        let mut detailed = manager.execute_detailed(&ctx, &[call], None, None).await;
        assert_eq!(
            detailed.pop().unwrap().tool_message.unwrap().content,
            "hello"
        );
    }

    #[tokio::test]
    async fn execute_single_tool_call_not_found_yields_ability_error() {
        // 同上：先初始化全局注册表再走全局兜底分支。
        Runner::global();
        let mgr = BaseAbilityManager::new();
        let tc = ToolCall::new("tc1", "nope", "{}");
        let err = mgr
            .execute_single_tool_call(&tc, None, None)
            .await
            .unwrap_err();
        assert!(err.inner().message().contains("not found"));
        // The error carries a ToolMessage with the matching tool_call_id.
        assert_eq!(err.tool_message().tool_call_id, "tc1");
    }

    /// Remote-agent card dispatch fall-through: a
    /// sub-agent card whose id is NOT in the remote-agent registry must fall
    /// through to the tool resolution below and surface the same not-found
    /// error — the dispatch branch never swallows a local-name miss.
    #[tokio::test]
    async fn execute_single_tool_call_remote_card_registry_miss_falls_through() {
        Runner::global();
        let mut mgr = BaseAbilityManager::new();
        mgr.add_agent(AgentCard::new("a2a-test-remote-miss", "a2a-test-agent", ""));
        let tc = ToolCall::new("tc2", "a2a-test-agent", "{}");
        let err = mgr
            .execute_single_tool_call(&tc, None, None)
            .await
            .unwrap_err();
        assert!(err.inner().message().contains("not found"));
        assert_eq!(err.tool_message().tool_call_id, "tc2");
    }

    /// `impl ToolRegistry` returns the per-agent instances from `get_tools`.
    #[test]
    fn tool_registry_get_tools_returns_per_agent_instances() {
        let mut mgr = BaseAbilityManager::new();
        let card = ToolCard::new("echo", "echo", "returns input");
        let func = LocalFunction::new(card, |inputs| Ok(inputs));
        mgr.add_tool(std::sync::Arc::new(func));
        let tools = ToolRegistry::get_tools(&mgr);
        assert!(tools.contains_key("echo"));
    }

    /// `impl ToolExecutor` deserializes a `Value` tool call and dispatches.
    #[tokio::test]
    async fn tool_executor_dispatches_value_tool_call() {
        let mut mgr = BaseAbilityManager::new();
        let card = ToolCard::new("echo", "echo", "returns input");
        let func = LocalFunction::new(card, |inputs| Ok(inputs));
        mgr.add_tool(std::sync::Arc::new(func));

        // A minimal session-api stub (the execute path ignores the session).
        struct NopSession;
        impl SessionApi for NopSession {
            fn get_session_id(&self) -> &str {
                "nop"
            }
            fn get_state(&self, _key: &str) -> Option<serde_json::Value> {
                None
            }
            fn update_state(
                &self,
                _state: &std::collections::HashMap<String, serde_json::Value>,
            ) -> Result<(), BaseError> {
                Ok(())
            }
        }
        let tc = serde_json::json!({"id": "tc1", "name": "echo", "arguments": r#"{"msg": "v"}"#});
        let result = ToolExecutor::execute(&mgr, tc, &NopSession).await.unwrap();
        assert_eq!(result.result["msg"], "v");
    }
}
