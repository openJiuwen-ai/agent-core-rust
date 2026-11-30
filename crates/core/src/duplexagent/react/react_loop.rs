//! Explicit ReAct loop with visible `ModelContext` message-append sequence.
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.ReactLoop`.
//!
//! # Structure
//!
//! This file is the **Shell** mirroring Java `ReactLoop.java` (568 lines): the
//! struct + constructor + config accessors, `run` / `run_from_pending` /
//! `execute_loop` orchestration, and `fire_before_invoke` /
//! `fire_after_invoke`. Every implementation that Java moved into
//! `react/reactloop/` (9 support classes) lives in the corresponding rust
//! `reactloop/` module files — model invoke, context write, gated tool,
//! force finish, stream support, round policy, tool invoke, stages, utils —
//! and is called directly from here (no forwarding shells).
//!
//! # Rust-specific deviations (documented inline)
//!
//! - `ReactRoundContext.current_task_id()` returns `Option<String>` (Java
//!   returns a nullable `String`); helpers needing a `&str` task id use
//!   `.as_deref().unwrap_or("")`.
//! - `ReactRoundContext.resolve_context_engine(ctx)` is NOT ported (rust
//!   `AgentCallbackContext.extra` is JSON-only, cannot stash a `ContextEngine`
//!   ref). Rust react consumers pass the `ContextEngine` directly. The Java
//!   `resolveContextEngine(ctx)` static forwarder is therefore a no-op stub
//!   here (returns the engine the caller already holds) — see
//!   [`ReactLoop::resolve_context_engine`].
//! - `MessageStamper::stamp_user` / `stamp_background_completion_user` take
//!   `&str` task id (not `Option`); a `None` task id is passed as `""`.
//! - Java statics `logDuplexConfig` / `formatDuplexConfig` are not sunk: they
//!   read `agentOwner.getConfig()` (`instanceof DuplexControllerConfig`), and
//!   the rust `AgentRef` seam exposes no config accessor — the log would be
//!   permanently all-defaults. `logLlmWireOut` / `formatLlmWireOut` belong to
//!   `invokeModelBody` and are handled with the `react_model_invoke` mirror.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::Value;

use crate::context::model_context::ModelContext;
use crate::context::context_engine::ContextEngine;
use crate::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore;
use crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy;
use crate::duplexagent::react::context_commit_policy::ContextCommitPolicy;
use crate::duplexagent::react::context_write_phase::ContextWritePhase;
use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::duplexagent::ua::{NoOpUaCommitListener, UaCommitListener};
use crate::models::message::AssistantMessage;
use crate::models::message::BaseMessage;
use crate::models::message::ToolMessage;
use crate::models::model::Model;
use crate::models::tool_call::ToolCall;
#[cfg(test)]
use crate::models::usage::UsageMetadata;
use crate::tools::tool_info::ToolInfo;
use crate::agent_base::base_agent::BaseAgent;
use crate::agent_base::rail::{AgentCallbackContext, AgentCallbackEvent, InvokeInputs};
use crate::agent_base::react_config::ReActConfig;
// `invoke_plan_model_only` deps - the speculative plan-model path wired by
// `RoutingEventHandler`'s parallel-coordination branch.
use crate::controller::schema::event::InputEvent;
use crate::duplexagent::matcher::coordinator::llm_pending_result::LlmPendingResult;
use crate::duplexagent::matcher::matcher_query_utils::MatcherQueryUtils;
use crate::models::message::UserMessage;

/// Session global flag: `llm_output` chunks were written during this ReAct run.
/// Mirrors Java `ReactLoop.REACT_LLM_OUTPUT_STREAMED`.
pub const REACT_LLM_OUTPUT_STREAMED: &str = "_react_llm_output_streamed";

/// Set on `AgentCallbackContext.extra` when tool results were persisted by a
/// rail/hook. Mirrors Java `ReactLoop.REACT_TOOL_RESULTS_PERSISTED`.
pub const REACT_TOOL_RESULTS_PERSISTED: &str = "react_tool_results_persisted";

/// Optional assistant text for `UaCommitHelper::commit_ta_pair` when
/// force-finish flushes `stagingT` without a model assistant message (e.g.
/// navi pending-speak rail). Mirrors Java
/// `ReactLoop.FORCE_FINISH_TA_ASSISTANT`. Single source is the
/// `ReactRoundContext` const (Java defines both, the loop one aliases it).
pub const FORCE_FINISH_TA_ASSISTANT: &str =
    crate::duplexagent::schema::react_round_context::FORCE_FINISH_TA_ASSISTANT;

/// Explicit ReAct loop with visible `ModelContext` message-append sequence.
///
/// Subclasses (java) may override `prepareModelContext` and
/// `addMessagesToContext` for orchestration-aware context customization; rust
/// surfaces these as overridable methods on the same struct via the
/// (future) live-runner layer.
///
/// Construction requires a `model_client_config` (throws in Java when null);
/// rust surfaces this as a `Result` from [`Model::new`].
pub struct ReactLoop {
    /// `protected final ReactRuntimeConfig runtimeConfig;`
    runtime_config: ReactRuntimeConfig,
    /// `private final Model model;`
    model: Model,
    /// `private volatile boolean sessionUaAtomicityEnabled;`
    session_ua_atomicity_enabled: std::sync::atomic::AtomicBool,
    /// `private volatile UaCommitListener uaCommitListener = new NoOpUaCommitListener();`
    ua_commit_listener: std::sync::Mutex<Arc<dyn UaCommitListener>>,
    /// Session UA gate (wired with atomicity). Used to detect a barge turn
    /// already waiting before `mark_first_a`, so placeholders can be committed
    /// from this host's live buffer (rust ContextEngine is clone-based).
    session_ua_gate: std::sync::Mutex<Option<Arc<crate::duplexagent::ua::SessionUaGate>>>,
}

impl ReactLoop {
    /// Mirror Java ctor `ReactLoop(ReactRuntimeConfig runtimeConfig)`.
    ///
    /// Throws `IllegalStateException("model_client_config is required")` in
    /// Java when `config.getModelClientConfig() == null`; rust returns
    /// `Err`.
    pub fn new(runtime_config: ReactRuntimeConfig) -> Result<Self, String> {
        let config = runtime_config.react_config().clone();
        if config.model_client_config.is_none() {
            return Err("model_client_config is required".to_string());
        }
        let model = Model::new(
            config.model_client_config.clone().unwrap(),
            config.model_config_obj.clone(),
        )
        .map_err(|e| format!("ReactLoop model init failed: {e}"))?;
        Ok(Self {
            runtime_config,
            model,
            session_ua_atomicity_enabled: std::sync::atomic::AtomicBool::new(false),
            ua_commit_listener: std::sync::Mutex::new(Arc::new(NoOpUaCommitListener)),
            session_ua_gate: std::sync::Mutex::new(None),
        })
    }

    /// Test-only constructor that injects a pre-built [`Model`] (built via
    /// [`Model::with_client`]) so the model-invoke paths
    /// (`invoke_plan_model_only`, ...) are unit-testable without a live HTTP
    /// endpoint.
    #[cfg(test)]
    pub fn with_model(runtime_config: ReactRuntimeConfig, model: Model) -> Self {
        Self {
            runtime_config,
            model,
            session_ua_atomicity_enabled: std::sync::atomic::AtomicBool::new(false),
            ua_commit_listener: std::sync::Mutex::new(Arc::new(NoOpUaCommitListener)),
            session_ua_gate: std::sync::Mutex::new(None),
        }
    }

    /// `protected final ReactRuntimeConfig runtimeConfig;` accessor.
    pub fn runtime_config(&self) -> &ReactRuntimeConfig {
        &self.runtime_config
    }

    /// `private final Model model;` accessor.
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Wires session UA atomicity; full deferred commit behavior is applied
    /// in later migration steps. Mirrors Java `configureUaAtomicity`.
    pub fn configure_ua_atomicity(
        &self,
        enabled: bool,
        listener: Option<Arc<dyn UaCommitListener>>,
        gate: Option<Arc<crate::duplexagent::ua::SessionUaGate>>,
    ) {
        self.session_ua_atomicity_enabled
            .store(enabled, std::sync::atomic::Ordering::Relaxed);
        let listener = listener.unwrap_or_else(|| Arc::new(NoOpUaCommitListener));
        *self.ua_commit_listener.lock().unwrap() = listener;
        *self.session_ua_gate.lock().unwrap() = if enabled { gate } else { None };
    }

    /// `public boolean isSessionUaAtomicityEnabled()`.
    pub fn is_session_ua_atomicity_enabled(&self) -> bool {
        self.session_ua_atomicity_enabled
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Borrow the wired UA-commit listener (for the future L4 commit path).
    pub fn ua_commit_listener(&self) -> Arc<dyn UaCommitListener> {
        self.ua_commit_listener.lock().unwrap().clone()
    }

    // ---- L1: static forwarders to `ReactRoundContext` --------------------
    //
    // Java `ReactLoop` exposes ~18 static methods that are 1-line forwarders
    // to `ReactRoundContext` (`bindTaskScope` / `bindUaTurnSeq` /
    // `bindBackgroundCompletionRound` / `isBackgroundCompletionRound` /
    // `bindRemoteDelegationProgressStage` / ...). In rust, `ReactRoundContext`
    // is the source of truth and callers invoke it directly, so these
    // forwarders are NOT sunk (sinking zero-consumer 1-liners violates the
    // sink rule). The few that java `ReactLoop` itself calls internally are
    // invoked via `rrc::...` directly in the L2/L3 bodies below.
    //
    // `resolveContextEngine(AgentCallbackContext)` is the one exception: java
    // stashes the `ContextEngine` in `ctx.extra` and this method pulls it
    // back out. Rust `AgentCallbackContext.extra` is JSON-only (`Value`),
    // cannot hold an engine ref, and rust react consumers pass the engine
    // directly. So this is a no-op here — callers already hold the engine.

    /// Mirror Java `ReactLoop.resolveContextEngine(ctx)`.
    ///
    /// Java recovers a `ContextEngine` stashed in `ctx.getExtra()`; rust
    /// `extra` is JSON-only and cannot hold an engine reference, so rust
    /// react consumers pass the `ContextEngine` directly into each method that
    /// needs it. This method is retained for API parity but is a no-op that
    /// documents the divergence — callers should pass their engine directly
    /// rather than rely on this stub.
    fn round_policy(&self) -> super::reactloop::react_round_policy::RoundPolicy<'_> {
        super::reactloop::react_round_policy::RoundPolicy::new(&self.runtime_config)
    }

    /// Mirror Java `ReactLoop.isRemoteDelegationProgressRound()`. True when a
    /// non-blank progress stage is bound to the current task scope.
    pub fn is_remote_delegation_progress_round(&self) -> bool {
        self.round_policy().is_remote_delegation_progress_round()
    }

    /// Mirror Java `ReactRoundPolicy.commitsAsRemoteProgressRound()`:
    /// stage-bound speak-only rounds (not MCP terminal continue_react).
    pub fn commits_as_remote_progress_round(&self) -> bool {
        self.round_policy().commits_as_remote_progress_round()
    }

    /// Mirror Java `ReactLoop.isTrueBackgroundCompletionRound()`.
    pub fn is_true_background_completion_round(&self) -> bool {
        self.round_policy().is_true_background_completion_round()
    }

    /// Mirror Java `ReactLoop.isBackgroundCompletionRound()` (static
    /// forwarder to `ReactRoundContext`). Kept as an instance method for API
    /// parity with the `is_true_background_completion_round` branch.
    pub fn is_background_completion_round(&self) -> bool {
        self.round_policy().is_background_completion_round()
    }

    /// Mirror Java `ReactLoop.resolveBackgroundContextIdForRound()`.
    ///
    /// Background rounds use an isolated `background-{taskId}` buffer for
    /// LLM inference so the model never sees dangling in-flight
    /// `A(tool_calls)` from the main ReAct loop. Returns `None` on FG rounds.
    pub fn resolve_background_context_id_for_round(&self) -> Option<String> {
        self.round_policy()
            .resolve_background_context_id_for_round()
    }

    /// Mirror Java `ReactLoop.resolveIterationLimit(ReActAgentConfig)`.
    /// Background rounds defer to `background_completion_policy().max_iterations()`;
    /// FG rounds defer to the react config's `max_iterations`.
    ///
    /// Java's `config.getMaxIterations()` is `int`; rust's
    /// `ReActConfig.max_iterations` is `u32` — narrowed to `i32` to match
    /// the java return type and the policy's `i32` accessor.
    pub fn resolve_iteration_limit(&self, config: &ReActConfig) -> i32 {
        self.round_policy().resolve_iteration_limit(config)
    }

    /// Mirror Java `ReactLoop.resolveToolsForRound(AbilityManager)`.
    ///
    /// Rust takes the already-listed `all_tools: Vec<ToolInfo>` (java calls
    /// `abilityManager.listToolInfo()` internally) so this stays a pure
    /// decision over a borrowed slice — the L4 layer will own the
    /// `list_tool_info` call.
    pub fn resolve_tools_for_round(&self, all_tools: &[ToolInfo]) -> Vec<ToolInfo> {
        self.round_policy().resolve_tools_for_round(all_tools)
    }

    /// Mirror Java `ReactLoop.excludeBackgroundOnlyTools(List<ToolInfo>)`.
    pub fn should_defer_user_query(&self, ua_pair_committed: bool) -> bool {
        self.round_policy()
            .should_defer_user_query(self.is_session_ua_atomicity_enabled(), ua_pair_committed)
    }

    /// Mirror Java `ReactLoop.buildSystemMessages()`.
    ///
    /// Rust constructs `BaseMessage` literals directly (java uses
    /// `new SystemMessage(prompt)`); the `From<SystemMessage> for BaseMessage`
    /// conversion is not implemented because rust unifies all message roles
    /// into one `BaseMessage` struct distinguished by the `role` field.
    pub(crate) fn background_completion_policy(&self) -> &BackgroundCompletionPolicy {
        self.runtime_config.background_completion_policy()
    }

    // ---- L4: loop-supporting helpers -----------------------------------
    //
    // These back `run`/`run_from_pending`/`execute_loop` (the L4 core loop,
    // still deferred — see [`ReactLoop`] module doc). Sunk now because their
    // deps are all satisfied and they are real java `ReactLoop` methods with
    // concrete (non-orphan) consumers: the loop itself.

    /// Same-agent barge cooperative stop after tools: host superseded, or any
    /// just-finished call was abandoned / closed with T*A* by a newer turn.
    ///
    /// **Documented adaptation**: Java `ReactLoopStages.executeToolPhase` gates
    /// this branch on `hostSuperseded || isCurrentHostSuperseded(session)` only
    /// (Java's placeholder scan marks the old host superseded, so the
    /// abandoned/placeholder cases surface through the superseded flag). Rust's
    /// clone-based engine can hand a stale peer buffer to the barge scan, so
    /// the host mark can be missed — the extra `is_abandoned_call` /
    /// `had_placeholder` checks (plus the compensating
    /// `SupersededHostTaskStore::mark` in `execute_tool_phase`) recover the
    /// same cooperative stop without the Java shared-buffer visibility.
    pub fn should_cooperative_finish_after_tools(
        session: &crate::session::agent_session::AgentSessionApi,
        tool_messages: &[ToolMessage],
    ) -> bool {
        use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
        if super::reactloop::react_force_finish_support::is_current_host_superseded(session) {
            return true;
        }
        for tm in tool_messages {
            let call_id = tm.tool_call_id.trim();
            if call_id.is_empty() {
                continue;
            }
            if SupersededHostTaskStore::is_abandoned_call(session, call_id) {
                return true;
            }
            if InFlightDelegationRegistry::had_placeholder(session, call_id) {
                return true;
            }
        }
        false
    }

    /// Mirror Java `ReactLoop.fireBeforeInvoke(BaseAgent, ctx, query, inputs)`.
    ///
    /// Sets `ctx.inputs` to an `InvokeInputs` carrying the query (+ payload),
    /// dispatches `BEFORE_INVOKE` through the agent's callback manager, then
    /// returns any force-finish a rail requested (java `tryConsumeForceFinish`).
    /// `None` when no rail short-circuited.
    pub async fn fire_before_invoke<'a, 'b>(
        agent_owner: Option<&'b dyn BaseAgent>,
        ctx: &'b mut AgentCallbackContext<'a>,
        query: &str,
        inputs: Option<&Value>,
    ) -> Option<Value>
    where
        'a: 'b,
    {
        let agent = match agent_owner {
            Some(a) => a,
            None => return None,
        };
        if query.trim().is_empty() {
            return None;
        }
        // java `queryPayload = inputs.getOrDefault("query", query)` — prefer the
        // inputs' query value, fall back to the raw query string.
        let query_payload = inputs
            .and_then(|i| i.get("query"))
            .cloned()
            .unwrap_or_else(|| Value::String(query.to_string()));
        let invoke_inputs = InvokeInputs {
            query: Some(query.to_string()),
            query_payload: Some(query_payload),
            conversation_id: None,
            result: None,
        };
        ctx.inputs = serde_json::to_value(&invoke_inputs).unwrap_or(Value::Null);
        agent
            .fire_callback_event(AgentCallbackEvent::BeforeInvoke, ctx)
            .await;
        super::reactloop::react_force_finish_support::try_consume_force_finish(ctx)
    }

    /// Mirror Java `ReactLoop.fireAfterInvoke(BaseAgent, ctx, result)`.
    ///
    /// Stamps the final result onto the invoke inputs (the query/payload set by
    /// `BEFORE_INVOKE` are preserved), dispatches `AFTER_INVOKE` through the
    /// agent's callback manager, then returns any force-finish a rail
    /// requested. `None` when no rail short-circuited.
    ///
    /// Note: the Java duplex `ReactLoop.run` main path does NOT fire
    /// AFTER_INVOKE (only the SA `ReActAgent.invoke` finally does). Rust keeps
    /// this symmetric finally-dispatch (run / run_from_pending); no rust rail
    /// currently listens on AFTER_INVOKE, so it is a no-op for behaviour.
    pub async fn fire_after_invoke<'a, 'b>(
        agent_owner: Option<&'b dyn BaseAgent>,
        ctx: &'b mut AgentCallbackContext<'a>,
        result: Option<&Value>,
    ) -> Option<Value>
    where
        'a: 'b,
    {
        let agent = match agent_owner {
            Some(a) => a,
            None => return None,
        };
        if let Some(obj) = ctx.inputs.as_object_mut() {
            match result {
                Some(r) => {
                    obj.insert("result".to_string(), r.clone());
                }
                None => {
                    obj.insert("result".to_string(), Value::Null);
                }
            }
        }
        agent
            .fire_callback_event(AgentCallbackEvent::AfterInvoke, ctx)
            .await;
        super::reactloop::react_force_finish_support::try_consume_force_finish(ctx)
    }

    /// Mirror Java `invokePlanModelOnly`. Speculative plan-model invoke used
    /// by `RoutingEventHandler`'s parallel-coordination branch to feed a
    /// [`LlmPendingResult`] into the coordinator (and onward to
    /// `run_from_pending`).
    ///
    /// Goes through the same railed chain java does (107-155):
    /// resolve shared buffer → seed initial context (history/loader) →
    /// build callback ctx with `react_user_query` → stamp iteration 1 →
    /// `railed_call_model` with the *speculative* (never-streaming) body
    /// (java `invokeSpeculativeModelBody`), so BEFORE/AFTER_MODEL_CALL rails
    /// fire. The user query is deferred (ephemeral preview) — never committed
    /// into the buffer.
    ///
    /// **Rust deviations**: Java takes `Event event` (base class with
    /// `inputData`); rust's base [`Event`](crate::controller::schema::event::Event)
    /// has no `input_data` field, so this takes [`InputEvent`] (the concrete
    /// subclass) for [`MatcherQueryUtils::extract_query`], and forwards
    /// `event.base` (the base `Event`) into [`LlmPendingResult::new`] - the
    /// same base java passes through. Java's engine hands out its live
    /// `ModelContext`, so the seed + rail writeback are immediately visible to
    /// a later `run_from_pending` `getContext`; rust's clone-based engine needs
    /// explicit `update_context` write-backs to mirror that.
    ///
    /// `agent_owner` mirrors java's `BaseAgent agentOwner` (java's
    /// `RoutingEventHandler` casts its `DuplexHostAgent` via `asBaseAgent`);
    /// rust resolves it through [`AgentRef`], so `None` when the host agent is
    /// not an `AgentRef` (java would throw the cast) — no rails fire.
    pub async fn invoke_plan_model_only(
        &self,
        event: &InputEvent,
        session: &crate::session::agent_session::AgentSessionApi,
        context_engine: &mut ContextEngine,
        ability_manager: &dyn crate::agent_base::ability::AbilityManager,
        agent_owner: Option<&dyn crate::agent_base::rail::AgentRef>,
    ) -> Result<LlmPendingResult, String> {
        let query = MatcherQueryUtils::extract_query(event)
            .map_err(|e| format!("invoke_plan_model_only failed: {}", e))?;
        let config = self.runtime_config().react_config();
        // Prefer the shared buffer: `createContext` would reload the session
        // checkpoint and wipe in-memory UA/TA commits not yet saveContexts'd
        // (java comment on `resolveSharedModelContext`).
        let mut model_context =
            crate::duplexagent::react::reactloop::react_context_write_support::resolve_shared_model_context(
                context_engine, session,
            );
        // Java `seedInitialReactContext(session, modelContext,
        // roundPolicy.resolveHistoryMessages())`: the speculative routing call
        // must see the static history + loader seed without committing U.
        let history = self.round_policy().resolve_history_messages();
        crate::duplexagent::react::reactloop::react_context_write_support::seed_initial_react_context(
            &self.runtime_config,
            session,
            &mut model_context,
            history,
        )
        .await;
        // Java's engine hands out the live object, so the seed above is
        // immediately visible to a concurrent `run_from_pending`/barge that
        // re-fetches `getContext`; write the clone back to mirror that.
        let shared_context_key = model_context.session_id().to_string();
        if let Some(shared) = context_engine.get_context(&shared_context_key).cloned() {
            super::reactloop::react_context_write_support::merge_remote_progress_from_shared(
                &mut model_context,
                &shared,
            );
        }
        context_engine.update_context(&shared_context_key, model_context.clone());
        let tools = ability_manager.list_tool_info();
        // Same ctx-snapshot pattern as `run`: the callback context borrows a
        // clone while `model_context` is owned mutably for the railed call
        // (rails publish/apply the real context through the writeback channel).
        let ctx_snapshot = model_context.clone();
        let mut ctx = super::reactloop::react_loop_utils::build_callback_context(
            agent_owner,
            config,
            session,
            &ctx_snapshot,
        );
        ctx.extra.insert(
            "react_user_query".to_string(),
            Value::String(query.clone()),
        );
        super::reactloop::react_model_invoke::stamp_model_call_iteration(&mut ctx, 1);
        // Java passes a null event emitter + null stream tracker: the
        // speculative body never streams, so both are inert placeholders.
        let mut stream_tracker =
            crate::duplexagent::base::remote_tool_stream_tracker::RemoteToolStreamTracker::new();
        let railed = super::reactloop::react_model_invoke::railed_call_model(
            &self.model,
            &self.runtime_config,
            agent_owner.and_then(|a| a.as_base_agent()),
            &mut ctx,
            &mut model_context,
            &tools,
            config,
            Some(session),
            None,
            &mut stream_tracker,
            Some(&query),
            &[], // no staging tool messages in the plan round
            0,   // no TA commit round
            self.is_session_ua_atomicity_enabled(),
            true, // speculative body (java `this::invokeSpeculativeModelBody`)
        )
        .await
        .map_err(|e| format!("invoke_plan_model_only failed: {}", e))?;
        // Write back again so rail writeback (apply_rail_context) on the clone
        // reaches the engine entry for the pending hand-off.
        if let Some(shared) = context_engine.get_context(&shared_context_key).cloned() {
            super::reactloop::react_context_write_support::merge_remote_progress_from_shared(
                &mut model_context,
                &shared,
            );
        }
        context_engine.update_context(&shared_context_key, model_context.clone());
        let ai_message = railed.ok_or_else(|| {
            "invoke_plan_model_only failed: model call skipped by rail (force finish)".to_string()
        })?;
        Ok(LlmPendingResult::new(
            ai_message,
            UserMessage::new(&query),
            model_context,
            event.base.clone(),
        ))
    }

    // ---- Chunk 3: execute_loop / run entry-point helpers ------------------

    /// Mirror Java `executeLoop(...)`. Orchestrates the ReAct round: supersede,
    /// obtain assistant, persist turn, execute tools.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute_loop<'a>(
        &self,
        ctx: &mut AgentCallbackContext<'a>,
        model_context: &mut ModelContext,
        query: String,
        ability_manager: &dyn crate::agent_base::ability::AbilityManager,
        session: Option<&crate::session::agent_session::AgentSessionApi>,
        agent_tag: &str,
        config: &ReActConfig,
        start_iteration: i32,
        first_ai_message: Option<AssistantMessage>,
        ua_pair_pre_committed: bool,
        agent_owner: Option<&'a dyn crate::agent_base::rail::AgentRef>,
        context_engine: Option<Arc<tokio::sync::Mutex<ContextEngine>>>,
    ) -> Result<Value, String> {
        // B5b: derive the host agent (as a `BaseAgent` firer) so rail events
        // fired inside the loop dispatch through the agent's callback manager.
        // Mirrors `run`/`run_from_pending` passing `agent_owner.and_then(as_base_agent)`
        // to `fire_before_invoke`; here it is reused at the model-call fire sites
        // (and, in 1b, the tool-call / exception sites).
        let agent: Option<&dyn BaseAgent> = agent_owner.and_then(|a| a.as_base_agent());
        let mut stream_tracker =
            crate::duplexagent::base::remote_tool_stream_tracker::RemoteToolStreamTracker::new();
        // Java e1bcdeb8 removed the pending-A AFTER_MODEL replay entirely:
        // the plan/speculative call already fired AFTER_MODEL inside
        // `railedCallModel`, so a resumed pending message is NOT railed a
        // second time here (`obtain_assistant` skips non-null aiMessage).
        // `firstAiMessage` is moved into `ai_message`, so capture the pre-move
        // flag for the `fromPendingReplay` log predicate below.
        let had_first_ai_message = first_ai_message.is_some();
        let event_emitter =
            super::reactloop::react_loop_stream_support::resolve_stream_event_emitter(ctx);
        let mut carry = super::reactloop::react_loop_stages::Carry {
            query,
            ai_message: first_ai_message,
            ua_pair_committed: ua_pair_pre_committed,
            skip_assistant_persist: ua_pair_pre_committed,
            staging_t: Vec::new(),
            gated_resume_call_ids: HashSet::new(),
            forced_after_model: None,
        };
        let iteration_limit = self.resolve_iteration_limit(config);
        let ua_atomicity = self.is_session_ua_atomicity_enabled();
        let stages = super::reactloop::react_loop_stages::ReactLoopStages::new(self);

        // Engine key must match `prepare_model_context` / `run`:
        // Java `createContext(contextIdOverride, session, …)` keeps sessionId
        // real and isolates via contextId=`background-{taskId}`. Rust's engine
        // is single-key, so bg rounds store under that override id — syncing
        // with only `session.session_id()` would overwrite the FG buffer with
        // the U*d ModelContext (seen as 「第一个」LLM-INPUT = 陆家嘴 U*d only).
        let engine_context_key = if rrc::is_background_completion_round() {
            self.resolve_background_context_id_for_round()
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| model_context.session_id().to_string())
        } else {
            session
                .map(|s| s.session_id().to_string())
                .unwrap_or_else(|| model_context.session_id().to_string())
        };
        let mut iteration = start_iteration;
        while iteration < iteration_limit {
            // Same gate as after_model (mirrors Java `plannedAtStart`): tool
            // calls planned by the previous model response must still run after
            // a barge T*A*, so force-finish on host supersession only when no
            // valid planned calls exist at iteration start.
            let planned_at_start: Vec<ToolCall> = match carry.ai_message.as_ref() {
                Some(ai) => match ai.tool_calls.as_deref() {
                    Some(calls) => {
                        super::reactloop::react_loop_utils::filter_valid_tool_calls(calls)
                    }
                    None => Vec::new(),
                },
                None => Vec::new(),
            };
            if planned_at_start.is_empty() {
                // Force-finish on host supersession at iteration start. Java
                // routes this through `finishForced` (FG-UA commit / BG-progress
                // commit / staging flush), not a bare terminal emit.
                let staging_ref: &[ToolMessage] = &carry.staging_t;
                if let Some(superseded) =
                    super::reactloop::react_force_finish_support::force_finish_if_host_superseded(
                        ctx,
                        session,
                        staging_ref,
                        "iteration_start",
                    )
                {
                    let progress_assistant = carry.ai_message.clone();
                    let flush_base = carry.ai_message.as_ref().map(assistant_persist_base);
                    return Ok(self
                        .finish_forced(
                            ctx,
                            model_context,
                            session,
                            event_emitter.as_deref(),
                            &carry.query,
                            progress_assistant.as_ref(),
                            flush_base.as_ref(),
                            superseded,
                            carry.ua_pair_committed,
                            &carry.staging_t,
                            iteration,
                            context_engine.as_ref(),
                            ua_atomicity,
                            false,
                        )
                        .await);
                }
            }
            let all_tools = ability_manager.list_tool_info();
            let tools = self.resolve_tools_for_round(&all_tools);
            super::reactloop::react_tool_invoke::log_tools(iteration, &tools);
            log::info!("ReactLoop iteration {}/{}", iteration + 1, iteration_limit);
            ctx.extra.insert(
                "react_user_query".to_string(),
                Value::String(carry.query.clone()),
            );

            // Stage: obtain assistant (gated resume / railed model / pending AFTER_MODEL).
            if let Some(result) = stages
                .obtain_assistant(
                    agent,
                    ctx,
                    model_context,
                    &tools,
                    config,
                    session,
                    event_emitter.as_deref(),
                    &mut stream_tracker,
                    iteration,
                    &mut carry,
                    context_engine.as_ref(),
                )
                .await?
            {
                return Ok(result);
            }
            let forced_after_model = carry.forced_after_model.take();

            let raw_calls: Vec<ToolCall> = carry
                .ai_message
                .as_ref()
                .and_then(|a| a.tool_calls.clone())
                .unwrap_or_default();
            let mut valid_tool_calls =
                super::reactloop::react_loop_utils::filter_valid_tool_calls(&raw_calls);
            valid_tool_calls =
                super::reactloop::react_tool_invoke::refine_tool_calls_before_execution(
                    valid_tool_calls,
                    ctx,
                    &carry.query,
                );
            // Before log / UA persist / preregister / early-barge T*A*: empty ids
            // are invisible to find_dangling_tool_calls and barge mirror.
            super::reactloop::react_loop_utils::ensure_tool_call_ids(&mut valid_tool_calls);
            // Mirrors Java ReactLoop 390-393: a background round clears
            // unexpected tool calls when it is NOT a BG-policy round
            // (speak-only progress) OR the policy forbids tool execution.
            if rrc::is_background_completion_round()
                && !valid_tool_calls.is_empty()
                && (!self.round_policy().applies_background_completion_policy()
                    || !self.background_completion_policy().allows_tool_execution())
            {
                log::warn!(
                    "Background completion round ignoring unexpected tool calls: {}",
                    super::reactloop::react_loop_utils::format_tool_calls(&valid_tool_calls)
                );
                valid_tool_calls = Vec::new();
            }
            ctx.extra.insert(
                "react_user_query".to_string(),
                Value::String(carry.query.clone()),
            );

            // java: `fromPendingReplay = firstAiMessage != null && iteration == startIteration`.
            let from_pending_replay = had_first_ai_message && iteration == start_iteration;
            // log_llm_output takes `&BaseMessage`; project the AssistantMessage
            // to role+content (tool_calls are logged separately via valid_tool_calls).
            if let Some(ai) = carry.ai_message.as_ref() {
                let ai_log_base = assistant_base(&ai.content_str());
                super::reactloop::react_model_invoke::log_llm_output(
                    session,
                    iteration + 1,
                    from_pending_replay,
                    &ai_log_base,
                    &valid_tool_calls,
                    Some(ctx),
                );
            }
            // Reusable BaseMessage view of the current model response for the
            // force-finish / flush paths below (they take `Option<&BaseMessage>`).
            let ai_base: Option<BaseMessage> = carry
                .ai_message
                .as_ref()
                .map(|a| assistant_base(&a.content_str()));

            let host_superseded = session
                .map(|s| {
                    super::reactloop::react_force_finish_support::is_current_host_superseded(s)
                })
                .unwrap_or(false);
            // Planned toolCalls must still run when a newer UA turn committed T*A*.
            // Handoff: invoke first, then retire this FG host (do not abort A2A).
            if host_superseded && valid_tool_calls.is_empty() {
                let staging_ref: &[ToolMessage] = &carry.staging_t;
                if let Some(superseded_after_model) =
                    super::reactloop::react_force_finish_support::force_finish_if_host_superseded(
                        ctx,
                        session,
                        staging_ref,
                        "after_model",
                    )
                {
                    // Java routes this through `finishForced` too (commit
                    // steps + terminal emit), closeNonUaToolResults=false.
                    let progress_assistant = carry.ai_message.clone();
                    let flush_base = carry.ai_message.as_ref().map(assistant_persist_base);
                    return Ok(self
                        .finish_forced(
                            ctx,
                            model_context,
                            session,
                            event_emitter.as_deref(),
                            &carry.query,
                            progress_assistant.as_ref(),
                            flush_base.as_ref(),
                            superseded_after_model,
                            carry.ua_pair_committed,
                            &carry.staging_t,
                            iteration,
                            context_engine.as_ref(),
                            ua_atomicity,
                            false,
                        )
                        .await);
                }
            }

            if let Some(forced) = forced_after_model {
                return Ok(self
                    .finish_forced(
                        ctx,
                        model_context,
                        session,
                        event_emitter.as_deref(),
                        &carry.query,
                        carry.ai_message.as_ref(),
                        ai_base.as_ref(),
                        forced,
                        carry.ua_pair_committed,
                        &carry.staging_t,
                        iteration,
                        context_engine.as_ref(),
                        ua_atomicity,
                        // after_model: no T written yet (java passes false).
                        false,
                    )
                    .await);
            }

            rrc::set_stamp_round(iteration);
            // Stage: persist assistant turn into shared history (UA pair / TA
            // flush / add A / handoff skip).
            stages
                .persist_assistant_turn(
                    ctx,
                    model_context,
                    session,
                    &mut carry,
                    &valid_tool_calls,
                    host_superseded,
                    iteration,
                    ua_atomicity,
                    context_engine.as_ref(),
                    &engine_context_key,
                )
                .await;

            // Mirror Java `ReactLoop.executeLoop` answer split: after persisting the
            // assistant turn, a run with no planned tool calls is a final text
            // answer — build it here (loop shell), not inside execute_tool_phase.
            if valid_tool_calls.is_empty() {
                let content = carry
                    .ai_message
                    .as_ref()
                    .map(|a| a.content_str())
                    .unwrap_or_default();
                let result = super::reactloop::react_loop_utils::build_result("answer", &content);
                super::reactloop::react_loop_stream_support::emit_terminal_outcome(
                    ctx,
                    event_emitter.as_deref(),
                    result.clone(),
                );
                return Ok(result);
            }

            if let Some(result) = stages
                .execute_tool_phase(
                    ctx,
                    model_context,
                    session,
                    ability_manager,
                    agent_tag,
                    &mut carry,
                    &valid_tool_calls,
                    host_superseded,
                    iteration,
                    ua_atomicity,
                    event_emitter.as_deref(),
                    context_engine.as_ref(),
                )
                .await?
            {
                return Ok(result);
            }
            iteration += 1;
        }
        let staging_base: Vec<BaseMessage> = carry
            .staging_t
            .iter()
            .map(super::reactloop::react_tool_invoke::tool_message_to_base)
            .collect();
        super::reactloop::react_context_write_support::flush_staging_ta_pair(
            ctx,
            model_context,
            &staging_base,
            iteration_limit - 1,
            None,
            ua_atomicity,
            self.background_completion_policy(),
            context_engine.as_ref(),
            session.map(|s| s.session_id()).unwrap_or_default(),
        )
        .await;
        let error_result = super::reactloop::react_loop_utils::build_result(
            "error",
            "Max iterations reached without completion",
        );
        super::reactloop::react_loop_stream_support::emit_terminal_outcome(
            ctx,
            event_emitter.as_deref(),
            error_result.clone(),
        );
        Ok(error_result)
    }

    /// Mirror Java private `finishForced`: persist the forced result and flush
    /// staging T, then emit the terminal outcome. Background remote-progress
    /// rounds commit a synthetic U+A first so later resume turns see the
    /// delegation progress.
    pub(crate) async fn finish_forced(
        &self,
        ctx: &AgentCallbackContext<'_>,
        model_context: &mut ModelContext,
        session: Option<&crate::session::agent_session::AgentSessionApi>,
        event_emitter: Option<
            &crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter,
        >,
        query: &str,
        progress_assistant: Option<&AssistantMessage>,
        flush_assistant: Option<&BaseMessage>,
        forced: Value,
        ua_pair_committed: bool,
        staging_t: &[ToolMessage],
        round: i32,
        context_engine: Option<&Arc<tokio::sync::Mutex<ContextEngine>>>,
        ua_atomicity: bool,
        close_non_ua_tool_results: bool,
    ) -> Value {
        // Java `roundPolicy.commitsAsRemoteProgressRound()` — stage-bound
        // speak-only rounds (not MCP terminal continue_react).
        let is_progress = self.commits_as_remote_progress_round();
        let sid = session
            .map(|s| s.session_id().to_string())
            .unwrap_or_default();
        let mut ua_target =
            super::reactloop::react_context_write_support::resolve_background_commit_target(
                model_context,
                is_progress,
                self.background_completion_policy(),
                context_engine,
                &sid,
            )
            .await;
        // FG UA-atomicity rounds commit U+A before persist (mirrors Java
        // ReactLoop:501 maybeCommitForegroundUaBeforeForceFinish; guards inside
        // are no-ops for background rounds).
        let ua_listener = self.ua_commit_listener();
        super::reactloop::react_force_finish_support::maybe_commit_foreground_ua_before_force_finish(
            model_context,
            ctx,
            query,
            progress_assistant,
            Some(&forced),
            ua_pair_committed,
            &sid,
            ua_atomicity,
            ua_listener.as_ref(),
        )
        .await;
        super::reactloop::react_force_finish_support::maybe_commit_background_progress_before_force_finish(
            self.is_session_ua_atomicity_enabled(),
            ctx,
            &mut ua_target,
            query,
            progress_assistant,
            Some(&forced),
            ua_pair_committed,
            session,
        )
        .await;
        if let Some(engine) = context_engine {
            let mut ce = engine.lock().await;
            if !rrc::is_background_completion_round() {
                if let Some(shared) = ce.get_context(ua_target.session_id()).cloned() {
                    super::reactloop::react_context_write_support::merge_remote_progress_from_shared(
                        &mut ua_target,
                        &shared,
                    );
                }
            }
            ce.update_context(ua_target.session_id(), ua_target.clone());
        }
        if ua_atomicity {
            let staging_base: Vec<BaseMessage> = staging_t
                .iter()
                .map(super::reactloop::react_tool_invoke::tool_message_to_base)
                .collect();
            super::reactloop::react_context_write_support::flush_staging_ta_pair(
                ctx,
                model_context,
                &staging_base,
                round,
                flush_assistant,
                ua_atomicity,
                self.background_completion_policy(),
                context_engine,
                session.map(|s| s.session_id()).unwrap_or_default(),
            )
            .await;
        } else if close_non_ua_tool_results {
            // UA off + after-tools already wrote T: append a closing A so the
            // next turn is not tool→user (DashScope HTTP 400 on sticky DA
            // sessions such as memory-agent). Mirrors Java finishForced's
            // closeNonUaToolResults branch:
            // `resolveForceFinishAssistant(ctx, null, forced)` +
            // `addReactMessages(ASSISTANT)`.
            let closing =
                super::reactloop::react_force_finish_support::resolve_force_finish_assistant(
                    ctx,
                    None,
                    Some(&forced),
                );
            let closing_base = assistant_base(&closing.content_str());
            super::reactloop::react_context_write_support::add_messages_to_context_with(
                model_context,
                vec![closing_base],
                ContextWritePhase::Assistant,
                ContextCommitPolicy::Loop,
            )
            .await;
        }
        super::reactloop::react_loop_stream_support::emit_terminal_outcome(
            ctx,
            event_emitter,
            forced.clone(),
        );
        forced
    }

    /// Brief write-back of the loop's cloned buffer so barge placeholder /
    /// peer prepares see mid-loop UA with tool_calls without holding the
    /// engine mutex across tool awaits.
    pub(crate) async fn sync_engine_after_commit(
        context_engine: Option<&Arc<tokio::sync::Mutex<ContextEngine>>>,
        context_key: &str,
        model_context: &mut ModelContext,
    ) {
        let Some(engine) = context_engine else {
            return;
        };
        let mut ce = engine.lock().await;
        if !rrc::is_background_completion_round() {
            if let Some(shared) = ce.get_context(context_key).cloned() {
                super::reactloop::react_context_write_support::merge_remote_progress_from_shared(
                    model_context,
                    &shared,
                );
            }
        }
        ce.update_context(context_key, model_context.clone());
    }

    /// When a later UA turn is already registered (barge waiting on the gate),
    /// commit T*A* placeholders from this host before `mark_first_a`.
    ///
    /// Java U2 `commitPlaceholders` sees the live shared `ModelContext` with
    /// dangling `tool_calls`. Rust peers only see clones — if U2's one-shot
    /// commit races empty, afterTool stays `hadPlaceholder=false` and ASYNC
    /// summary never opens. Committing here uses the host buffer that just
    /// persisted UA with tool_calls (+ preregister).
    pub(crate) async fn commit_placeholders_if_barge_waiting(
        &self,
        session: &crate::session::agent_session::AgentSessionApi,
        context_engine: Option<&Arc<tokio::sync::Mutex<ContextEngine>>>,
        model_context: &mut ModelContext,
        engine_context_key: &str,
        session_id: &str,
        ua_turn_seq: i32,
    ) {
        let gate = self.session_ua_gate.lock().unwrap().clone();
        let barge_waiting = gate
            .as_ref()
            .is_some_and(|gate| gate.has_later_turn_registered(session_id, ua_turn_seq));
        // 接管信号可能早于后继注册 gate；仍须在放行前补齐 A1 的占位 T。
        if !barge_waiting
            && !super::reactloop::react_force_finish_support::is_current_host_superseded(session)
        {
            return;
        }
        let Some(engine) = context_engine else {
            return;
        };
        let barge_turn = ua_turn_seq + 1;
        let commit_result = {
            let mut ce = engine.lock().await;
            crate::duplexagent::delegation::in_flight_placeholder_service::InFlightPlaceholderService::commit_placeholders_for_new_user_turn(
                &mut ce,
                session,
                barge_turn,
            )
            .await
        };
        {
            let ce = engine.lock().await;
            if let Some(mc) = ce.get_context(engine_context_key) {
                *model_context = mc.clone();
            }
        }
        crate::common::logging::Loggers::agent().info(&format!(
            "[BARGE-ATTR] firstA commitPlaceholders (barge waiting) sessionId={} hostTurn={} \
             bargeTurn={} supersededHosts={} abandonedCalls={}",
            session_id,
            ua_turn_seq,
            barge_turn,
            commit_result
                .superseded_host_task_ids
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(","),
            commit_result
                .abandoned_call_ids
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(","),
        ));
    }

    /// 首个 A 提交时登记所有工具（含本地工具），供插嘴补占位和逐项交接使用。
    /// Register planned toolCalls into the in-flight registry at first-A
    /// commit time (before `mark_first_a`). Barge placeholder runs after the
    /// gate unblocks and historically depended on hydrate finding dangling
    /// rows; pre-register makes `list_needing_placeholder` non-empty even when
    /// the peer engine clone is still stale.
    pub(crate) fn preregister_planned_tool_calls(
        session: &crate::session::agent_session::AgentSessionApi,
        tool_calls: &[ToolCall],
        user_query: &str,
        ua_turn_seq: i32,
    ) {
        use crate::duplexagent::delegation::in_flight_delegation::InFlightDelegation;
        use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
        use crate::duplexagent::delegation::in_flight_delegation_tool_call_filter::InFlightDelegationToolCallFilter;
        let host = rrc::current_task_id();
        let source_turn = session
            .get_state("team.turnId")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        // 接管扫描与 A1 提交可能交错；普通执行和 pending-plan 回放均在放行 gate 前补登记。
        super::merge_window::register_planned(session.session_id(), &source_turn, tool_calls);
        for tc in tool_calls {
            let Some(call_id) = tc.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if InFlightDelegationRegistry::get(session, call_id).is_some() {
                continue;
            }
            let query =
                InFlightDelegationToolCallFilter::extract_query_from_tool_args(&tc.arguments)
                    .or_else(|| {
                        // navi-agent uses `subtask` rather than `query`.
                        let args =
                            crate::duplexagent::delegation::delegation_tool_args_util::parse_args(
                                &tc.arguments,
                            );
                        args.get("subtask")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|s| s.to_string())
                    })
                    .or_else(|| {
                        let q = user_query.trim();
                        if q.is_empty() {
                            None
                        } else {
                            Some(q.to_string())
                        }
                    });
            let Ok(delegation) = InFlightDelegation::builder()
                .call_id(call_id.to_string())
                .tool_name(tc.name.clone())
                .user_query(query)
                .host_task_id(host.clone())
                .ua_turn_seq(ua_turn_seq)
                .placeholder_committed(false)
                .build()
            else {
                continue;
            };
            InFlightDelegationRegistry::register(session, delegation);
            crate::common::logging::Loggers::agent().info(&format!(
                "[BARGE-ATTR] preregisterInFlight callId={} toolName={} hostTaskId={} sessionId={}",
                call_id,
                tc.name,
                host.as_deref().unwrap_or("-"),
                session.session_id(),
            ));
        }
    }

    /// Mirror Java `run(inputs, session, contextEngine, abilityManager,
    /// agentOwner, agentTag)`.
    ///
    /// Takes `Arc<Mutex<ContextEngine>>` so the task executor can avoid
    /// pinning the engine lock across the whole ReAct/tool await (barge
    /// placeholder must interleave).
    #[allow(clippy::too_many_arguments)]
    pub async fn run<'a>(
        &self,
        inputs: &Value,
        session: &crate::session::agent_session::AgentSessionApi,
        context_engine: Arc<tokio::sync::Mutex<ContextEngine>>,
        ability_manager: &dyn crate::agent_base::ability::AbilityManager,
        agent_owner: Option<&'a dyn crate::agent_base::rail::AgentRef>,
        agent_tag: &str,
    ) -> Result<Value, String> {
        let query = super::reactloop::react_loop_utils::require_query(inputs)?;
        let config = self.runtime_config.react_config();
        // Java passes `roundPolicy.resolveProcessorSpecs()` into every
        // `createContext` (prepareModelContext / resolveSharedModelContext): the
        // runtime config's processors first, falling back to the react config's.
        // The rust ContextEngine applies processor specs engine-wide via
        // `set_processor_specs` (react_agent ReActAgent does this in its
        // constructor / recover path); the duplex agent has no such hook, so
        // apply the resolved processors here before any context is created for
        // this run. Mirrors Java `resolveProcessorSpecs` (runtime wins, else
        // react config).
        {
            let mut ce = context_engine.lock().await;
            let specs = if !self.runtime_config.context_processors().is_empty() {
                self.runtime_config.context_processors().to_vec()
            } else {
                config.context_processors.clone()
            };
            if !specs.is_empty() {
                ce.set_processor_specs(specs);
            }
        }
        // Resolve the context key up front: `prepare_model_context` hands out a
        // CLONE of the engine's context, so the loop's mutations must be written
        // back via `update_context` before the finally-save — otherwise the
        // engine keeps the stale pre-loop entry and the next turn starts with an
        // empty window (cross-turn history loss, 2c-β-10).
        let bg_id = if rrc::is_background_completion_round() {
            self.resolve_background_context_id_for_round()
        } else {
            None
        };
        let context_key = match bg_id.as_deref() {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => session.session_id().to_string(),
        };
        let mut model_context = {
            let mut ce = context_engine.lock().await;
            if rrc::is_background_completion_round() {
                super::reactloop::react_context_write_support::prepare_model_context(
                    &self.runtime_config,
                    &mut ce,
                    session,
                    Some(&query),
                    ContextCommitPolicy::Loop,
                    bg_id.as_deref(),
                    self.is_session_ua_atomicity_enabled(),
                )
                .await
            } else {
                if self.is_session_ua_atomicity_enabled() {
                    super::reactloop::react_context_write_support::prepare_model_context_for_inference(
                        &self.runtime_config,
                        &mut ce,
                        session,
                        self.is_session_ua_atomicity_enabled(),
                    )
                    .await
                } else {
                    super::reactloop::react_context_write_support::prepare_model_context(
                        &self.runtime_config,
                        &mut ce,
                        session,
                        Some(&query),
                        ContextCommitPolicy::Loop,
                        None,
                        self.is_session_ua_atomicity_enabled(),
                    )
                    .await
                }
            }
        };
        // build_callback_context borrows `&'a ModelContext` into the ctx for the
        // loop's lifetime; execute_loop needs `&mut model_context`. Clone a
        // snapshot for the ctx (rails are no-ops without a bound firer, and every
        // loop method that mutates the context takes `model_context` as a direct
        // `&mut` param, so the snapshot is never read for live state).
        let ctx_snapshot = model_context.clone();
        let mut ctx = super::reactloop::react_loop_utils::build_callback_context(
            agent_owner,
            config,
            session,
            &ctx_snapshot,
        );
        // rust `extra` is JSON-only; a ContextEngine cannot be stashed, so the
        // key is a placeholder null (java stashes the engine instance).
        ctx.extra
            .insert(rrc::CONTEXT_ENGINE_EXTRA_KEY.to_string(), Value::Null);
        super::reactloop::react_gated_tool_support::copy_gate_meta_from_inputs(&mut ctx, inputs);
        super::reactloop::react_loop_stream_support::prepare_llm_streaming_session(
            self.runtime_config.is_llm_streaming(),
            Some(session),
        );
        super::reactloop::react_loop_stream_support::register_stream_event_emitter(
            session,
            ability_manager,
            self.background_completion_policy(),
        );

        let event_emitter =
            super::reactloop::react_loop_stream_support::resolve_stream_event_emitter(&ctx);
        let before_invoke_result = Self::fire_before_invoke(
            agent_owner.and_then(|a| a.as_base_agent()),
            &mut ctx,
            &query,
            Some(inputs),
        )
        .await;
        if let Some(result) = before_invoke_result {
            super::reactloop::react_loop_stream_support::emit_terminal_outcome(
                &ctx,
                event_emitter.as_deref(),
                result.clone(),
            );
            // finally: write the loop's context back, then save (2c-β-10).
            {
                let mut ce = context_engine.lock().await;
                if let Some(shared) = ce.get_context(&context_key).cloned() {
                    super::reactloop::react_context_write_support::merge_remote_progress_from_shared(
                        &mut model_context,
                        &shared,
                    );
                }
                ce.update_context(&context_key, model_context.clone());
                let _ = ce.save_contexts_for_agent_session(session).await;
            }
            return Ok(result);
        }

        let result = self
            .execute_loop(
                &mut ctx,
                &mut model_context,
                query,
                ability_manager,
                Some(session),
                agent_tag,
                config,
                0,
                None,
                false,
                agent_owner,
                Some(Arc::clone(&context_engine)),
            )
            .await;
        // finally: AFTER_INVOKE (rust symmetric close; java duplex run does not
        // fire it — see `fire_after_invoke` doc) + save contexts.
        let after_override = Self::fire_after_invoke(
            agent_owner.and_then(|a| a.as_base_agent()),
            &mut ctx,
            result.as_ref().ok(),
        )
        .await;
        {
            let mut ce = context_engine.lock().await;
            if let Some(shared) = ce.get_context(&context_key).cloned() {
                super::reactloop::react_context_write_support::merge_remote_progress_from_shared(
                    &mut model_context,
                    &shared,
                );
            }
            ce.update_context(&context_key, model_context.clone());
            let _ = ce.save_contexts_for_agent_session(session).await;
        }
        if let Some(ov) = after_override {
            return Ok(ov);
        }
        result
    }

    /// Mirror Java `runFromPending(pending, session, contextEngine,
    /// abilityManager, agentOwner, agentTag)`. Continue ReAct from a
    /// concurrent `LlmPendingResult` (iteration 1 model already done).
    ///
    /// **Rust deviation**: `LlmPendingResult` is not yet sunk to rust (it
    /// carries a snapshot ModelContext + response + event); this method's
    /// signature takes the pending pieces directly (`response`, `model_context`,
    /// `query`) until the DTO sinks. The orchestration body is faithful.
    #[allow(clippy::too_many_arguments)]
    pub async fn run_from_pending<'a>(
        &self,
        response: AssistantMessage,
        mut model_context: ModelContext,
        query: String,
        session: &crate::session::agent_session::AgentSessionApi,
        context_engine: Arc<tokio::sync::Mutex<ContextEngine>>,
        ability_manager: &dyn crate::agent_base::ability::AbilityManager,
        agent_owner: Option<&'a dyn crate::agent_base::rail::AgentRef>,
        agent_tag: &str,
    ) -> Result<Value, String> {
        let config = self.runtime_config.react_config();
        let ua_atomicity = self.is_session_ua_atomicity_enabled();
        // Mirror Java `runFromPending`: `ModelContext live =
        // contextEngine.getContext(null, session.getSessionId()); modelContext =
        // live != null ? live : pending.getContext();` — prefer the live shared
        // buffer (a later barge / placeholder commit / UA writeback may have
        // superseded the snapshot the pending result captured at
        // `invoke_plan_model_only` time), falling back to the pending copy when
        // the engine has no entry yet. Pure read (`get_context`), no side
        // effects — Java's `getContext` is likewise a plain pool lookup.
        {
            let ce = context_engine.lock().await;
            if let Some(live) = ce.get_context(session.session_id()) {
                model_context = live.clone();
            }
        }
        let mut ua_pair_pre_committed = false;
        if ua_atomicity {
            super::reactloop::react_context_write_support::commit_loop_context_with(
                &self.runtime_config,
                session,
                &mut model_context,
                None,
                ContextCommitPolicy::Loop,
                ua_atomicity,
            )
            .await;
            use crate::duplexagent::ua::ua_commit_helper::commit_ua_pair;
            let listener = self.ua_commit_listener();
            let session_id = session.session_id().to_string();
            let ua_turn_seq = rrc::current_ua_turn_seq();
            commit_ua_pair(
                &mut model_context,
                &query,
                &assistant_persist_base(&response),
                rrc::current_task_id().as_deref().unwrap_or(""),
                ua_turn_seq,
                &session_id,
                None,
            )
            .await;
            {
                let mut ce = context_engine.lock().await;
                if let Some(shared) = ce.get_context(session.session_id()).cloned() {
                    super::reactloop::react_context_write_support::merge_remote_progress_from_shared(
                        &mut model_context,
                        &shared,
                    );
                }
                ce.update_context(session.session_id(), model_context.clone());
            }
            // Same package as execute_loop: preregister before mark_first_a so
            // barge-before-beforeTool can list_needing_placeholder.
            if let Some(tool_calls) = response.tool_calls.as_ref() {
                Self::preregister_planned_tool_calls(session, tool_calls, &query, ua_turn_seq);
            }
            self.commit_placeholders_if_barge_waiting(
                session,
                Some(&context_engine),
                &mut model_context,
                session.session_id(),
                &session_id,
                ua_turn_seq,
            )
            .await;
            listener.on_ua_pair_committed(&session_id, ua_turn_seq);
            ua_pair_pre_committed = true;
        } else {
            super::reactloop::react_context_write_support::commit_loop_context_with(
                &self.runtime_config,
                session,
                &mut model_context,
                Some(&query),
                ContextCommitPolicy::Loop,
                ua_atomicity,
            )
            .await;
        }

        // Clone a snapshot for the ctx (see `run`); execute_loop mutates the
        // live `model_context` directly.
        let ctx_snapshot = model_context.clone();
        let mut ctx = super::reactloop::react_loop_utils::build_callback_context(
            agent_owner,
            config,
            session,
            &ctx_snapshot,
        );
        ctx.extra
            .insert(rrc::CONTEXT_ENGINE_EXTRA_KEY.to_string(), Value::Null);
        super::reactloop::react_loop_stream_support::prepare_llm_streaming_session(
            self.runtime_config.is_llm_streaming(),
            Some(session),
        );
        super::reactloop::react_loop_stream_support::register_stream_event_emitter(
            session,
            ability_manager,
            self.background_completion_policy(),
        );

        let event_emitter =
            super::reactloop::react_loop_stream_support::resolve_stream_event_emitter(&ctx);
        let before_invoke_result = Self::fire_before_invoke(
            agent_owner.and_then(|a| a.as_base_agent()),
            &mut ctx,
            &query,
            Some(&serde_json::json!({"query": query})),
        )
        .await;
        if let Some(result) = before_invoke_result {
            super::reactloop::react_loop_stream_support::emit_terminal_outcome(
                &ctx,
                event_emitter.as_deref(),
                result.clone(),
            );
            // finally: write the loop's context back, then save (2c-β-10).
            {
                let mut ce = context_engine.lock().await;
                if let Some(shared) = ce.get_context(session.session_id()).cloned() {
                    super::reactloop::react_context_write_support::merge_remote_progress_from_shared(
                        &mut model_context,
                        &shared,
                    );
                }
                ce.update_context(session.session_id(), model_context.clone());
                let _ = ce.save_contexts_for_agent_session(session).await;
            }
            return Ok(result);
        }

        let result = self
            .execute_loop(
                &mut ctx,
                &mut model_context,
                query,
                ability_manager,
                Some(session),
                agent_tag,
                config,
                0,
                Some(response),
                ua_pair_pre_committed,
                agent_owner,
                Some(Arc::clone(&context_engine)),
            )
            .await;
        // finally: AFTER_INVOKE (rust symmetric close; java duplex run does not
        // fire it — see `fire_after_invoke` doc) + save contexts.
        let after_override = Self::fire_after_invoke(
            agent_owner.and_then(|a| a.as_base_agent()),
            &mut ctx,
            result.as_ref().ok(),
        )
        .await;
        {
            let mut ce = context_engine.lock().await;
            if let Some(shared) = ce.get_context(session.session_id()).cloned() {
                super::reactloop::react_context_write_support::merge_remote_progress_from_shared(
                    &mut model_context,
                    &shared,
                );
            }
            ce.update_context(session.session_id(), model_context.clone());
            let _ = ce.save_contexts_for_agent_session(session).await;
        }
        if let Some(ov) = after_override {
            return Ok(ov);
        }
        result
    }
}

