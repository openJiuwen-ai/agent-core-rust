//! Routes user input via Matcher + LLM parallel coordination, or to a react
//! [`Task`]. Mirrors Java
//! `com.openjiuwen.core.duplexagent.scheduler.RoutingEventHandler`.
//!
//! Java `RoutingEventHandler extends EventHandler` and inherits `config` /
//! `contextEngine` / `taskManager` / `taskScheduler` from the base `EventHandler`.
//! Rust [`EventHandler`] is a trait (no base struct), so this handler owns those
//! deps as fields (wired by the `DuplexController` keystone when it sinks).
//!
//! Java `EventHandlerInput.getSession()` returns the live session; rust
//! [`EventHandlerInput`] carries only `session_id`, so the session is recovered
//! via [`DuplexTaskScheduler::resolve_session`] (the handler holds the
//! scheduler).
//!
//! Java's `ContextEngine` is a shared mutable object accessed concurrently;
//! rust's is `Arc<Mutex<ContextEngine>>`. The lock is acquired **per access**
//! (MatchContext build, MatcherResultHandler, placeholder commit) and released
//! before [`ParallelCoordinator::coordinate`] - the [`ReactPlanInvoker`] locks
//! the engine internally for `invoke_plan_model_only`, so holding it across
//! `coordinate` would deadlock (tokio `Mutex` is non-reentrant).
//!
//! `handleInput` returns `null` (Java) / `None` (rust) on every path. The Java
//! `handleInputWithParallelCoordination` error branch *throws*
//! `AGENT_CONTROLLER_RUNTIME_ERROR`; rust [`EventHandler::handle_input`]
//! returns `Option`, not `Result`, so the error is logged (not thrown) - the
//! event queue discards the `Option` return either way.

use std::sync::{Arc, Weak};

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

use crate::context_engine::engine::ContextEngine;
use crate::controller::modules::event_handler::{EventHandler, EventHandlerInput};
use crate::controller::modules::task_manager::AsyncTaskManager;
use crate::controller::schema::data_frame::DataFrame;
use crate::controller::schema::event::{ControllerEvent, Event, InputEvent};
use crate::controller::task::{Task, TaskStatus};
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::base::duplex_controller_config::DuplexControllerConfig;
use crate::duplexagent::base::duplex_controller_config_support as config_support;
use crate::duplexagent::base::duplex_controller_parallel_support as parallel_support;
use crate::duplexagent::base::ua_turn_seq_support::{
    stamp_ua_turn_seq_event, stamp_ua_turn_seq_task,
};
use crate::duplexagent::base::DuplexHostAgent;
use crate::duplexagent::delegation::in_flight_placeholder_service::{
    CommitResult, InFlightPlaceholderService,
};
use crate::duplexagent::duplex_ability_manager::DuplexAbilityManager;
use crate::duplexagent::matcher::coordinator::llm_pending_result::LlmPendingResult;
use crate::duplexagent::matcher::coordinator::llm_pending_task_registry;
use crate::duplexagent::matcher::coordinator::parallel_coordination;
use crate::duplexagent::matcher::coordinator::parallel_coordinator::ParallelCoordinator;
use crate::duplexagent::matcher::coordinator::react_llm_runner::PlanInvoker;
use crate::duplexagent::matcher::match_context::MatchContext;
use crate::duplexagent::matcher::matcher_query_utils::MatcherQueryUtils;
use crate::duplexagent::matcher::matcher_registry::MatcherRegistry;
use crate::duplexagent::matcher::matcher_result_handler::MatcherResultHandler;
use crate::duplexagent::react::react_loop::ReactLoop;
use crate::duplexagent::react::react_task_executor::ReActTaskExecutor;
use crate::duplexagent::scheduler::duplex_task_scheduler::DuplexTaskScheduler;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::duplexagent::schema::synthetic_ta_content::{
    DefaultInFlightPlaceholderFormatter, InFlightPlaceholderFormatter,
};
use crate::duplexagent::ua::{NoOpUaCommitListener, SessionUaGate, UaCommitListener};
use crate::session::agent_session::{AgentSessionApi, TaskScopedAgentSessionApi};

