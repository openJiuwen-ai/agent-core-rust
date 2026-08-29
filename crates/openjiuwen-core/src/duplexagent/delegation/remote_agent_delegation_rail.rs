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
use crate::single_agent::rail::{AgentCallbackContext, AgentRail, ToolCallInputsWithMeta};

use super::background_delegation_event_publisher::BackgroundDelegationEventPublisher;
use super::delegation_tool_args_util::{is_remote_agent_tool, parse_args, to_json};
use super::in_flight_delegation::InFlightDelegation;
use super::in_flight_delegation_registry::InFlightDelegationRegistry;
use super::in_flight_delegation_tool_call_filter::InFlightDelegationToolCallFilter;
use super::pending_remote_delegation::PendingRemoteDelegation;
use super::pending_remote_delegation_store::PendingRemoteDelegationStore;
use crate::duplexagent::schema::keys::{InFlightDelegationKeys, PendingRemoteDelegationKeys};
use crate::duplexagent::schema::react_round_context as rrc;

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

/// WORKER-side in-flight tool interrupt rail (DA). Mirrors Java
/// `InFlightLocalToolInterruptRail extends AgentRail` (priority 21). Wraps the
/// static `before_tool_call_da` / `after_tool_call_da` decision logic.
pub struct WorkerInterruptRail;

#[async_trait::async_trait]
impl AgentRail for HostDelegationRail {
    fn priority(&self) -> i32 {
        22
    }

    async fn before_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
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

    async fn after_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
        let Some(inputs) = parse_tool_inputs(ctx) else {
            return;
        };
        let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) else {
            return;
        };
        let tool_name = &inputs.base.tool_name;
        let call_id = call_id_from_inputs(&inputs);
        let Some(call_id) = call_id else {
            return;
        };
        let had_placeholder = InFlightDelegationRegistry::get(session, &call_id)
            .is_some_and(|d| d.is_placeholder_committed());
        let outcome = RemoteAgentDelegationRail::after_tool_call(
            session,
            tool_name,
            Some(&call_id),
            inputs.base.tool_result.as_ref(),
            had_placeholder,
            bg_completion_enabled(ctx),
        );
        apply_outcome(ctx, session, tool_name, &call_id, outcome);
    }
}

#[async_trait::async_trait]
impl AgentRail for WorkerInterruptRail {
    fn priority(&self) -> i32 {
        21
    }

