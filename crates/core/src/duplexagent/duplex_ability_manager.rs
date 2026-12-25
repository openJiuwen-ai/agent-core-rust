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
//! - **a2a streaming branch** (`executeSingleToolCallWithA2a` ->
//!   `A2aCapableRemoteAgent` streaming) is direct-driven from rust: the
//!   adapter's `Ability::Agent` branch runs
//!   `remote_a2a_tool_executor::execute_remote_a2a_streaming` (registry lookup
//!   → pure-Rust `invoke_streaming` → progress speak + tool-column flush →
//!   ToolMessage). A registry miss falls back to the `JniCallbackTool` / Java
//!   thin-shell path, which materializes the lazy `ResourceMgr` supplier and
//!   mirrors the facade into the registry. Mid-flight frames reach the SA tool
//!   column via `remote_a2a_stream_bridge` (process-scoped mutex bound in
//!   `ReactLoop.invoke_tools`) — the tool-column forwarder lives in
//!   `client_stream::send_streaming`.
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

use crate::context::context_engine::ContextEngine;
use crate::duplexagent::ability::duplex_mcp_tool_adapter::{error_entry, DuplexMcpToolAdapter};
use crate::duplexagent::ability::tool_call_json_support::build_tool_message_content;
use crate::duplexagent::ability::tool_info_list_support::dedupe_tool_infos_by_name;
use crate::duplexagent::async_tasks::api::mcp_async_task_prompt_config::McpAsyncTaskPromptConfig;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
#[cfg(feature = "tools-mcp")]
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink_source::McpAsyncTaskResultSinkSource;
use crate::duplexagent::async_tasks::tool::async_mcp_tool::AsyncTaskKwargs;
#[cfg(test)]
use crate::duplexagent::delegation::delegation_tool_args_util;
#[cfg(test)]
use crate::duplexagent::delegation::PendingRemoteDelegation;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
#[cfg(test)]
use crate::duplexagent::schema::react_round_context as rrc;
use crate::models::message::ToolMessage;
use crate::models::tool_call::ToolCall;
#[cfg(feature = "tools-mcp")]
use crate::tools::mcp::task::McpTaskClientCapabilities;
#[cfg(feature = "tools-mcp")]
use crate::tools::mcp::McpServerConfig;
use crate::tools::tool_card::{Tool, ToolCard};
use crate::tools::tool_info::ToolInfo;
use crate::session::session::Session;
use crate::agent_base::ability::{
    parse_tool_args, Ability, AbilityManager, AddAbilityResult, BaseAbilityManager,
    ToolExecutionEntry,
};
use crate::agent_base::ability_execution_error::AbilityExecutionError;
use crate::agent_base::agent_card::AgentCard;
#[cfg(test)]
use crate::agent_base::rail::SessionRef;
use crate::agent_base::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, RailError, RailExecutor,
    RailOutcome, ToolCallInputsWithMeta,
};

/// `_skip_tool` extra key (java `ctx.getExtra().get("_skip_tool")`).
const SKIP_TOOL_EXTRA_KEY: &str = "_skip_tool";

/// Host hook for agent-card tools (P0 spike): route a tool call that names a
/// team worker to the team's P2P dispatcher instead of the local tool/MCP
/// chain. `None` means "not an agent card" — dispatch falls through unchanged.
#[async_trait]
pub trait DuplexAgentToolDispatch: Send + Sync {
    async fn dispatch_agent_tool(
        &self,
        tool_call: &ToolCall,
        session: Option<&Session>,
        tag: Option<&str>,
    ) -> Option<ToolExecutionEntry>;
}

/// Duplex `AbilityManager` with optional parallel tool execution and the
/// mcp.task direct-connection chain.
pub struct DuplexAbilityManager {
    /// The base registry. Registration surface stays on `BaseAbilityManager`
    /// per the Chunk A seam (`add`/`add_tool`/`get_ability`/`list_all`/...).
    base: BaseAbilityManager,
    /// Parallel-execution flag. `AtomicBool` so the demo can toggle it through
    /// the agent facade after the agent is `Arc`-shared (mirrors Java
    /// `setParallelToolExecutionEnabled`, which writes a plain boolean but the
    /// agent is never shared across threads the same way).
    parallel_tool_execution_enabled: std::sync::atomic::AtomicBool,
    /// MCP duplex adapter — owns the mcp sink / prompt config / AsyncMcpTool
    /// cache and the whole MCP tool-dispatch branch (mirrors Java composition of
    /// a `DuplexMcpToolAdapter` inside `DuplexAbilityManager`).
    mcp_tool_adapter: DuplexMcpToolAdapter,
    /// Late-registered tool cards (schema only) added via the JNI `&self` path
    /// (2c-β-4: `add_tool_shared`). Same `Arc::get_mut` impedance as
    /// [`crate::duplexagent::duplex_react_agent::DuplexReActAgent::register_rail_shared`]
    /// — the `init()`-stashed `Weak` back-refs block `&mut self.add`, so a
    /// shared inbox under a `Mutex` is the only reachable write path. Drained as
    /// a snapshot by [`list_tool_info`] (merged with `base`). Tool *instances*
    /// stay on the java `Runner.resourceMgr()`; dispatch bridge is a later cut.
    shared_tool_cards: Mutex<HashMap<String, ToolCard>>,
    /// Agent-card registry for duplex supervisor mode. Empty by default; the
    /// duplex supervisor registers its P2P worker cards here so they appear in
    /// `list_tool_info` (the LLM's tool list) and can be routed through
    /// [`DuplexAgentToolDispatch`].
    agent_cards: Mutex<HashMap<String, AgentCard>>,
    /// Optional host hook for agent-card dispatch (P2P). `None` keeps the
    /// existing local tool/MCP path byte-for-byte unchanged.
    agent_dispatch: std::sync::RwLock<Option<Arc<dyn DuplexAgentToolDispatch>>>,
}

