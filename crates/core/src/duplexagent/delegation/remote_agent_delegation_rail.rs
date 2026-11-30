//! Remote A2A delegation rail — mirrors Java `RemoteAgentDelegationRail`
//! (gold `beforeToolCall` / `afterToolCall`).
//!
//! The rail keeps a stable delegate `conversation_id`, tracks the delegation
//! in the in-flight registry, saves pending (`input_required` / gated) rows for
//! sticky resume, and dispatches background completion after a barge-in
//! placeholder.
//!
//! Design: pure decision logic, no side effects. Callers own the side effects
//! (rewriting tool args, publishing background events, force-finish) so the
//! behaviour is testable without a JVM / emitter.

use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Map, Value};

use crate::session::agent_session::AgentSessionApi;
use crate::agent_base::rail::{AgentCallbackContext, AgentRail, ToolCallInputsWithMeta};

use super::background_delegation_event_publisher::BackgroundDelegationEventPublisher;
use super::background_delegation_result_publisher::BackgroundDelegationResultPublisher;
use super::delegation_tool_args_util::{is_remote_agent_tool, parse_args, to_json};
use super::in_flight_delegation::InFlightDelegation;
use super::in_flight_delegation_registry::InFlightDelegationRegistry;
use super::in_flight_delegation_tool_call_filter::InFlightDelegationToolCallFilter;
use super::pending_remote_delegation::PendingRemoteDelegation;
use super::pending_remote_delegation_store::PendingRemoteDelegationStore;
use crate::duplexagent::schema::background_delegation_handoff::BackgroundDelegationHandoff;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::schema::pending_remote_delegation_keys::PendingRemoteDelegationKeys;
use crate::duplexagent::schema::react_round_context as rrc;
#[cfg(feature = "a2a_remote")]
use crate::a2a::client::a2a_remote_client::LfA2aClient;
#[cfg(feature = "a2a_remote")]
use crate::a2a::{A2aClient, A2aClientConfig};

/// Result-type protocol constants — mirrors gold `ResultTypeKeys`.
pub mod result_type_keys {
    pub const INPUT_REQUIRED: &str = "input_required";
    pub const ANSWER: &str = "answer";
    pub const COMPLETED: &str = "completed";
    pub const ERROR: &str = "error";

    /// Mirrors Java `ResultTypeKeys.isTerminal`.
    pub fn is_terminal(result_type: Option<&str>) -> bool {
        match result_type {
            Some(t) => {
                t.eq_ignore_ascii_case(ANSWER)
                    || t.eq_ignore_ascii_case(COMPLETED)
                    || t.eq_ignore_ascii_case(ERROR)
            }
            None => false,
        }
    }

    /// Mirrors Java `ResultTypeKeys.isInputRequired`.
    pub fn is_input_required(result_type: Option<&str>) -> bool {
        result_type.is_some_and(|t| t.eq_ignore_ascii_case(INPUT_REQUIRED))
    }
}

/// What the caller must do after a tool result was processed.
#[derive(Debug, Clone, PartialEq)]
pub enum AfterToolCallOutcome {
    /// No registry / pending action (non-remote tool, background round, no
    /// call id, non-object result, or lost registry row).
    Settled,
    /// Registry row completed; no pending action.
    Completed,
    /// Registry row completed and a pending delegation was saved.
    PendingSaved {
        /// A2A task id persisted on the row (may be `None`).
        a2a_task_id: Option<String>,
    },
    /// Registry row completed and the matching pending delegation was cleared.
    PendingCleared,
    /// Barge-in placeholder had been committed: dispatch background completion
    /// (open SA U* with the real result), then complete the registry row.
    DispatchBackgroundCompletion {
        delegation: InFlightDelegation,
        tool_result: Value,
        result_type: Option<String>,
    },
    /// Background handoff / publisher-off: complete the row, force-finish
    /// without opening U*.
    HandoffWithoutBackgroundEvent,
    /// MCP-cancelled tool result: commit the cancel progress (skip background
    /// LLM), complete the row, force-finish.
    McpCancelledProgress {
        tool_name: String,
        call_id: String,
        tool_result: Value,
    },
}

/// Process-wide helper; all access is via associated functions.
pub struct RemoteAgentDelegationRail {
    _private: (),
}

/// HOST-side delegation rail (SA). Mirrors Java
/// `RemoteAgentDelegationRail extends AgentRail` (priority 22). Wraps the
/// static decision logic in [`RemoteAgentDelegationRail`] and executes the
/// side effects (args rewrite, registry/pending, background publish, suppress)
/// from the `AgentCallbackContext` — the structural counterpart of Java
/// `registerRail(DuplexDelegationRails.forHost())`.
pub struct HostDelegationRail;

#[async_trait::async_trait]
impl AgentRail for HostDelegationRail {
    fn priority(&self) -> i32 {
        22
    }

    async fn before_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        let Some(inputs) = parse_tool_inputs(ctx) else {
            return;
        };
        let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) else {
            return;
        };
        let tool_name = &inputs.base.tool_name;
        let tool_args = tool_args_json(&inputs.base.tool_args);
        let call_id = call_id_from_inputs(&inputs);
        if let Some(rewritten) =
            RemoteAgentDelegationRail::before_tool_call(session, tool_name, &tool_args, call_id)
        {
            write_tool_args(ctx, rewritten);
        }
    }

    async fn after_tool_call(&self, ctx: &mut AgentCallbackContext<'_>) {
        let Some(inputs) = parse_tool_inputs(ctx) else {
            return;
        };
        let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) else {
            return;
        };
        let tool_name = &inputs.base.tool_name;
        let call_id = call_id_from_inputs(&inputs);
        // Registry flag OR transcript probe — mirrors Java
        // `RemoteAgentDelegationRail.afterToolCall` calling `probePlaceholder`
        // (same promotion as the Worker/DA side; a synthetic in-flight
        // ToolMessage in the model context proves the placeholder even when
        // the registry row was completed / never visible in this snapshot).
        let delegation = call_id.and_then(|cid| InFlightDelegationRegistry::get(session, cid));
        let had_placeholder =
            RemoteAgentDelegationRail::probe_placeholder(ctx, session, call_id, delegation.as_ref());
        // Extract the user query for the synthesize fallback — mirrors Java
        // passing `inputs` into `settleAfterPlaceholder`
        // (`inputs.extractUserText`).
        let user_query = InFlightDelegationToolCallFilter::extract_query_from_tool_args(
            &tool_args_json(&inputs.base.tool_args),
        );
        let outcome = RemoteAgentDelegationRail::after_tool_call(
            session,
            tool_name,
            call_id,
            inputs.base.tool_result.as_ref(),
            had_placeholder,
            bg_completion_enabled(ctx),
            user_query.as_deref(),
        );
        apply_outcome(ctx, session, tool_name, call_id, outcome).await;
    }
}

