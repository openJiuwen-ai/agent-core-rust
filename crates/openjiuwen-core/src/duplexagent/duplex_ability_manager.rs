//! Duplex `AbilityManager` with optional parallel tool execution per batch and
//! the mcp.task direct-connection chain.
//!
//! Rust port of Java `com.openjiuwen.core.duplexagent.DuplexAbilityManager`
//! (`extends AbilityManager implements McpAsyncTaskResultSinkSource`). Rust has
//! no inheritance, so this composes a [`BaseAbilityManager`] (the registry:
//! `add`/`add_tool`/`get_ability`/`list_all`/...) and implements the
//! [`AbilityManager`] trait (Chunk A seam) for the three polymorphic methods
//! (`list_tool_info`/`execute`/`execute_single_tool_call`). The mcp.task
//! direct-connection chain (`resolve_duplex_mcp_tool`/`assemble_tool_kwargs`/
//! `invoke_tool_direct`) lets the duplex path call MCP tools **directly in the
//! rust layer** - no java `RustTaskMcpClient` reflection bridge. An [`McpTool`]
//! is wrapped once (cached) into an [`AsyncMcpTool`] backed by a [`McpTaskClient`],
//! so `tools/call` carries `_meta` and (when task support is required) the
//! step-wise task RPC runs against the same rust MCP kernel.
//!
//! ## Faithful deferrals (documented)
//! - **a2a streaming branch** (`executeSingleToolCallWithA2a` -> `A2aCapableRemoteAgent`
//!   streaming): remote AgentCard abilities are sunk as `JniCallbackTool` /
//!   `LocalFunction` wrappers that call `invokeStreaming` on the Java
//!   `StreamingRemoteAgent` (direct `A2ARemoteClient` poll). Mid-flight frames
//!   reach the SA tool column via `remote_tool_column_bridge` (process-scoped
//!   mutex bound in `ReactLoop.invoke_tools`) + `JniRemoteToolColumn`. The
//!   Java thin-shell `DuplexAbilityManager.executeSingleToolCallWithA2a` covers
//!   the java-legacy execute path.
//! - **controller / session kwargs**: `AsyncTaskKwargs.controller`
//!   (`Arc<DuplexController>`) and `session` (`Arc<TaskScopedAgentSessionApi>`)
//!   cannot be obtained from the `&dyn AgentRef` / `&Session` the execute surface
//!   holds. Direct-mode `tools/call` works without them; task-mode (media-agent /
//!   `taskSupport=required`) errors until controller wiring is added.
//! - **rail firer (B5b)**: `RailExecutor` is invoked with the host agent's
//!   callback manager as the firer (extracted from `tool_ctx.agent` ->
//!   `as_base_agent()`), so `BeforeToolCall`/`AfterToolCall`/`OnToolException`
//!   rails dispatch when rails are registered on the duplex agent.
//! - **extra / force-finish propagation**: java merges `toolCtx.extra` /
//!   `forceFinish` back into the parent `ctx`; the `execute` trait surface is
//!   `&AgentCallbackContext` (immutable), so cross-ctx propagation is deferred.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::common::exception::BaseError;
use crate::context_engine::engine::ContextEngine;
use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink_source::McpAsyncTaskResultSinkSource;
use crate::duplexagent::async_tasks::tool::async_mcp_tool::{AsyncMcpTool, AsyncTaskKwargs};
use crate::duplexagent::base::duplex_host_agent::DuplexHostAgent;
use crate::duplexagent::delegation::delegation_tool_args_util;
use crate::duplexagent::delegation::PendingRemoteDelegation;
use crate::duplexagent::schema::keys::InFlightDelegationKeys;
use crate::foundation::llm::message::ToolMessage;
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::tool::mcp::task::mcp_task_tool_card::upgrade;
use crate::foundation::tool::mcp::task::{McpTaskClient, McpTaskClientCapabilities};
use crate::foundation::tool::mcp::McpServerConfig;
use crate::foundation::tool::tool_card::{Tool, ToolCard};
use crate::foundation::tool::tool_info::ToolInfo;
use crate::runner::base::TagMatchStrategy;
use crate::runner::resource::ResourceMgr;
use crate::runner::runner::Runner;
use crate::session::session::Session;
use crate::single_agent::ability::{
    parse_tool_args, Ability, AbilityManager, AddAbilityResult, BaseAbilityManager,
    ToolExecutionEntry,
};
use crate::single_agent::ability_execution_error::AbilityExecutionError;
use crate::single_agent::agent_card::AgentCard;
use crate::single_agent::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, AgentRef, RailError,
    RailExecutor, RailOutcome, SessionRef, ToolCallInputsWithMeta,
};

/// `_skip_tool` extra key (java `ctx.getExtra().get("_skip_tool")`).
const SKIP_TOOL_EXTRA_KEY: &str = "_skip_tool";

/// Fill missing remote-agent tool args that Java rails normally inject before
/// dispatch (`DemoRemoteAgentArgsRail` subtask→query / `deviceId`,
/// `RemoteAgentDelegationRail` sticky `conversation_id`). No-op for non-`*-agent`
/// tools. JNI BeforeToolCall rails mutate a Java-side copy that is not written
/// back into Rust tool args — these defaults keep the A2A wire path aligned.
fn apply_remote_agent_arg_defaults(tool_call: &mut ToolCall, session: Option<&dyn SessionRef>) {
    if !tool_call.name.ends_with("-agent") {
        return;
    }
    let mut args = delegation_tool_args_util::parse_args(&tool_call.arguments);

    let has_query = args
        .get("query")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !has_query {
        if let Some(subtask) = args
            .get("subtask")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.insert("query".to_string(), Value::String(subtask.to_string()));
        }
    }

    let has_conversation_id = args
        .get("conversation_id")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !has_conversation_id {
        if let Some(session_id) = session
            .and_then(|s| s.as_agent_session_api())
            .map(|s| s.session_id().to_string())
            .filter(|s| !s.trim().is_empty())
        {
            let child =
                PendingRemoteDelegation::build_child_conversation_id(&session_id, &tool_call.name);
            args.insert("conversation_id".to_string(), Value::String(child));
        }
    }

    // Mirror DemoRemoteAgentArgsRail: fill deviceId from session env when the
    // LLM omitted it (required for DA Context Hub / metadata on A2A outbound).
    let has_device_id = args
        .get("deviceId")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if !has_device_id {
        if let Some(device_id) = session
            .and_then(|s| s.as_agent_session_api())
            .and_then(|s| s.get_env("deviceId"))
            .and_then(|v| match v {
                Value::String(s) => {
                    let t = s.trim().to_string();
                    if t.is_empty() {
                        None
                    } else {
                        Some(t)
                    }
                }
                other => {
                    let t = other
                        .as_str()
                        .map(|s| s.trim().to_string())
                        .unwrap_or_else(|| other.to_string());
                    let t = t.trim().trim_matches('"').to_string();
                    if t.is_empty() {
                        None
                    } else {
                        Some(t)
                    }
                }
            })
        {
            args.insert("deviceId".to_string(), Value::String(device_id));
        }
    }

    tool_call.arguments = delegation_tool_args_util::to_json(&args);
}