/// Routes user input via Matcher + LLM parallel coordination, or to a react
/// `Task`. Mirrors Java `RoutingEventHandler`.
///
/// `matcher_registry` / `session_ua_gate` / `ua_commit_listener` are set late
/// (after construction) via setters, mirroring Java
/// `setMatcherRegistry` / `setSessionUaGate` / `setUaCommitListener`.
pub struct RoutingEventHandler {
    react_loop: Arc<ReactLoop>,
    /// Weak back-ref to the host agent (cycle break - see
    /// [`ReActTaskExecutor::owner_agent`](crate::duplexagent::react::ReActTaskExecutor)).
    /// Upgraded per dispatch via [`upgrade_owner`]; the host's `&`-ref returns
    /// borrow from the upgraded `Arc` held in the calling scope.
    ///
    /// [`upgrade_owner`]: RoutingEventHandler::upgrade_owner
    owner_agent: Weak<dyn DuplexHostAgent>,
    /// Shared, replaceable config. Outer (tokio) `RwLock` allows the
    /// controller's `set_event_handler` to swap in the controller's own config
    /// `Arc` (so a late `set_config` is visible without a trait `set_config`
    /// method — java `eventHandler.setConfig`). Inner
    /// `Arc<std::sync::RwLock<DuplexControllerConfig>>` is the shared cell the
    /// controller writes in `set_config` (sync — the controller's `config()`
    /// accessor and `DuplexControllerApi::config` trait method are sync).
    config: Arc<RwLock<Arc<std::sync::RwLock<DuplexControllerConfig>>>>,
    context_engine: Arc<Mutex<ContextEngine>>,
    task_manager: Arc<AsyncTaskManager>,
    task_scheduler: Arc<DuplexTaskScheduler>,
    matcher_registry: Arc<RwLock<Option<Arc<MatcherRegistry>>>>,
    session_ua_gate: Arc<RwLock<Option<Arc<SessionUaGate>>>>,
    ua_commit_listener: Arc<RwLock<Arc<dyn UaCommitListener>>>,
}

impl RoutingEventHandler {
    /// Mirrors Java `RoutingEventHandler(ReactLoop, DuplexHostAgent)` plus the
    /// base `EventHandler` deps (config / contextEngine / taskManager /
    /// taskScheduler) that Java inherits - rust has no base struct, so the
    /// controller passes them here.
    pub fn new(
        react_loop: Arc<ReactLoop>,
        owner_agent: Arc<dyn DuplexHostAgent>,
        config: Arc<std::sync::RwLock<DuplexControllerConfig>>,
        context_engine: Arc<Mutex<ContextEngine>>,
        task_manager: Arc<AsyncTaskManager>,
        task_scheduler: Arc<DuplexTaskScheduler>,
    ) -> Self {
        Self {
            react_loop,
            owner_agent: Arc::downgrade(&owner_agent),
            config: Arc::new(RwLock::new(config)),
            context_engine,
            task_manager,
            task_scheduler,
            matcher_registry: Arc::new(RwLock::new(None)),
            session_ua_gate: Arc::new(RwLock::new(None)),
            ua_commit_listener: Arc::new(RwLock::new(Arc::new(NoOpUaCommitListener))),
        }
    }

    /// Upgrade the weak host back-ref to a strong `Arc`. Returns `None` when the
    /// host agent has been dropped (the controller/handler outlived the agent) -
    /// routing/execution cannot proceed without a host, matching the java
    /// invariant that `ownerAgent` is always live during dispatch.
    fn upgrade_owner(&self) -> Option<Arc<dyn DuplexHostAgent>> {
        self.owner_agent.upgrade()
    }

    /// Mirrors Java `setMatcherRegistry`.
    pub async fn set_matcher_registry(&self, registry: Arc<MatcherRegistry>) {
        *self.matcher_registry.write().await = Some(registry);
    }

    /// Swap the handler's config cell for the controller's shared config `Arc`
    /// (wired by `DuplexController::set_event_handler`). After this, a late
    /// `DuplexController::set_config` — which writes the shared cell — is
    /// visible to the handler's `ParallelCoordination::is_enabled` reads,
    /// mirroring java's `eventHandler.setConfig(config)` re-propagation without
    /// adding a `set_config` method to the `EventHandler` trait.
    pub async fn share_config(&self, shared: Arc<std::sync::RwLock<DuplexControllerConfig>>) {
        *self.config.write().await = shared;
    }

    /// Mirrors Java `setSessionUaGate`.
    pub async fn set_session_ua_gate(&self, gate: Arc<SessionUaGate>) {
        *self.session_ua_gate.write().await = Some(gate);
    }

    /// Mirrors Java `setUaCommitListener` (Java falls back to `NoOp` on null;
    /// rust takes a non-null `Arc`, so the null branch is dead).
    pub async fn set_ua_commit_listener(&self, listener: Arc<dyn UaCommitListener>) {
        *self.ua_commit_listener.write().await = listener;
    }

    /// Mirrors Java `getSessionUaGate`.
    pub async fn session_ua_gate(&self) -> Option<Arc<SessionUaGate>> {
        self.session_ua_gate.read().await.clone()
    }

    /// Snapshot of the handler's current config (read from the shared cell
    /// wired by `share_config`). Used by tests to assert a late `set_config`
    /// reached the handler; the live dispatch path reads the cell directly.
    pub async fn config(&self) -> DuplexControllerConfig {
        self.config.read().await.read().unwrap().clone()
    }

    /// Mirrors Java `getUaCommitListener`.
    pub async fn ua_commit_listener(&self) -> Arc<dyn UaCommitListener> {
        Arc::clone(&*self.ua_commit_listener.read().await)
    }