impl RemoteAgentDelegationRail {
    /// Mirrors Java `beforeToolCall`. Returns the rewritten tool-args JSON when
    /// the args were modified (remote-agent tool only), else `None`.
    pub fn before_tool_call(
        session: &AgentSessionApi,
        tool_name: &str,
        tool_args: &str,
        call_id: Option<&str>,
    ) -> Option<String> {
        if !is_remote_agent_tool(tool_name) {
            return None;
        }
        if rrc::is_background_completion_round() {
            // Background-completion round: inject the stable child id only.
            return apply_background_remote_delegation_args(session, tool_name, tool_args);
        }

        let mut args = parse_args(tool_args);
        args.remove(PendingRemoteDelegationKeys::RESUME_ARG);

        let child_conversation_id =
            PendingRemoteDelegation::build_child_conversation_id(session.session_id(), tool_name);
        args.insert(
            "conversation_id".to_string(),
            Value::String(child_conversation_id),
        );

        let continuing = call_id.and_then(|cid| InFlightDelegationRegistry::get(session, cid));
        let continuing_after_placeholder = continuing
            .as_ref()
            .is_some_and(|d| d.is_placeholder_committed());
        // Release other same-agent live rows, but keep this call's placeholder
        // entry so afterToolCall can still open U* after the barge handoff.
        abandon_other_live_for_agent(
            session,
            tool_name,
            if continuing_after_placeholder {
                call_id
            } else {
                None
            },
        );

        // Cross-agent pending: cancel + clear. Same-agent: sticky child
        // conversation_id only (do not inject task_id for navi resume).
        let pending = PendingRemoteDelegationStore::get(session);
        if let Some(pending) = pending {
            if !tool_name.eq_ignore_ascii_case(pending.remote_agent_id()) {
                cancel_remote_task_quietly(&pending);
                PendingRemoteDelegationStore::clear(session);
            } else if let Some(sticky) = pending.child_conversation_id() {
                if !sticky.trim().is_empty() {
                    args.insert(
                        "conversation_id".to_string(),
                        Value::String(sticky.to_string()),
                    );
                }
            }
        }

        register_in_flight_delegation(
            session,
            tool_name,
            &args,
            call_id,
            continuing_after_placeholder,
        );
        Some(to_json(&args))
    }

    /// Mirrors Java `afterToolCall`. Pure decision: the caller executes the
    /// returned outcome.
    ///
    /// `user_query` is the already-extracted user text (Java extracts it from
    /// `inputs.getToolArgs()` inside `resolveEffectiveDelegation`; rust
    /// callers pass it pre-extracted — cf.
    /// `InFlightDelegationRailSupport::resolve_effective_delegation`).
    pub fn after_tool_call(
        session: &AgentSessionApi,
        tool_name: &str,
        call_id: Option<&str>,
        tool_result: Option<&Value>,
        had_placeholder: bool,
        bg_completion_enabled: bool,
        user_query: Option<&str>,
    ) -> AfterToolCallOutcome {
        if !is_remote_agent_tool(tool_name) || rrc::is_background_completion_round() {
            return AfterToolCallOutcome::Settled;
        }

        // Java threads a possibly-null callId into the settle paths (the
        // registry complete becomes a no-op; foreground settle still saves /
        // clears pending) — mirror that instead of bailing out.
        let delegation = call_id.and_then(|cid| InFlightDelegationRegistry::get(session, cid));
        if !had_placeholder {
            if let Some(cid) = call_id {
                complete_in_flight_delegation(session, cid);
            }
            let normalized = match tool_result {
                Some(Value::Object(obj)) => obj.clone(),
                _ => return AfterToolCallOutcome::Settled,
            };
            return settle_foreground(session, tool_name, call_id, &normalized);
        }

        // Java `afterToolCall` with a non-Map tool result completes the row
        // and returns plainly — no suppress / force-finish side effects.
        let (normalized, call_id) = match (tool_result, call_id) {
            (Some(Value::Object(obj)), Some(cid)) => (obj.clone(), cid),
            _ => {
                if let Some(cid) = call_id {
                    complete_in_flight_delegation(session, cid);
                }
                return AfterToolCallOutcome::Completed;
            }
        };
        // Placeholder was committed: settle after the barge. Java threads the
        // possibly-missing registry row into `settleAfterPlaceholder`, whose
        // `resolveEffectiveDelegation` synthesizes a committed row from call
        // id / tool / args — mirror that instead of bailing out on a lost row.
        let delegation =
            super::in_flight_delegation_rail_support::resolve_effective_delegation(
                delegation,
                call_id,
                tool_name,
                user_query,
            );
        settle_after_placeholder(
            session,
            delegation,
            call_id,
            tool_name,
            &normalized,
            bg_completion_enabled,
        )
    }

    /// Mirrors Java `RemoteAgentDelegationRail.probePlaceholder`: true when the
    /// delegation row is placeholder-committed, or when the transcript carries
    /// a synthetic in-flight `ToolMessage` for this call id (in which case the
    /// row is promoted so the settle path sees the placeholder). The message
    /// probe covers the case where the registry row was completed / never
    /// visible in this rail's snapshot while the synthetic placeholder already
    /// landed in the model context. Shared by the host rail (`after_tool_call`)
    /// and the worker rail (`InFlightLocalToolInterruptRail`) — Java keeps the
    /// same method on `RemoteAgentDelegationRail` and the identical inline
    /// logic on `InFlightLocalToolInterruptRail`.
    pub fn probe_placeholder(
        ctx: &AgentCallbackContext<'_>,
        session: &AgentSessionApi,
        call_id: Option<&str>,
        delegation: Option<&InFlightDelegation>,
    ) -> bool {
        if delegation.is_some_and(|d| d.is_placeholder_committed()) {
            return true;
        }
        let Some(cid) = call_id else {
            return false;
        };
        if !super::in_flight_delegation_rail_support::has_committed_synthetic_placeholder(
            ctx,
            Some(session),
            cid,
        ) {
            return false;
        }
        InFlightDelegationRegistry::mark_placeholder_committed(session, cid);
        true
    }
}

// -------------------------------------------------------------------------
// AgentRail wrapper helpers (HostDelegationRail / WorkerInterruptRail)
// -------------------------------------------------------------------------

pub(crate) fn parse_tool_inputs(ctx: &AgentCallbackContext<'_>) -> Option<ToolCallInputsWithMeta> {
    serde_json::from_value::<ToolCallInputsWithMeta>(ctx.inputs.clone()).ok()
}

