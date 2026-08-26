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
use serde_json::Value;

use crate::context_engine::engine::ContextEngine;
use crate::duplexagent::ability::duplex_mcp_tool_adapter::{
    error_entry, DuplexMcpToolAdapter,
};
use crate::duplexagent::ability::tool_call_json_support::build_tool_message_content;
use crate::duplexagent::ability::tool_info_list_support::dedupe_tool_infos_by_name;
use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink_source::McpAsyncTaskResultSinkSource;
use crate::duplexagent::async_tasks::tool::async_mcp_tool::AsyncTaskKwargs;
use crate::duplexagent::delegation::barge_jvm_mirror;
use crate::duplexagent::delegation::background_delegation_result_publisher::BackgroundDelegationResultPublisher;
use crate::duplexagent::delegation::delegation_tool_args_util;
use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
use crate::duplexagent::delegation::pending_remote_delegation_store::PendingRemoteDelegationStore;
use crate::duplexagent::delegation::remote_agent_delegation_rail::{
    AfterToolCallOutcome, RemoteAgentDelegationRail,
};
use crate::duplexagent::delegation::remote_delegation_mcp_task_lifecycle_registry::mark_terminal as mark_mcp_task_terminal;
use crate::duplexagent::delegation::PendingRemoteDelegation;
use crate::duplexagent::schema::remote_delegation_progress::RemoteDelegationProgressPayload;
use crate::duplexagent::base::duplex_controller_config::RailRole;
use crate::duplexagent::delegation::in_flight_completed_tool_store::InFlightCompletedToolStore;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::deferred_a2a_handoff_settle;
use crate::duplexagent::schema::keys::InFlightDelegationKeys;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::foundation::llm::message::BaseMessage;
use crate::session::agent_session::AgentSessionApi;
use crate::foundation::llm::message::ToolMessage;
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::tool::mcp::task::McpTaskClientCapabilities;
use crate::foundation::tool::mcp::McpServerConfig;
use crate::foundation::tool::tool_card::{Tool, ToolCard};
use crate::foundation::tool::tool_info::ToolInfo;
use crate::session::session::Session;
use crate::single_agent::ability::{
    parse_tool_args, Ability, AbilityManager, AddAbilityResult, BaseAbilityManager,
    ToolExecutionEntry,
};
use crate::single_agent::ability_execution_error::AbilityExecutionError;
use crate::single_agent::agent_card::AgentCard;
use crate::single_agent::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, RailError,
    RailExecutor, RailOutcome, SessionRef, ToolCallInputsWithMeta,
};

/// `_skip_tool` extra key (java `ctx.getExtra().get("_skip_tool")`).
const SKIP_TOOL_EXTRA_KEY: &str = "_skip_tool";