    /// Mirrors Java `registerUaTurnAndAwait`. Returns -1 (no turn registered)
    /// when session-UA atomicity is disabled, the gate is unset, or the session
    /// is absent (the latter two are dead in rust: the gate is `Option`, and the
    /// session is always resolved before this call).
    async fn register_ua_turn_and_await(
        &self,
        config: &DuplexControllerConfig,
        session_id: &str,
    ) -> i32 {
        if !config_support::is_session_ua_atomicity_enabled(Some(config)) {
            return -1;
        }
        // Clone the Arc out so the RwLock read guard is not held across the
        // `await_prior_first_a` await.
        let gate = self.session_ua_gate.read().await.clone();
        let Some(gate) = gate else {
            return -1;
        };
        let ua_turn_seq = gate.register_turn(session_id);
        gate.await_prior_first_a(session_id, ua_turn_seq).await;
        ua_turn_seq
    }

    /// Mirrors Java `handleInputWithParallelCoordination`.
    async fn handle_input_with_parallel_coordination(
        &self,
        event: &InputEvent,
        session: &Arc<TaskScopedAgentSessionApi>,
        user_input: &Value,
        ua_turn_seq: i32,
        config: &DuplexControllerConfig,
    ) -> Option<Value> {
        // Java's `extractQuery` cannot fail on this path (an InputEvent always
        // carries a valid single-text query); rust surfaces the only real
        // failure mode (multi-text / file frames) as `Err` and logs it as a
        // defensive early-return.
        let query = match MatcherQueryUtils::extract_query(event) {
            Ok(q) => q,
            Err(e) => {
                log::error!(
                    "[PARALLEL-COORDINATOR] extractQuery failed sessionId={}: {}",
                    session.session_id(),
                    e
                );
                return None;
            }
        };
        let agent_session = session.inner_arc();
        // Build the match context under a brief engine read lock (released at
        // block end) - the lock MUST NOT span `coordinate` (the ReactPlanInvoker
        // re-locks the engine).
        let mut match_context = {
            let engine = self.context_engine.lock().await;
            MatchContext::from_session(Arc::clone(&agent_session), &engine)
        };
        if config_support::is_session_ua_atomicity_enabled(Some(config)) {
            match_context.configure_session_ua_atomicity(true);
        }
        let Some(owner_agent) = self.upgrade_owner() else {
            log::error!(
                "[PARALLEL-COORDINATOR] host agent dropped, sessionId={}",
                session.session_id()
            );
            return None;
        };
        let ability_manager = owner_agent.get_ability_manager();
        let event_timeout = config.base.event_timeout;
        let Some(registry) = self.matcher_registry.read().await.clone() else {
            log::error!(
                "[PARALLEL-COORDINATOR] no matcher registry, sessionId={}",
                session.session_id()
            );
            return None;
        };
        // The plan invoker captures the originating InputEvent (the coordinator
        // only has the base Event) + the shared deps; see [`ReactPlanInvoker`].
        let plan_invoker: Arc<dyn PlanInvoker> = Arc::new(ReactPlanInvoker {
            input_event: event.clone(),
            owner_agent: Arc::clone(&owner_agent),
            react_loop: Arc::clone(&self.react_loop),
            context_engine: Arc::clone(&self.context_engine),
        });
        let mut coordinator =
            ParallelCoordinator::new_with_timeout(&registry, plan_invoker, event_timeout);
        let result = coordinator
            .coordinate(
                &query,
                &match_context,
                &event.base,
                Arc::clone(&agent_session),
            )
            .await;

        if result.is_matcher() {
            let Some(match_result) = result.match_result() else {
                return None;
            };
            let listener = self.ua_commit_listener.read().await.clone();
            let listener_opt: Option<&dyn UaCommitListener> = Some(&*listener);
            let mut engine = self.context_engine.lock().await;
            if let Err(e) = MatcherResultHandler::handle_for_task_scheduler(
                match_result,
                event,
                session,
                &registry,
                &mut engine,
                &self.task_manager,
                ability_manager,
                Some(config),
                ua_turn_seq,
                listener_opt,
            )
            .await
            {
                log::error!(
                    "[PARALLEL-COORDINATOR] MatcherResultHandler failed sessionId={}: {}",
                    session.session_id(),
                    e
                );
            }
            log::info!(
                "[PARALLEL-COORDINATOR] route sessionId={}, taskType={}, matcherId={}, reason=matched",
                session.session_id(),
                match_result.task_type().unwrap_or("unknown"),
                match_result.matcher_id()
            );
            return None;
        }
        if result.is_llm() {
            if let Some(pending) = result.llm_pending() {
                if let Err(e) = self
                    .create_react_task(
                        session,
                        user_input,
                        Some(pending),
                        "llm_fallback",
                        event,
                        ua_turn_seq,
                    )
                    .await
                {
                    log::error!("createReactTask (llm_fallback) failed: {}", e);
                }
            }
            return None;
        }
        // Error branch: Java throws AGENT_CONTROLLER_RUNTIME_ERROR, which
        // bubbles up ParallelEventQueue.publishEvent (catch RuntimeException →
        // rethrow) to DuplexController.stream's catch, which runs
        // abortStreamStartup (releases stream ref / unbinds writer /
        // unregisters task session) and rethrows. Rust deliberately does NOT
        // replicate that bubble: `handle_input` returns `Option` (the base
        // EventHandler trait signature), so a coord failure is logged here and
        // the caller treats it as "no route" - the abort-stream side effect is
        // not triggered (deviation from java, accepted as B-scope; do not
        // "fix" by panic - see module doc).
        let msg = result
            .error_message()
            .unwrap_or("Parallel coordination failed");
        log::error!(
            "[PARALLEL-COORDINATOR] sessionId={}, reason=error: {}",
            session.session_id(),
            msg
        );
        None
    }

