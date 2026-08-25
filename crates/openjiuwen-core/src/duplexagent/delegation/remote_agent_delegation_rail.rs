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

use serde_json::{Map, Value};

use crate::session::agent_session::AgentSessionApi;

use super::background_delegation_event_publisher::BackgroundDelegationEventPublisher;
use super::delegation_tool_args_util::{is_remote_agent_tool, parse_args, to_json};
use super::in_flight_delegation::InFlightDelegation;
use super::in_flight_delegation_registry::InFlightDelegationRegistry;
use super::in_flight_delegation_tool_call_filter::InFlightDelegationToolCallFilter;
use super::pending_remote_delegation::PendingRemoteDelegation;
use super::pending_remote_delegation_store::PendingRemoteDelegationStore;
use crate::duplexagent::schema::keys::PendingRemoteDelegationKeys;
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

        let continuing = call_id
            .and_then(|cid| InFlightDelegationRegistry::get(session, cid));
        let continuing_after_placeholder =
            continuing.as_ref().is_some_and(|d| d.is_placeholder_committed());
        // Release other same-agent live rows, but keep this call's placeholder
        // entry so afterToolCall can still open U* after the barge handoff.
        abandon_other_live_for_agent(
            session,
            tool_name,
            if continuing_after_placeholder { call_id } else { None },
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
                    args.insert("conversation_id".to_string(), Value::String(sticky.to_string()));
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
                m.insert(
                    "output".to_string(),
                    Value::String(other.to_string()),
                );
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
fn abandon_other_live_for_agent(session: &AgentSessionApi, tool_name: &str, keep_call_id: Option<&str>) {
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

/// Cross-agent pending cancellation. The Rust side has `a2a::cancel_task`,
/// but agent-instance lookup (gold `Runner.resourceMgr().getAgent`) is not
/// ported yet; log-only until a cancellation sink exists.
fn cancel_remote_task_quietly(pending: &PendingRemoteDelegation) {
    let Some(task_id) = pending.a2a_task_id() else {
        return;
    };
    if task_id.trim().is_empty() {
        return;
    }
    log::info!(
        "[REMOTE-A2A] would cancel remote task agentId={} taskId={} (cancel sink not ported)",
        pending.remote_agent_id(),
        task_id
    );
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
fn save_pending(session: &AgentSessionApi, tool_name: &str, result: &Map<String, Value>) -> Option<String> {
    let task_id = string_or_none(result.get("task_id"));
    let mcp_task_id = extract_mcp_task_id(result);
    let prompt = string_or_none(result.get("output"));
    let child_conversation_id = string_or_none(result.get("sessionId"));
    let Ok(delegation) = PendingRemoteDelegation::builder()
        .remote_agent_id(tool_name)
        .a2a_task_id(task_id)
        .child_conversation_id(child_conversation_id)
        .pending_prompt(prompt)
        .remote_base_url(string_or_none(result.get(PendingRemoteDelegationKeys::REMOTE_BASE_URL)))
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
        let out = RemoteAgentDelegationRail::before_tool_call(&s, "poi_search", r#"{"query":"x"}"#, Some("c1"));
        assert!(out.is_none());
    }

    #[test]
    fn remote_tool_injects_conversation_id_and_registers() {
        let s = session("t-reg");
        let out = RemoteAgentDelegationRail::before_tool_call(&s, "navi-agent", r#"{"query":"导航去陆家嘴"}"#, Some("c1"))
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
            &format!(r#"{{"query":"x","{}":"RESUME"}}"#, PendingRemoteDelegationKeys::RESUME_ARG),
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
        assert!(PendingRemoteDelegationStore::get(&s).is_none(), "pending cleared on terminal");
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
        let had = InFlightDelegationRegistry::get(&s, "c1")
            .is_some_and(|d| d.is_placeholder_committed());
        let out = RemoteAgentDelegationRail::after_tool_call(
            &s,
            "navi-agent",
            Some("c1"),
            Some(&serde_json::json!({"result_type": "mcp_cancelled", "mcp_task_id": "m1"})),
            had,
            false,
        );
        match out {
            AfterToolCallOutcome::McpCancelledProgress { tool_name, call_id, .. } => {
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
        let had = InFlightDelegationRegistry::get(&s, "c1")
            .is_some_and(|d| d.is_placeholder_committed());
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
        let had = InFlightDelegationRegistry::get(&s, "c1")
            .is_some_and(|d| d.is_placeholder_committed());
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
        assert!(!result_type_keys::is_terminal(Some("background_delegation_handoff")));
        assert!(result_type_keys::is_input_required(Some("input_required")));
        assert!(!result_type_keys::is_input_required(Some("answer")));
    }
}