impl DuplexAbilityManager {
    /// Mirror Java `DuplexAbilityManager` (no-arg ctor). The java static block
    /// `McpTaskClientRegistrar.ensureRegistered()` is the reflection bridge this
    /// port removes - rust uses [`McpTaskClient`] directly.
    pub fn new() -> Self {
        Self {
            base: BaseAbilityManager::new(),
            parallel_tool_execution_enabled: std::sync::atomic::AtomicBool::new(false),
            mcp_tool_adapter: DuplexMcpToolAdapter::new(),
            shared_tool_cards: Mutex::new(HashMap::new()),
            agent_cards: Mutex::new(HashMap::new()),
            agent_dispatch: std::sync::RwLock::new(None),
        }
    }

    /// Register a P2P worker card (duplex supervisor mode). `&self` so the
    /// card can be added after `DuplexReActAgent` is `Arc`-shared.
    pub fn add_agent_card(&self, card: AgentCard) -> AddAbilityResult {
        let key = card.id().to_string();
        let mut cards = self
            .agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if cards.contains_key(&key) {
            return AddAbilityResult {
                name: key,
                added: false,
                reason: "already exists".to_string(),
            };
        }
        cards.insert(key.clone(), card);
        AddAbilityResult {
            name: key,
            added: true,
            reason: String::new(),
        }
    }

    /// P2P worker cards, sorted by id for deterministic LLM tool ordering.
    pub fn list_agent_cards(&self) -> Vec<AgentCard> {
        let cards = self
            .agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut cards: Vec<AgentCard> = cards.values().cloned().collect();
        cards.sort_by(|a, b| a.id().cmp(b.id()));
        cards
    }

    /// Install (or clear) the agent-card dispatch hook used by duplex
    /// supervisor mode. `None` restores the default local-tool/MCP behavior.
    pub fn set_agent_dispatch(&self, dispatch: Option<Arc<dyn DuplexAgentToolDispatch>>) {
        *self
            .agent_dispatch
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = dispatch;
    }

    pub fn set_mcp_async_task_result_sink(&self, sink: Option<Arc<dyn McpAsyncTaskResultSink>>) {
        #[cfg(feature = "tools-mcp")]
        self.mcp_tool_adapter.set_mcp_async_task_result_sink(sink);
        #[cfg(not(feature = "tools-mcp"))]
        let _ = sink;
    }

    /// Shared (`&self`) install path for JNI after the agent Arc is registered.
    pub fn set_mcp_async_task_result_sink_shared(
        &self,
        sink: Option<Arc<dyn McpAsyncTaskResultSink>>,
    ) {
        #[cfg(feature = "tools-mcp")]
        self.mcp_tool_adapter.set_mcp_async_task_result_sink(sink);
        #[cfg(not(feature = "tools-mcp"))]
        let _ = sink;
    }

    pub fn get_mcp_async_task_result_sink(&self) -> Option<Arc<dyn McpAsyncTaskResultSink>> {
        #[cfg(feature = "tools-mcp")]
        {
            return self.mcp_tool_adapter.get_mcp_async_task_result_sink();
        }
        #[cfg(not(feature = "tools-mcp"))]
        {
            None
        }
    }

    pub fn set_mcp_async_task_prompt_config(&self, prompt_config: McpAsyncTaskPromptConfig) {
        #[cfg(feature = "tools-mcp")]
        self.mcp_tool_adapter
            .set_mcp_async_task_prompt_config(prompt_config);
        #[cfg(not(feature = "tools-mcp"))]
        let _ = prompt_config;
    }

    pub fn get_mcp_async_task_prompt_config(&self) -> McpAsyncTaskPromptConfig {
        #[cfg(feature = "tools-mcp")]
        {
            return self.mcp_tool_adapter.get_mcp_async_task_prompt_config();
        }
        #[cfg(not(feature = "tools-mcp"))]
        {
            McpAsyncTaskPromptConfig::default()
        }
    }

    /// Mirror Java `setDelegateResumeHintTemplate`: only touches the DA resume
    /// hint on the MCP async-task prompt config (delegates to
    /// `set_mcp_async_task_prompt_config` like the Java setter does). `&self`
    /// because the config lives under the internal `Mutex`.
    pub fn set_delegate_resume_hint_template(
        &self,
        template: impl Into<String>,
    ) -> Result<(), String> {
        #[cfg(feature = "tools-mcp")]
        {
            let mut config = self.mcp_tool_adapter.get_mcp_async_task_prompt_config();
            config
                .set_delegate_resume_hint_template(template)
                .map_err(|e| e.message().to_string())?;
            self.mcp_tool_adapter
                .set_mcp_async_task_prompt_config(config);
        }
        #[cfg(not(feature = "tools-mcp"))]
        let _ = template.into();
        Ok(())
    }