    /// Mirrors Java `createReactTask`.
    async fn create_react_task(
        &self,
        session: &Arc<TaskScopedAgentSessionApi>,
        user_input: &Value,
        pending: Option<&LlmPendingResult>,
        reason: &str,
        event: &InputEvent,
        ua_turn_seq: i32,
    ) -> Result<(), String> {
        let config = self.config.read().await.read().unwrap().clone();
        let task_id = parallel_support::resolve_stream_task_id(&event.base)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let mut task = Task::new(session.session_id(), &task_id, ReActTaskExecutor::TASK_TYPE);
        // Inputs: `[userInput]` only — `LlmPendingResult` is not `Serialize` and
        // cannot live in `task.inputs` after the TaskManager JSON round-trip.
        // When concurrent plan produced a pending result, stash it in
        // `llm_pending_task_registry` keyed by `task_id` so `ReActTaskExecutor`
        // can call `run_from_pending` (mirrors Java in-memory `Task.inputs`).
        task.inputs = vec![DataFrame::json(user_input.clone())];
        if let Some(pending) = pending {
            llm_pending_task_registry::store(task_id.clone(), pending.clone()).await;
        }
        stamp_ua_turn_seq_task(&mut task, ua_turn_seq);
        BackgroundDelegationCompletionPayload::copy_completion_metadata(&event.base, &mut task);
        RemoteDelegationProgressPayload::copy_progress_metadata(&event.base, &mut task);
        McpAsyncTaskProgressPayload::copy_progress_metadata(&event.base, &mut task);
        Self::copy_deferred_a2a_task_id(event, &mut task);
        task.status = TaskStatus::Submitted;
        task.priority = config.base.default_task_priority;
        log::info!(
            "[EXECUTOR] route sessionId={}, taskType={}, taskId={}, reason={}, pending={}",
            session.session_id(),
            task.task_type,
            task.task_id,
            reason,
            pending.is_some()
        );
        self.task_manager
            .add_task(task)
            .await
            .map_err(|e| format!("add_task failed: {}", e))?;
        // Sticky parallel A2A streams each own a session with the same sessionId;
        // bind this React task to the event's session so siblings never fall back
        // to sessions.get(sessionId) (mirrors Java registerTaskSession).
        self.task_scheduler
            .register_task_session(&task_id, Arc::clone(session))
            .await;
        Ok(())
    }

    /// Mirrors Java `commitInFlightPlaceholdersIfEnabled`.
    async fn commit_in_flight_placeholders_if_enabled(
        &self,
        config: &DuplexControllerConfig,
        session: &Arc<TaskScopedAgentSessionApi>,
        ua_turn_seq: i32,
    ) {
        if !config_support::is_in_flight_delegation_placeholder_enabled(Some(config)) {
            return;
        }
        // Upgrade the weak host back-ref and resolve the formatter from it,
        // holding the `Arc` for the commit call (the `&dyn` borrows from it).
        // Java falls back to `DEFAULT` when `ownerAgent` is null; here `None`
        // (host dropped) falls back to `DefaultInFlightPlaceholderFormatter`.
        let owner_agent = self.upgrade_owner();
        let default_formatter = DefaultInFlightPlaceholderFormatter;
        let formatter: &dyn InFlightPlaceholderFormatter = owner_agent
            .as_ref()
            .map(|o| o.get_in_flight_placeholder_formatter())
            .unwrap_or(&default_formatter);
        let commit_result = {
            let mut engine = self.context_engine.lock().await;
            InFlightPlaceholderService::commit_placeholders_for_new_user_turn_with_formatter(
                &mut engine,
                session.get_inner(),
                ua_turn_seq,
                Some(formatter),
            )
            .await
        };
        Self::cancel_superseded_host_tasks(&commit_result);
    }

    /// Mirrors Java `cancelStaleGatedStickyIfNeeded`: when the demo registered
    /// a `GatedBargeCancelHandler`, a new user turn cancels stale gated /
    /// sticky parks. No-op when the host has no handler (demo default).
    async fn cancel_stale_gated_sticky_if_needed(
        &self,
        session: &Arc<TaskScopedAgentSessionApi>,
        user_input: &Value,
    ) {
        let Some(owner_agent) = self.upgrade_owner() else {
            return;
        };
        let Some(handler) = owner_agent.get_gated_barge_cancel_handler() else {
            return;
        };
        let query = first_non_blank_query(user_input);
        let mut engine = self.context_engine.lock().await;
        let cancelled = handler.on_new_user_turn(&mut engine, session.get_inner(), &query);
        drop(engine);
        if cancelled {
            crate::common::logging::Loggers::controller().info(&format!(
                "Barge gated cancel applied sessionId={} queryPreview={}",
                session.session_id(),
                // Java `query.substring(0, 48) + "…"` cuts at 48 UTF-16 units —
                // char-safe truncation here (byte slicing would panic inside a
                // multi-byte CJK run).
                if query.chars().count() > 48 {
                    format!("{}…", query.chars().take(48).collect::<String>())
                } else {
                    query
                }
            ));
        }
    }