/// Duplex `AbilityManager` with optional parallel tool execution and the
/// mcp.task direct-connection chain.
pub struct DuplexAbilityManager {
    /// The base registry. Registration surface stays on `BaseAbilityManager`
    /// per the Chunk A seam (`add`/`add_tool`/`get_ability`/`list_all`/...).
    base: BaseAbilityManager,
    parallel_tool_execution_enabled: bool,
    /// Interior-mutable so JNI can install the demo async SSE sink via `&self`
    /// (Arc shared DuplexReActAgent cannot `Arc::get_mut` after init).
    mcp_async_task_result_sink: Mutex<Option<Arc<dyn McpAsyncTaskResultSink>>>,
    mcp_async_task_prompt_config: McpAsyncTaskPromptConfig,
    /// Cache of duplex `AsyncMcpTool` wrappers keyed by tool card id (java
    /// `ConcurrentHashMap<String, AsyncMcpTool> duplexMcpToolCache`).
    duplex_mcp_tool_cache: Mutex<HashMap<String, Arc<AsyncMcpTool>>>,
    /// Late-registered tool cards (schema only) added via the JNI `&self` path
    /// (2c-β-4: `add_tool_shared`). Same `Arc::get_mut` impedance as
    /// [`crate::duplexagent::react::react_controller_agent::DuplexReActAgent::register_rail_shared`]
    /// — the `init()`-stashed `Weak` back-refs block `&mut self.add`, so a
    /// shared inbox under a `Mutex` is the only reachable write path. Drained as
    /// a snapshot by [`list_tool_info`] (merged with `base`). Tool *instances*
    /// stay on the java `Runner.resourceMgr()`; dispatch bridge is a later cut.
    shared_tool_cards: Mutex<HashMap<String, ToolCard>>,
}

impl DuplexAbilityManager {
    /// Mirror Java `DuplexAbilityManager` (no-arg ctor). The java static block
    /// `McpTaskClientRegistrar.ensureRegistered()` is the reflection bridge this
    /// port removes - rust uses [`McpTaskClient`] directly.
    pub fn new() -> Self {
        Self {
            base: BaseAbilityManager::new(),
            parallel_tool_execution_enabled: false,
            mcp_async_task_result_sink: Mutex::new(None),
            mcp_async_task_prompt_config: McpAsyncTaskPromptConfig::default(),
            duplex_mcp_tool_cache: Mutex::new(HashMap::new()),
            shared_tool_cards: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_mcp_async_task_result_sink(
        &mut self,
        sink: Option<Arc<dyn McpAsyncTaskResultSink>>,
    ) {
        *self
            .mcp_async_task_result_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = sink;
    }

    /// Shared (`&self`) install path for JNI after the agent Arc is registered.
    pub fn set_mcp_async_task_result_sink_shared(
        &self,
        sink: Option<Arc<dyn McpAsyncTaskResultSink>>,
    ) {
        *self
            .mcp_async_task_result_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = sink;
    }

    pub fn get_mcp_async_task_result_sink(&self) -> Option<Arc<dyn McpAsyncTaskResultSink>> {
        self.mcp_async_task_result_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_mcp_async_task_prompt_config(&mut self, prompt_config: McpAsyncTaskPromptConfig) {
        self.mcp_async_task_prompt_config = prompt_config;
    }

    pub fn get_mcp_async_task_prompt_config(&self) -> &McpAsyncTaskPromptConfig {
        &self.mcp_async_task_prompt_config
    }

    pub fn is_parallel_tool_execution_enabled(&self) -> bool {
        self.parallel_tool_execution_enabled
    }

    pub fn set_parallel_tool_execution_enabled(&mut self, enabled: bool) {
        self.parallel_tool_execution_enabled = enabled;
    }

    /// Read-only access to the base registry (for hosts that compose a duplex
    /// manager and need the underlying `BaseAbilityManager`).
    pub fn base(&self) -> &BaseAbilityManager {
        &self.base
    }

    /// Mutable access to the base registry (mirrors [`base`] for hosts that
    /// need `&mut`, e.g. `BaseAgent::ability_manager_mut`).
    pub fn base_mut(&mut self) -> &mut BaseAbilityManager {
        &mut self.base
    }

    // --- registration surface: thin forwarders to the base registry --------

    pub fn add(&mut self, card: ToolCard) -> AddAbilityResult {
        self.base.add(card)
    }

    /// `&self` variant of [`Self::add`] for the duplex JNI late-registration
    /// path. The duplex registry stores `Arc<DuplexReActAgent>` with no
    /// inner `Mutex`, so the `&mut self.add` trait path is served by `take` +
    /// `Arc::get_mut` + re-insert — but `init()` stashed a `Weak` back-ref into
    /// the controller's executor/handler (cycle break), and `Arc::get_mut`
    /// returns `None` while any `Weak` points at the `Arc` (regardless of
    /// `strong_count`), so `&mut self` is unreachable at registration time.
    /// This entry stores the card's schema under the internal-`Mutex` inbox;
    /// [`Self::list_tool_info`] drains a snapshot (merged with `base`) so the
    /// LLM sees the tool. Tool *instances* are not bridged here — they stay on
    /// the java `Runner.resourceMgr()`; dispatch bridge is a later cut.
    pub fn add_tool_shared(&self, card: ToolCard) {
        let key = if !card.name().is_empty() {
            card.name().to_string()
        } else {
            card.id().to_string()
        };
        let mut shared = self
            .shared_tool_cards
            .lock()
            .expect("shared_tool_cards lock poisoned");
        shared.insert(key, card);
    }

    pub fn add_tool(&mut self, tool: Arc<dyn Tool>) -> AddAbilityResult {
        self.base.add_tool(tool)
    }
    pub fn add_agent(&mut self, card: AgentCard) -> AddAbilityResult {
        self.base.add_agent(card)
    }
    pub fn add_workflow(&mut self, workflow: Value) -> AddAbilityResult {
        self.base.add_workflow(workflow)
    }
    pub fn add_mcp_server(&mut self, config: McpServerConfig) -> AddAbilityResult {
        self.base
            .add_mcp_server(serde_json::to_value(&config).unwrap_or(Value::Null))
    }
    pub fn get_ability(&self, name: &str) -> Option<Ability> {
        self.base.get_ability(name)
    }
    pub fn list_all(&self) -> Vec<Ability> {
        self.base.list_all()
    }
    pub fn set_context_engine(&mut self, engine: Option<ContextEngine>) {
        self.base.set_context_engine(engine);
    }

    // --- execute helpers ----------------------------------------------------

    /// Build a per-tool callback context mirroring Java `buildToolContext`:
    /// clone the parent ctx, seed `inputs` with a `ToolCallInputsWithMeta` built
    /// from the single tool call, and copy `extra`.
    fn build_tool_context<'a>(
        ctx: &AgentCallbackContext<'a>,
        single_tool_call: &ToolCall,
        extra: HashMap<String, Value>,
    ) -> AgentCallbackContext<'a> {
        let mut tool_ctx = AgentCallbackContext::new();
        tool_ctx.agent = ctx.agent;
        tool_ctx.event = ctx.event;
        tool_ctx.inputs =
            serde_json::to_value(ToolCallInputsWithMeta::from_tool_call(single_tool_call))
                .unwrap_or(Value::Null);
        tool_ctx.config = ctx.config.clone();
        tool_ctx.session = ctx.session;
        tool_ctx.context = ctx.context;
        tool_ctx.extra = extra;
        tool_ctx.steering = ctx.steering;
        tool_ctx
    }

    /// Mirror Java `runSingleToolCall`: run the railed single-tool call, write
    /// result/msg + response_meta back into `tool_ctx.inputs`, then fold the
    /// result into a `ToolExecutionEntry` (honoring `SUPPRESS_TOOL_RESULT`).
    async fn run_single_tool_call<'a>(
        &self,
        tool_ctx: &mut AgentCallbackContext<'a>,
        single_tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> ToolExecutionEntry {
        let invoke_kwargs = self.assemble_tool_kwargs(session, Some(&*tool_ctx)).await;
        let response_sink = invoke_kwargs.response_meta_sink.clone();
        // JNI BeforeToolCall rails (DemoRemoteAgentArgsRail / RemoteAgentDelegationRail)
        // mutate a Java-side ToolCallInputs copy that is not written back into
        // `tool_ctx.inputs`, and the body below cannot re-read mutated args.
        // Apply the same sticky-conversation + subtask→query defaults here so
        // multi-turn remote DA resume (e.g. navi 「第一个」) keeps working on
        // the rust thin-shell path.
        let mut effective_call = single_tool_call.clone();
        apply_remote_agent_arg_defaults(&mut effective_call, tool_ctx.session);

        // Railed body: BEFORE_TOOL_CALL + ON_TOOL_EXCEPTION around dispatch.
        // AFTER_TOOL_CALL is fired *after* writeback so Java rails
        // (`RemoteAgentDelegationRail`) see `inputs.toolResult` (Map) — matching
        // Java `railedExecuteSingleToolCall` which sets toolResult before after.
        // The body cannot borrow `tool_ctx` while `RailExecutor` holds `&mut`.
        // B5b: bind the host agent's callback manager as the RailExecutor firer.
        let firer: Option<&dyn AgentCallbackFirer> = tool_ctx
            .agent
            .and_then(|a| a.as_base_agent())
            .map(|b| b.agent_callback_manager() as &dyn AgentCallbackFirer);
        let outcome = RailExecutor::execute(
            tool_ctx,
            Some(AgentCallbackEvent::BeforeToolCall),
            None, // AfterToolCall deferred until tool_result is on inputs
            Some(AgentCallbackEvent::OnToolException),
            firer,
            || {
                let call = effective_call.clone();
                let kwargs = invoke_kwargs.clone();
                async move {
                    let entry = self
                        .dispatch_with_kwargs(&call, session, tag, &kwargs)
                        .await;
                    Ok::<ToolExecutionEntry, RailError>(entry)
                }
            },
        )
        .await;

        // `finally`: clear `_skip_tool` (java removes it after the railed call).
        tool_ctx.extra.remove(SKIP_TOOL_EXTRA_KEY);

        let entry = match outcome {
            Ok(RailOutcome::Ok(e)) => e,
            Ok(RailOutcome::Skipped) => {
                // Force-finish requested before the body — still fire after so
                // rails see the skip (tool_result remains null).
                tool_ctx
                    .fire(AgentCallbackEvent::AfterToolCall, firer)
                    .await;
                return ToolExecutionEntry {
                    result: Value::Null,
                    tool_message: None,
                };
            }
            Err(rail_err) => {
                let msg = rail_err.message();
                log::error!(
                    "Ability execution error for tool {}: {}",
                    single_tool_call.name,
                    msg
                );
                // Mirror RailExecutor finally: after on exception path.
                tool_ctx
                    .fire(AgentCallbackEvent::AfterToolCall, firer)
                    .await;
                return error_entry(single_tool_call, &msg);
            }
        };

        // Write result/msg + response_meta back into `tool_ctx.inputs` BEFORE
        // AfterToolCall (Java RemoteAgentDelegationRail needs the Map).
        // `tool_msg` MUST be a ToolMessage-shaped object (not a bare string):
        // JNI `JniDuplexReActAgent.parseInputs` deserializes into Java
        // `ToolCallInputs.toolMsg: ToolMessage`. A JSON string there makes
        // GSON fail → inputs=null → every after* rail silently no-ops
        // (no `[RAIL] after tool call`, no skipU*).
        if let Ok(mut inputs) =
            serde_json::from_value::<ToolCallInputsWithMeta>(tool_ctx.inputs.clone())
        {
            inputs.base.tool_result = Some(entry.result.clone());
            if let Some(tm) = &entry.tool_message {
                inputs.base.tool_msg = serde_json::to_value(tm).ok().or_else(|| {
                    Some(serde_json::json!({
                        "role": "tool",
                        "content": tm.content.clone(),
                        "tool_call_id": tm.tool_call_id,
                        "name": tm.name,
                    }))
                });
            }
            if let Some(sink) = &response_sink {
                let meta = sink.lock().unwrap().clone();
                if !meta.is_empty() {
                    inputs.tool_response_meta = Some(meta);
                }
            }
            tool_ctx.inputs = serde_json::to_value(&inputs).unwrap_or(Value::Null);
        }

        tool_ctx
            .fire(AgentCallbackEvent::AfterToolCall, firer)
            .await;

        // JNI rails mutate a Java-side ctx copy; pull force-finish / suppress
        // back onto this tool_ctx (Java AbilityManager sees the same object).
        let call_id = crate::single_agent::rail_writeback::call_id_from_inputs(&tool_ctx.inputs);
        let call_id = if call_id.is_empty() {
            single_tool_call.id.clone().unwrap_or_default()
        } else {
            call_id
        };
        crate::single_agent::rail_writeback::apply_to_tool_ctx(&call_id, tool_ctx);

        // Read back preferring `inputs` (mirrors java
        // `inputs.getToolResult() != null ? ... : result.getResult()`).
        let (tool_result, tool_msg_value) =
            serde_json::from_value::<ToolCallInputsWithMeta>(tool_ctx.inputs.clone())
                .map(|i| {
                    (
                        i.base.tool_result.unwrap_or_else(|| entry.result.clone()),
                        i.base.tool_msg,
                    )
                })
                .unwrap_or_else(|_| (entry.result.clone(), None));

        let mut tool_message = rebuild_tool_message_after_rails(
            tool_msg_value.as_ref(),
            single_tool_call.id.as_deref().unwrap_or(""),
            entry.tool_message.as_ref(),
        );

        // SUPPRESS_TOOL_RESULT -> null tool message (java
        // `if (toolCtx.getExtra().containsKey(SUPPRESS_TOOL_RESULT)) toolMessage = null`).
        if tool_ctx
            .extra
            .get(InFlightDelegationKeys::SUPPRESS_TOOL_RESULT)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            tool_message = None;
        }

        ToolExecutionEntry {
            result: tool_result,
            tool_message,
        }
    }