/// Mirrors gold `InFlightLocalToolInterruptRail.resolveA2aTaskId`: host task →
/// `host_a2a_task_map`, falling back to the thread-local current A2A task id.
///
/// The host-task lookup is passed in explicitly rather than read from
/// `rrc::current_host_task_id()`: the afterTool rail can run on a JNI
/// callback / other worker where the task-local is lost — or worse, poisoned
/// by a concurrent A2A task (interrupt case: the superseded 陆家嘴 host's
/// dispatch resolved to the 北大 request's task id, so the U*d round's
/// notify_sa_msg landed on the wrong A2A stream). `delegation.host_task_id()`
/// is the deterministic host identity of the tool call being dispatched.
fn resolve_a2a_task_id_for_dispatch(
    session: &AgentSessionApi,
    host_task_id: Option<&str>,
) -> Option<String> {
    if let Some(host_task_id) = host_task_id.filter(|s| !s.trim().is_empty()) {
        if let Some(Value::Object(map)) = session
            .get_state(InFlightDelegationKeys::STATE_HOST_A2A_TASK_MAP)
            .as_ref()
        {
            if let Some(value) = map.get(host_task_id) {
                let s = match value {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
    }
    deferred_a2a_handoff_settle::current_a2a_task_id()
}

/// Fill missing remote-agent tool args that Java rails normally inject before
/// dispatch (`DemoRemoteAgentArgsRail` subtask→query / `deviceId`,
/// `RemoteAgentDelegationRail` sticky `conversation_id`). No-op for non-`*-agent`
/// tools. JNI BeforeToolCall rails mutate a Java-side copy that is not written
/// back into Rust tool args — these defaults keep the A2A wire path aligned.
fn apply_remote_agent_arg_defaults(tool_call: &mut ToolCall, session: Option<&dyn SessionRef>) {
    if !delegation_tool_args_util::is_remote_agent_tool(&tool_call.name) {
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
    /// MCP duplex adapter — owns the mcp sink / prompt config / AsyncMcpTool
    /// cache and the whole MCP tool-dispatch branch (mirrors Java composition of
    /// a `DuplexMcpToolAdapter` inside `DuplexAbilityManager`).
    mcp_tool_adapter: DuplexMcpToolAdapter,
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
            mcp_tool_adapter: DuplexMcpToolAdapter::new(),
            shared_tool_cards: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_mcp_async_task_result_sink(
        &self,
        sink: Option<Arc<dyn McpAsyncTaskResultSink>>,
    ) {
        self.mcp_tool_adapter.set_mcp_async_task_result_sink(sink);
    }

    /// Shared (`&self`) install path for JNI after the agent Arc is registered.
    pub fn set_mcp_async_task_result_sink_shared(
        &self,
        sink: Option<Arc<dyn McpAsyncTaskResultSink>>,
    ) {
        self.mcp_tool_adapter.set_mcp_async_task_result_sink(sink);
    }

    pub fn get_mcp_async_task_result_sink(&self) -> Option<Arc<dyn McpAsyncTaskResultSink>> {
        self.mcp_tool_adapter.get_mcp_async_task_result_sink()
    }

    pub fn set_mcp_async_task_prompt_config(&mut self, prompt_config: McpAsyncTaskPromptConfig) {
        self.mcp_tool_adapter.set_mcp_async_task_prompt_config(prompt_config);
    }

    pub fn get_mcp_async_task_prompt_config(&self) -> &McpAsyncTaskPromptConfig {
        self.mcp_tool_adapter.get_mcp_async_task_prompt_config()
    }

    /// Mirror Java `setDelegateResumeHintTemplate`: only touches the DA resume
    /// hint on the MCP async-task prompt config (delegates to
    /// `set_mcp_async_task_prompt_config` like the Java setter does).
    pub fn set_delegate_resume_hint_template(
        &mut self,
        template: impl Into<String>,
    ) -> Result<(), String> {
        let mut config = self
            .mcp_tool_adapter
            .get_mcp_async_task_prompt_config()
            .clone();
        config
            .set_delegate_resume_hint_template(template)
            .map_err(|e| e.message().to_string())?;
        self.mcp_tool_adapter
            .set_mcp_async_task_prompt_config(config);
        Ok(())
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
        let invoke_kwargs = self.mcp_tool_adapter.assemble_tool_kwargs(session, Some(&*tool_ctx)).await;
        let response_sink = invoke_kwargs.response_meta_sink.clone();
        // JNI BeforeToolCall rails (DemoRemoteAgentArgsRail / RemoteAgentDelegationRail)
        // mutate a Java-side ToolCallInputs copy that is not written back into
        // `tool_ctx.inputs`, and the body below cannot re-read mutated args.
        // Apply the same sticky-conversation + subtask→query defaults here so
        // multi-turn remote DA resume (e.g. navi 「第一个」) keeps working on
        // the rust thin-shell path.
        let mut effective_call = single_tool_call.clone();
        apply_remote_agent_arg_defaults(&mut effective_call, tool_ctx.session);
        // Delegation rail parity on the rust side (beforeToolCall), gated by
        // the rail role: HOST runs RemoteAgentDelegationRail (remote `*-agent`
        // tools), WORKER runs InFlightLocalToolInterruptRail (local tools).
        // Unresolved role falls back to the host logic (previous behaviour).
        let rail_role = tool_ctx
            .agent
            .and_then(|a| a.as_duplex_host_agent())
            .and_then(|h| h.get_duplex_controller())
            .map(|c| c.config().rail_role());
        let is_host_path = matches!(rail_role, None | Some(RailRole::Host));
        // Mirrors gold `InFlightDelegationRailSupport.resolveControllerConfig(ctx)`
        // → `BackgroundDelegationEventPublisher.isEnabled(config)`: the demo host
        // sets `enable_background_completion_event` on its DuplexControllerConfig.
        let bg_completion_enabled = tool_ctx
            .agent
            .and_then(|a| a.as_duplex_host_agent())
            .and_then(|h| h.get_duplex_controller())
            .map(|c| c.config().enable_background_completion_event)
            .unwrap_or(false);
        if let Some(agent_session) = tool_ctx.session.and_then(|s| s.as_agent_session_api()) {
            if is_host_path {
                if let Some(args_json) = RemoteAgentDelegationRail::before_tool_call(
                    agent_session,
                    &effective_call.name,
                    &effective_call.arguments,
                    effective_call.id.as_deref(),
                ) {
                    effective_call.arguments = args_json;
                }
            } else {
                RemoteAgentDelegationRail::before_tool_call_da(
                    agent_session,
                    &effective_call.name,
                    &effective_call.arguments,
                    effective_call.id.as_deref(),
                );
            }
            // Mirror the registration to the JVM live store so JVM demo rails
            // keep reading current data after the JVM rails are unregistered.
            if let Some(call_id) = effective_call.id.as_deref() {
                barge_jvm_mirror::mirror_rail(
                    "delegation_registered",
                    agent_session.session_id(),
                    call_id,
                    &effective_call.name,
                    "",
                );
            }
        }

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
                // A before rail requested a short-circuit (`_skip_tool`, e.g.
                // MCP Path C `submit_mcp_input_resp`): the synthetic tool result
                // + msg were staged on `tool_ctx.inputs`. Still fire after so
                // rails see the skip.
                let synthetic = serde_json::from_value::<crate::single_agent::rail::ToolCallInputs>(
                    tool_ctx.inputs.clone(),
                )
                .map(|i| ToolExecutionEntry {
                    result: i.tool_result.unwrap_or(Value::Null),
                    tool_message: i.tool_msg.map(|m| {
                        serde_json::from_value::<ToolMessage>(m).unwrap_or_else(|_| {
                            ToolMessage::new(single_tool_call.id.as_deref().unwrap_or(""), "")
                        })
                    }),
                })
                .unwrap_or_else(|_| ToolExecutionEntry {
                    result: Value::Null,
                    tool_message: None,
                });
                tool_ctx
                    .fire(AgentCallbackEvent::AfterToolCall, firer)
                    .await;
                return synthetic;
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

        // RemoteAgentDelegationRail parity on the rust side (afterToolCall):
        // settle the in-flight row (complete / save pending / clear pending /
        // placeholder settle decisions). Side effects that need the duplex
        // controller (background-completion publish, force-finish suppress)
        // are still executed by the JVM rails during the dual-execution
        // transition; this side owns registry + pending stores.
        if let Some(agent_session) = tool_ctx.session.and_then(|s| s.as_agent_session_api()) {
            let had_placeholder = InFlightDelegationRegistry::get(agent_session, &call_id)
                .is_some_and(|d| d.is_placeholder_committed());
            let inputs_now =
                serde_json::from_value::<ToolCallInputsWithMeta>(tool_ctx.inputs.clone()).ok();
            let tool_result_ref = inputs_now.as_ref().and_then(|i| i.base.tool_result.as_ref());
            let outcome = if is_host_path {
                RemoteAgentDelegationRail::after_tool_call(
                    agent_session,
                    &effective_call.name,
                    Some(&call_id),
                    tool_result_ref,
                    had_placeholder,
                    bg_completion_enabled,
                )
            } else {
                RemoteAgentDelegationRail::after_tool_call_da(
                    agent_session,
                    &effective_call.name,
                    Some(&call_id),
                    tool_result_ref,
                    had_placeholder,
                    bg_completion_enabled,
                )
            };
            if !matches!(outcome, AfterToolCallOutcome::Settled) {
                log::debug!(
                    "[RAIL-RUST] after_tool_call callId={} tool={} outcome={:?}",
                    call_id,
                    effective_call.name,
                    outcome
                );
            }
            // Mirror the rail writes to the JVM live store (dual-execution
            // transition: JVM demo rails read JVM-side data).
            let session_id = agent_session.session_id();
            match &outcome {
                AfterToolCallOutcome::Settled => {}
                AfterToolCallOutcome::Completed => {
                    // DA 路径:工具在占位前完成——把真实 T 存 completed store
                    // (gold InFlightLocalToolInterruptRail 无占位分支),供后续
                    // barge 用真实结果而非假占位。
                    if !is_host_path {
                        if let Some(tm) = &entry.tool_message {
                            let base = BaseMessage {
                                role: "tool".to_string(),
                                content: tm.content.clone(),
                                name: tm.name.clone(),
                                tool_call_id: Some(tm.tool_call_id.clone()),
                                tool_calls: None,
                                reasoning_content: None,
                                metadata: None,
                            };
                            InFlightCompletedToolStore::put_tool(
                                agent_session.session_id(),
                                base,
                            );
                        }
                    }
                    barge_jvm_mirror::mirror_rail(
                        "delegation_completed",
                        session_id,
                        &call_id,
                        &effective_call.name,
                        "",
                    );
                }
                AfterToolCallOutcome::PendingSaved { a2a_task_id } => {
                    barge_jvm_mirror::mirror_rail(
                        "delegation_completed",
                        session_id,
                        &call_id,
                        &effective_call.name,
                        "",
                    );
                    barge_jvm_mirror::mirror_rail(
                        "pending_saved",
                        session_id,
                        "",
                        &effective_call.name,
                        a2a_task_id.as_deref().unwrap_or(""),
                    );
                }
                AfterToolCallOutcome::PendingCleared => {
                    barge_jvm_mirror::mirror_rail(
                        "delegation_completed",
                        session_id,
                        &call_id,
                        &effective_call.name,
                        "",
                    );
                    barge_jvm_mirror::mirror_rail(
                        "pending_cleared",
                        session_id,
                        "",
                        &effective_call.name,
                        "",
                    );
                }
                AfterToolCallOutcome::DispatchBackgroundCompletion {
                    delegation,
                    tool_result,
                    result_type,
                } => {
                    // DA 路径:gold dispatchBackgroundCompletion 先注册
                    // DeferredA2aHandoffSettle,再由 U*d 的 A*d 结算 A2A。
                    //
                    // a2a_task_id 必须带进 payload:U*d 事件经
                    // METADATA_EVENT_DEFERRED_A2A_TASK_ID 路由回原 A2A 流
                    // (task_executor::read_deferred_a2a_task_id /
                    // settle_deferred_a2a_handoff)。漏填时后台任务的
                    // notify_sa_msg 会落到并发活跃的 A2A 桥——插话场景里
                    // 旧任务的陆家嘴结果被当成北大任务的结果返回。
                    let a2a_task_id = if !is_host_path {
                        resolve_a2a_task_id_for_dispatch(
                            agent_session,
                            delegation.host_task_id().as_deref(),
                        )
                    } else {
                        None
                    };
                    if let Some(a2a) = a2a_task_id.as_deref() {
                        deferred_a2a_handoff_settle::register(a2a);
                    }
                    // Take over the JVM rail's dispatchBackgroundCompletion:
                    // publish the background U* (with the real result), then
                    // complete the registry row.
                    let published = match (
                        tool_ctx.agent.and_then(|a| a.as_duplex_host_agent()),
                        invoke_kwargs.session.clone(),
                    ) {
                        (Some(host), Some(session_arc)) => {
                            if let Some(controller) = host.get_duplex_controller() {
                                let payload = BackgroundDelegationCompletionPayload {
                                    call_id: delegation.call_id().to_string(),
                                    tool_name: delegation.tool_name().to_string(),
                                    user_query: delegation.user_query().map(|s| s.to_string()),
                                    host_task_id: delegation.host_task_id().map(|s| s.to_string()),
                                    a2a_task_id,
                                    tool_result: tool_result.clone(),
                                    result_type: result_type.clone(),
                                    had_placeholder: true,
                                };
                                controller.publish_background_delegation_complete(
                                    &session_arc, &payload, None,
                                );
                                true
                            } else {
                                log::warn!(
                                    "[RAIL-RUST] dispatch background completion: host has no duplex controller"
                                );
                                false
                            }
                        }
                        _ => {
                            log::warn!(
                                "[RAIL-RUST] dispatch background completion: host agent / session unavailable"
                            );
                            false
                        }
                    };
                    if !published {
                        // Fallback: suppress the tool result so the host does
                        // not surface the late DA result as a foreground step.
                        tool_ctx.extra.insert(
                            InFlightDelegationKeys::SUPPRESS_TOOL_RESULT.to_string(),
                            Value::Bool(true),
                        );
                    }
                    barge_jvm_mirror::mirror_rail(
                        "delegation_completed",
                        session_id,
                        &call_id,
                        &effective_call.name,
                        "",
                    );
                }
                AfterToolCallOutcome::HandoffWithoutBackgroundEvent => {
                    // Take over the JVM rail's handoffWithoutBackgroundEvent:
                    // suppress the tool result (no U*), registry completed by
                    // the rail already.
                    tool_ctx.extra.insert(
                        InFlightDelegationKeys::SUPPRESS_TOOL_RESULT.to_string(),
                        Value::Bool(true),
                    );
                    barge_jvm_mirror::mirror_rail(
                        "delegation_completed",
                        session_id,
                        &call_id,
                        &effective_call.name,
                        "",
                    );
                }
                AfterToolCallOutcome::McpCancelledProgress {
                    tool_name: mcp_tool_name,
                    call_id: mcp_call_id,
                    tool_result,
                } => {
                    // Take over the JVM rails' MCP-cancelled commit
                    // (RemoteA2aProgressSpeakBridge.handleTerminalMcpCancelledFromToolResult):
                    // async CANCELLED progress + lifecycle terminal + pending
                    // cleanup. The shared U/A commit part is skipped (the
                    // deferred A2A settles via the progress speak path).
                    if let Some(host) = tool_ctx.agent.and_then(|a| a.as_duplex_host_agent()) {
                        if let Some(sink) = host.get_mcp_async_task_result_sink() {
                            BackgroundDelegationResultPublisher::publish_mcp_cancelled_from_tool_result(
                                Some(sink.as_ref()),
                                agent_session,
                                tool_result,
                                Some(mcp_tool_name),
                                Some(mcp_call_id),
                            );
                        }
                    }
                    if let Some(Value::Object(meta)) = tool_result.get("_meta") {
                        if let Some(mcp_task_id) = meta
                            .get("mcp_task_id")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.trim().is_empty())
                        {
                            mark_mcp_task_terminal(
                                mcp_task_id,
                                RemoteDelegationProgressPayload::STAGE_CANCELLED,
                            );
                            let pending = PendingRemoteDelegationStore::get(agent_session);
                            if pending
                                .as_ref()
                                .is_some_and(|p| p.mcp_task_id() == Some(mcp_task_id))
                            {
                                PendingRemoteDelegationStore::clear(agent_session);
                            }
                        }
                    }
                    barge_jvm_mirror::mirror_rail(
                        "delegation_completed",
                        session_id,
                        &call_id,
                        &effective_call.name,
                        "",
                    );
                }
            }
        }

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
        let ability = self.base.get_ability(&tool_name);
        self.mcp_tool_adapter
            .execute_single_tool_call(
                &self.base,
                tool_call,
                &tool_args,
                session,
                tag,
                invoke_kwargs,
                ability.as_ref(),
            )
            .await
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

    /// Mirror Java `DuplexAbilityManager.resolveTaskClientCapabilities(toolName,
    /// agentTag)` — delegates to the MCP adapter.
    pub async fn resolve_task_client_capabilities(
        &self,
        tool_name: &str,
        agent_tag: Option<&str>,
    ) -> Option<Arc<dyn McpTaskClientCapabilities>> {
        self.mcp_tool_adapter
            .resolve_task_client_capabilities(&self.base, tool_name, agent_tag)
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
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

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
        dedupe_tool_infos_by_name(infos)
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
        let kwargs = self.mcp_tool_adapter.assemble_tool_kwargs(session, None).await;
        Ok(self
            .dispatch_with_kwargs(tool_call, session, tag, &kwargs)
            .await)
    }
}

// --- free-function helpers (java static methods) ---------------------------

/// Mirror Java `unwrapToolResult(result)`: prefer nested `output`/`response`/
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use crate::foundation::tool::function::LocalFunction;
    use crate::foundation::tool::mcp::{McpClient, McpTool, McpToolCard, McpToolResult};
    use crate::session::agent_session::{AgentCard as SessionAgentCard, AgentSessionApi};
    use crate::single_agent::rail::AgentRef;
    use async_trait::async_trait;
    use serde_json::json;
    use crate::runner::runner::Runner;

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
    fn duplex_ability_manager_list_tool_info_distinct_names() {
        let mut dup = DuplexAbilityManager::new();
        dup.add(ToolCard::new("t2", "zebra", "z").with_params(json!({})));
        dup.add(ToolCard::new("t1", "alpha", "a").with_params(json!({})));
        let infos = dup.list_tool_info();
        let names: Vec<&str> = infos.iter().map(|i| i.name.as_str()).collect();
        // `dedupeToolInfosByName` returns a deterministic (name-sorted) distinct
        // list; Rust's upstream tool order is HashMap-derived, so this is the
        // only stable output.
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
        let out = dedupe_tool_infos_by_name(vec![thin, rich]);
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
        let out2 = dedupe_tool_infos_by_name(vec![rich2, thin2]);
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
        let resolved = dup.mcp_tool_adapter.resolve_duplex_mcp_tool(&tool);
        assert!(resolved.as_async_mcp_tool().is_some());
        // Cached: a second resolve of the same tool returns the cached wrapper.
        let resolved2 = dup.mcp_tool_adapter.resolve_duplex_mcp_tool(&tool);
        assert!(resolved2.as_async_mcp_tool().is_some());
        assert_eq!(
            dup.mcp_tool_adapter.duplex_mcp_tool_cache.lock().unwrap().len(),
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
        let resolved = dup.mcp_tool_adapter.resolve_duplex_mcp_tool(&tool);
        assert!(resolved.as_async_mcp_tool().is_none());
        assert!(resolved.as_mcp_tool().is_none());
        assert!(dup.mcp_tool_adapter.duplex_mcp_tool_cache.lock().unwrap().is_empty());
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
            .mcp_tool_adapter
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
            .mcp_tool_adapter
            .assemble_tool_kwargs(None, None)
            .await;
        assert!(kwargs.controller.is_none());
        assert!(kwargs.session.is_none());
        // prompts are always populated; sink is None for the core ability
        // manager (only a demo-layer subclass implements the sink source).
        assert!(kwargs.prompts.is_some());
    }
}