    pub fn is_parallel_tool_execution_enabled(&self) -> bool {
        self.parallel_tool_execution_enabled
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Shared (`&self`) install path for the parallel-execution flag - mirrors
    /// Java `setParallelToolExecutionEnabled(bool)` but reachable after the
    /// agent is `Arc`-shared. The flag is an `AtomicBool` so execute path reads
    /// it without a lock.
    pub fn set_parallel_tool_execution_enabled(&self, enabled: bool) {
        self.parallel_tool_execution_enabled
            .store(enabled, std::sync::atomic::Ordering::Relaxed);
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

    /// Remove a late-registered tool card from the shared inbox — the `&self`
    /// counterpart of [`Self::add_tool_shared`], used when a rail that carried
    /// the card is unregistered. Only the shared inbox is touched (the base
    /// registry needs `&mut self`, which the late-registration path cannot
    /// reach); that is the store the JNI `addTool` path writes to.
    ///
    /// @return true when a card was present and removed
    pub fn remove_tool_shared(&self, name: &str) -> bool {
        let mut shared = self
            .shared_tool_cards
            .lock()
            .expect("shared_tool_cards lock poisoned");
        shared.remove(name).is_some()
    }

    /// `&self` variant of [`Self::add_agent`] for late remote-agent exposure
    /// (the agent is `Arc`-shared by then). Mirrors
    /// [`Self::add_tool_shared`]'s inbox pattern, but agent cards are bridged
    /// into dispatch too: [`Self::get_ability`] consults this inbox so the
    /// `Ability::Agent` branch can drive the direct A2A path.
    pub fn add_agent_shared(&self, card: AgentCard) {
        // Remote-agent exposure rides the agent-card registry (duplex
        // supervisor mode): same `&self` late-registration seam, keyed by card
        // id like [`Self::add_agent_card`]. Idempotent refresh is
        // remove-then-add by the caller (capi exposure orchestration).
        let key = card.id().to_string();
        let mut cards = self
            .agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cards.insert(key, card);
    }

    /// Remove a late-registered remote-agent card by tool name (the LLM-visible
    /// card name; the registry itself is id-keyed, so match either form).
    pub fn remove_agent_shared(&self, tool_name: &str) -> bool {
        let mut cards = self
            .agent_cards
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if cards.remove(tool_name).is_some() {
            return true;
        }
        let id = cards
            .values()
            .find(|c| c.name() == tool_name)
            .map(|c| c.id().to_string());
        match id {
            Some(id) => cards.remove(&id).is_some(),
            None => false,
        }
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
    #[cfg(feature = "tools-mcp")]
    pub fn add_mcp_server(&mut self, config: McpServerConfig) -> AddAbilityResult {
        self.base
            .add_mcp_server(serde_json::to_value(&config).unwrap_or(Value::Null))
    }
    pub fn get_ability(&self, name: &str) -> Option<Ability> {
        // The construction-time base registry wins; late-registered agent
        // cards (supervisor P2P workers + exposed remote agents) are the
        // fallback so dispatch reaches the `Ability::Agent` branch for them.
        // The registry is id-keyed ([`Self::add_agent_card`]) while the LLM
        // calls by card name, so match either form.
        self.base.get_ability(name).or_else(|| {
            let cards = self
                .agent_cards
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            cards
                .get(name)
                .or_else(|| cards.values().find(|c| c.name() == name))
                .cloned()
                .map(Ability::Agent)
        })
        // Late-registered local tool cards (shared inbox) project the same
        // way: dispatch resolves the instance through the resource manager
        // by the card's id/name (see `invoke_registered_tool`), so the card
        // alone closes the loop.
        .or_else(|| self.late_tool_ability(name))
    }

    /// Schema-only projection of a late-registered local tool (the
    /// `shared_tool_cards` inbox). The instance is not carried here — it
    /// lives in the process-global resource manager.
    fn late_tool_ability(&self, name: &str) -> Option<Ability> {
        self.shared_tool_cards
            .lock()
            .expect("shared_tool_cards lock poisoned")
            .get(name)
            .cloned()
            .map(Ability::Tool)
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
        let invoke_kwargs = self
            .mcp_tool_adapter
            .assemble_tool_kwargs(session, Some(&*tool_ctx))
            .await;
        let response_sink = invoke_kwargs.response_meta_sink.clone();
        // Seed the effective call with the sticky-conversation + subtask→query
        // defaults (AbilityManager responsibility, not rail — mirrors Java
        // `DuplexAbilityManager` applying remote-agent arg defaults before the
        // railed body). The before delegation rail (HOST `HostDelegationRail` /
        // WORKER `WorkerInterruptRail`) additionally rewrites `ctx.inputs[
        // tool_args]`; the railed body below re-reads args from `ctx.inputs`
        // after the before fire, so the rail's `conversation_id` injection etc.
        // reach the dispatch (Java reads the same `ToolCallInputs` object).
        // Seed the default-filled args into ctx.inputs so both the before rail
        // and the railed body read the same sticky-conversation defaults.
        let mut defaults_call = single_tool_call.clone();
        crate::duplexagent::ability::remote_a2a_tool_executor::apply_remote_agent_arg_defaults(
            &mut defaults_call,
            tool_ctx.session,
        );
        if let Ok(mut inputs) =
            serde_json::from_value::<ToolCallInputsWithMeta>(tool_ctx.inputs.clone())
        {
            inputs.base.tool_args = Value::String(defaults_call.arguments.clone());
            if let Some(Value::Object(call)) = inputs.base.tool_call.as_mut() {
                if let Some(args) = call.get_mut("arguments") {
                    *args = Value::String(defaults_call.arguments.clone());
                }
            }
            tool_ctx.inputs = serde_json::to_value(&inputs).unwrap_or(Value::Null);
        }

        // Railed body: BEFORE_TOOL_CALL + ON_TOOL_EXCEPTION around dispatch.
        // AFTER_TOOL_CALL is fired *after* writeback so rails
        // (`RemoteAgentDelegationRail` / `WorkerInterruptRail`) see
        // `inputs.toolResult` (Map) — matching Java `railedExecuteSingleToolCall`
        // which sets toolResult before after. The before rail's args rewrite on
        // `ctx.inputs` is visible to the body because `body_factory` receives
        // `&ctx` (mirrors Java body reading the same `ToolCallInputs`).
        // B5b: bind the host agent's callback manager as the RailExecutor firer.
        let firer: Option<&dyn AgentCallbackFirer> = tool_ctx
            .agent
            .and_then(|a| a.as_base_agent())
            .map(|b| b.agent_callback_manager() as &dyn AgentCallbackFirer);
        // The base `AbilityManager::execute` injects the host tool-call id
        // before dispatch. The duplex override runs the railed body instead,
        // so preserve the same contract here (Java local async tools use it to
        // correlate the accepted T with the transcript row).
        let inject_host_call_id = self.base.inject_host_tool_call_id_enabled();
        let outcome = RailExecutor::execute(
            tool_ctx,
            Some(AgentCallbackEvent::BeforeToolCall),
            None, // AfterToolCall deferred until tool_result is on inputs
            Some(AgentCallbackEvent::OnToolException),
            firer,
            |ctx| {
                let kwargs = invoke_kwargs.clone().with_rail_inputs(&ctx.inputs);
                // Mirror Java `railedExecuteSingleToolCall` body:
                //   if (inputs.getToolArgs() != null) toolCall.setArguments(...)
                // Prefer `tool_args` over nested `tool_call.arguments` so HOST
                // `HostDelegationRail`'s sticky `conversation_id`
                // (`session:delegate:navi-agent`) reaches A2A. Reading only
                // `tool_call` dropped the rewrite and fell back to per-call
                // `session:callId` / bare `navi-agent`, breaking 「第N个」resume.
                let mut call: ToolCall =
                    rebuild_tool_call_preferring_tool_args(&ctx.inputs, single_tool_call);
                // The single-agent turn executor stamps `team.turnId` on the
                // session; the Java local async tool uses it as the merge
                // group (per-turn, so a superseding turn cannot overwrite an
                // older in-flight tool call's group).
                let turn_id = ctx
                    .session
                    .and_then(|session| session.as_agent_session_api())
                    .and_then(|session| session.get_state(TURN_ID_STATE_KEY))
                    .and_then(|value| value.as_str().map(str::to_string));
                inject_tool_call_context(
                    &mut call,
                    single_tool_call,
                    inject_host_call_id,
                    turn_id.as_deref(),
                );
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
                let synthetic =
                    serde_json::from_value::<crate::agent_base::rail::ToolCallInputs>(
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

        // AfterToolCall 需要同时看到执行结果、调用前改写的参数和 MCP 响应元数据。
        if let Ok(inputs) =
            serde_json::from_value::<ToolCallInputsWithMeta>(tool_ctx.inputs.clone())
        {
            let meta = response_sink
                .map(|sink| sink.lock().unwrap_or_else(|err| err.into_inner()).clone());
            let inputs =
                inputs.with_response(entry.result.clone(), entry.tool_message.as_ref(), meta);
            tool_ctx.inputs = serde_json::to_value(&inputs).unwrap_or(Value::Null);
        }
        tool_ctx
            .fire(AgentCallbackEvent::AfterToolCall, firer)
            .await;

        // JNI rails mutate a Java-side ctx copy; pull force-finish / suppress
        // back onto this tool_ctx (Java AbilityManager sees the same object).
        let call_id = crate::agent_base::rail_writeback::call_id_from_inputs(&tool_ctx.inputs);
        let call_id = if call_id.is_empty() {
            single_tool_call.id.clone().unwrap_or_default()
        } else {
            call_id
        };
        crate::agent_base::rail_writeback::apply_to_tool_ctx(&call_id, tool_ctx);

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
        // P0 seam: agent-card tools (P2P workers) go through the host hook
        // first. The hook is `None` by default, so the local tool/MCP path is
        // unchanged for every existing duplex user.
        let agent_dispatch = self
            .agent_dispatch
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(dispatch) = agent_dispatch {
            if let Some(entry) = dispatch
                .dispatch_agent_tool(tool_call, session, tag)
                .await
            {
                return entry;
            }
        }

        let tool_name = tool_call.name.clone();
        let tool_args = parse_tool_args(&tool_call.arguments);
        // Ability resolution order (all inboxes): construction-time base
        // registry → late-registered agent cards (supervisor P2P workers +
        // exposed remote agents: `Ability::Agent` → the adapter's
        // direct-drive A2A branch — WITHOUT this the tool falls into the
        // MCP/resource_mgr fallback and the call never leaves the local
        // machine) → late-registered local tool cards (`Ability::Tool` →
        // resource_mgr instance). The duplex `get_ability` override must be
        // the resolver here; going straight to `self.base.get_ability`
        // silently bypasses every late-registered card.
        let ability = self.get_ability(&tool_name);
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
        let entry = self
            .run_single_tool_call(&mut tool_ctx, single_tool_call, session, tag)
            .await;
        // Mirror Java `mergeExtra(toolCtx, parentCtx)` (finally path): merge
        // the tool ctx's extra (rails + tool side effects) back onto the
        // parent ctx. The execute surface holds `&AgentCallbackContext`
        // (immutable), so the writeback goes through rail_writeback
        // (`apply_pending_extra` merges onto the live ctx at the caller).
        // `_skip_tool` is internal and removed first, like Java's finally.
        let mut merged = tool_ctx.extra.clone();
        merged.remove(SKIP_TOOL_EXTRA_KEY);
        crate::agent_base::rail_writeback::stash_extra(merged);
        entry
    }

    /// Mirror Java `DuplexAbilityManager.resolveTaskClientCapabilities(toolName,
    /// agentTag)` — delegates to the MCP adapter.
    #[cfg(feature = "tools-mcp")]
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

/// Rebuild the dispatch [`ToolCall`] the way Java does after BeforeToolCall:
/// prefer `inputs.tool_args` (rail rewrite) over nested `tool_call.arguments`.
/// Session-state key carrying the duplex turn id. The literal matches
/// `runner::duplex_turns::TEAM_TURN_ID_KEY`; `duplexagent` architecture gates
/// forbid naming `runner` / `multi_agent_bridge` here.
const TURN_ID_STATE_KEY: &str = "team.turnId";

/// Mirror the base `AbilityManager::execute` host-call-id contract for the
/// railed duplex dispatch and add the per-turn id:
/// - `_ojw_host_tool_call_id`: the Java local tool correlates an async
///   `accepted` result with the transcript row (later replaced by the
///   late-result merge rail);
/// - `_ojw_turn_id`: the local-async merge group, so a superseding turn
///   cannot overwrite an older in-flight call's group.
fn inject_tool_call_context(
    call: &mut ToolCall,
    original: &ToolCall,
    inject_host_call_id: bool,
    turn_id: Option<&str>,
) {
    let turn_id = turn_id.filter(|value| !value.trim().is_empty());
    if !inject_host_call_id && turn_id.is_none() {
        return;
    }
    let Ok(Value::Object(mut args)) = serde_json::from_str::<Value>(&call.arguments) else {
        return;
    };
    if inject_host_call_id {
        let call_id = call
            .id
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| original.id.as_deref().filter(|value| !value.trim().is_empty()));
        if let Some(call_id) = call_id {
            args.insert(
                "_ojw_host_tool_call_id".to_string(),
                Value::String(call_id.to_string()),
            );
        }
    }
    if let Some(turn_id) = turn_id {
        args.insert(
            "_ojw_turn_id".to_string(),
            Value::String(turn_id.to_string()),
        );
    }
    if let Ok(text) = serde_json::to_string(&Value::Object(args)) {
        call.arguments = text;
    }
}

fn rebuild_tool_call_preferring_tool_args(inputs_value: &Value, fallback: &ToolCall) -> ToolCall {
    let Ok(inputs) = serde_json::from_value::<ToolCallInputsWithMeta>(inputs_value.clone()) else {
        return fallback.clone();
    };
    let mut call = inputs
        .base
        .tool_call
        .as_ref()
        .and_then(|v| serde_json::from_value::<ToolCall>(v.clone()).ok())
        .unwrap_or_else(|| fallback.clone());
    // Java `!inputs.getToolName().isEmpty()` — null/empty only (a blank name
    // still wins over the fallback).
    if !inputs.base.tool_name.is_empty() {
        call.name = inputs.base.tool_name.clone();
    }
    // Java `if (inputs.getToolArgs() != null)`: a String passes through
    // verbatim (even blank); any other value serializes via
    // `ToolCallJsonSupport.mapper().writeValueAsString` (numbers included).
    match &inputs.base.tool_args {
        Value::String(s) => {
            call.arguments = s.clone();
        }
        Value::Null => {}
        other => {
            if let Ok(s) = serde_json::to_string(other) {
                call.arguments = s;
            }
        }
    }
    call
}

impl Default for DuplexAbilityManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "tools-mcp")]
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

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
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
        {
            // Agent cards (duplex supervisor mode + remote exposure both
            // register here; empty by default).
            let cards = self
                .agent_cards
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for card in cards.values() {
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
        if self.is_parallel_tool_execution_enabled() && tool_calls.len() > 1 {
            // Java `CachedThreadPool` + `Future.get()` -> rust `join_all` over
            // async blocks (cooperative; no separate threads). `join_all`
            // preserves index order (java fills `finalResults.set(slot, ...)`).
            let futs = tool_calls.iter().map(|tc| {
                let tc = tc.clone();
                async move {
                    let entry = self.execute_one_tool_call(ctx, &tc, session, tag).await;
                    record_completed_tool(ctx, &entry);
                    entry
                }
            });
            futures::future::join_all(futs).await
        } else {
            let mut results = Vec::with_capacity(tool_calls.len());
            for tc in tool_calls {
                let entry = self.execute_one_tool_call(ctx, tc, session, tag).await;
                record_completed_tool(ctx, &entry);
                results.push(entry);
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
        let kwargs = self
            .mcp_tool_adapter
            .assemble_tool_kwargs(session, None)
            .await;
        Ok(self
            .dispatch_with_kwargs(tool_call, session, tag, &kwargs)
            .await)
    }
}

/// 每个调用一完成就保存/交接结果，不能等整批 join_all 后才通知后继窗口。
fn record_completed_tool(ctx: &AgentCallbackContext<'_>, entry: &ToolExecutionEntry) {
    let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) else {
        return;
    };
    let Some(message) = entry.tool_message.as_ref() else {
        return;
    };
    use crate::duplexagent::react::reactloop::react_force_finish_support as finish;
    if let Ok(base) = serde_json::from_value(serde_json::to_value(message).unwrap_or(Value::Null)) {
        crate::duplexagent::delegation::in_flight_completed_tool_store::InFlightCompletedToolStore::put_tool(session.session_id(), base);
    }
    if finish::is_current_host_superseded(session) {
        finish::publish_staging_as_background_completion(
            ctx,
            session,
            std::slice::from_ref(message),
        );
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
    use crate::common::schema::BaseCard;
    use crate::tools::function::LocalFunction;
    use crate::tools::mcp::task::McpTaskClient;
    use crate::tools::mcp::{McpClient, McpTool, McpToolCard, McpToolResult};
    use crate::runner::Runner;
    use crate::session::agent_session::{AgentCard as SessionAgentCard, AgentSessionApi};
    use crate::agent_base::rail::AgentRef;
    use async_trait::async_trait;
    use serde_json::json;

    #[test]
    fn remote_agent_defaults_mirror_subtask_and_per_call_conversation_id() {
        // Mirrors Java `RemoteA2aToolExecutor.execute`'s
        // `putIfAbsent("conversation_id", sessionId + ":" + callId)` fallback
        // (the rails normally inject the sticky delegate id first).
        let session = AgentSessionApi::create(Some("sess-host"), None, SessionAgentCard::None);
        let mut call = ToolCall::new("c1", "navi-agent", r#"{"subtask":"第一个"}"#);
        crate::duplexagent::ability::remote_a2a_tool_executor::apply_remote_agent_arg_defaults(
            &mut call,
            Some(&session as &dyn SessionRef),
        );
        let args = delegation_tool_args_util::parse_args(&call.arguments);
        assert_eq!(args.get("query").and_then(|v| v.as_str()), Some("第一个"));
        assert_eq!(
            args.get("conversation_id").and_then(|v| v.as_str()),
            Some("sess-host:c1")
        );
    }

    #[test]
    fn rebuild_prefers_tool_args_sticky_over_nested_tool_call() {
        let original = ToolCall::new(
            "c1",
            "navi-agent",
            r#"{"subtask":"第3个","conversation_id":"sess:c1"}"#,
        );
        let inputs = json!({
            "tool_call": {
                "id": "c1",
                "type": "function",
                "name": "navi-agent",
                "arguments": "{\"subtask\":\"第3个\",\"conversation_id\":\"sess:c1\"}"
            },
            "tool_name": "navi-agent",
            "tool_args": "{\"subtask\":\"第3个\",\"conversation_id\":\"sess:delegate:navi-agent\"}"
        });
        let rebuilt = rebuild_tool_call_preferring_tool_args(&inputs, &original);
        let args = delegation_tool_args_util::parse_args(&rebuilt.arguments);
        assert_eq!(
            args.get("conversation_id").and_then(|v| v.as_str()),
            Some("sess:delegate:navi-agent")
        );
    }

    #[test]
    fn remote_agent_defaults_preserve_existing_query_and_conversation_id() {
        let mut call = ToolCall::new(
            "c1",
            "navi-agent",
            r#"{"subtask":"第一个","query":"保留","conversation_id":"sticky"}"#,
        );
        crate::duplexagent::ability::remote_a2a_tool_executor::apply_remote_agent_arg_defaults(
            &mut call, None,
        );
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
        crate::duplexagent::ability::remote_a2a_tool_executor::apply_remote_agent_arg_defaults(
            &mut call,
            Some(&session as &dyn SessionRef),
        );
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
        crate::duplexagent::ability::remote_a2a_tool_executor::apply_remote_agent_arg_defaults(
            &mut call,
            Some(&session as &dyn SessionRef),
        );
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

    /// The shared agent-card inbox is bridged both ways — projected into
    /// `list_tool_info` (LLM visibility) and resolved by `get_ability` (the
    /// `Ability::Agent` dispatch branch), with the base registry winning on a
    /// key collision.
    #[test]
    fn exposed_agent_cards_are_visible_and_dispatchable() {
        let mut dup = DuplexAbilityManager::new();
        let card = AgentCard::new("remote-01", "navi-agent", "远端导航");
        dup.add_agent_shared(card);

        // LLM visibility.
        let infos = dup.list_tool_info();
        assert!(infos.iter().any(|t| t.name == "navi-agent"));

        // Dispatch bridge: resolves as Ability::Agent with the registry-key id.
        match dup.get_ability("navi-agent") {
            Some(Ability::Agent(card)) => assert_eq!(card.id(), "remote-01"),
            other => panic!("expected Ability::Agent, got {other:?}"),
        }

        // Base registry wins on a key collision.
        dup.base_mut()
            .add_agent(AgentCard::new("base-agent", "poi-agent", "本地"));
        dup.add_agent_shared(AgentCard::new("remote-02", "poi-agent", "远端"));
        match dup.get_ability("poi-agent") {
            Some(Ability::Agent(card)) => assert_eq!(card.id(), "base-agent"),
            other => panic!("expected base Ability::Agent, got {other:?}"),
        }

        // Removal.
        assert!(dup.remove_agent_shared("navi-agent"));
        assert!(dup.get_ability("navi-agent").is_none());
        assert!(!dup.remove_agent_shared("navi-agent"));
    }

    #[test]
    fn duplex_ability_manager_list_tool_info_distinct_names() {
        let mut dup = DuplexAbilityManager::new();
        dup.add(ToolCard::new("t2", "zebra", "z").with_params(json!({})));
        dup.add(ToolCard::new("t1", "alpha", "a").with_params(json!({})));
        let infos = dup.list_tool_info();
        let mut names: Vec<&str> = infos.iter().map(|i| i.name.as_str()).collect();
        // Test intent is dedup (distinct names), not order: the upstream base
        // registry is a HashMap, so `values()` iteration order is
        // hash-seed-dependent here. `dedupeToolInfosByName` preserves first-seen
        // order (Java `LinkedHashMap`), which for this manager is the HashMap
        // iteration order — so only the distinct set is asserted, deterministically.
        names.sort_unstable();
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
            method: &str,
            params: &Value,
            _: f32,
        ) -> Result<Value, BaseError> {
            if method != "tools/call" || params["name"] != "metadataLookup" {
                return Ok(json!({}));
            }
            assert!(params.get("task").is_none());
            Ok(json!({
                "content": [{"type":"text","text":"first"}, {"type":"text","text":"second"}],
                "isError": params["arguments"]["fail"] == true,
                "structuredContent": {"count": 2},
                "_meta": {"trace": params["_meta"]["trace"], "fromServer": true}
            }))
        }
    }

    #[tokio::test]
    async fn sdk_response_metadata_survives_duplex_tool_success_and_error() {
        use crate::tools::SdkMcpClient;

        let config = serde_json::from_value(json!({
            "server_id": "meta-test",
            "server_name": "test",
            "server_path": "http://127.0.0.1:1/mcp"
        }))
        .unwrap();
        let sdk = SdkMcpClient::from_config(config).unwrap();
        sdk.replace_sync_client(Arc::new(StubMcpClient), None)
            .await
            .unwrap();
        let raw = sdk
            .call_tool_with_meta("metadataLookup", &json!({}), None, 1.)
            .await
            .unwrap();
        assert_eq!(raw["structuredContent"]["count"], 2);
        assert_eq!(raw["content"].as_array().unwrap().len(), 2);
        let card = McpToolCard {
            base: BaseCard::with_id("meta-test.test.metadataLookup", "metadataLookup", "test"),
            server_name: "test".into(),
            server_id: "meta-test".into(),
            input_params: json!({}),
        };
        let tool: Arc<dyn Tool> = Arc::new(McpTool::new(
            sdk.clone(),
            card,
            "meta-test.test.metadataLookup".into(),
            Some(sdk.clone()),
        ));
        let adapter = DuplexAbilityManager::new().mcp_tool_adapter;
        for fail in [false, true] {
            let kwargs = adapter
                .assemble_tool_kwargs(None, None)
                .await
                .with_rail_inputs(
                    &json!({"tool_request_meta": {"trace": if fail { "bad" } else { "ok" }}}),
                );
            let entry = adapter
                .invoke_resolved_tool(
                    &ToolCall::new("c", "metadataLookup", "{}"),
                    &json!({"fail": fail}),
                    None,
                    &kwargs,
                    tool.clone(),
                )
                .await;
            if fail {
                let message = entry.result.as_str().unwrap();
                assert!(message.starts_with("Tool execution error:"), "{message}");
                assert!(message.contains("first\nsecond"), "{message}");
            } else {
                assert_eq!(entry.result, json!("first\nsecond"));
            }
            let meta = kwargs.response_meta_sink.unwrap();
            let response = meta.lock().unwrap();
            assert_eq!(response["trace"], if fail { "bad" } else { "ok" });
            assert_eq!(response["fromServer"], true);
        }
        sdk.disconnect(1.).await.unwrap();
    }

    #[test]
    fn resolve_duplex_mcp_tool_wraps_mcp_tool_and_caches() {
        let card = McpToolCard {
            base: BaseCard::with_id("srv.srv.search", "search", "d"),
            server_name: "srv".into(),
            server_id: "srv".into(),
            input_params: json!({}),
        };
        let client: Arc<dyn McpClient> = Arc::new(StubMcpClient);
        let mcp_tool = McpTool::new(client, card, "srv.srv.search".into(), None);
        let tool: Arc<dyn Tool> = Arc::new(mcp_tool);
        let dup = DuplexAbilityManager::new();
        let resolved = dup.mcp_tool_adapter.resolve_duplex_mcp_tool(&tool);
        assert!(resolved.as_mcp_task_tool().is_some());
        // Cached: a second resolve of the same tool returns the cached wrapper.
        let resolved2 = dup.mcp_tool_adapter.resolve_duplex_mcp_tool(&tool);
        assert!(resolved2.as_mcp_task_tool().is_some());
        assert_eq!(
            dup.mcp_tool_adapter
                .duplex_mcp_tool_cache
                .lock()
                .unwrap()
                .len(),
            1,
            "cache should hold exactly one entry"
        );
    }

    #[test]
    fn resolve_duplex_mcp_tool_prefers_carried_task_view() {
        // When the McpTool carries a task view from the creation point, the
        // resolved AsyncMcpTool must use that very view (the facade's own
        // task impl) instead of re-wrapping the erased client.
        let card = McpToolCard {
            base: BaseCard::with_id("srv.srv.search", "search", "d"),
            server_name: "srv".into(),
            server_id: "srv".into(),
            input_params: json!({}),
        };
        let client: Arc<dyn McpClient> = Arc::new(StubMcpClient);
        let carried: Arc<dyn McpTaskClientCapabilities> =
            Arc::new(McpTaskClient::new(client.clone()));
        let mcp_tool = McpTool::new(
            client,
            card,
            "srv.srv.search".into(),
            Some(Arc::clone(&carried)),
        );
        let tool: Arc<dyn Tool> = Arc::new(mcp_tool);
        let dup = DuplexAbilityManager::new();
        let resolved = dup.mcp_tool_adapter.resolve_duplex_mcp_tool(&tool);
        let async_tool = resolved
            .as_mcp_task_tool()
            .expect("must resolve to AsyncMcpTool");
        assert!(
            Arc::ptr_eq(async_tool.task_client(), &carried),
            "AsyncMcpTool must use the task view carried from the creation point"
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
        assert!(resolved.as_mcp_task_tool().is_none());
        assert!(resolved.as_mcp_tool().is_none());
        assert!(dup
            .mcp_tool_adapter
            .duplex_mcp_tool_cache
            .lock()
            .unwrap()
            .is_empty());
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
    fn tool_metadata_follows_rail_rewrites_and_preserves_call_result() {
        let call = ToolCall::new("c-1", "lookup", "{}");
        let mut inputs = ToolCallInputsWithMeta::from_tool_call(&call);
        let mut kwargs = AsyncTaskKwargs::default();
        kwargs.request_meta = Some(serde_json::json!({"old": true}));
        inputs.base.tool_args = serde_json::json!({"value": "new"});
        inputs.tool_request_meta = Some(serde_json::Map::from_iter([(
            "trace".into(),
            serde_json::json!("current"),
        )]));
        let kwargs = kwargs.with_rail_inputs(&serde_json::to_value(&inputs).unwrap());
        assert_eq!(
            kwargs.request_meta,
            Some(serde_json::json!({"trace": "current"}))
        );
        let response = serde_json::Map::from_iter([("server".into(), serde_json::json!(7))]);
        let updated = inputs.with_response(
            serde_json::json!({"ok": true}),
            Some(&ToolMessage::new("c-1", "done")),
            Some(response),
        );
        assert_eq!(updated.base.tool_args["value"], "new");
        assert_eq!(updated.base.tool_msg.unwrap()["tool_call_id"], "c-1");
        assert_eq!(updated.base.tool_result.unwrap()["ok"], true);
        assert_eq!(updated.tool_request_meta.unwrap()["trace"], "current");
        assert_eq!(updated.tool_response_meta.unwrap()["server"], 7);
        let cleared = kwargs.with_rail_inputs(&serde_json::json!({"tool_request_meta": {}}));
        assert!(cleared.request_meta.is_none());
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

    use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
    use crate::duplexagent::react::ReactRuntimeConfig;
    use crate::session::agent_session::TaskScopedAgentSessionApi;
    use crate::agent_base::react_config::ReActConfig;

    fn sink_test_card() -> AgentCard {
        AgentCard::new("react-ctrl-1", "DuplexReActAgent", "test host")
    }

    fn sink_test_runtime_config() -> ReactRuntimeConfig {
        // ReactLoop::new requires a model_client_config (builds a `Model`). A
        // known provider + dummy endpoint builds an offline reqwest client (no
        // network at construction) - see `create_model_client` tests.
        let mut rc = ReActConfig::new();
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

    /// Java `assembleToolKwargs` injects the session unconditionally
    /// (`if (session != null) kwargs.put("session", session)`). The ctx-less
    /// mcp.task direct chain previously lost the session completely; it must
    /// now carry it so `maybe_invoke_async_task` does not fail-fast on a
    /// missing session.
    #[tokio::test]
    async fn assemble_tool_kwargs_injects_session_without_ctx() {
        let agent = sink_build_agent().await;
        let session = Session::new(Some("direct-sid"));
        let kwargs = agent
            .duplex_ability_manager()
            .mcp_tool_adapter
            .assemble_tool_kwargs(Some(&session), None)
            .await;
        assert!(kwargs.controller.is_none(), "no ctx -> no controller");
        assert_eq!(
            kwargs.session.as_ref().map(|s| s.session_id()),
            Some("direct-sid"),
            "session must be injected from the param even with ctx==None"
        );
    }

    struct RecordingAgentDispatch {
        calls: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl DuplexAgentToolDispatch for RecordingAgentDispatch {
        async fn dispatch_agent_tool(
            &self,
            tool_call: &ToolCall,
            _session: Option<&Session>,
            _tag: Option<&str>,
        ) -> Option<ToolExecutionEntry> {
            if tool_call.name == "worker" {
                self.calls
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(tool_call.name.clone());
                Some(ToolExecutionEntry {
                    result: json!({"output": "p2p-ok"}),
                    tool_message: None,
                })
            } else {
                None
            }
        }
    }

    /// P0 seam: a duplex supervisor's agent-card tool calls must reach the
    /// host's P2P dispatcher, while regular tools keep the local path.
    #[tokio::test]
    async fn agent_card_dispatch_hook_routes_worker_tools() {
        let mgr = DuplexAbilityManager::new();
        mgr.add_agent_card(AgentCard::new("worker", "worker", "worker"));
        let hook = Arc::new(RecordingAgentDispatch {
            calls: Mutex::new(Vec::new()),
        });
        mgr.set_agent_dispatch(Some(hook.clone()));

        let entry = AbilityManager::execute_single_tool_call(
            &mgr,
            &ToolCall::new("c1", "worker", "{}"),
            None,
            None,
        )
        .await
        .expect("agent dispatch");
        assert_eq!(entry.result["output"], "p2p-ok");
        assert_eq!(
            hook.calls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .as_slice(),
            ["worker".to_string()]
        );

        // Regular tools are not intercepted by the agent hook.
        let plain = AbilityManager::execute_single_tool_call(
            &mgr,
            &ToolCall::new("c2", "plain", "{}"),
            None,
            None,
        )
        .await
        .expect("plain dispatch returns an error entry, not the hook result");
        assert_ne!(plain.result["output"], "p2p-ok");

        let infos = mgr.list_tool_info();
        assert!(
            infos.iter().any(|info| info.name == "worker"),
            "worker card must be visible in the LLM tool list"
        );
    }

    #[test]
    fn late_agent_card_resolves_as_ability_agent() {
        // Expose puts a remote card into the agent_cards registry via
        // add_agent_shared (key = card.id(); the LLM calls by card name, so
        // get_ability matches both). dispatch_with_kwargs must resolve it as
        // Ability::Agent through get_ability to reach the adapter's A2A
        // direct-drive branch — a card that misses that resolution falls into
        // the MCP/resource_mgr fallback and the call never leaves the local
        // machine.
        let manager = DuplexAbilityManager::new();
        assert!(manager.get_ability("Jiuwen Camera Agent-agent").is_none());

        let card = AgentCard::new(
            "Jiuwen Camera Agent",
            "Jiuwen Camera Agent-agent",
            "Camera provider device agent, takes photos on request",
        );
        manager.add_agent_shared(card);

        match manager.get_ability("Jiuwen Camera Agent-agent").unwrap() {
            Ability::Agent(card) => {
                assert_eq!(card.name(), "Jiuwen Camera Agent-agent");
            }
            other => panic!("expected Ability::Agent, got {other:?}"),
        }
    }

    #[test]
    fn host_call_and_turn_ids_are_injected_into_duplex_dispatch_args() {
        let original = ToolCall::new(
            "call-42",
            "carControlAgent",
            r#"{"subtask":"把空调调到24度"}"#,
        );
        let mut call = original.clone();
        inject_tool_call_context(&mut call, &original, true, Some("android-turn-7"));
        let args: Value = serde_json::from_str(&call.arguments).expect("args json");
        assert_eq!(args["_ojw_host_tool_call_id"], "call-42");
        assert_eq!(args["_ojw_turn_id"], "android-turn-7");
        assert_eq!(args["subtask"], "把空调调到24度");

        let mut untouched = original.clone();
        inject_tool_call_context(&mut untouched, &original, false, None);
        assert_eq!(untouched.arguments, original.arguments);
    }
    #[tokio::test]
    async fn parallel_tools_publish_fast_result_before_slow_batch_finishes() {
        use crate::duplexagent::delegation::in_flight_completed_tool_store::InFlightCompletedToolStore;
        use crate::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore;
        use crate::duplexagent::react::merge_window as window;
        use crate::duplexagent::schema::react_round_context as rrc;
        let sid = format!("per-tool-{}", uuid::Uuid::new_v4());
        let session = crate::session::AgentSessionApi::with_id(Some(&sid));
        let fast_name = format!("fast-{}", uuid::Uuid::new_v4());
        let slow_name = format!("slow-{}", uuid::Uuid::new_v4());
        let fast_card = ToolCard::new("", &fast_name, "fast");
        let slow_card = ToolCard::new("", &slow_name, "slow");
        let (release, wait) = std::sync::mpsc::channel();
        let wait = Arc::new(std::sync::Mutex::new(wait));
        let fast = LocalFunction::new(fast_card.clone(), |_| Ok(json!("t11-ready")));
        let slow = LocalFunction::new(slow_card.clone(), move |_| {
            wait.lock()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            Ok(json!("t12-ready"))
        });
        {
            let runner_handle = Runner::global();
            let mut runner = runner_handle.write().await;
            runner.add_tool(Arc::new(fast), false);
            runner.add_tool(Arc::new(slow), false);
        }
        let mut ability = DuplexAbilityManager::new();
        ability.add(fast_card);
        ability.add(slow_card);
        ability.set_parallel_tool_execution_enabled(true);
        let calls = vec![
            ToolCall::new("t11", &fast_name, "{}"),
            ToolCall::new("t12", &slow_name, "{}"),
        ];
        window::merge_window_record_supersede(
            &sid,
            "U2",
            [("t11".into(), fast_name), ("t12".into(), slow_name)],
            [],
        );
        SupersededHostTaskStore::mark(&session, Some("host-u1"), None);
        let ctx = AgentCallbackContext {
            session: Some(&session),
            ..AgentCallbackContext::default()
        };
        rrc::bind_task_scope(Some("host-u1".into()), async {
            let execute = ability.execute(&ctx, &calls, None, None);
            let observe = async {
                tokio::time::timeout(std::time::Duration::from_secs(2), async {
                    while InFlightCompletedToolStore::get_tool(&sid, "t11").is_none() {
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .expect("t11 must arrive independently");
                let (returned, pending) = window::merge_window_close(&sid, "U2", 0).await;
                assert_eq!(returned.len(), 1);
                assert_eq!(returned[0].call_id, "t11");
                assert_eq!(returned[0].output, "t11-ready");
                assert_eq!(pending.len(), 1);
                assert_eq!(pending[0].0, "t12");
                release.send(()).unwrap();
            };
            let (entries, _) = tokio::join!(execute, observe);
            assert_eq!(entries.len(), 2);
        })
        .await;
        window::merge_window_clear_session(&sid);
        SupersededHostTaskStore::clear_session(&sid);
        InFlightCompletedToolStore::clear_session(&sid);
    }
}