    /// Mirrors Java `cancelSupersededHostTasks`. Does NOT interrupt the host
    /// React thread - cooperative handoff/finish happens in `ReactLoop`
    /// (`after_model` / `after_tool_handoff`); interrupting previously starved
    /// navi A2A while T*A* claimed "仍在后台" was the old buggy behavior.
    fn cancel_superseded_host_tasks(commit_result: &CommitResult) {
        if commit_result.superseded_host_task_ids.is_empty() {
            if !commit_result.abandoned_call_ids.is_empty() {
                crate::common::logging::Loggers::controller().info(&format!(
                    "Abandoned in-flight tool calls (no host task id) callIds={:?}",
                    commit_result.abandoned_call_ids
                ));
            }
            return;
        }
        // Prefer Loggers::controller so the line matches Java JUL `controller`
        // naming (openjiuwen.controller) used in good barge logs.
        crate::common::logging::Loggers::controller().info(&format!(
            "Superseded host React tasks marked for cooperative handoff/finish (no interrupt) taskIds={:?}",
            commit_result.superseded_host_task_ids
        ));
    }

    /// Mirrors Java static `copyDeferredA2aTaskId(Event, Task)`: copies the
    /// deferred-A2A task id from the event metadata onto the task metadata
    /// (stringified, no-op when absent/blank).
    fn copy_deferred_a2a_task_id(event: &InputEvent, task: &mut Task) {
        let Some(meta) = event.base.metadata.as_ref().and_then(|m| m.as_object()) else {
            return;
        };
        let Some(a2a_task_id) =
            meta.get(InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID)
        else {
            return;
        };
        let s = match a2a_task_id {
            Value::String(s) => s.clone(),
            // Java `a2aTaskId == null` — an explicit JSON null is a no-op,
            // not the literal "null".
            Value::Null => return,
            v => v.to_string(),
        };
        if s.trim().is_empty() {
            return;
        }
        let task_meta = task.metadata.get_or_insert_with(|| json!({}));
        if let Some(obj) = task_meta.as_object_mut() {
            obj.insert(
                InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID.to_string(),
                Value::String(s),
            );
        }
    }
}

#[async_trait]
impl EventHandler for RoutingEventHandler {
    async fn handle_input(&self, input: EventHandlerInput) -> Option<Value> {
        // Only InputEvent is routed (mirrors Java `instanceof InputEvent`).
        let ControllerEvent::Input(mut event) = input.event else {
            return None;
        };
        let session_id = input.session_id;
        let Some(session) = self.task_scheduler.resolve_session(&session_id).await else {
            log::warn!(
                "RoutingEventHandler: no session registered for sessionId={}, dropping input",
                session_id
            );
            return None;
        };
        // Snapshot config once (read lock released immediately); helpers borrow
        // this snapshot rather than re-locking.
        let config = self.config.read().await.read().unwrap().clone();

        if BackgroundDelegationCompletionPayload::is_background_completion_input(&event.base) {
            if !config_support::is_background_completion_event_enabled(Some(&config)) {
                return None;
            }
            let user_input = extract_user_input(&event);
            if let Err(e) = self
                .create_react_task(
                    &session,
                    &user_input,
                    None,
                    "background_delegation_complete",
                    &event,
                    -1,
                )
                .await
            {
                log::error!(
                    "createReactTask (background_delegation_complete) failed: {}",
                    e
                );
            }
            return None;
        }
        if RemoteDelegationProgressPayload::is_remote_delegation_progress_input(&event.base) {
            let user_input = extract_user_input(&event);
            if let Err(e) = self
                .create_react_task(
                    &session,
                    &user_input,
                    None,
                    "remote_delegation_progress",
                    &event,
                    -1,
                )
                .await
            {
                log::error!("createReactTask (remote_delegation_progress) failed: {}", e);
            }
            return None;
        }
        if McpAsyncTaskProgressPayload::is_mcp_async_task_progress_input(&event.base) {
            let user_input = extract_user_input(&event);
            if let Err(e) = self
                .create_react_task(
                    &session,
                    &user_input,
                    None,
                    "mcp_async_task_progress",
                    &event,
                    -1,
                )
                .await
            {
                log::error!("createReactTask (mcp_async_task_progress) failed: {}", e);
            }
            return None;
        }

        let ua_turn_seq = self
            .register_ua_turn_and_await(&config, session.session_id())
            .await;
        crate::common::logging::Loggers::controller().info(&format!(
            "[UA-GATE] registerUaTurnAndAwait sessionId={}, uaTurnSeq={}, uaAtomicity={}, placeholder={}",
            session.session_id(),
            ua_turn_seq,
            config_support::is_session_ua_atomicity_enabled(Some(&config)),
            config_support::is_in_flight_delegation_placeholder_enabled(Some(&config)),
        ));
        stamp_ua_turn_seq_event(&mut event.base, ua_turn_seq);
        let user_input = extract_user_input(&event);
        // Java order: extractUserInput → cancelStaleGatedStickyIfNeeded →
        // commitInFlightPlaceholdersIfEnabled. The gated barge-cancel runs
        // BEFORE in-flight placeholders so a stale gated park is closed before
        // new placeholders commit.
        self.cancel_stale_gated_sticky_if_needed(&session, &user_input)
            .await;
        self.commit_in_flight_placeholders_if_enabled(&config, &session, ua_turn_seq)
            .await;

        let registry = self.matcher_registry.read().await.clone();
        let parallel_enabled = registry
            .as_ref()
            .map(|r| parallel_coordination::is_enabled(Some(&config), r))
            .unwrap_or(false);
        if parallel_enabled {
            return self
                .handle_input_with_parallel_coordination(
                    &event,
                    &session,
                    &user_input,
                    ua_turn_seq,
                    &config,
                )
                .await;
        }
        if let Err(e) = self
            .create_react_task(
                &session,
                &user_input,
                None,
                "no_matcher",
                &event,
                ua_turn_seq,
            )
            .await
        {
            log::error!("createReactTask (no_matcher) failed: {}", e);
        }
        None
    }