/// Mirror Java `DelegationToolArgsUtil.parseArgs(Object)` input shaping:
/// `tool_args` may be a JSON object string (`Value::String`) or an already-
/// parsed object. `Value::to_string()` on a String value double-encodes and
/// makes `parse_args` return `{}`, wiping `query`/`subtask` when the rail
/// rewrites sticky `conversation_id`.
pub(crate) fn tool_args_json(tool_args: &Value) -> String {
    match tool_args {
        Value::String(s) => s.clone(),
        Value::Object(_) | Value::Array(_) => {
            serde_json::to_string(tool_args).unwrap_or_else(|_| "{}".to_string())
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub(crate) fn call_id_from_inputs(inputs: &ToolCallInputsWithMeta) -> Option<&str> {
    let from_call = inputs
        .base
        .tool_call
        .as_ref()
        .and_then(|v| v.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty());
    if from_call.is_some() {
        return from_call;
    }
    inputs
        .base
        .tool_msg
        .as_ref()
        .and_then(|v| v.get("tool_call_id"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

pub(crate) fn write_tool_args(ctx: &AgentCallbackContext<'_>, rewritten: String) {
    if let Ok(mut inputs) = serde_json::from_value::<ToolCallInputsWithMeta>(ctx.inputs.clone()) {
        inputs.base.tool_args = Value::String(rewritten.clone());
        // Keep nested tool_call.arguments in sync — some dispatch paths still
        // read it; sticky conversation_id must not live only on tool_args.
        if let Some(Value::Object(call)) = inputs.base.tool_call.as_mut() {
            call.insert("arguments".to_string(), Value::String(rewritten));
        }
        crate::agent_base::rail_writeback::stash_inputs(
            serde_json::to_value(&inputs).unwrap_or(Value::Null),
        );
    }
}

pub(crate) fn bg_completion_enabled(ctx: &AgentCallbackContext<'_>) -> bool {
    // Single source of truth — mirrors Java `resolveControllerConfig` +
    // `BackgroundDelegationEventPublisher.isEnabled`.
    super::in_flight_delegation_rail_support::is_background_completion_enabled(ctx)
}

/// Execute the side effects an [`AfterToolCallOutcome`] requests. Mirrors the
/// inline after block in `DuplexAbilityManager::run_single_tool_call` that this
/// refactor removes — moved here so the rail owns the full delegation close.
pub(crate) async fn apply_outcome(
    ctx: &AgentCallbackContext<'_>,
    session: &AgentSessionApi,
    tool_name: &str,
    call_id: Option<&str>,
    outcome: AfterToolCallOutcome,
) {
    if matches!(outcome, AfterToolCallOutcome::Settled) {
        return;
    }
    let call_id = call_id.unwrap_or_default();
    log::debug!(
        "[RAIL-RUST] after_tool_call callId={} tool={} outcome={:?}",
        call_id,
        tool_name,
        outcome
    );
    match &outcome {
        AfterToolCallOutcome::Settled => {}
        AfterToolCallOutcome::Completed => {}
        AfterToolCallOutcome::PendingSaved { a2a_task_id: _ } => {}
        AfterToolCallOutcome::PendingCleared => {}
        AfterToolCallOutcome::DispatchBackgroundCompletion {
            delegation,
            tool_result,
            result_type,
        } => {
            // Mirrors Java `dispatchBackgroundCompletion` (DA-side rail):
            // register the deferred settle, publish, then ALWAYS complete the
            // row and suppress + force-finish with a handoff so A2A does not
            // settle from the raw tool body (the waiting A2A task settles
            // later from U*d A*d).
            let a2a_task_id = resolve_a2a_for_dispatch(session);
            if let Some(a2a) = a2a_task_id.as_deref() {
                crate::duplexagent::schema::deferred_a2a_handoff_settle::register(a2a);
            }
            let published = publish_background_complete(
                ctx,
                session,
                delegation,
                tool_result,
                result_type,
                a2a_task_id,
            );
            InFlightDelegationRegistry::complete(session, delegation.call_id());
            ctx_extra_bool(ctx, InFlightDelegationKeys::SUPPRESS_TOOL_RESULT);
            stash_handoff_force_finish(call_id);
            if !published {
                log::warn!(
                    "[RAIL-RUST] dispatch background completion: publish failed callId={} tool={}",
                    call_id,
                    tool_name
                );
            }
        }
        AfterToolCallOutcome::HandoffWithoutBackgroundEvent => {
            // Java handoff path: complete (done in the decision fn) +
            // `suppressToolResultAndForceFinish`.
            ctx_extra_bool(ctx, InFlightDelegationKeys::SUPPRESS_TOOL_RESULT);
            stash_handoff_force_finish(call_id);
        }
        AfterToolCallOutcome::McpCancelledProgress {
            tool_name: mcp_tool_name,
            call_id: mcp_call_id,
            tool_result: mcp_tool_result,
        } => {
            // Mirrors Java `dispatchBackgroundCompletion` cancelled sub-branch:
            // speak-bridge terminal commit (async UI + shared U/A commit +
            // pending cleanup), then registry complete + suppress/force-finish.
            let host = ctx.agent.and_then(|a| a.as_duplex_host_agent());
            let context_engine = host
                .and_then(|host| host.duplex_controller_arc())
                .map(|controller| Arc::clone(controller.context_engine()));
            super::remote_a2a_progress_speak_bridge::handle_terminal_mcp_cancelled_from_tool_result(
                host,
                session,
                mcp_tool_result,
                mcp_tool_name,
                mcp_call_id,
                context_engine.as_ref(),
            )
            .await;
            InFlightDelegationRegistry::complete(session, mcp_call_id);
            ctx_extra_bool(ctx, InFlightDelegationKeys::SUPPRESS_TOOL_RESULT);
            stash_handoff_force_finish(mcp_call_id);
            log::info!(
                "Dispatched MCP cancelled progress commit (skip background LLM) callId={}, toolName={}",
                mcp_call_id,
                mcp_tool_name
            );
        }
    }
}

fn publish_background_complete(
    ctx: &AgentCallbackContext<'_>,
    session: &AgentSessionApi,
    delegation: &InFlightDelegation,
    tool_result: &Value,
    result_type: &Option<String>,
    a2a_task_id: Option<String>,
) -> bool {
    let Some(host) = ctx.agent.and_then(|a| a.as_duplex_host_agent()) else {
        log::warn!("[RAIL-RUST] dispatch background completion: host agent unavailable");
        return false;
    };
    // Resolve the TaskScoped session for publish. Prefer the task-bound one the
    // react loop registered; fall back to a fresh one from the session id.
    let tss = match crate::duplexagent::schema::react_round_context::current_task_scoped_session() {
        Some(tss) => tss,
        None => Arc::new(
            crate::session::agent_session::TaskScopedAgentSessionApi::from_inner(Arc::new(
                crate::session::agent_session::AgentSessionApi::new(
                    Some(session.session_id()),
                    None,
                    crate::session::agent_session::AgentCard::Base(host.get_card().base.clone()),
                ),
            )),
        ),
    };
    let payload =
        super::super::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload {
            call_id: delegation.call_id().to_string(),
            tool_name: delegation.tool_name().to_string(),
            user_query: delegation.user_query().map(|s| s.to_string()),
            host_task_id: delegation.host_task_id().map(|s| s.to_string()),
            a2a_task_id,
            tool_result: tool_result.clone(),
            result_type: result_type.clone(),
            had_placeholder: true,
        };
    BackgroundDelegationEventPublisher::publish(Some(host), &tss, Some(&payload));
    true
}

fn ctx_extra_bool(ctx: &AgentCallbackContext<'_>, key: &str) {
    // Side effects that reach back into the ability manager must go through
    // the writeback slot (the rail hook receives `&AgentCallbackContext`, not
    // `&mut`) — stash an extra key the manager drains via `apply_pending_extra`.
    let mut extra = std::collections::HashMap::new();
    extra.insert(key.to_string(), Value::Bool(true));
    crate::agent_base::rail_writeback::stash_extra(extra);
}

/// Request the `background_delegation_handoff` force-finish on the parent
/// React ctx — mirrors Java `suppressToolResultAndForceFinish`'s
/// `ctx.requestForceFinish(BackgroundDelegationHandoff.forceFinishResult())`.
/// The rail ctx is `&`-borrowed, so the request crosses the rail-writeback
/// channel (`stash_for_call` → parent force-finish slot → ReactLoop drain).
fn stash_handoff_force_finish(call_id: &str) {
    crate::agent_base::rail_writeback::stash_for_call(
        call_id.to_string(),
        crate::agent_base::rail_writeback::RailWriteback {
            force_finish: Some(BackgroundDelegationHandoff::force_finish_result().into()),
            ..Default::default()
        },
    );
}

/// Mirrors Java `InFlightLocalToolInterruptRail.resolveA2aTaskId` /
/// `RemoteAgentDelegationRail.dispatchBackgroundCompletion` a2a resolution:
/// key the `host_a2a_task_map` by the CURRENT host task id (Java reads
/// `ReactRoundContext.currentHostTaskId()`), fall back to the deferred-settle
/// thread-local.
fn resolve_a2a_for_dispatch(session: &AgentSessionApi) -> Option<String> {
    if let Some(host_task_id) = rrc::current_host_task_id()
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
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
    crate::duplexagent::schema::deferred_a2a_handoff_settle::current_a2a_task_id()
}

// -------------------------------------------------------------------------
// beforeToolCall helpers
// -------------------------------------------------------------------------

fn apply_background_remote_delegation_args(
    session: &AgentSessionApi,
    tool_name: &str,
    tool_args: &str,
) -> Option<String> {
    let mut args = parse_args(tool_args);
    let child_conversation_id =
        PendingRemoteDelegation::build_child_conversation_id(session.session_id(), tool_name);
    args.insert(
        "conversation_id".to_string(),
        Value::String(child_conversation_id),
    );
    Some(to_json(&args))
}

/// Same-agent live entries other than `keep_call_id` are released so a new
/// dispatch can run. The call being handed off after T*A* must not clear its
/// own placeholder registry row.
fn abandon_other_live_for_agent(
    session: &AgentSessionApi,
    tool_name: &str,
    keep_call_id: Option<&str>,
) {
    for delegation in InFlightDelegationRegistry::list_live_open_for_agent(session, tool_name) {
        if let Some(keep) = keep_call_id {
            if keep == delegation.call_id() {
                continue;
            }
        }
        InFlightDelegationRegistry::complete(session, delegation.call_id());
    }
}

pub(crate) fn register_in_flight_delegation(
    session: &AgentSessionApi,
    tool_name: &str,
    args: &Map<String, Value>,
    call_id: Option<&str>,
    keep_placeholder_committed: bool,
) {
    let Some(call_id) = call_id else {
        return;
    };
    let user_query = InFlightDelegationToolCallFilter::extract_query_from_tool_args(&to_json(args));
    let Ok(delegation) = InFlightDelegation::builder()
        .call_id(call_id)
        .tool_name(tool_name)
        .user_query(user_query)
        .host_task_id(rrc::current_host_task_id())
        .ua_turn_seq(rrc::current_host_ua_turn_seq())
        .placeholder_committed(keep_placeholder_committed)
        .build()
    else {
        log::warn!("[REMOTE-A2A] register in-flight delegation failed callId={call_id}");
        return;
    };
    InFlightDelegationRegistry::register(session, delegation);
}

/// Cross-agent pending cancellation sink. Mirrors gold
/// `RemoteAgentDelegationRail.cancelRemoteTaskQuietly`: look up the remote
/// agent instance by id (`Runner.resourceMgr().getAgent(remoteAgentId)`) and
/// call `cancelRemoteTask(a2aTaskId)` on it. The JNI bridge installs an impl
/// that forwards to Java (the real A2A client lives on the Java side); core
/// keeps a log-only fallback so a non-JNI host degrades gracefully.
pub type RemoteA2aCancelHandler = Arc<dyn Fn(&str, &str) + Send + Sync + 'static>; // (remote_agent_id, a2a_task_id)

fn cancel_handler_slot() -> &'static Mutex<Option<RemoteA2aCancelHandler>> {
    static CELL: OnceLock<Mutex<Option<RemoteA2aCancelHandler>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

/// Install a process-wide cross-DA cancel handler (called from JNI OnLoad).
pub fn set_remote_a2a_cancel_handler(handler: Option<RemoteA2aCancelHandler>) {
    *cancel_handler_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = handler;
}

/// Cross-agent pending cancellation. The Rust side has `a2a::cancel_task`, but
/// agent-instance lookup (gold `Runner.resourceMgr().getAgent`) only exists on
/// the Java side; the JNI bridge injects a [`RemoteA2aCancelHandler`] so the
/// real A2A cancel reaches the remote agent. Without a handler (non-JNI host)
/// this stays log-only — the old task is dropped from the pending store either
/// way, but the remote stream is left to time out rather than cancelled.
fn cancel_remote_task_quietly(pending: &PendingRemoteDelegation) {
    let Some(task_id) = pending.a2a_task_id() else {
        return;
    };
    if task_id.trim().is_empty() {
        return;
    }
    let remote_agent_id = pending.remote_agent_id();
    let handler = cancel_handler_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    match handler {
        Some(h) => h(remote_agent_id, task_id),
        // Fire-and-forget on the ambient runtime: this decision fn is sync
        // (mirrors the gold static helper), the one-shot HTTP cancel is async.
        #[cfg(feature = "a2a_remote")]
        None => match tokio::runtime::Handle::try_current() {
            Ok(_) => {
                let agent = remote_agent_id.to_string();
                let task = task_id.to_string();
                let url = pending.remote_base_url().map(str::to_string);
                tokio::spawn(async move {
                    rust_direct_cancel(&agent, &task, url.as_deref()).await;
                });
            }
            // No ambient runtime (sync embedding / unit tests): nothing can be
            // awaited — degrade to the original log line instead of panicking.
            Err(_) => log::info!(
                "[REMOTE-A2A] would cancel remote task agentId={} taskId={} (no runtime for rust-native cancel)",
                remote_agent_id,
                task_id
            ),
        },
        #[cfg(not(feature = "a2a_remote"))]
        None => log::info!(
            "[REMOTE-A2A] would cancel remote task agentId={} taskId={} (a2a_remote disabled)",
            remote_agent_id,
            task_id
        ),
    }
}

/// Rust-native cancel when no JNI handler is installed: gold reaches the
/// remote agent object via `Runner.resourceMgr().getAgent(remoteAgentId)`;
/// core reaches the same remote by URL instead — the delegation row carries
/// the remote agent's `remote_base_url`, so a one-shot A2A `tasks/cancel`
/// goes straight over the protocol. Without a base URL the old log-only
/// degradation stays (nothing addressable to cancel).
#[cfg(feature = "a2a_remote")]
async fn rust_direct_cancel(
    remote_agent_id: &str,
    a2a_task_id: &str,
    remote_base_url: Option<&str>,
) {
    let Some(url) = remote_base_url.map(str::trim).filter(|u| !u.is_empty()) else {
        log::info!(
            "[REMOTE-A2A] cannot cancel remote task agentId={} taskId={} (no remote_base_url; JNI handler absent)",
            remote_agent_id,
            a2a_task_id
        );
        return;
    };
    let client = LfA2aClient::new(A2aClientConfig::new(url));
    match client.cancel_task(a2a_task_id, 10.0).await {
        Ok(task) => log::info!(
            "[REMOTE-A2A] cancelled remote task agentId={} taskId={} via {} (taskState={})",
            remote_agent_id,
            a2a_task_id,
            url,
            task.get("status")
                .and_then(|s| s.get("state"))
                .and_then(|v| v.as_str())
                .unwrap_or("?")
        ),
        Err(e) => log::warn!(
            "[REMOTE-A2A] cancel failed agentId={} taskId={}: {}",
            remote_agent_id,
            a2a_task_id,
            e
        ),
    }
    let _ = client.destroy().await;
}

// -------------------------------------------------------------------------
// afterToolCall helpers
// -------------------------------------------------------------------------

fn settle_after_placeholder(
    session: &AgentSessionApi,
    delegation: InFlightDelegation,
    call_id: &str,
    tool_name: &str,
    normalized: &Map<String, Value>,
    bg_completion_enabled: bool,
) -> AfterToolCallOutcome {
    let result_type = string_or_none(normalized.get("result_type"));
    let a2a_task_id = string_or_none(normalized.get("task_id"))
        .or_else(|| string_or_none(normalized.get("a2a_task_id")));

    // Incomplete keep-alive handoff is not a real DA result — do not open SA U*.
    // Mirrors gold `BackgroundDelegationHandoff.RESULT_TYPE.equalsIgnoreCase(...)`.
    if result_type
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("background_delegation_handoff"))
    {
        complete_in_flight_delegation(session, call_id);
        log::info!(
            "[DEFERRED-SETTLE] sa afterTool handoffWithoutU* callId={} toolName={} a2aTaskId={:?} hadPlaceholder=true",
            delegation.call_id(),
            tool_name,
            a2a_task_id
        );
        return AfterToolCallOutcome::HandoffWithoutBackgroundEvent;
    }

    if bg_completion_enabled {
        // MCP-cancelled tool result: commit the cancel progress, skip the
        // background LLM. Mirrors Java `dispatchBackgroundCompletion`'s
        // cancelled sub-branch — `isMcpCancelledToolResult` reads
        // `_meta.stage == cancelled`, and the branch only runs when the
        // publisher is enabled (with the publisher off Java handsoff too).
        if BackgroundDelegationResultPublisher::is_mcp_cancelled_tool_result(&Value::Object(
            normalized.clone(),
        )) {
            log::info!(
                "[DEFERRED-SETTLE] sa afterTool MCP cancelled progress callId={} toolName={}",
                delegation.call_id(),
                tool_name
            );
            return AfterToolCallOutcome::McpCancelledProgress {
                tool_name: tool_name.to_string(),
                call_id: delegation.call_id().to_string(),
                tool_result: Value::Object(normalized.clone()),
            };
        }
        log::info!(
            "[DEFERRED-SETTLE] sa afterTool dispatchBackgroundU* callId={} toolName={} resultType={:?} a2aTaskId={:?}",
            delegation.call_id(),
            tool_name,
            result_type,
            a2a_task_id
        );
        return AfterToolCallOutcome::DispatchBackgroundCompletion {
            delegation,
            tool_result: Value::Object(normalized.clone()),
            result_type,
        };
    }
    complete_in_flight_delegation(session, call_id);
    log::info!(
        "[DEFERRED-SETTLE] sa afterTool handoffWithoutU* (publisher off) callId={} toolName={} resultType={:?}",
        delegation.call_id(),
        tool_name,
        result_type
    );
    AfterToolCallOutcome::HandoffWithoutBackgroundEvent
}

fn settle_foreground(
    session: &AgentSessionApi,
    tool_name: &str,
    call_id: Option<&str>,
    normalized: &Map<String, Value>,
) -> AfterToolCallOutcome {
    if let Some(cid) = call_id {
        complete_in_flight_delegation(session, cid);
    }
    let result_type = string_or_none(normalized.get("result_type"));
    if result_type_keys::is_input_required(result_type.as_deref())
        || result_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("tool_call_gated"))
    {
        let a2a_task_id = save_pending(session, tool_name, normalized);
        return AfterToolCallOutcome::PendingSaved { a2a_task_id };
    }
    if result_type_keys::is_terminal(result_type.as_deref()) {
        let pending = PendingRemoteDelegationStore::get(session);
        if pending
            .as_ref()
            .is_some_and(|p| tool_name.eq_ignore_ascii_case(&p.remote_agent_id()))
        {
            PendingRemoteDelegationStore::clear(session);
            return AfterToolCallOutcome::PendingCleared;
        }
    }
    AfterToolCallOutcome::Completed
}

/// Mirrors Java `savePending` — MergedA2AResult contract: output + sessionId.
/// Returns the persisted A2A task id (may be `None`).
fn save_pending(
    session: &AgentSessionApi,
    tool_name: &str,
    result: &Map<String, Value>,
) -> Option<String> {
    let task_id = string_or_none(result.get("task_id"));
    let mcp_task_id = extract_mcp_task_id(result);
    let prompt = string_or_none(result.get("output"));
    let child_conversation_id = string_or_none(result.get("sessionId"));
    let Ok(delegation) = PendingRemoteDelegation::builder()
        .remote_agent_id(tool_name)
        .a2a_task_id(task_id)
        .child_conversation_id(child_conversation_id)
        .pending_prompt(prompt)
        .remote_base_url(string_or_none(
            result.get(PendingRemoteDelegationKeys::REMOTE_BASE_URL),
        ))
        .mcp_task_id(mcp_task_id)
        .build()
    else {
        log::warn!("[REMOTE-A2A] save pending failed agentId={tool_name}");
        return None;
    };
    let a2a = delegation.a2a_task_id().map(|s| s.to_string());
    PendingRemoteDelegationStore::save(session, &delegation);
    log::info!(
        "[REMOTE-A2A] saved pending remote delegation agentId={} taskId={:?} mcpTaskId={:?} childConversationId={:?} remoteBaseUrl={:?}",
        tool_name,
        delegation.a2a_task_id(),
        delegation.mcp_task_id(),
        delegation.child_conversation_id(),
        delegation.remote_base_url()
    );
    a2a
}

/// Mirrors Java `extractMcpTaskId`: `_meta.mcp_task_id`, then `_meta.async_task_id`.
fn extract_mcp_task_id(result: &Map<String, Value>) -> Option<String> {
    match result.get("_meta") {
        Some(Value::Object(meta)) => string_or_none(meta.get("mcp_task_id"))
            .or_else(|| string_or_none(meta.get("async_task_id"))),
        _ => None,
    }
}

pub(crate) fn complete_in_flight_delegation(session: &AgentSessionApi, call_id: &str) {
    InFlightDelegationRegistry::complete(session, call_id);
}

// -------------------------------------------------------------------------
// Shared utilities
// -------------------------------------------------------------------------

/// Mirrors Java `stringOrNull`: `String.valueOf(value)`, blank -> null.
/// The value is NOT trimmed (Java returns the raw string for non-blank input).
pub(crate) fn string_or_none(value: Option<&Value>) -> Option<String> {
    let text = match value {
        Some(Value::Null) => return None,
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => return None,
    };
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No JNI handler + no `remote_base_url` → addressable-nothing branch:
    /// rust-native cancel returns immediately without a network attempt.
    #[cfg(feature = "a2a_remote")]
    #[tokio::test]
    async fn rust_direct_cancel_without_url_is_a_noop() {
        rust_direct_cancel("agent-x", "task-1", None).await;
        rust_direct_cancel("agent-x", "task-1", Some("  ")).await;
    }

    use super::*;
    use crate::duplexagent::schema::pending_remote_delegation_keys::PendingRemoteDelegationKeys;
    use crate::models::BaseMessage;

    fn session(id: &str) -> AgentSessionApi {
        AgentSessionApi::with_id(Some(id))
    }

    #[test]
    fn non_remote_tool_is_untouched() {
        let s = session("t-skip");
        let out = RemoteAgentDelegationRail::before_tool_call(
            &s,
            "poi_search",
            r#"{"query":"x"}"#,
            Some("c1"),
        );
        assert!(out.is_none());
    }

    #[test]
    fn remote_tool_injects_conversation_id_and_registers() {
        let s = session("t-reg");
        let out = RemoteAgentDelegationRail::before_tool_call(
            &s,
            "navi-agent",
            r#"{"query":"导航去陆家嘴"}"#,
            Some("c1"),
        )
        .expect("remote tool args rewritten");
        let args = parse_args(&out);
        assert_eq!(
            args.get("conversation_id").and_then(|v| v.as_str()),
            Some("t-reg:delegate:navi-agent")
        );
        let reg = InFlightDelegationRegistry::get(&s, "c1").expect("registered");
        assert_eq!(reg.tool_name(), "navi-agent");
        assert_eq!(reg.user_query(), Some("导航去陆家嘴"));
    }

    #[test]
    fn remote_tool_removes_resume_arg() {
        let s = session("t-resume");
        let out = RemoteAgentDelegationRail::before_tool_call(
            &s,
            "navi-agent",
            &format!(
                r#"{{"query":"x","{}":"RESUME"}}"#,
                PendingRemoteDelegationKeys::RESUME_ARG
            ),
            Some("c1"),
        )
        .expect("rewritten");
        let args = parse_args(&out);
        assert!(!args.contains_key(PendingRemoteDelegationKeys::RESUME_ARG));
    }

    #[test]
    fn background_round_only_injects_conversation_id() {
        // Exercise the background-round branch directly: the process-wide
        // `REACT_ROUND` static is mutated by parallel tests, so binding it here
        // would race. The branch's contract — inject conversation_id only, no
        // registry write — is asserted below.
        let s = session("t-bg");
        let out = apply_background_remote_delegation_args(&s, "navi-agent", r#"{"query":"x"}"#)
            .expect("rewritten");
        let args = parse_args(&out);
        assert!(args.contains_key("conversation_id"));
        assert!(
            InFlightDelegationRegistry::get(&s, "c1").is_none(),
            "background round must not register"
        );
    }

    #[test]
    fn settle_foreground_input_required_saves_pending() {
        let s = session("t-pending-save");
        let out = RemoteAgentDelegationRail::after_tool_call(
            &s,
            "navi-agent",
            Some("c1"),
            Some(&serde_json::json!({
                "result_type": "input_required",
                "task_id": "t-1",
                "output": "请确认",
                "sessionId": "child-1",
            })),
            false,
            false,
            None,
        );
        assert_eq!(
            out,
            AfterToolCallOutcome::PendingSaved {
                a2a_task_id: Some("t-1".to_string())
            }
        );
        let pending = PendingRemoteDelegationStore::get(&s).expect("pending saved");
        assert_eq!(pending.remote_agent_id(), "navi-agent");
        assert_eq!(pending.a2a_task_id(), Some("t-1"));
        assert_eq!(pending.pending_prompt(), Some("请确认"));
        assert_eq!(pending.child_conversation_id(), Some("child-1"));
    }

    #[test]
    fn settle_foreground_terminal_clears_pending() {
        let s = session("t-pending-clear");
        // seed a pending row
        let d = PendingRemoteDelegation::builder()
            .remote_agent_id("navi-agent")
            .a2a_task_id(Some("t-1".to_string()))
            .build()
            .unwrap();
        PendingRemoteDelegationStore::save(&s, &d);
        let out = RemoteAgentDelegationRail::after_tool_call(
            &s,
            "navi-agent",
            Some("c1"),
            Some(&serde_json::json!({"result_type": "completed"})),
            false,
            false,
            None,
        );
        assert_eq!(out, AfterToolCallOutcome::PendingCleared);
        assert!(
            PendingRemoteDelegationStore::get(&s).is_none(),
            "pending cleared on terminal"
        );
    }

    #[test]
    fn settle_after_placeholder_mcp_cancelled_commits_progress() {
        let s = session("t-pl-dispatch");
        // register + promote to placeholder
        let d = InFlightDelegation::builder()
            .call_id("c1")
            .tool_name("navi-agent")
            .user_query(Some("导航去陆家嘴".to_string()))
            .host_task_id(Some("h1".to_string()))
            .build()
            .unwrap();
        InFlightDelegationRegistry::register(&s, d);
        InFlightDelegationRegistry::mark_placeholder_committed(&s, "c1");
        let had =
            InFlightDelegationRegistry::get(&s, "c1").is_some_and(|d| d.is_placeholder_committed());
        let out = RemoteAgentDelegationRail::after_tool_call(
            &s,
            "navi-agent",
            Some("c1"),
            Some(&serde_json::json!({
                "_meta": {"stage": "cancelled", "mcp_task_id": "m1"},
                "output": "mcp cancelled"
            })),
            had,
            true,
            None,
        );
        match out {
            AfterToolCallOutcome::McpCancelledProgress {
                tool_name, call_id, ..
            } => {
                assert_eq!(tool_name, "navi-agent");
                assert_eq!(call_id, "c1");
            }
            other => panic!("expected McpCancelledProgress, got {other:?}"),
        }
        // Mirrors Java: with the publisher off the cancelled branch is never
        // reached — Java handsoffs without a background event instead.
        let s2 = session("t-pl-dispatch-off");
        let d2 = InFlightDelegation::builder()
            .call_id("c1")
            .tool_name("navi-agent")
            .build()
            .unwrap();
        InFlightDelegationRegistry::register(&s2, d2);
        InFlightDelegationRegistry::mark_placeholder_committed(&s2, "c1");
        let out_off = RemoteAgentDelegationRail::after_tool_call(
            &s2,
            "navi-agent",
            Some("c1"),
            Some(&serde_json::json!({
                "_meta": {"stage": "cancelled", "mcp_task_id": "m1"},
                "output": "mcp cancelled"
            })),
            true,
            false,
            None,
        );
        assert_eq!(out_off, AfterToolCallOutcome::HandoffWithoutBackgroundEvent);
    }

    #[test]
    fn settle_after_placeholder_dispatch_requires_publisher_enabled() {
        let s = session("t-pl-dispatch2");
        let d = InFlightDelegation::builder()
            .call_id("c1")
            .tool_name("navi-agent")
            .user_query(Some("导航去陆家嘴".to_string()))
            .host_task_id(Some("h1".to_string()))
            .build()
            .unwrap();
        InFlightDelegationRegistry::register(&s, d);
        InFlightDelegationRegistry::mark_placeholder_committed(&s, "c1");
        let had =
            InFlightDelegationRegistry::get(&s, "c1").is_some_and(|d| d.is_placeholder_committed());
        let out = RemoteAgentDelegationRail::after_tool_call(
            &s,
            "navi-agent",
            Some("c1"),
            Some(&serde_json::json!({"result_type": "completed", "output": "done"})),
            had,
            false,
            None,
        );
        // No DuplexControllerConfig available in the pure-decision module:
        // publisher defaults to off -> handoff without background event.
        assert_eq!(out, AfterToolCallOutcome::HandoffWithoutBackgroundEvent);
    }

    #[test]
    fn settle_after_placeholder_handoff_without_background_event() {
        let s = session("t-pl-handoff");
        let d = InFlightDelegation::builder()
            .call_id("c1")
            .tool_name("navi-agent")
            .build()
            .unwrap();
        InFlightDelegationRegistry::register(&s, d);
        InFlightDelegationRegistry::mark_placeholder_committed(&s, "c1");
        let had =
            InFlightDelegationRegistry::get(&s, "c1").is_some_and(|d| d.is_placeholder_committed());
        let out = RemoteAgentDelegationRail::after_tool_call(
            &s,
            "navi-agent",
            Some("c1"),
            Some(&serde_json::json!({"result_type": "background_delegation_handoff"})),
            had,
            false,
            None,
        );
        assert_eq!(out, AfterToolCallOutcome::HandoffWithoutBackgroundEvent);
    }

    #[test]
    fn settle_after_placeholder_synthesizes_row_when_registry_missing() {
        let s = session("t-pl-synthesize");
        // No registry row at all: Java's `settleAfterPlaceholder` synthesizes
        // a committed row via `resolveEffectiveDelegation` instead of bailing
        // out, carrying the caller-extracted user query.
        let out = RemoteAgentDelegationRail::after_tool_call(
            &s,
            "navi-agent",
            Some("c1"),
            Some(&serde_json::json!({"result_type": "completed", "output": "done"})),
            true,
            true,
            Some("导航去陆家嘴"),
        );
        match out {
            AfterToolCallOutcome::DispatchBackgroundCompletion {
                delegation,
                tool_result,
                result_type,
            } => {
                assert!(delegation.is_placeholder_committed());
                assert_eq!(delegation.call_id(), "c1");
                assert_eq!(
                    delegation.user_query().as_deref(),
                    Some("导航去陆家嘴"),
                    "synthesized row must carry the extracted user query"
                );
                assert_eq!(result_type.as_deref(), Some("completed"));
                assert_eq!(
                    tool_result.get("output").and_then(|v| v.as_str()),
                    Some("done")
                );
            }
            other => panic!("expected DispatchBackgroundCompletion, got {other:?}"),
        }
    }

    #[test]
    fn result_type_keys_match_gold() {
        assert!(result_type_keys::is_terminal(Some("answer")));
        assert!(result_type_keys::is_terminal(Some("COMPLETED")));
        assert!(result_type_keys::is_terminal(Some("error")));
        assert!(!result_type_keys::is_terminal(Some(
            "background_delegation_handoff"
        )));
        assert!(result_type_keys::is_input_required(Some("input_required")));
        assert!(!result_type_keys::is_input_required(Some("answer")));
    }

    #[tokio::test]
    async fn host_rail_before_injects_conversation_id_and_registers() {
        use crate::models::tool_call::ToolCall;
        // Build a ctx whose inputs is a remote `*-agent` ToolCallInputs.
        let s = session("sa-host");
        let tool_call = crate::models::tool_call::ToolCall {
            id: Some("c1".into()),
            type_: "function".into(),
            name: "navi-agent".into(),
            arguments: r#"{"query":"导航"}"#.into(),
            index: None,
        };
        let inputs = ToolCallInputsWithMeta::from_tool_call(&tool_call);
        let mut ctx = AgentCallbackContext::default();
        ctx.session = Some(&s);
        ctx.inputs = serde_json::to_value(&inputs).unwrap_or(Value::Null);

        HostDelegationRail.before_tool_call(&mut ctx).await;
        crate::agent_base::rail_writeback::apply_pending_inputs(&mut ctx);
        // The rail registered the delegation (args rewrite is stashed via
        // writeback, drained by the manager; registry row proves the hook ran).
        let reg = InFlightDelegationRegistry::get(&s, "c1").expect("host registered");
        assert_eq!(reg.tool_name(), "navi-agent");
        // Sticky rewrite must keep query — Value::to_string() on a String
        // tool_args used to double-encode and wipe it (A2A missing 'query').
        let rewritten: ToolCallInputsWithMeta =
            serde_json::from_value(ctx.inputs.clone()).expect("inputs");
        let args = parse_args(&tool_args_json(&rewritten.base.tool_args));
        assert_eq!(args.get("query").and_then(|v| v.as_str()), Some("导航"));
        assert_eq!(
            args.get("conversation_id").and_then(|v| v.as_str()),
            Some("sa-host:delegate:navi-agent")
        );
    }

    #[test]
    fn tool_args_json_does_not_double_encode_string_value() {
        let raw = r#"{"query":"导航去陆家嘴","conversation_id":"sess:c1"}"#;
        let as_string = Value::String(raw.to_string());
        assert_eq!(tool_args_json(&as_string), raw);
        let as_object: Value = serde_json::from_str(raw).unwrap();
        let from_object = tool_args_json(&as_object);
        let map = parse_args(&from_object);
        assert_eq!(
            map.get("query").and_then(|v| v.as_str()),
            Some("导航去陆家嘴")
        );
    }

    #[tokio::test]
    async fn worker_rail_before_registers_local_tool() {
        use crate::models::tool_call::ToolCall;
        let s = session("da-worker");
        let tool_call = ToolCall {
            id: Some("wc1".into()),
            type_: "function".into(),
            name: "poi_search".into(),
            arguments: r#"{"query":"附近"}"#.into(),
            index: None,
        };
        let inputs = ToolCallInputsWithMeta::from_tool_call(&tool_call);
        let mut ctx = AgentCallbackContext::default();
        ctx.session = Some(&s);
        ctx.inputs = serde_json::to_value(&inputs).unwrap_or(Value::Null);

        crate::duplexagent::delegation::in_flight_local_tool_interrupt_rail::InFlightLocalToolInterruptRail
            .before_tool_call(&mut ctx)
            .await;
        let reg = InFlightDelegationRegistry::get(&s, "wc1").expect("worker registered");
        assert_eq!(reg.tool_name(), "poi_search");
    }

    #[test]
    #[serial_test::serial(remote_a2a_cancel_handler)]
    fn cancel_quietly_no_handler_logs_only() {
        // Without an injected handler the cancellation degrades to a log line
        // (non-JNI host). Must not panic, and must not invoke anything.
        set_remote_a2a_cancel_handler(None);
        let d = PendingRemoteDelegation::builder()
            .remote_agent_id("navi-agent")
            .a2a_task_id(Some("t-1".to_string()))
            .build()
            .unwrap();
        cancel_remote_task_quietly(&d); // no panic
    }

    #[test]
    #[serial_test::serial(remote_a2a_cancel_handler)]
    fn cancel_quietly_forwards_to_injected_handler() {
        // The JNI bridge injects a handler that forwards to Java
        // `Runner.resourceMgr().getAgent(remoteAgentId).cancelRemoteTask`.
        // Verify the handler receives (remote_agent_id, a2a_task_id).
        let hits = Arc::new(std::sync::Mutex::new(Vec::new()));
        let hits2 = Arc::clone(&hits);
        set_remote_a2a_cancel_handler(Some(Arc::new(move |agent_id, task_id| {
            hits2
                .lock()
                .unwrap()
                .push((agent_id.to_string(), task_id.to_string()));
        })));

        let d = PendingRemoteDelegation::builder()
            .remote_agent_id("navi-agent")
            .a2a_task_id(Some("t-7".to_string()))
            .build()
            .unwrap();
        cancel_remote_task_quietly(&d);
        assert_eq!(
            hits.lock().unwrap().clone(),
            vec![("navi-agent".to_string(), "t-7".to_string())]
        );

        // Blank a2a_task_id is a no-op even with a handler installed — the
        // handler must not be invoked (no additional hit recorded).
        let blank = PendingRemoteDelegation::builder()
            .remote_agent_id("navi-agent")
            .a2a_task_id(Some("   ".to_string()))
            .build()
            .unwrap();
        cancel_remote_task_quietly(&blank);
        assert_eq!(
            hits.lock().unwrap().clone(),
            vec![("navi-agent".to_string(), "t-7".to_string())],
            "blank a2a_task_id must not reach the handler"
        );

        set_remote_a2a_cancel_handler(None); // restore
    }

    /// Registry flag OR transcript probe — mirrors Java `probePlaceholder`:
    /// a synthetic in-flight ToolMessage in the model context promotes the
    /// row even when the registry entry was completed / never visible.
    #[test]
    fn probe_placeholder_promotes_from_message_metadata() {
        let s = session("t-probe-msg");
        // No registry row at all — the placeholder only lives as a synthetic
        // ToolMessage in the model context (e.g. the registry was completed).
        let mut mc = crate::context::model_context::ModelContext::new(s.session_id(), 10);
        let synthetic_t = BaseMessage {
            role: "tool".to_string(),
            content: serde_json::Value::String("任务执行中…".to_string()),
            name: None,
            tool_call_id: Some("c-probe".to_string()),
            tool_calls: None,
            reasoning_content: None,
            metadata: Some(serde_json::json!({
                InFlightDelegationKeys::METADATA_SYNTHETIC: true,
                InFlightDelegationKeys::METADATA_IN_FLIGHT: true,
            })),
        };
        mc.set_messages(vec![synthetic_t]);
        let mut ctx = AgentCallbackContext::default();
        ctx.session = Some(&s);
        ctx.context = Some(&mc);

        // Row missing from the registry → probe must discover via metadata.
        assert!(InFlightDelegationRegistry::get(&s, "c-probe").is_none());
        assert!(
            RemoteAgentDelegationRail::probe_placeholder(&ctx, &s, Some("c-probe"), None),
            "synthetic in-flight ToolMessage must prove the placeholder"
        );
        // Java `probePlaceholder` marks the live store but does not CREATE the
        // row; the settle path then synthesizes via `resolveEffectiveDelegation`.
        // Verify that fallback produces a committed row from the present but
        // rowless state (the exact case `after_tool_call_da` now uses).
        let effective =
            crate::duplexagent::delegation::in_flight_delegation_rail_support::resolve_effective_delegation(
                None,
                "c-probe",
                "navi-agent",
                Some("导航去陆家嘴"),
            );
        assert!(
            effective.is_placeholder_committed(),
            "resolve_effective_delegation must synthesize a committed row"
        );
        assert_eq!(effective.call_id(), "c-probe");
        assert_eq!(
            effective.user_query().as_deref(),
            Some("导航去陆家嘴"),
            "synthesized row must carry the extracted user query (Java builder sets userQuery)"
        );
    }

    /// A non-synthetic ToolMessage (plain tool result) must NOT promote.
    #[test]
    fn probe_placeholder_ignores_plain_tool_message() {
        let s = session("t-probe-plain");
        let mut mc = crate::context::model_context::ModelContext::new(s.session_id(), 10);
        mc.set_messages(vec![BaseMessage {
            role: "tool".to_string(),
            content: serde_json::Value::String("真实结果".to_string()),
            name: None,
            tool_call_id: Some("c-plain".to_string()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }]);
        let mut ctx = AgentCallbackContext::default();
        ctx.session = Some(&s);
        ctx.context = Some(&mc);
        assert!(
            !RemoteAgentDelegationRail::probe_placeholder(&ctx, &s, Some("c-plain"), None),
            "a plain tool result is not a placeholder"
        );
    }
}