    /// Single-tool dispatch (java `executeSingleToolCall(toolCall, session, tag,
    /// ctx)`). Resolves the ability by name and routes to the registered tool /
    /// workflow / agent / mcp.task direct chain. `invoke_kwargs` is pre-built by
    /// the caller (the railed body owns no `ctx`).
    async fn dispatch_with_kwargs(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
        invoke_kwargs: &AsyncTaskKwargs,
    ) -> ToolExecutionEntry {
        let tool_name = tool_call.name.clone();
        let tool_args = parse_tool_args(&tool_call.arguments);

        match self.base.get_ability(&tool_name) {
            Some(Ability::Tool(card)) => {
                // Registered tool card -> resolve instance + mcp.task chain.
                self.invoke_registered_tool(
                    tool_call,
                    &tool_args,
                    session,
                    tag,
                    invoke_kwargs,
                    &card,
                )
                .await
            }
            Some(Ability::Workflow(_)) | Some(Ability::Agent(_)) => {
                // super.executeSingleToolCall (workflow/agent non-streaming).
                AbilityManager::execute_single_tool_call(&self.base, tool_call, session, tag)
                    .await
                    .unwrap_or_else(|e| error_entry(tool_call, e.inner().message()))
            }
            Some(Ability::Mcp(_)) => error_entry(
                tool_call,
                &format!("MCP server name is not directly executable: {}", tool_name),
            ),
            None => {
                if let Some(tool) = self.resolve_mcp_tool_by_name(&tool_name, tag).await {
                    self.invoke_resolved_tool(tool_call, &tool_args, session, invoke_kwargs, tool)
                        .await
                } else if let Some(tool) = get_tool_from_resource_mgr(&tool_name, tag).await {
                    self.invoke_resolved_tool(tool_call, &tool_args, session, invoke_kwargs, tool)
                        .await
                } else {
                    // super.executeSingleToolCall (yields ability-not-found).
                    AbilityManager::execute_single_tool_call(&self.base, tool_call, session, tag)
                        .await
                        .unwrap_or_else(|e| error_entry(tool_call, e.inner().message()))
                }
            }
        }
    }