    async fn handle_task_interaction(&self, _input: EventHandlerInput) -> Option<Value> {
        None
    }
    async fn handle_task_completion(&self, _input: EventHandlerInput) -> Option<Value> {
        None
    }
    async fn handle_task_failed(&self, _input: EventHandlerInput) -> Option<Value> {
        None
    }
    async fn handle_follow_up(&self, _input: EventHandlerInput) -> Option<Value> {
        None
    }
}

/// Mirrors Java `ReactLlmRunner.PlanInvoker` lambda
/// `(inputEvent, inputSession) -> reactLoop.invokePlanModelOnly(inputEvent,
/// inputSession, contextEngine, abilityManager, asBaseAgent(ownerAgent))`.
///
/// The coordinator calls `invoke(event: Event, session)` with only the base
/// `Event`, but `invoke_plan_model_only` needs the full `InputEvent` (for
/// `extract_query` + the model-context path). The originating `InputEvent` is
/// therefore **captured** at construction (the coordinator passes the same event
/// it holds, so the capture is equivalent to Java's parameter) and the `event`
/// parameter is ignored.
struct ReactPlanInvoker {
    input_event: InputEvent,
    owner_agent: Arc<dyn DuplexHostAgent>,
    react_loop: Arc<ReactLoop>,
    context_engine: Arc<Mutex<ContextEngine>>,
}

#[async_trait]
impl PlanInvoker for ReactPlanInvoker {
    async fn invoke(
        &self,
        _event: Event,
        session: Arc<AgentSessionApi>,
    ) -> Result<LlmPendingResult, String> {
        let ability_manager = self.owner_agent.get_ability_manager();
        let mut engine = self.context_engine.lock().await;
        // Mirrors java `invokePlanModelOnly(..., asBaseAgent(ownerAgent))`:
        // the routing handler casts its DuplexHostAgent to the BaseAgent
        // (throwing when the cast fails); rust resolves the same downcast
        // through `AgentRef::as_base_agent` — `None` when the host is not an
        // `AgentRef`, in which case no model rails fire.
        let agent_owner = self.owner_agent.as_agent_ref();
        self.react_loop
            .invoke_plan_model_only(
                &self.input_event,
                &session,
                &mut engine,
                ability_manager,
                agent_owner,
            )
            .await
    }
}

/// Mirrors Java static `extractUserInput(InputEvent)`: the first JSON frame's
/// object becomes the user-input map; else the first text frame becomes
/// `{"query": text}`; else an empty map.
fn extract_user_input(event: &InputEvent) -> Value {
    for frame in &event.input_data {
        match frame {
            DataFrame::Json { data } if data.is_object() => return data.clone(),
            DataFrame::Text { text } => return json!({ "query": text }),
            _ => {}
        }
    }
    json!({})
}