    async fn before_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
        let Some(inputs) = parse_tool_inputs(ctx) else {
            return;
        };
        let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) else {
            return;
        };
        let tool_name = &inputs.base.tool_name;
        let tool_args = tool_args_json(&inputs.base.tool_args);
        let call_id = call_id_from_inputs(&inputs);
        RemoteAgentDelegationRail::before_tool_call_da(session, tool_name, &tool_args, call_id);
    }

    async fn after_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
        let Some(inputs) = parse_tool_inputs(ctx) else {
            return;
        };
        let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) else {
            return;
        };
        let tool_name = &inputs.base.tool_name;
        let call_id = call_id_from_inputs(&inputs);
        let Some(call_id) = call_id else {
            return;
        };
        let had_placeholder = InFlightDelegationRegistry::get(session, &call_id)
            .is_some_and(|d| d.is_placeholder_committed());
        let outcome = RemoteAgentDelegationRail::after_tool_call_da(
            session,
            tool_name,
            Some(&call_id),
            inputs.base.tool_result.as_ref(),
            had_placeholder,
            bg_completion_enabled(ctx),
        );
        // DA / worker: when the tool finished before any barge placeholder (no
        // placeholder committed), stash the real ToolMessage so a later barge
        // uses the real result instead of a synthetic placeholder. Mirrors the
        // inline `AfterToolCallOutcome::Completed` branch (non-host path) the
        // refactor removed.
        if matches!(outcome, AfterToolCallOutcome::Completed) && !had_placeholder {
            if let Some(tm) = inputs.base.tool_msg.as_ref() {
                if let Ok(tool_message) = serde_json::from_value::<
                    crate::foundation::llm::message::ToolMessage,
                >(tm.clone())
                {
                    let base = crate::foundation::llm::message::BaseMessage {
                        role: "tool".to_string(),
                        content: tool_message.content.clone(),
                        name: tool_message.name.clone(),
                        tool_call_id: Some(tool_message.tool_call_id.clone()),
                        tool_calls: None,
                        reasoning_content: None,
                        metadata: tool_message.metadata.clone(),
                    };
                    super::in_flight_completed_tool_store::InFlightCompletedToolStore::put_tool(
                        session.session_id(),
                        base,
                    );
                }
            }
        }
        apply_outcome(ctx, session, tool_name, &call_id, outcome);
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
    pub fn after_tool_call(
        session: &AgentSessionApi,
        tool_name: &str,
        call_id: Option<&str>,
        tool_result: Option<&Value>,
        had_placeholder: bool,
        bg_completion_enabled: bool,
    ) -> AfterToolCallOutcome {
        if !is_remote_agent_tool(tool_name) || rrc::is_background_completion_round() {
            return AfterToolCallOutcome::Settled;
        }
        let Some(call_id) = call_id else {
            return AfterToolCallOutcome::Settled;
        };

        let delegation = InFlightDelegationRegistry::get(session, call_id);
        if !had_placeholder {
            complete_in_flight_delegation(session, call_id);
            let normalized = match tool_result {
                Some(Value::Object(obj)) => obj.clone(),
                _ => return AfterToolCallOutcome::Settled,
            };
            return settle_foreground(session, tool_name, call_id, &normalized);
        }

        // Placeholder was committed: settle after the barge.
        let Some(delegation) = delegation else {
            // Registry row lost (edge); nothing to settle.
            return AfterToolCallOutcome::Settled;
        };
        let normalized = match tool_result {
            Some(Value::Object(obj)) => obj.clone(),
            _ => {
                complete_in_flight_delegation(session, call_id);
                return AfterToolCallOutcome::HandoffWithoutBackgroundEvent;
            }
        };
        settle_after_placeholder(
            session,
            delegation,
            call_id,
            tool_name,
            &normalized,
            bg_completion_enabled,
        )
    }

    /// Mirrors Java `InFlightLocalToolInterruptRail.beforeToolCall` (DA /
    /// worker side): register a local (non-remote) tool call in the in-flight
    /// registry so a later barge can placeholder it. Args are NOT rewritten.
    pub fn before_tool_call_da(
        session: &AgentSessionApi,
        tool_name: &str,
        tool_args: &str,
        call_id: Option<&str>,
    ) -> Option<String> {
        if is_remote_agent_tool(tool_name) || rrc::is_background_completion_round() {
            return None;
        }
        register_in_flight_delegation(session, tool_name, &parse_args(tool_args), call_id, false);
        None
    }

    /// Mirrors Java `InFlightLocalToolInterruptRail.afterToolCall` (DA /
    /// worker side).
    ///
    /// - No placeholder: the tool finished before any barge — the caller
    ///   stashes the real `ToolMessage` (`InFlightCompletedToolStore::put_tool`)
    ///   and the row is completed (`Completed`).
    /// - Placeholder committed: dispatch background completion (U*d) with the
    ///   real mid-flight result (`DispatchBackgroundCompletion`), or handoff
    ///   when the publisher is off (`HandoffWithoutBackgroundEvent`).
    pub fn after_tool_call_da(
        session: &AgentSessionApi,
        tool_name: &str,
        call_id: Option<&str>,
        tool_result: Option<&Value>,
        had_placeholder: bool,
        bg_completion_enabled: bool,
    ) -> AfterToolCallOutcome {
        if is_remote_agent_tool(tool_name) || rrc::is_background_completion_round() {
            return AfterToolCallOutcome::Settled;
        }
        let Some(call_id) = call_id else {
            return AfterToolCallOutcome::Settled;
        };
        if !had_placeholder {
            complete_in_flight_delegation(session, call_id);
            return AfterToolCallOutcome::Completed;
        }
        let Some(delegation) = InFlightDelegationRegistry::get(session, call_id) else {
            return AfterToolCallOutcome::Settled;
        };
        let normalized = match tool_result {
            Some(Value::Object(obj)) => {
                let mut m = obj.clone();
                if !m.contains_key("output") {
                    m.insert("output".to_string(), Value::String(String::new()));
                }
                m
            }
            Some(other) => {
                let mut m = Map::new();
                m.insert("output".to_string(), Value::String(other.to_string()));
                m
            }
            None => {
                let mut m = Map::new();
                m.insert("output".to_string(), Value::String(String::new()));
                m
            }
        };
        let result_type = string_or_none(normalized.get("result_type"));
        if bg_completion_enabled {
            AfterToolCallOutcome::DispatchBackgroundCompletion {
                delegation,
                tool_result: Value::Object(normalized),
                result_type,
            }
        } else {
            complete_in_flight_delegation(session, call_id);
            AfterToolCallOutcome::HandoffWithoutBackgroundEvent
        }
    }

    /// Mirrors Java `probePlaceholder` + the registry flag check: true when the
    /// delegation row is placeholder-committed. Callers with a synthetic
    /// in-flight ToolMessage should pass `message_proves_placeholder` to
    /// promote the row (mirrors `InFlightDelegationRailSupport` probe).
    pub fn probe_placeholder(
        session: &AgentSessionApi,
        call_id: Option<&str>,
        delegation: Option<&InFlightDelegation>,
        message_proves_placeholder: bool,
    ) -> bool {
        if delegation.is_some_and(|d| d.is_placeholder_committed()) {
            return true;
        }
        if !message_proves_placeholder {
            return false;
        }
        if let Some(cid) = call_id {
            InFlightDelegationRegistry::mark_placeholder_committed(session, cid);
            return true;
        }
        false
    }
}