/// Build an assistant `BaseMessage` (role = "assistant") with the given text
/// content. Rust has no `From<AssistantMessage> for BaseMessage` (the
/// `AssistantMessage` struct carries extra streaming/parser fields that
/// `BaseMessage` does not); the closing-assistant path only needs role +
/// content, so a `BaseMessage` literal is the faithful port of java's
/// `AssistantMessage.builder().content(text).build()`.
fn assistant_base(content: &str) -> BaseMessage {
    BaseMessage {
        role: "assistant".to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

/// Build the persistable assistant `BaseMessage` from an `AssistantMessage`,
/// preserving `tool_calls`. Java persists `assistantToPersist` /
/// `pending.getResponse()` (AssistantMessages carrying `toolCalls`) directly,
/// so the next model round's context window has `assistant` + `tool_calls`
/// immediately preceding the `tool` results. A content-only projection (see
/// `assistant_base`) drops them and DeepSeek 400s with "Messages with role
/// 'tool' must be a response to a preceding message with 'tool_calls'".
pub(crate) fn assistant_persist_base(ai: &AssistantMessage) -> BaseMessage {
    BaseMessage {
        role: "assistant".to_string(),
        content: ai.content.clone(),
        name: None,
        tool_call_id: None,
        tool_calls: ai.tool_calls.clone(),
        reasoning_content: ai.reasoning_content.clone(),
        metadata: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Stub-client helpers for the entry-point integration tests below.
    use crate::common::exception::BaseError;
    use crate::context::context_engine_config::ContextEngineConfig;
    use crate::controller::schema::data_frame::DataFrame;
    use crate::controller::schema::event::{Event, EventType};
    use crate::models::chunk::AssistantMessageChunk;
    use crate::models::client::BaseModelClient;
    use crate::models::model_request_config::ModelClientConfig;
    use crate::session::agent_session::AgentSessionApi;
    use crate::agent_base::ability::{AbilityManager, BaseAbilityManager};
    use async_trait::async_trait;
    use futures::Stream;
    use std::pin::Pin;

    /// Stub `BaseModelClient` returning a canned `AssistantMessage` from
    /// `invoke` (stream is empty). Enables `invoke_plan_model_only` unit tests
    /// without a live HTTP endpoint.
    struct StubPlanClient {
        response: AssistantMessage,
    }

    #[async_trait]
    impl BaseModelClient for StubPlanClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(self.response.clone())
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    /// Build a `ReactLoop` backed by a `StubPlanClient` returning `response`.
    fn loop_with_stub_model(response: AssistantMessage) -> ReactLoop {
        let cfg = ReactRuntimeConfig::new(ReActConfig::new(), "system prompt");
        let model = Model::with_client(
            Box::new(StubPlanClient { response }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        ReactLoop::with_model(cfg, model)
    }
    fn minimal_runtime_config() -> ReactRuntimeConfig {
        use crate::agent_base::react_config::ReActConfig;
        // `model_client_config` is None — ctor must reject. The L2/L3 tests
        // that need a constructed `ReactLoop` build a config WITH a client
        // (see `loop_with_stub_model`).
        ReactRuntimeConfig::new(ReActConfig::new(), "system prompt")
    }

    /// Build a `BaseMessage` literal for tests (rust has no
    /// `From<SystemMessage/UserMessage/AssistantMessage> for BaseMessage`;
    /// all roles are one struct distinguished by `role`).
    fn msg(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn ctor_rejects_missing_model_client_config() {
        let cfg = minimal_runtime_config();
        // `ReactLoop` does not impl `Debug` (holds a `Box<dyn ...>` client +
        // `Mutex`), so `expect_err` is unusable — match on the `Result`.
        match ReactLoop::new(cfg) {
            Err(e) => assert_eq!(e, "model_client_config is required"),
            Ok(_) => panic!("ctor must reject null model_client_config"),
        }
    }

    // ---- L2 pure helpers (no runtime_config needed) ----

    #[tokio::test]
    async fn resolve_shared_model_context_creates_when_absent() {
        let loop_ = loop_with_stub_model(AssistantMessage::new("plan"));
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let session = AgentSessionApi::with_id(Some("sess-absent"));
        // No context seeded -> resolve must create one.
        assert!(engine.get_context("sess-absent").is_none());
        let resolved = crate::duplexagent::react::reactloop::react_context_write_support::resolve_shared_model_context(
            &mut engine, &session,
        );
        assert_eq!(resolved.session_id(), "sess-absent");
        assert!(engine.get_context("sess-absent").is_some());
    }

    #[tokio::test]
    async fn resolve_shared_model_context_returns_existing_session() {
        let loop_ = loop_with_stub_model(AssistantMessage::new("plan"));
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let session = AgentSessionApi::with_id(Some("sess-existing"));
        // Seed a context; the present path returns a context for the same
        // session without error and without touching other sessions.
        let _seeded = engine.create_context("sess-existing");
        assert!(engine.get_context("sess-existing").is_some());
        let resolved = crate::duplexagent::react::reactloop::react_context_write_support::resolve_shared_model_context(
            &mut engine, &session,
        );
        assert_eq!(resolved.session_id(), "sess-existing");
        assert!(engine.get_context("sess-other").is_none());
    }

    #[tokio::test]
    async fn invoke_plan_model_only_wraps_stub_response() {
        let loop_ = loop_with_stub_model(AssistantMessage::new("plan-answer"));
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let session = AgentSessionApi::with_id(Some("sess-plan"));
        let ability = BaseAbilityManager::new();
        let event = InputEvent::from_text("hello");
        let pending = loop_
            .invoke_plan_model_only(&event, &session, &mut engine, &ability, None)
            .await
            .expect("invoke_plan_model_only should succeed with stub model");
        assert_eq!(
            pending.response().content,
            serde_json::Value::String("plan-answer".to_string())
        );
        assert_eq!(
            pending.user_message().content,
            serde_json::Value::String("hello".to_string())
        );
        assert_eq!(pending.event().event_type, EventType::Input);
    }

    #[tokio::test]
    async fn invoke_plan_model_only_errors_on_file_input() {
        let loop_ = loop_with_stub_model(AssistantMessage::new("plan-answer"));
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let session = AgentSessionApi::with_id(Some("sess-err"));
        let ability = BaseAbilityManager::new();
        // File inputs are rejected by MatcherQueryUtils::extract_query before
        // the model is touched.
        let event = InputEvent {
            base: Event::new(EventType::Input),
            input_data: vec![DataFrame::file("f.bin", "application/octet-stream")],
        };
        // `LlmPendingResult` doesn't impl `Debug`, so match instead of
        // `expect_err` (which would require `T: Debug`).
        match loop_
            .invoke_plan_model_only(&event, &session, &mut engine, &ability, None)
            .await
        {
            Ok(_) => panic!("file input must fail extract_query"),
            Err(e) => assert!(e.contains("invoke_plan_model_only failed"), "got: {e}"),
        }
    }

    #[tokio::test]
    async fn run_writes_context_back_to_engine_across_turns() {
        // 2c-β-10 regression: `prepare_model_context` clones the engine's
        // context; without `update_context` write-back at the finally-save the
        // engine kept the stale (empty) entry and the next turn lost history.
        let loop_ = loop_with_stub_model(AssistantMessage::new("answer"));
        let engine = Arc::new(tokio::sync::Mutex::new(ContextEngine::new(
            ContextEngineConfig::default(),
        )));
        let ability = BaseAbilityManager::new();

        // Turn 1.
        let session1 = AgentSessionApi::with_id(Some("sess-multi"));
        loop_
            .run(
                &serde_json::json!({"query": "turn-1"}),
                &session1,
                Arc::clone(&engine),
                &ability,
                None,
                "test",
            )
            .await
            .expect("turn 1 run");
        let stored = {
            let eng = engine.lock().await;
            eng.get_context("sess-multi")
                .expect("context stored")
                .clone()
        };
        let roles: Vec<&str> = stored
            .get_messages()
            .iter()
            .map(|m| m.role.as_str())
            .collect();
        assert!(
            roles.contains(&"user"),
            "turn-1 user message persisted, got {roles:?}"
        );
        assert!(
            roles.contains(&"assistant"),
            "turn-1 assistant message persisted, got {roles:?}"
        );

        // Turn 2: fresh AgentSessionApi, same session id — the loop must start
        // from the turn-1 context (in-memory engine hit), not an empty one.
        let session2 = AgentSessionApi::with_id(Some("sess-multi"));
        loop_
            .run(
                &serde_json::json!({"query": "turn-2"}),
                &session2,
                Arc::clone(&engine),
                &ability,
                None,
                "test",
            )
            .await
            .expect("turn 2 run");
        let stored = {
            let eng = engine.lock().await;
            eng.get_context("sess-multi")
                .expect("context stored")
                .clone()
        };
        let contents: Vec<String> = stored
            .get_messages()
            .iter()
            .map(|m| m.content.to_string())
            .collect();
        assert!(
            contents.iter().any(|c| c.contains("turn-1")),
            "turn-2 context must retain turn-1 history, got {contents:?}"
        );
        assert!(
            contents.iter().any(|c| c.contains("turn-2")),
            "turn-2 query committed, got {contents:?}"
        );
    }

    // ---- invoke_plan_model_only railed chain (T2) ----

    use std::collections::HashMap;
    use std::future::Future;
    use std::sync::Arc as StdArc;
    use std::sync::Mutex as StdMutex;

    use crate::session::stream::OutputSchema;
    use crate::agent_base::agent_card::AgentCard;
    use crate::agent_base::prompt_builder::SystemPromptBuilder;
    use crate::agent_base::rail::AgentRail;

    /// `StubPlanClient` variant that records every model-input message batch,
    /// so tests can assert what the plan model actually saw (seed history /
    /// deferred query).
    struct RecordingPlanClient {
        response: AssistantMessage,
        seen: StdArc<StdMutex<Vec<BaseMessage>>>,
    }

    #[async_trait]
    impl BaseModelClient for RecordingPlanClient {
        async fn invoke(
            &self,
            _model: &str,
            messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            self.seen
                .lock()
                .unwrap()
                .extend(messages.iter().cloned());
            Ok(self.response.clone())
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    fn loop_with_recording_model(
        history: Vec<BaseMessage>,
        seen: StdArc<StdMutex<Vec<BaseMessage>>>,
    ) -> ReactLoop {
        let cfg = ReactRuntimeConfig::builder()
            .react_config(ReActConfig::new())
            .system_prompt("system prompt")
            .history_messages(history)
            .build();
        let model = Model::with_client(
            Box::new(RecordingPlanClient {
                response: AssistantMessage::new("plan-answer"),
                seen,
            }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        ReactLoop::with_model(cfg, model)
    }

    #[tokio::test]
    async fn invoke_plan_model_only_seeds_history_and_defers_query() {
        let seen: StdArc<StdMutex<Vec<BaseMessage>>> = StdArc::new(StdMutex::new(Vec::new()));
        let history = vec![msg("user", "历史用户消息"), msg("assistant", "历史助手消息")];
        let loop_ = loop_with_recording_model(history, StdArc::clone(&seen));
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let session = AgentSessionApi::with_id(Some("sess-seed"));
        let ability = BaseAbilityManager::new();
        let event = InputEvent::from_text("hello");
        let pending = loop_
            .invoke_plan_model_only(&event, &session, &mut engine, &ability, None)
            .await
            .expect("plan invoke should succeed with stub model");
        assert_eq!(
            pending.response().content,
            Value::String("plan-answer".to_string())
        );

        // 1) The seed must reach the model inputs — history first, deferred
        // query last (java `seedInitialReactContext` + `deferredQuery=query`).
        let captured = seen.lock().unwrap().clone();
        let contents: Vec<String> = captured
            .iter()
            .map(|m| m.content_str().to_string())
            .collect();
        assert!(
            contents.iter().any(|c| c.contains("历史")),
            "static history must reach the plan model, got {contents:?}"
        );
        assert!(
            captured
                .last()
                .map(|m| m.content_str().contains("hello"))
                .unwrap_or(false),
            "deferred query must be the last preview message, got {contents:?}"
        );

        // 2) The engine entry mirrors java's live-object seeding: the static
        // history is persisted for the later `run_from_pending` getContext,
        // while the deferred U is NOT committed by the plan call.
        let stored = engine
            .get_context("sess-seed")
            .expect("plan context must be written back to the engine");
        let stored_contents: Vec<String> = stored
            .get_messages()
            .iter()
            .map(|m| m.content_str().to_string())
            .collect();
        assert!(
            stored_contents.iter().any(|c| c.contains("历史")),
            "seed must persist in the shared buffer, got {stored_contents:?}"
        );
        assert!(
            !stored_contents.iter().any(|c| c.contains("hello")),
            "deferred query must not be committed by the plan call, got {stored_contents:?}"
        );
    }

    /// Minimal `BaseAgent` + `AgentRef` probe that records every callback
    /// event fired on it (with snapshots of `ctx.extra` + `ctx.inputs`). Java
    /// rails observe the ctx through the agent's callback manager, so a fired
    /// BEFORE/AFTER_MODEL_CALL pair carrying the right extras is the
    /// rail-equivalent assertion for the plan path.
    struct PlanRailProbe {
        card: AgentCard,
        ability: BaseAbilityManager,
        prompt: SystemPromptBuilder,
        seen: StdArc<
            StdMutex<Vec<(AgentCallbackEvent, HashMap<String, Value>, serde_json::Value)>>,
        >,
    }

    impl PlanRailProbe {
        fn new(
            seen: StdArc<
                StdMutex<Vec<(AgentCallbackEvent, HashMap<String, Value>, serde_json::Value)>>,
            >,
        ) -> Self {
            Self {
                card: AgentCard::new("probe", "probe", "plan rail probe"),
                ability: BaseAbilityManager::new(),
                prompt: SystemPromptBuilder::new(),
                seen,
            }
        }
    }

    #[async_trait]
    impl BaseAgent for PlanRailProbe {
        fn card(&self) -> &AgentCard {
            &self.card
        }
        fn ability_manager(&self) -> &BaseAbilityManager {
            &self.ability
        }
        fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
            &mut self.ability
        }
        fn prompt_builder(&self) -> &SystemPromptBuilder {
            &self.prompt
        }
        fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
            &mut self.prompt
        }
        async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
            Ok(())
        }
        async fn invoke(
            &mut self,
            inputs: serde_json::Value,
            _session: Option<crate::session::session::Session>,
        ) -> Result<serde_json::Value, BaseError> {
            Ok(inputs)
        }
        fn stream(
            self: Box<Self>,
            _inputs: serde_json::Value,
            _session: Option<crate::session::session::Session>,
        ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
            Box::pin(futures::stream::empty::<OutputSchema>())
        }
        fn fire_callback_event<'a, 'b>(
            &'b self,
            event: AgentCallbackEvent,
            ctx: &'b mut AgentCallbackContext<'a>,
        ) -> Pin<Box<dyn Future<Output = ()> + Send + 'b>>
        where
            'a: 'b,
        {
            let seen = StdArc::clone(&self.seen);
            let extra = ctx.extra.clone();
            let inputs = ctx.inputs.clone();
            Box::pin(async move {
                seen.lock().unwrap().push((event, extra, inputs));
            })
        }
    }

    impl crate::agent_base::rail::AgentRef for PlanRailProbe {
        fn as_base_agent(&self) -> Option<&dyn BaseAgent> {
            Some(self)
        }
    }

    #[tokio::test]
    async fn invoke_plan_model_only_fires_model_rails_with_iteration_stamp() {
        let seen = StdArc::new(StdMutex::new(Vec::new()));
        let probe = PlanRailProbe::new(StdArc::clone(&seen));
        let loop_ = loop_with_stub_model(AssistantMessage::new("plan-answer"));
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let session = AgentSessionApi::with_id(Some("sess-rail"));
        let ability = BaseAbilityManager::new();
        let event = InputEvent::from_text("hello");
        let pending = loop_
            .invoke_plan_model_only(&event, &session, &mut engine, &ability, Some(&probe))
            .await
            .expect("plan invoke should succeed with stub model");
        assert_eq!(
            pending.response().content,
            Value::String("plan-answer".to_string())
        );

        let fired = seen.lock().unwrap().clone();
        assert_eq!(fired.len(), 2, "BEFORE + AFTER_MODEL_CALL must both fire");
        let event_types: Vec<AgentCallbackEvent> = fired.iter().map(|(e, _, _)| *e).collect();
        assert_eq!(
            event_types,
            vec![
                AgentCallbackEvent::BeforeModelCall,
                AgentCallbackEvent::AfterModelCall
            ]
        );
        // `react_user_query` set before the call (java puts it on `extra`),
        // iteration stamped 1 before rails (java `stampModelCallIteration(ctx, 1)`).
        let (_, before_extra, before_inputs) = &fired[0];
        assert_eq!(
            before_extra.get("react_user_query"),
            Some(&Value::String("hello".to_string()))
        );
        assert_eq!(before_extra.get("llm_iteration"), Some(&Value::from(1)));
        // Prepare/finalize ran before rails: BEFORE_MODEL_CALL sees the
        // ModelCallInputs messages (rails may rewrite them).
        assert!(
            before_inputs.get("messages").is_some(),
            "BEFORE_MODEL_CALL must see prepared ModelCallInputs"
        );
        // AFTER_MODEL_CALL sees the response on ctx.inputs.
        let (_, after_extra, after_inputs) = &fired[1];
        assert_eq!(after_extra.get("llm_iteration"), Some(&Value::from(1)));
        assert_eq!(
            after_inputs.pointer("/response/content"),
            Some(&Value::String("plan-answer".to_string()))
        );
    }
    #[tokio::test]
    async fn early_barge_commits_real_first_a_before_releasing_gate() {
        use crate::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore;
        use crate::duplexagent::react::reactloop::react_loop_stages::{Carry, ReactLoopStages};
        use crate::duplexagent::ua::{SessionUaGate, UaCommitListener};
        struct Listener(Arc<SessionUaGate>);
        impl UaCommitListener for Listener {
            fn on_ua_pair_committed(&self, sid: &str, seq: i32) {
                self.0.mark_first_a(sid, seq);
            }
        }
        let sid = format!("early-barge-{}", uuid::Uuid::new_v4());
        let session = AgentSessionApi::with_id(Some(&sid));
        let gate = Arc::new(SessionUaGate::new());
        let seq1 = gate.register_turn(&sid);
        let seq2 = gate.register_turn(&sid);
        assert!(tokio::time::timeout(
            std::time::Duration::from_millis(10),
            gate.await_prior_first_a(&sid, seq2)
        )
        .await
        .is_err());
        let loop_ = loop_with_stub_model(AssistantMessage::new(""));
        loop_.configure_ua_atomicity(
            true,
            Some(Arc::new(Listener(gate.clone()))),
            Some(gate.clone()),
        );
        let engine = Arc::new(tokio::sync::Mutex::new(ContextEngine::new(
            ContextEngineConfig::default(),
        )));
        let mut context = engine.lock().await.create_context(&sid);
        let calls = vec![
            ToolCall::new("t11", "local_one", "{}"),
            ToolCall::new("t12", "local_two", "{}"),
        ];
        let mut carry = Carry {
            query: "U1".into(),
            ai_message: Some(AssistantMessage::new("")),
            ua_pair_committed: false,
            skip_assistant_persist: false,
            staging_t: vec![],
            gated_resume_call_ids: Default::default(),
            forced_after_model: None,
        };
        crate::duplexagent::react::merge_window::merge_window_record_supersede(&sid, "U2", [], []);
        SupersededHostTaskStore::mark(&session, Some("host-u1"), None);
        rrc::bind_task_scope(Some("host-u1".into()), async {
            rrc::bind_ua_turn_seq(seq1);
            ReactLoopStages::new(&loop_)
                .persist_assistant_turn(
                    &AgentCallbackContext::default(),
                    &mut context,
                    Some(&session),
                    &mut carry,
                    &calls,
                    true,
                    0,
                    true,
                    Some(&engine),
                    &sid,
                )
                .await;
        })
        .await;
        tokio::time::timeout(
            std::time::Duration::from_millis(100),
            gate.await_prior_first_a(&sid, seq2),
        )
        .await
        .expect("A1 releases U2");
        assert!(carry.ua_pair_committed);
        let stored = engine.lock().await.get_context(&sid).unwrap().clone();
        assert!(stored
            .get_messages()
            .iter()
            .any(|m| m.role == "user" && m.content_str() == "U1"));
        let a1 = stored
            .get_messages()
            .iter()
            .find(|m| m.tool_calls.is_some())
            .expect("real A1");
        assert_eq!(a1.tool_calls.as_ref().unwrap().len(), 2);
        for id in ["t11", "t12"] {
            assert!(stored
                .get_messages()
                .iter()
                .any(|m| m.role == "tool" && m.tool_call_id.as_deref() == Some(id)));
        }
        let (_, pending) =
            crate::duplexagent::react::merge_window::merge_window_close(&sid, "U2", 0).await;
        assert_eq!(
            pending.len(),
            2,
            "A1 planned calls registered after window opened"
        );
        crate::duplexagent::react::merge_window::merge_window_clear_session(&sid);
        SupersededHostTaskStore::clear_session(&sid);
    }
}