/// Mirrors Java static `firstNonBlankQuery(userInput)`: the first non-blank of
/// `query` / `text` / `content` in the user-input map, stringified + trimmed.
/// Java `String.valueOf` stringifies non-string values (number → decimal,
/// boolean → `"true"`/`"false"`, null → `"null"`); rust mirrors that by keeping
/// `Value::String` verbatim and `to_string()`-widening everything else (the
/// JSON quoting that adds round-trips through users of this value does not
/// matter - this is only a query heuristic for the gated-barge hook).
fn first_non_blank_query(user_input: &Value) -> String {
    let Some(obj) = user_input.as_object() else {
        return String::new();
    };
    if obj.is_empty() {
        return String::new();
    }
    for key in ["query", "text", "content"] {
        let Some(value) = obj.get(key) else {
            continue;
        };
        let s = match value {
            Value::String(s) => s.clone(),
            // Java `query != null` — an explicit JSON null is skipped, not
            // stringified into the literal "null".
            Value::Null => continue,
            other => other.to_string(),
        };
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use crate::context_engine::context_engine_config::ContextEngineConfig;
    use crate::controller::config::ControllerConfig;
    use crate::controller::schema::event::{EventType, TaskCompletionEvent};
    use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
    use crate::duplexagent::scheduler::parallel_event_queue::ParallelEventQueue;
    use crate::duplexagent::schema::gated_tool_barge_cancel_support::GatedBargeCancelHandler;
    use crate::duplexagent::schema::synthetic_ta_content::DefaultInFlightPlaceholderFormatter;
    use crate::foundation::llm::{
        AssistantMessage, AssistantMessageChunk, BaseModelClient, Model, ModelClientConfig,
    };
    use crate::foundation::tool::tool_info::ToolInfo;
    use crate::single_agent::ability::{AbilityManager, BaseAbilityManager};
    use crate::single_agent::agent_card::AgentCard;
    use crate::single_agent::react_agent_config::ReActAgentConfig;
    use futures::stream::Stream;
    use std::pin::Pin;

    /// Stub `BaseModelClient` returning a canned `AssistantMessage` (mirrors
    /// `react_loop` tests' `StubPlanClient`). Only `invoke` is exercised by the
    /// plan path; `stream` is never called in these tests.
    struct StubPlanClient {
        response: AssistantMessage,
    }

    #[async_trait]
    impl BaseModelClient for StubPlanClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[crate::foundation::llm::BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(self.response.clone())
        }
        fn stream(
            &self,
            _model: &str,
            _messages: &[crate::foundation::llm::BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    fn loop_with_stub_model(response: AssistantMessage) -> ReactLoop {
        let cfg = ReactRuntimeConfig::new(ReActAgentConfig::new(), "system prompt");
        let model = Model::with_client(
            Box::new(StubPlanClient { response }),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        );
        ReactLoop::with_model(cfg, model)
    }

    /// Minimal `DuplexHostAgent` mock (mirrors `MockHost`).
    struct StubHost {
        ability: BaseAbilityManager,
        card: AgentCard,
        formatter: DefaultInFlightPlaceholderFormatter,
    }

    impl DuplexHostAgent for StubHost {
        fn get_duplex_controller(
            &self,
        ) -> Option<&dyn crate::duplexagent::base::DuplexControllerApi> {
            None
        }
        fn get_ability_manager(&self) -> &dyn AbilityManager {
            &self.ability
        }
        fn get_card(&self) -> &AgentCard {
            &self.card
        }
        fn get_in_flight_placeholder_formatter(&self) -> &dyn InFlightPlaceholderFormatter {
            &self.formatter
        }
        fn publish_background_completion_as_async_summary(&self) -> bool {
            false
        }
    }

    fn stub_host() -> StubHost {
        StubHost {
            ability: BaseAbilityManager::new(),
            card: AgentCard::new("h1", "host", "test"),
            formatter: DefaultInFlightPlaceholderFormatter,
        }
    }

    fn make_config() -> DuplexControllerConfig {
        DuplexControllerConfig::new(ControllerConfig::default())
    }

    async fn make_handler() -> (
        RoutingEventHandler,
        Arc<AsyncTaskManager>,
        Arc<DuplexTaskScheduler>,
    ) {
        let cfg = make_config();
        let tm = Arc::new(AsyncTaskManager::new(cfg.base.clone()));
        let eq = Arc::new(ParallelEventQueue::new(cfg.base.clone()));
        let context_engine = Arc::new(Mutex::new(ContextEngine::new(
            ContextEngineConfig::default(),
        )));
        let scheduler = Arc::new(DuplexTaskScheduler::new(
            cfg.clone(),
            Arc::clone(&tm),
            eq,
            AgentCard::new("h1", "host", "test"),
            Arc::new(DuplexAbilityManager::new()),
            Arc::clone(&context_engine),
        ));
        // Register a session so resolve_session succeeds.
        let session = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(
            AgentSessionApi::with_id(Some("s1")),
        )));
        scheduler.register_session("s1", session).await;
        let react_loop = Arc::new(loop_with_stub_model(AssistantMessage::new("stub-plan")));
        let owner_agent: Arc<dyn DuplexHostAgent> = Arc::new(stub_host());
        let handler = RoutingEventHandler::new(
            react_loop,
            owner_agent,
            Arc::new(std::sync::RwLock::new(cfg)),
            context_engine,
            Arc::clone(&tm),
            Arc::clone(&scheduler),
        );
        (handler, tm, scheduler)
    }

    fn input_with_stream_task_id(text: &str, stream_task_id: &str) -> InputEvent {
        let mut event = InputEvent::from_text(text);
        event.base.metadata = Some(json!({ "stream_task_id": stream_task_id }));
        event
    }

    // ---- extract_user_input ----

    #[test]
    fn extract_user_input_text_frame_becomes_query_map() {
        let event = InputEvent::from_text("hello");
        let got = extract_user_input(&event);
        assert_eq!(got, json!({ "query": "hello" }));
    }

    #[test]
    fn extract_user_input_json_frame_becomes_data_map() {
        let event = InputEvent::from_json(json!({ "foo": "bar", "n": 3 }));
        let got = extract_user_input(&event);
        assert_eq!(got, json!({ "foo": "bar", "n": 3 }));
    }

    #[test]
    fn extract_user_input_empty_when_no_frames() {
        let event = InputEvent {
            base: Event::new(EventType::Input),
            input_data: vec![],
        };
        assert_eq!(extract_user_input(&event), json!({}));
    }

    // ---- copy_deferred_a2a_task_id ----

    #[test]
    fn copy_deferred_a2a_task_id_copies_when_present() {
        let mut event = InputEvent::from_text("hi");
        event.base.metadata = Some(json!({
            InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID: "a2a-1"
        }));
        let mut task = Task::new("s1", "t1", "react");
        RoutingEventHandler::copy_deferred_a2a_task_id(&event, &mut task);
        let meta = task.metadata.as_ref().unwrap();
        assert_eq!(
            meta[InFlightDelegationKeys::METADATA_EVENT_DEFERRED_A2A_TASK_ID],
            "a2a-1"
        );
    }

    #[test]
    fn copy_deferred_a2a_task_id_noop_when_absent() {
        let event = InputEvent::from_text("hi");
        let mut task = Task::new("s1", "t1", "react");
        RoutingEventHandler::copy_deferred_a2a_task_id(&event, &mut task);
        assert!(task.metadata.is_none());
    }

    // ---- first_non_blank_query ----

    #[test]
    fn first_non_blank_query_prefers_query_then_text_then_content() {
        assert_eq!(first_non_blank_query(&json!({})), "");
        // Blank query falls through to text.
        assert_eq!(
            first_non_blank_query(&json!({"query": "  ", "text": "hi"})),
            "hi"
        );
        // Blank query + blank text falls through to content.
        assert_eq!(
            first_non_blank_query(&json!({"query": "", "text": "", "content": "hello"})),
            "hello"
        );
        // Trim applied.
        assert_eq!(first_non_blank_query(&json!({"query": "  hi  "})), "hi");
        // Non-string value stringified (mirrors String.valueOf).
        assert_eq!(first_non_blank_query(&json!({"query": 42})), "42");
        assert_eq!(first_non_blank_query(&json!({"query": true})), "true");
        assert_eq!(first_non_blank_query(&json!({"text": 0})), "0");
        // First non-blank wins even when a later key has a value.
        assert_eq!(
            first_non_blank_query(&json!({"query": "", "content": "c", "text": "t"})),
            "t"
        );
        // Explicit JSON null is skipped like Java's `query != null`.
        assert_eq!(
            first_non_blank_query(&json!({"query": null, "text": "hi"})),
            "hi"
        );
        // Non-object input -> empty.
        assert_eq!(first_non_blank_query(&json!("string")), "");
        assert_eq!(first_non_blank_query(&Value::Null), "");
    }

    // ---- handle_input routing ----

    #[tokio::test]
    async fn handle_input_non_input_event_returns_none() {
        let (handler, _tm, _sched) = make_handler().await;
        let input = EventHandlerInput {
            event: ControllerEvent::TaskCompletion(TaskCompletionEvent::new(vec![
                DataFrame::text("ok"),
            ])),
            session_id: "s1".to_string(),
        };
        assert!(handler.handle_input(input).await.is_none());
    }

    #[tokio::test]
    async fn handle_input_no_session_returns_none() {
        let (handler, _tm, _sched) = make_handler().await;
        let input = EventHandlerInput {
            event: ControllerEvent::Input(InputEvent::from_text("hi")),
            session_id: "no-such-session".to_string(),
        };
        assert!(handler.handle_input(input).await.is_none());
    }

    #[tokio::test]
    async fn handle_input_no_matcher_creates_react_task() {
        let (handler, tm, _sched) = make_handler().await;
        // No matcher registry set + parallel coordination disabled by default ->
        // no_matcher path creates a react task with the stream task id.
        let event = input_with_stream_task_id("hello", "tid-1");
        let input = EventHandlerInput {
            event: ControllerEvent::Input(event),
            session_id: "s1".to_string(),
        };
        assert!(handler.handle_input(input).await.is_none());
        let tasks = tm.get_all_tasks().await;
        let task = tasks
            .iter()
            .find(|t| t.task_id == "tid-1")
            .expect("react task with stream task id should be created");
        assert_eq!(task.task_type, ReActTaskExecutor::TASK_TYPE);
        assert_eq!(task.status, TaskStatus::Submitted);
        // User-input map stored as the single JSON input frame.
        assert_eq!(task.inputs.len(), 1);
        match &task.inputs[0] {
            DataFrame::Json { data } => assert_eq!(data["query"], "hello"),
            other => panic!("expected Json frame, got {:?}", other),
        }
    }
}