    /// Mirror Java `invokeRegisteredTool`: resolve the `Tool` instance from the
    /// resource manager by the card's id (fallback name), then
    /// `invoke_resolved_tool`.
    async fn invoke_registered_tool(
        &self,
        tool_call: &ToolCall,
        tool_args: &Value,
        session: Option<&Session>,
        tag: Option<&str>,
        invoke_kwargs: &AsyncTaskKwargs,
        card: &ToolCard,
    ) -> ToolExecutionEntry {
        let tool_id = if !card.id().is_empty() {
            card.id().to_string()
        } else {
            card.name().to_string()
        };
        match get_tool_from_resource_mgr(&tool_id, tag).await {
            Some(tool) => {
                self.invoke_resolved_tool(tool_call, tool_args, session, invoke_kwargs, tool)
                    .await
            }
            None => error_entry(
                tool_call,
                &format!("Tool instance not found in resource_mgr: {}", tool_id),
            ),
        }
    }

    /// Mirror Java `invokeResolvedTool`: resolve the duplex mcp tool
    /// (cache -> `AsyncMcpTool`), invoke directly with kwargs, build the
    /// `ToolMessage`. The `response_meta` drain happens inside
    /// `AsyncMcpTool::invoke_with_kwargs` (into the shared `response_meta_sink`
    /// Arc), so `run_single_tool_call` reads it back after.
    async fn invoke_resolved_tool(
        &self,
        tool_call: &ToolCall,
        tool_args: &Value,
        session: Option<&Session>,
        invoke_kwargs: &AsyncTaskKwargs,
        tool: Arc<dyn Tool>,
    ) -> ToolExecutionEntry {
        let executable = self.resolve_duplex_mcp_tool(&tool);
        let result = match invoke_tool_direct(
            &executable,
            tool_args,
            session,
            invoke_kwargs.clone(),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                let msg = format!("Tool execution error: {}", e.message());
                log::error!("{}", msg);
                return error_entry(tool_call, &msg);
            }
        };
        let content = build_tool_message_content(&result);
        let tool_message = ToolMessage::new(tool_call.id.as_deref().unwrap_or(""), &content);
        ToolExecutionEntry {
            result,
            tool_message: Some(tool_message),
        }
    }

    /// Mirror Java `assembleToolKwargs(session, ctx)`: build the
    /// `AsyncTaskKwargs` for the mcp.task direct chain. `response_meta_sink` is
    /// always created (java creates an empty map regardless of ctx);
    /// `request_meta` is seeded from `ctx.inputs.tool_request_meta` when ctx is
    /// present. `controller` / `session` are resolved from `ctx` when present
    /// (see module docs): the controller from `ctx.agent` -> `DuplexHostAgent`,
    /// the owned session handle by id lookup on the controller's scheduler.
    async fn assemble_tool_kwargs(
        &self,
        _session: Option<&Session>,
        ctx: Option<&AgentCallbackContext<'_>>,
    ) -> AsyncTaskKwargs {
        let mut kwargs = AsyncTaskKwargs::default();
        kwargs.response_meta_sink = Some(Arc::new(Mutex::new(Map::new())));
        if let Some(ctx) = ctx {
            if let Ok(inputs) = serde_json::from_value::<ToolCallInputsWithMeta>(ctx.inputs.clone())
            {
                if let Some(req) = inputs.tool_request_meta {
                    if !req.is_empty() {
                        kwargs.request_meta = Some(Value::Object(req));
                    }
                }
            }

            // mcp.task direct-connection kwargs. Java `assembleToolKwargs`
            // resolves the controller from `ctx.getAgent() instanceof
            // DuplexHostAgent` and threads the session object in directly. Rust
            // diverges: the `execute` surface carries the live session as
            // `&AgentSessionApi` via `ctx.session` (not a `&Session` the param
            // type expects, so the param is `None` on the duplex path), so the
            // controller is resolved from `ctx.agent` -> host and the owned
            // `Arc<TaskScopedAgentSessionApi>` is looked up by id on the
            // controller's scheduler -- the spawned async MCP task must outlive
            // the `&AgentSessionApi` borrow. Both resolved values are owned
            // before any `.await`, so no ctx borrow is held across the lookup.
            let controller = ctx
                .agent
                .and_then(|a| a.as_duplex_host_agent())
                .and_then(|h| h.duplex_controller_arc());
            if let Some(controller) = controller {
                kwargs.controller = Some(Arc::clone(&controller));
                let session_id = ctx
                    .session
                    .and_then(|s| s.as_agent_session_api())
                    .map(|s| s.session_id().to_string());
                if let Some(session_id) = session_id {
                    kwargs.session = controller.lookup_session(&session_id).await;
                }
            }
        }
        kwargs.sink = self.get_mcp_async_task_result_sink();
        kwargs.prompts = Some(self.mcp_async_task_prompt_config.clone());
        kwargs
    }

    /// Mirror Java `resolveDuplexMcpTool(tool)`: cache an `AsyncMcpTool` per
    /// tool card id. Replaces the java reflection path
    /// (`AsyncMcpClients.resolveClient(mcpTool)`) with [`McpTaskClient::new`],
    /// which wraps the `McpTool`'s client and implements both `McpClient` and
    /// `McpTaskClientCapabilities`. Non-MCP tools pass through unchanged.
    fn resolve_duplex_mcp_tool(&self, tool: &Arc<dyn Tool>) -> Arc<dyn Tool> {
        if tool.as_async_mcp_tool().is_some() {
            return Arc::clone(tool);
        }
        let Some(mcp_tool) = tool.as_mcp_tool() else {
            return Arc::clone(tool);
        };
        let base_card = mcp_tool.mcp_card().clone();
        let cache_key = if !base_card.id.is_empty() {
            base_card.id.clone()
        } else {
            format!("{}::{}", base_card.server_id, base_card.name)
        };
        {
            let cache = self.duplex_mcp_tool_cache.lock().unwrap();
            if let Some(cached) = cache.get(&cache_key) {
                return Arc::clone(cached) as Arc<dyn Tool>;
            }
        }
        let duplex_card = upgrade(base_card, None);
        let client = mcp_tool.client().clone();
        let task_client: Arc<dyn McpTaskClientCapabilities> =
            Arc::new(McpTaskClient::new(client.clone()));
        match AsyncMcpTool::new(client, duplex_card, Some(task_client)) {
            Ok(t) => {
                let arc: Arc<AsyncMcpTool> = Arc::new(t);
                let mut cache = self.duplex_mcp_tool_cache.lock().unwrap();
                cache.insert(cache_key, Arc::clone(&arc));
                arc as Arc<dyn Tool>
            }
            Err(_) => Arc::clone(tool),
        }
    }

    /// Mirror Java `resolveMcpToolByName(toolName, tag)`: scan registered
    /// `McpServerConfig` abilities (stored as opaque `Value`), generate the
    /// composite tool id, and look it up in the resource manager.
    async fn resolve_mcp_tool_by_name(
        &self,
        tool_name: &str,
        tag: Option<&str>,
    ) -> Option<Arc<dyn Tool>> {
        let mgr = Runner::global();
        let guard = mgr.read().await;
        for ability in self.base.list_all() {
            if let Ability::Mcp(v) = ability {
                let server_id = v
                    .get("server_id")
                    .or_else(|| v.get("serverId"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                let server_name = v
                    .get("server_name")
                    .or_else(|| v.get("serverName"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                if server_id.is_empty() {
                    continue;
                }
                let tool_id = ResourceMgr::generate_mcp_tool_id(server_id, server_name, tool_name);
                let tool = match tag {
                    Some(t) if !t.trim().is_empty() => {
                        guard.get_tool_with_tag(&tool_id, &[t.to_string()], TagMatchStrategy::All)
                    }
                    _ => guard.get_tool(&tool_id),
                };
                if let Some(t) = tool {
                    return Some(t);
                }
                if let Some(t) = guard.get_mcp_tool(tool_name, server_id) {
                    return Some(t);
                }
            }
        }
        None
    }

    /// `list_tool_info` dedupe (java `dedupeToolInfosByName`): keep the
    /// richer-schema `ToolInfo` per name.
    fn dedupe_tool_infos_by_name(tools: Vec<ToolInfo>) -> Vec<ToolInfo> {
        let mut unique: HashMap<String, ToolInfo> = HashMap::new();
        for tool in tools {
            if tool.name.trim().is_empty() {
                continue;
            }
            let keep = match unique.get(&tool.name) {
                Some(existing) => {
                    tool_info_schema_richness(existing) < tool_info_schema_richness(&tool)
                }
                None => true,
            };
            if keep {
                unique.insert(tool.name.clone(), tool);
            }
        }
        let mut out: Vec<ToolInfo> = unique.into_values().collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    async fn execute_one_tool_call<'a>(
        &self,
        ctx: &AgentCallbackContext<'a>,
        single_tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> ToolExecutionEntry {
        let extra = ctx.extra.clone();
        let mut tool_ctx = Self::build_tool_context(ctx, single_tool_call, extra);
        self.run_single_tool_call(&mut tool_ctx, single_tool_call, session, tag)
            .await
    }
}

impl Default for DuplexAbilityManager {
    fn default() -> Self {
        Self::new()
    }
}

impl McpAsyncTaskResultSinkSource for DuplexAbilityManager {
    fn get_mcp_async_task_result_sink(&self) -> Option<Arc<dyn McpAsyncTaskResultSink>> {
        DuplexAbilityManager::get_mcp_async_task_result_sink(self)
    }
}

#[async_trait]
impl AbilityManager for DuplexAbilityManager {
    fn list_tool_info(&self) -> Vec<ToolInfo> {
        // Merge the base registry's ToolInfo with the late-registered
        // `shared_tool_cards` (JNI `&self` path, 2c-β-4). Short lock to snapshot
        // the cards out, then `tool_info()` each — same conversion `base`
        // `list_tool_info` uses. Dedupe by name last (java `dedupeToolInfosByName`).
        let mut infos: Vec<ToolInfo> = AbilityManager::list_tool_info(&self.base);
        {
            let shared = self
                .shared_tool_cards
                .lock()
                .expect("shared_tool_cards lock poisoned");
            for card in shared.values() {
                infos.push(card.tool_info());
            }
        }
        Self::dedupe_tool_infos_by_name(infos)
    }

    async fn execute(
        &self,
        ctx: &AgentCallbackContext<'_>,
        tool_calls: &[ToolCall],
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Vec<ToolExecutionEntry> {
        if tool_calls.is_empty() {
            return Vec::new();
        }
        if self.parallel_tool_execution_enabled && tool_calls.len() > 1 {
            // Java `CachedThreadPool` + `Future.get()` -> rust `join_all` over
            // async blocks (cooperative; no separate threads). `join_all`
            // preserves index order (java fills `finalResults.set(slot, ...)`).
            let futs = tool_calls.iter().map(|tc| {
                let tc = tc.clone();
                async move { self.execute_one_tool_call(ctx, &tc, session, tag).await }
            });
            futures::future::join_all(futs).await
        } else {
            let mut results = Vec::with_capacity(tool_calls.len());
            for tc in tool_calls {
                results.push(self.execute_one_tool_call(ctx, tc, session, tag).await);
            }
            results
        }
    }

    async fn execute_single_tool_call(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Result<ToolExecutionEntry, AbilityExecutionError> {
        // Java 3-arg `executeSingleToolCall(toolCall, session, tag)` delegates
        // to the 4-arg with null ctx. Without ctx there is no `request_meta`,
        // but `response_meta_sink` is still created; dispatch resolves tools by
        // name as usual.
        let kwargs = self.assemble_tool_kwargs(session, None).await;
        Ok(self
            .dispatch_with_kwargs(tool_call, session, tag, &kwargs)
            .await)
    }
}

// --- free-function helpers (java static methods) ---------------------------

/// Mirror Java `unwrapToolResult(result)`: prefer nested `output`/`response`/
/// `result` when present (remote A2A / MCP wrappers), else the value itself.
///
/// Blank check matches java `String.valueOf(x).isBlank()` — a whitespace-only
/// `output` falls through to `response`/`result` rather than winning.
fn unwrap_tool_result(result: &Value) -> &Value {
    let Some(map) = result.as_object() else {
        return result;
    };
    for key in ["output", "response"] {
        if let Some(v) = map.get(key) {
            if !v.is_null() && !value_to_str(v).trim().is_empty() {
                return v;
            }
        }
    }
    if let Some(inner) = map.get("result") {
        return inner;
    }
    result
}

/// Mirror Java `formatToolResultContent(result)`: strings pass through as-is,
/// everything else is serialized as JSON (never a debug/`toString` rendering,
/// which would be invalid JSON in the transcript and make the provider reject
/// the next turn).
fn format_tool_result_content(result: &Value) -> String {
    match result {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Mirror Java `buildToolMessageContent(result)` =
/// `formatToolResultContent(unwrapToolResult(result))`.
///
/// Without the unwrap the raw A2A envelope (`{"artifacts":[…],"output":…,
/// "remote_base_url":…,"task_id":…}`) lands verbatim in the tool message, so
/// the SA sees transport metadata instead of the delegate's answer and cannot
/// act on the result.
fn build_tool_message_content(result: &Value) -> String {
    format_tool_result_content(unwrap_tool_result(result))
}

fn value_to_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}

/// Rebuild the post-rail `ToolMessage` from whatever a rail left on
/// `ToolCallInputs.tool_msg` (java `inputs.getToolMsg()`), falling back to the
/// pre-rail message when the rail wrote nothing.
///
/// `metadata` MUST survive: demo `CmsPoiCaptureRail.afterToolCall` registers the
/// POI payload with the Context Hub and stores the resulting ref on the
/// `ToolMessage` metadata (`contextHubAgentName` / `contextHubLocalRef` /
/// `contextHubInfoPayload`). `DemoNaviPoiPromptUtil.latestCmsContextRef` reads it
/// back off the transcript on the next round, and only then does
/// `DemoNaviInputRequiredUtil` emit the `input_required` envelope carrying
/// `info[].ref_name`. Java rails mutate one in-process `ToolMessage`, so nothing
/// is lost there; over JNI every field has to round-trip explicitly, and dropping
/// `metadata` here silently breaks the whole alias chain — SA's
/// `CmsRemoteRefBindingRail` fails its `hasTPrimeInfo` guard and never binds
/// `navi_search@1 <- poi_search@1`.
fn rebuild_tool_message_after_rails(
    tool_msg_value: Option<&Value>,
    fallback_call_id: &str,
    pre_rail: Option<&ToolMessage>,
) -> Option<ToolMessage> {
    match tool_msg_value {
        Some(Value::String(s)) => Some(ToolMessage::new(fallback_call_id, s)),
        Some(Value::Object(map)) => {
            let call_id = map
                .get("tool_call_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(fallback_call_id);
            let content = map
                .get("content")
                .map(build_tool_message_content)
                .unwrap_or_default();
            let mut tm = ToolMessage::new(call_id, &content);
            if let Some(name) = map.get("name").and_then(|v| v.as_str()) {
                tm.name = Some(name.to_string());
            }
            tm.metadata = map
                .get("metadata")
                .filter(|v| !v.is_null())
                .cloned()
                // A rail that replaced content but not metadata must not lose
                // the ref keys an earlier rail already stamped.
                .or_else(|| pre_rail.and_then(|m| m.metadata.clone()));
            Some(tm)
        }
        Some(v) => Some(ToolMessage::new(
            fallback_call_id,
            &build_tool_message_content(v),
        )),
        None => pre_rail.cloned(),
    }
}

/// Build an error `ToolExecutionEntry` from a message (java
/// `buildRemoteExecutionError` arm + the catch arm's fallback).
fn error_entry(tool_call: &ToolCall, msg: &str) -> ToolExecutionEntry {
    let tool_message = ToolMessage::new(tool_call.id.as_deref().unwrap_or(""), msg);
    ToolExecutionEntry {
        result: Value::String(msg.to_string()),
        tool_message: Some(tool_message),
    }
}

/// Mirror Java `getToolFromResourceMgr(toolId, tag)`: tag-aware get against the
/// process-global registry.
async fn get_tool_from_resource_mgr(tool_id: &str, tag: Option<&str>) -> Option<Arc<dyn Tool>> {
    let mgr = Runner::global();
    let guard = mgr.read().await;
    match tag {
        Some(t) if !t.trim().is_empty() => {
            guard.get_tool_with_tag(tool_id, &[t.to_string()], TagMatchStrategy::All)
        }
        _ => guard.get_tool(tool_id),
    }
}

/// Mirror Java `invokeToolDirect(tool, toolArgs, session, kwargs)`: invoke the
/// tool, threading MCP kwargs for `AsyncMcpTool` (direct `tools/call` or
/// step-wise task RPC). Non-MCP tools ignore kwargs (java `Tool.invoke(args,
/// kwargs)` ignores the kwargs map for non-mcp tools).
async fn invoke_tool_direct(
    tool: &Arc<dyn Tool>,
    tool_args: &Value,
    _session: Option<&Session>,
    kwargs: AsyncTaskKwargs,
) -> Result<Value, BaseError> {
    // Java `SessionContextHolder.setCurrentSession(session)` + clear in finally.
    // The rust direct path passes session explicitly via kwargs (deferred); the
    // thread-local current-session is for downstream java code reading it.
    let inputs = tool_args.clone();
    if let Some(async_mcp) = tool.as_async_mcp_tool() {
        async_mcp.invoke_with_kwargs(inputs, kwargs).await
    } else {
        tool.invoke(inputs).await
    }
}

/// Java `toolInfoSchemaRichness`: #properties in `parameters.properties` else
/// #parameters.
fn tool_info_schema_richness(tool: &ToolInfo) -> usize {
    if tool.parameters.is_null() {
        return 0;
    }
    let Some(obj) = tool.parameters.as_object() else {
        return 0;
    };
    if let Some(Value::Object(properties)) = obj.get("properties") {
        return properties.len();
    }
    obj.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use crate::foundation::tool::function::LocalFunction;
    use crate::foundation::tool::mcp::{McpClient, McpTool, McpToolCard, McpToolResult};
    use crate::session::agent_session::{AgentCard as SessionAgentCard, AgentSessionApi};
    use async_trait::async_trait;
    use serde_json::json;

    #[test]
    fn remote_agent_defaults_mirror_subtask_and_sticky_conversation_id() {
        let session = AgentSessionApi::create(Some("sess-host"), None, SessionAgentCard::None);
        let mut call = ToolCall::new("c1", "navi-agent", r#"{"subtask":"第一个"}"#);
        apply_remote_agent_arg_defaults(&mut call, Some(&session as &dyn SessionRef));
        let args = delegation_tool_args_util::parse_args(&call.arguments);
        assert_eq!(args.get("query").and_then(|v| v.as_str()), Some("第一个"));
        assert_eq!(
            args.get("conversation_id").and_then(|v| v.as_str()),
            Some(
                PendingRemoteDelegation::build_child_conversation_id("sess-host", "navi-agent")
                    .as_str()
            )
        );
    }

    #[test]
    fn remote_agent_defaults_preserve_existing_query_and_conversation_id() {
        let mut call = ToolCall::new(
            "c1",
            "navi-agent",
            r#"{"subtask":"第一个","query":"保留","conversation_id":"sticky"}"#,
        );
        apply_remote_agent_arg_defaults(&mut call, None);
        let args = delegation_tool_args_util::parse_args(&call.arguments);
        assert_eq!(args.get("query").and_then(|v| v.as_str()), Some("保留"));
        assert_eq!(
            args.get("conversation_id").and_then(|v| v.as_str()),
            Some("sticky")
        );
    }

    #[test]
    fn remote_agent_defaults_inject_device_id_from_session_env() {
        let mut envs = std::collections::HashMap::new();
        envs.insert("deviceId".to_string(), json!("demo-device-001"));
        let session =
            AgentSessionApi::create(Some("sess-host"), Some(&envs), SessionAgentCard::None);
        let mut call = ToolCall::new("c1", "navi-agent", r#"{"query":"导航去陆家嘴"}"#);
        apply_remote_agent_arg_defaults(&mut call, Some(&session as &dyn SessionRef));
        let args = delegation_tool_args_util::parse_args(&call.arguments);
        assert_eq!(
            args.get("deviceId").and_then(|v| v.as_str()),
            Some("demo-device-001")
        );
    }

    #[test]
    fn remote_agent_defaults_preserve_explicit_device_id() {
        let mut envs = std::collections::HashMap::new();
        envs.insert("deviceId".to_string(), json!("session-device"));
        let session =
            AgentSessionApi::create(Some("sess-host"), Some(&envs), SessionAgentCard::None);
        let mut call = ToolCall::new(
            "c1",
            "navi-agent",
            r#"{"query":"导航去陆家嘴","deviceId":"explicit-device"}"#,
        );
        apply_remote_agent_arg_defaults(&mut call, Some(&session as &dyn SessionRef));
        let args = delegation_tool_args_util::parse_args(&call.arguments);
        assert_eq!(
            args.get("deviceId").and_then(|v| v.as_str()),
            Some("explicit-device")
        );
    }

    #[test]
    fn duplex_ability_manager_new_defaults() {
        let m = DuplexAbilityManager::new();
        assert!(!m.is_parallel_tool_execution_enabled());
        assert!(m.get_mcp_async_task_result_sink().is_none());
        assert!(m.list_tool_info().is_empty());
    }

    #[test]
    fn duplex_ability_manager_list_tool_info_sorted_distinct_names() {
        let mut dup = DuplexAbilityManager::new();
        dup.add(ToolCard::new("t2", "zebra", "z").with_params(json!({})));
        dup.add(ToolCard::new("t1", "alpha", "a").with_params(json!({})));
        let infos = dup.list_tool_info();
        let names: Vec<&str> = infos.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "zebra"]);
    }

    #[test]
    fn dedupe_tool_infos_by_name_keeps_richer_schema() {
        // Two ToolInfos with the same name; the richer-schema one wins
        // regardless of insertion order (mirrors java
        // `dedupeToolInfosByName` + `toolInfoSchemaRichness`).
        let thin = ToolInfo::new("search", "thin", json!({}));
        let rich = ToolInfo::new(
            "search",
            "rich",
            json!({"type":"object","properties":{"q":{"type":"string"},"limit":{"type":"number"}}}),
        );
        // Thin first -> rich replaces it.
        let out = DuplexAbilityManager::dedupe_tool_infos_by_name(vec![thin, rich]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].description, "rich");
        assert_eq!(
            out[0].parameters["properties"].as_object().unwrap().len(),
            2
        );

        // Rich first -> thin does NOT replace it.
        let rich2 = ToolInfo::new(
            "search",
            "rich",
            json!({"type":"object","properties":{"q":{"type":"string"},"limit":{"type":"number"}}}),
        );
        let thin2 = ToolInfo::new("search", "thin", json!({}));
        let out2 = DuplexAbilityManager::dedupe_tool_infos_by_name(vec![rich2, thin2]);
        assert_eq!(out2.len(), 1);
        assert_eq!(out2[0].description, "rich");
    }

    #[tokio::test]
    async fn duplex_execute_registered_local_tool() {
        let tool_name = "duplex_echo_test_unique";
        let card = ToolCard::new("", tool_name, "echo via duplex");
        let func = LocalFunction::new(card.clone(), |inputs| Ok(inputs));
        // Register the instance in the process-global registry (mimics
        // Runner.resource_mgr.add_tool); the duplex mgr holds only the card.
        {
            let mgr = Runner::global();
            let mut g = mgr.write().await;
            g.add_tool(Arc::new(func), false);
        }
        let mut dup = DuplexAbilityManager::new();
        dup.add(card);
        let tc = ToolCall::new("tc1", tool_name, r#"{"msg":"hi"}"#);
        let ctx = AgentCallbackContext::new();
        let results = AbilityManager::execute(&dup, &ctx, &[tc], None, None).await;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].result["msg"], "hi");
        assert!(results[0].tool_message.is_some());
    }

    #[tokio::test]
    async fn duplex_execute_single_tool_call_resolves_not_found() {
        let dup = DuplexAbilityManager::new();
        let tc = ToolCall::new("tc1", "no_such_tool_unique", "{}");
        // execute_single_tool_call returns Ok(entry) (the dispatch yields an
        // ability-not-found error entry, not an Err).
        let entry = dup.execute_single_tool_call(&tc, None, None).await.unwrap();
        assert!(entry.tool_message.is_some());
    }

    /// Minimal MCP client stub (impls the 6 required `McpClient` methods).
    struct StubMcpClient;
    #[async_trait]
    impl McpClient for StubMcpClient {
        async fn connect(&self, _: u32, _: f32) -> Result<bool, BaseError> {
            Ok(true)
        }
        async fn disconnect(&self, _: f32) -> Result<bool, BaseError> {
            Ok(true)
        }
        async fn list_tools(&self, _: f32) -> Result<Vec<McpToolCard>, BaseError> {
            Ok(Vec::new())
        }
        async fn call_tool(&self, _: &str, _: &Value, _: f32) -> Result<McpToolResult, BaseError> {
            Ok(McpToolResult::Text("stub".into()))
        }
        fn server_path(&self) -> &str {
            "stub"
        }
        async fn send_custom_request(
            &self,
            _: &str,
            _: &Value,
            _: f32,
        ) -> Result<Value, BaseError> {
            Ok(json!({}))
        }
    }

    #[test]
    fn resolve_duplex_mcp_tool_wraps_mcp_tool_and_caches() {
        let card = McpToolCard {
            id: "srv.srv.search".into(),
            name: "search".into(),
            server_name: "srv".into(),
            server_id: "srv".into(),
            description: "d".into(),
            input_params: json!({}),
        };
        let client: Arc<dyn McpClient> = Arc::new(StubMcpClient);
        let mcp_tool = McpTool::new(client, card, "srv.srv.search".into());
        let tool: Arc<dyn Tool> = Arc::new(mcp_tool);
        let dup = DuplexAbilityManager::new();
        let resolved = dup.resolve_duplex_mcp_tool(&tool);
        assert!(resolved.as_async_mcp_tool().is_some());
        // Cached: a second resolve of the same tool returns the cached wrapper.
        let resolved2 = dup.resolve_duplex_mcp_tool(&tool);
        assert!(resolved2.as_async_mcp_tool().is_some());
        assert_eq!(
            dup.duplex_mcp_tool_cache.lock().unwrap().len(),
            1,
            "cache should hold exactly one entry"
        );
    }

    #[test]
    fn resolve_duplex_mcp_tool_passes_non_mcp_through() {
        // A plain LocalFunction (not an McpTool) passes through unchanged.
        let card = ToolCard::new("", "plain_tool", "plain");
        let func = LocalFunction::new(card, |inputs| Ok(inputs));
        let tool: Arc<dyn Tool> = Arc::new(func);
        let dup = DuplexAbilityManager::new();
        let resolved = dup.resolve_duplex_mcp_tool(&tool);
        assert!(resolved.as_async_mcp_tool().is_none());
        assert!(resolved.as_mcp_tool().is_none());
        assert!(dup.duplex_mcp_tool_cache.lock().unwrap().is_empty());
    }

    #[test]
    fn build_tool_message_content_prefers_output_field() {
        let s = build_tool_message_content(&json!({"output": "hello", "result": "x"}));
        assert_eq!(s, "hello");
        let s = build_tool_message_content(&json!({"response": "world"}));
        assert_eq!(s, "world");
        let s = build_tool_message_content(&json!({"result": "inner"}));
        assert_eq!(s, "inner");
        // java `formatToolResultContent` returns a String unchanged (no
        // re-quoting) — the transcript must not gain literal quote characters.
        let s = build_tool_message_content(&json!("plain"));
        assert_eq!(s, "plain");
    }

    #[test]
    fn build_tool_message_content_unwraps_a2a_envelope() {
        // Shape actually returned by a remote A2A delegate (navi-agent). Only
        // `output` may reach the transcript; the transport metadata
        // (artifacts / remote_base_url / task_id / status) must be dropped,
        // otherwise the SA reasons over the envelope instead of the answer.
        let envelope = json!({
            "artifacts": [{"artifactId": "message", "parts": [{"text": "找到多个陆家嘴"}]}],
            "metadata": {},
            "output": r#"[{"name":"navi-agent","result":{"msg":"找到多个陆家嘴，你要去第几个呢？","status":"waiting"}}]"#,
            "remote_base_url": "http://0.0.0.0:8083",
            "result_type": "answer",
            "sessionId": "",
            "status": "completed",
            "task_id": "019fdf84-0315-7ec0-9044-d0f4a326f9fe"
        });
        let s = build_tool_message_content(&envelope);
        assert_eq!(
            s,
            r#"[{"name":"navi-agent","result":{"msg":"找到多个陆家嘴，你要去第几个呢？","status":"waiting"}}]"#
        );
        assert!(!s.contains("remote_base_url"), "envelope leaked: {s}");
        assert!(!s.contains("artifacts"), "envelope leaked: {s}");
    }

    #[test]
    fn build_tool_message_content_skips_blank_output() {
        // java uses `String.valueOf(x).isBlank()`, so a whitespace-only
        // `output` must fall through to `response`/`result`.
        let s = build_tool_message_content(&json!({"output": "   ", "response": "real"}));
        assert_eq!(s, "real");
        let s = build_tool_message_content(&json!({"output": null, "result": "inner"}));
        assert_eq!(s, "inner");
    }

    #[test]
    fn build_tool_message_content_serializes_structured_result_as_json() {
        // Never a Debug/`toString` rendering — that would be invalid JSON in
        // the transcript and the provider rejects the next turn.
        let s = build_tool_message_content(&json!({"output": {"msg": "hi", "n": 1}}));
        assert_eq!(s, r#"{"msg":"hi","n":1}"#);
        let s = build_tool_message_content(&json!({"no_wrapper": true}));
        assert_eq!(s, r#"{"no_wrapper":true}"#);
    }

    // --- rebuild_tool_message_after_rails: Context Hub ref round-trip --------

    /// The metadata keys demo `CmsPoiCaptureRail.afterToolCall` stamps on the
    /// `ToolMessage` after registering the POI payload with the Context Hub.
    fn cms_ref_metadata() -> Value {
        json!({
            "contextHubAgentName": "navi-agent",
            "contextHubLocalRef": "poi_search@1",
            "contextHubInfoPayload": [{"label": "陆家嘴", "detail": "上海市浦东新区"}],
        })
    }

    #[test]
    fn rebuild_tool_message_preserves_rail_written_metadata() {
        // The whole LOCAL_ALIAS_BIND chain hangs off this: without metadata
        // `latestCmsContextRef` is null, navi finishes `result_type=answer`
        // instead of `input_required`, and SA never binds
        // `navi_search@1 <- poi_search@1`.
        let written = json!({
            "role": "tool",
            "tool_call_id": "call-1",
            "content": "找到多个陆家嘴",
            "name": "poi_search",
            "metadata": cms_ref_metadata(),
        });
        let tm = rebuild_tool_message_after_rails(Some(&written), "fallback", None)
            .expect("rail-written tool_msg rebuilds");
        assert_eq!(tm.tool_call_id, "call-1");
        assert_eq!(tm.name.as_deref(), Some("poi_search"));
        assert_eq!(
            tm.metadata
                .as_ref()
                .and_then(|m| m.get("contextHubLocalRef")),
            Some(&json!("poi_search@1")),
        );
    }

    #[test]
    fn rebuild_tool_message_keeps_prior_metadata_when_rail_omits_it() {
        // A later rail may rewrite only the display content. It must not erase
        // the ref an earlier rail (CmsPoiCaptureRail) already stamped.
        let mut pre_rail = ToolMessage::new("call-1", "raw");
        pre_rail.metadata = Some(cms_ref_metadata());
        let written = json!({"tool_call_id": "call-1", "content": "友好文案"});
        let tm = rebuild_tool_message_after_rails(Some(&written), "call-1", Some(&pre_rail))
            .expect("rebuild");
        assert_eq!(tm.content, json!("友好文案"));
        assert_eq!(
            tm.metadata
                .as_ref()
                .and_then(|m| m.get("contextHubLocalRef")),
            Some(&json!("poi_search@1")),
        );
    }

    #[test]
    fn rebuild_tool_message_falls_back_to_pre_rail_message() {
        let mut pre_rail = ToolMessage::new("call-1", "raw");
        pre_rail.metadata = Some(cms_ref_metadata());
        let tm = rebuild_tool_message_after_rails(None, "call-1", Some(&pre_rail))
            .expect("falls back when no rail wrote");
        assert_eq!(tm.content, json!("raw"));
        assert_eq!(tm.metadata, Some(cms_ref_metadata()));
        assert!(rebuild_tool_message_after_rails(None, "call-1", None).is_none());
    }

    #[test]
    fn rebuild_tool_message_blank_call_id_uses_fallback() {
        // Java rails routinely hand back a ToolMessage with no id; the entry
        // must still key to the live tool call or the transcript loses the pair.
        let written = json!({"tool_call_id": "  ", "content": "x"});
        let tm = rebuild_tool_message_after_rails(Some(&written), "call-1", None).expect("rebuild");
        assert_eq!(tm.tool_call_id, "call-1");
    }

    #[test]
    fn tool_message_metadata_survives_json_round_trip() {
        // The rail boundary is JSON in both directions: rust serializes with
        // `serde_json::to_value(tm)` (duplex_ability_manager) and Gson maps
        // `metadata` straight onto the Java `BaseMessage.metadata` field.
        let mut tm = ToolMessage::new("call-1", "content");
        tm.metadata = Some(cms_ref_metadata());
        let wire = serde_json::to_value(&tm).expect("serialize");
        assert_eq!(wire.get("metadata"), Some(&cms_ref_metadata()));
        let back = rebuild_tool_message_after_rails(Some(&wire), "call-1", None).expect("rebuild");
        assert_eq!(back.metadata, tm.metadata);
    }

    // --- assemble_tool_kwargs controller/session wiring (mcp.task direct) ----

    use crate::duplexagent::react::react_controller_agent::DuplexReActAgent;
    use crate::duplexagent::react::ReactRuntimeConfig;
    use crate::session::agent_session::TaskScopedAgentSessionApi;
    use crate::single_agent::react_agent_config::ReActAgentConfig;

    fn sink_test_card() -> AgentCard {
        AgentCard::new("react-ctrl-1", "DuplexReActAgent", "test host")
    }

    fn sink_test_runtime_config() -> ReactRuntimeConfig {
        // ReactLoop::new requires a model_client_config (builds a `Model`). A
        // known provider + dummy endpoint builds an offline reqwest client (no
        // network at construction) - see `create_model_client` tests.
        let mut rc = ReActAgentConfig::new();
        rc.configure_model_client("OpenAI", "key", "https://x/v1", "m", false);
        ReactRuntimeConfig::new(rc, "system prompt")
    }

    async fn sink_build_agent() -> Arc<DuplexReActAgent> {
        DuplexReActAgent::new(sink_test_card(), sink_test_runtime_config(), None)
            .await
            .expect("agent builds")
    }

    #[tokio::test]
    async fn assemble_tool_kwargs_resolves_controller_and_session_from_ctx() {
        let agent = sink_build_agent().await;
        // Register a task-scoped session in the agent's controller scheduler so
        // the id lookup in assemble_tool_kwargs finds the owned handle.
        let task_scoped = Arc::new(TaskScopedAgentSessionApi::new(
            Some("sess-1"),
            None,
            SessionAgentCard::Base(sink_test_card().base.clone()),
            None,
        ));
        agent
            .controller()
            .task_scheduler()
            .register_session("sess-1", Arc::clone(&task_scoped))
            .await;
        // ctx mirrors the live ReactLoop path: agent = host (AgentRef), session
        // = the inner &AgentSessionApi (SessionRef) carrying the session id.
        let mut ctx = AgentCallbackContext::new();
        let agent_ref: &dyn AgentRef = agent.as_ref();
        let session_ref: &dyn SessionRef = task_scoped.get_inner();
        ctx.agent = Some(agent_ref);
        ctx.session = Some(session_ref);
        let kwargs = agent
            .duplex_ability_manager()
            .assemble_tool_kwargs(None, Some(&ctx))
            .await;
        assert!(
            kwargs.controller.is_some(),
            "controller kwargs resolves from ctx.agent host"
        );
        assert!(
            kwargs.session.is_some(),
            "session kwargs resolves by id lookup on the controller scheduler"
        );
        assert_eq!(kwargs.session.as_ref().unwrap().session_id(), "sess-1");
    }

    #[tokio::test]
    async fn assemble_tool_kwargs_without_ctx_has_no_controller_or_session() {
        let agent = sink_build_agent().await;
        let kwargs = agent
            .duplex_ability_manager()
            .assemble_tool_kwargs(None, None)
            .await;
        assert!(kwargs.controller.is_none());
        assert!(kwargs.session.is_none());
        // prompts are always populated; sink is None for the core ability
        // manager (only a demo-layer subclass implements the sink source).
        assert!(kwargs.prompts.is_some());
    }
}