// -------------------------------------------------------------------------
// AgentRail wrapper helpers (HostDelegationRail / WorkerInterruptRail)
// -------------------------------------------------------------------------

fn parse_tool_inputs(ctx: &AgentCallbackContext<'_>) -> Option<ToolCallInputsWithMeta> {
    serde_json::from_value::<ToolCallInputsWithMeta>(ctx.inputs.clone()).ok()
}

/// Mirror Java `DelegationToolArgsUtil.parseArgs(Object)` input shaping:
/// `tool_args` may be a JSON object string (`Value::String`) or an already-
/// parsed object. `Value::to_string()` on a String value double-encodes and
/// makes `parse_args` return `{}`, wiping `query`/`subtask` when the rail
/// rewrites sticky `conversation_id`.
fn tool_args_json(tool_args: &Value) -> String {
    match tool_args {
        Value::String(s) => s.clone(),
        Value::Object(_) | Value::Array(_) => {
            serde_json::to_string(tool_args).unwrap_or_else(|_| "{}".to_string())
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn call_id_from_inputs(inputs: &ToolCallInputsWithMeta) -> Option<&str> {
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

fn write_tool_args(ctx: &AgentCallbackContext<'_>, rewritten: String) {
    if let Ok(mut inputs) = serde_json::from_value::<ToolCallInputsWithMeta>(ctx.inputs.clone()) {
        inputs.base.tool_args = Value::String(rewritten.clone());
        // Keep nested tool_call.arguments in sync — some dispatch paths still
        // read it; sticky conversation_id must not live only on tool_args.
        if let Some(Value::Object(call)) = inputs.base.tool_call.as_mut() {
            call.insert("arguments".to_string(), Value::String(rewritten));
        }
        crate::single_agent::rail_writeback::stash_inputs(
            serde_json::to_value(&inputs).unwrap_or(Value::Null),
        );
    }
}

fn bg_completion_enabled(ctx: &AgentCallbackContext<'_>) -> bool {
    ctx.agent
        .and_then(|a| a.as_duplex_host_agent())
        .and_then(|h| h.get_duplex_controller())
        .map(|c| c.config().enable_background_completion_event)
        .unwrap_or(false)
}

/// Execute the side effects an [`AfterToolCallOutcome`] requests. Mirrors the
/// inline after block in `DuplexAbilityManager::run_single_tool_call` that this
/// refactor removes — moved here so the rail owns the full delegation close.
fn apply_outcome(
    ctx: &AgentCallbackContext<'_>,
    session: &AgentSessionApi,
    tool_name: &str,
    call_id: &str,
    outcome: AfterToolCallOutcome,
) {
    if matches!(outcome, AfterToolCallOutcome::Settled) {
        return;
    }
    log::debug!(
        "[RAIL-RUST] after_tool_call callId={} tool={} outcome={:?}",
        call_id,
        tool_name,
        outcome
    );
    let session_id = session.session_id();
    match &outcome {
        AfterToolCallOutcome::Settled => {}
        AfterToolCallOutcome::Completed => {
            mirror_rail("delegation_completed", session_id, call_id, tool_name, "");
        }
        AfterToolCallOutcome::PendingSaved { a2a_task_id } => {
            mirror_rail("delegation_completed", session_id, call_id, tool_name, "");
            mirror_rail(
                "pending_saved",
                session_id,
                "",
                tool_name,
                a2a_task_id.as_deref().unwrap_or(""),
            );
        }
        AfterToolCallOutcome::PendingCleared => {
            mirror_rail("delegation_completed", session_id, call_id, tool_name, "");
            mirror_rail("pending_cleared", session_id, "", tool_name, "");
        }
        AfterToolCallOutcome::DispatchBackgroundCompletion {
            delegation,
            tool_result,
            result_type,
        } => {
            let a2a_task_id =
                resolve_a2a_for_dispatch(session, delegation.host_task_id().as_deref());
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
            if !published {
                ctx_extra_bool(ctx, InFlightDelegationKeys::SUPPRESS_TOOL_RESULT);
            }
            mirror_rail("delegation_completed", session_id, call_id, tool_name, "");
        }
        AfterToolCallOutcome::HandoffWithoutBackgroundEvent => {
            ctx_extra_bool(ctx, InFlightDelegationKeys::SUPPRESS_TOOL_RESULT);
            mirror_rail("delegation_completed", session_id, call_id, tool_name, "");
        }
        AfterToolCallOutcome::McpCancelledProgress {
            tool_name: mcp_tool_name,
            call_id: mcp_call_id,
            tool_result: mcp_tool_result,
        } => {
            if let Some(host) = ctx.agent.and_then(|a| a.as_duplex_host_agent()) {
                if let Some(sink) = host.get_mcp_async_task_result_sink() {
                    super::background_delegation_result_publisher::BackgroundDelegationResultPublisher::publish_mcp_cancelled_from_tool_result(
                        Some(sink.as_ref()),
                        session,
                        mcp_tool_result,
                        Some(mcp_tool_name),
                        Some(mcp_call_id),
                    );
                }
            }
            if let Some(Value::Object(meta)) = mcp_tool_result.get("_meta") {
                if let Some(mcp_task_id) = meta
                    .get("mcp_task_id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    super::remote_delegation_mcp_task_lifecycle_registry::mark_terminal(
                        mcp_task_id,
                        crate::duplexagent::schema::remote_delegation_progress::RemoteDelegationProgressPayload::STAGE_CANCELLED,
                    );
                    let pending = PendingRemoteDelegationStore::get(session);
                    if pending
                        .as_ref()
                        .is_some_and(|p| p.mcp_task_id() == Some(mcp_task_id))
                    {
                        PendingRemoteDelegationStore::clear(session);
                    }
                }
            }
            mirror_rail("delegation_completed", session_id, call_id, tool_name, "");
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
        super::super::schema::background_completion::BackgroundDelegationCompletionPayload {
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
    crate::single_agent::rail_writeback::stash_extra(extra);
}

fn mirror_rail(op: &str, session: &str, call_id: &str, tool_name: &str, value: &str) {
    super::barge_jvm_mirror::mirror_rail(op, session, call_id, tool_name, value);
}

fn resolve_a2a_for_dispatch(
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

fn register_in_flight_delegation(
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
pub type RemoteA2aCancelHandler =
    Arc<dyn Fn(&str, &str) + Send + Sync + 'static>; // (remote_agent_id, a2a_task_id)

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
        None => log::info!(
            "[REMOTE-A2A] would cancel remote task agentId={} taskId={} (cancel sink not ported)",
            remote_agent_id,
            task_id
        ),
    }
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

    // MCP-cancelled tool result: commit the cancel progress, skip background LLM.
    if is_mcp_cancelled_tool_result(normalized) {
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

    if bg_completion_enabled {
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
    call_id: &str,
    normalized: &Map<String, Value>,
) -> AfterToolCallOutcome {
    complete_in_flight_delegation(session, call_id);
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
        "[REMOTE-A2A] saved pending remote delegation agentId={} taskId={:?} mcpTaskId={:?}",
        tool_name,
        delegation.a2a_task_id(),
        delegation.mcp_task_id()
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

/// Mirrors Java `BackgroundDelegationResultPublisher.isMcpCancelledToolResult`.
fn is_mcp_cancelled_tool_result(normalized: &Map<String, Value>) -> bool {
    string_or_none(normalized.get("result_type"))
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("mcp_cancelled"))
}

fn complete_in_flight_delegation(session: &AgentSessionApi, call_id: &str) {
    InFlightDelegationRegistry::complete(session, call_id);
}

// -------------------------------------------------------------------------
// Shared utilities
// -------------------------------------------------------------------------

fn string_or_none(value: Option<&Value>) -> Option<String> {
    let text = match value {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => return None,
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::schema::keys::PendingRemoteDelegationKeys;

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
            Some(&serde_json::json!({"result_type": "mcp_cancelled", "mcp_task_id": "m1"})),
            had,
            false,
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
        );
        assert_eq!(out, AfterToolCallOutcome::HandoffWithoutBackgroundEvent);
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
        use crate::foundation::llm::tool_call::ToolCall;
        // Build a ctx whose inputs is a remote `*-agent` ToolCallInputs.
        let s = session("sa-host");
        let tool_call = crate::foundation::llm::tool_call::ToolCall {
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

        HostDelegationRail.before_tool_call(&ctx).await;
        crate::single_agent::rail_writeback::apply_pending_inputs(&mut ctx);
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
        use crate::foundation::llm::tool_call::ToolCall;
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

        WorkerInterruptRail.before_tool_call(&ctx).await;
        let reg = InFlightDelegationRegistry::get(&s, "wc1").expect("worker registered");
        assert_eq!(reg.tool_name(), "poi_search");
    }

    #[test]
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
}
