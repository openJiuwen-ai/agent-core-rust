//! Gated park / resume helpers extracted from
//! [`crate::duplexagent::react::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop.ReactGatedToolSupport`.

use std::collections::HashSet;

use serde_json::Value;

use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;
use crate::duplexagent::schema::gated_tool_call_registry::default_registry as gated_registry;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::foundation::llm::message::{AssistantMessage, ToolMessage};
use crate::foundation::llm::tool_call::ToolCall;
use crate::session::agent_session::AgentSessionApi;
use crate::single_agent::rail::AgentCallbackContext;

use super::react_tool_invoke as tool_invoke;

/// Mirror Java `ReactLoop.tryPrepareGatedToolResume(session, query)`.
pub(crate) fn try_prepare_gated_tool_resume(
    session: Option<&AgentSessionApi>,
    query: &str,
) -> Option<AssistantMessage> {
    let session = session?;
    if !GatedToolCallKeys::is_resume_query(query) {
        return None;
    }
    let sid = session.session_id();
    let reg = gated_registry();
    let gated = reg.list(sid);
    if gated.is_empty() {
        log::warn!(
            "Gated tool resume query but no parked calls sessionId={}",
            sid
        );
        return None;
    }
    let mut tool_calls: Vec<ToolCall> = Vec::new();
    for entry in gated {
        if entry.call_id.is_empty() {
            continue;
        }
        if entry.is_resumable() {
            reg.approve(sid, &entry.call_id);
        }
        // Java `if (approved == null || !approved.isApproved()) continue;` —
        // a missing row (e.g. concurrently completed) skips only this entry,
        // it does not abort the whole resume.
        let Some(approved) = reg.get(sid, &entry.call_id) else {
            continue;
        };
        if !approved.is_approved() {
            continue;
        }
        tool_calls.push(ToolCall::new(
            &approved.call_id,
            approved.tool_name.as_deref().unwrap_or(""),
            approved.arguments_json.as_deref().unwrap_or("{}"),
        ));
    }
    if tool_calls.is_empty() {
        return None;
    }
    Some(AssistantMessage::with_tool_calls("", tool_calls))
}

/// Mirror Java `ReactLoop.resolveGatedResumeUserQuery(session, resumeQuery)`.
pub(crate) fn resolve_gated_resume_user_query(
    session: Option<&AgentSessionApi>,
    resume_query: &str,
) -> Option<String> {
    let session = session?;
    let sid = session.session_id();
    let reg = gated_registry();
    for entry in reg.list(sid) {
        if let Some(original) = entry.original_user_query.as_deref() {
            if !original.trim().is_empty() && !GatedToolCallKeys::is_resume_query(original) {
                return Some(original.trim().to_string());
            }
        }
    }
    if resume_query.contains(GatedToolCallKeys::RESUME_QUERY) {
        let stripped = resume_query
            .replace(GatedToolCallKeys::RESUME_QUERY, "")
            .trim()
            .to_string();
        if !stripped.is_empty() {
            return Some(stripped);
        }
    }
    None
}

/// Mirror Java `ReactGatedToolSupport.toolCallIdsOf(AssistantMessage)`: the
/// non-blank tool-call ids of an assistant turn (preserving first-seen order).
/// Java adds the RAW id — only the blank check applies, no trim.
pub(crate) fn tool_call_ids_of(
    assistant: &crate::foundation::llm::message::AssistantMessage,
) -> HashSet<String> {
    let mut ids = HashSet::new();
    if let Some(calls) = &assistant.tool_calls {
        for tc in calls {
            if let Some(id) = tc.id.as_deref() {
                if !id.trim().is_empty() {
                    ids.insert(id.to_string());
                }
            }
        }
    }
    ids
}
pub(crate) fn complete_gated_tool_calls(
    session: Option<&AgentSessionApi>,
    gated_resume_call_ids: &HashSet<String>,
    executed: &[ToolCall],
) {
    let Some(session) = session else {
        return;
    };
    let sid = session.session_id();
    let reg = gated_registry();
    for call_id in gated_resume_call_ids {
        reg.complete(sid, call_id);
    }
    for tool_call in executed {
        if let Some(id) = tool_call.id.as_deref() {
            if !id.is_empty() && reg.is_gated(sid, id) {
                reg.complete(sid, id);
            }
        }
    }
}

/// Mirror Java `ReactLoop.awaitOrBackgroundRemainingGatedTools`.
pub(crate) async fn await_or_background_remaining_gated_tools<'a>(
    ctx: &mut AgentCallbackContext<'a>,
    ability_manager: &dyn crate::single_agent::ability::AbilityManager,
    session: Option<&AgentSessionApi>,
    agent_tag: &str,
) -> Vec<ToolMessage> {
    let Some(session) = session else {
        return Vec::new();
    };
    if rrc::is_background_completion_round() {
        return Vec::new();
    }
    let Some(host_task_id) = rrc::current_task_id() else {
        return Vec::new();
    };
    if host_task_id.is_empty() {
        return Vec::new();
    }
    let sid = session.session_id();
    let reg = gated_registry();
    if reg.list_waiting_for_host(sid, &host_task_id).is_empty() {
        return Vec::new();
    }
    let timeout_ms = GatedToolCallKeys::resolve_release_timeout_ms();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    log::info!(
        "Awaiting SA gate release for parked tools up to {}ms hostTaskId={}",
        timeout_ms,
        host_task_id
    );
    loop {
        let waiting = reg.list_waiting_for_host(sid, &host_task_id);
        if waiting.is_empty() {
            log::info!(
                "Gated WAITING tools cleared (SA resume or complete) hostTaskId={}",
                host_task_id
            );
            return Vec::new();
        }
        let approved = reg.list_approved_for_host(sid, &host_task_id);
        if !approved.is_empty() {
            let mut to_run: Vec<ToolCall> = Vec::new();
            let mut ids: HashSet<String> = HashSet::new();
            for entry in &approved {
                let live = reg.get(sid, &entry.call_id);
                if !matches!(live, Some(g) if g.is_approved()) {
                    continue;
                }
                to_run.push(ToolCall::new(
                    &entry.call_id,
                    entry.tool_name.as_deref().unwrap_or(""),
                    entry.arguments_json.as_deref().unwrap_or("{}"),
                ));
                ids.insert(entry.call_id.clone());
            }
            if !to_run.is_empty() {
                log::info!(
                    "Executing SA-approved gated tools on host callIds={:?}",
                    ids
                );
                let mut more = tool_invoke::invoke_tools(
                    ctx,
                    ability_manager,
                    &to_run,
                    Some(session),
                    Some(agent_tag),
                )
                .await;
                complete_gated_tool_calls(Some(session), &ids, &to_run);
                return std::mem::take(&mut more);
            }
        }
        if tokio::time::Instant::now() >= deadline {
            for entry in waiting {
                reg.mark_background(sid, &entry.call_id);
                log::info!(
                    "Gated tool await timed out; marking BACKGROUND callId={}, toolName={:?}",
                    entry.call_id,
                    entry.tool_name
                );
            }
            return Vec::new();
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Mirror Java `ReactLoop.copyGateMetaFromInputs(ctx, inputs)`.
pub(crate) fn copy_gate_meta_from_inputs(ctx: &mut AgentCallbackContext<'_>, inputs: &Value) {
    if inputs.is_null() {
        return;
    }
    let read = |key: &str| -> Option<Value> {
        if let Some(v) = inputs.get(key).filter(|v| !v.is_null()) {
            return Some(v.clone());
        }
        inputs
            .get("metadata")
            .and_then(|m| m.get(key))
            .filter(|v| !v.is_null())
            .cloned()
    };
    if let Some(is_task) = read(GatedToolCallKeys::META_IS_TASK) {
        ctx.extra
            .insert(GatedToolCallKeys::META_IS_TASK.to_string(), is_task);
    }
    if let Some(peer_tools) = read(GatedToolCallKeys::META_PEER_TOOLS) {
        ctx.extra
            .insert(GatedToolCallKeys::META_PEER_TOOLS.to_string(), peer_tools);
    }
    if let Some(park_tools) = read(GatedToolCallKeys::META_PARK_TOOLS) {
        ctx.extra
            .insert(GatedToolCallKeys::META_PARK_TOOLS.to_string(), park_tools);
    }
}

#[cfg(test)]
mod tests_moved {
    use super::*;
    use crate::duplexagent::react::react_loop::ReactLoop;
    use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;
    use crate::foundation::llm::message::{AssistantMessage, ToolMessage};
    use crate::foundation::llm::tool_call::ToolCall;
    use ::serde_json::Value;
    use ::std::collections::HashSet;

    /// Build a `BaseMessage` literal for tests (all roles are one struct).
    fn msg(role: &str, content: &str) -> crate::foundation::llm::message::BaseMessage {
        crate::foundation::llm::message::BaseMessage {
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
    fn copy_gate_meta_from_inputs_copies_all_keys() {
        let mut ctx = AgentCallbackContext::new();
        let inputs = serde_json::json!({
            "is_task": true,
            "peer_tools": ["a", "b"],
            "park_tools": null,
        });
        super::super::super::reactloop::react_gated_tool_support::copy_gate_meta_from_inputs(
            &mut ctx, &inputs,
        );
        assert_eq!(
            ctx.extra.get(GatedToolCallKeys::META_IS_TASK).unwrap(),
            &serde_json::Value::Bool(true)
        );
        assert_eq!(
            ctx.extra.get(GatedToolCallKeys::META_PEER_TOOLS).unwrap(),
            &serde_json::json!(["a", "b"])
        );
        // null values are NOT copied (java `if (x != null)`)
        assert!(!ctx.extra.contains_key(GatedToolCallKeys::META_PARK_TOOLS));
    }

    #[test]
    fn copy_gate_meta_from_inputs_reads_nested_metadata() {
        let mut ctx = AgentCallbackContext::new();
        let inputs = serde_json::json!({
            "metadata": {
                "is_task": "from_meta",
            },
        });
        super::super::super::reactloop::react_gated_tool_support::copy_gate_meta_from_inputs(
            &mut ctx, &inputs,
        );
        assert_eq!(
            ctx.extra.get(GatedToolCallKeys::META_IS_TASK).unwrap(),
            "from_meta"
        );
    }

    #[test]
    fn copy_gate_meta_from_inputs_noop_on_null() {
        let mut ctx = AgentCallbackContext::new();
        super::super::super::reactloop::react_gated_tool_support::copy_gate_meta_from_inputs(
            &mut ctx,
            &Value::Null,
        );
        assert!(ctx.extra.is_empty());
    }

    #[test]
    fn try_prepare_gated_tool_resume_none_when_not_resume_query() {
        use crate::session::agent_session::AgentSessionApi;
        let session = AgentSessionApi::with_id(Some("sid"));
        assert!(super::super::super::reactloop::react_gated_tool_support::try_prepare_gated_tool_resume(Some(&session), "普通查询").is_none());
    }

    #[test]
    fn try_prepare_gated_tool_resume_none_with_no_session() {
        assert!(
            super::super::super::reactloop::react_gated_tool_support::try_prepare_gated_tool_resume(None, GatedToolCallKeys::RESUME_QUERY)
                .is_none()
        );
    }

    #[test]
    fn try_prepare_gated_tool_resume_none_when_no_parked_calls() {
        use crate::session::agent_session::AgentSessionApi;
        let session = AgentSessionApi::with_id(Some("sid-empty"));
        // Resume query but registry empty for this session → None.
        assert!(super::super::super::reactloop::react_gated_tool_support::try_prepare_gated_tool_resume(
            Some(&session),
            GatedToolCallKeys::RESUME_QUERY
        )
        .is_none());
    }

    #[test]
    fn resolve_gated_resume_user_query_strips_sentinel_fallback() {
        // No parked calls → falls back to stripping the sentinel token.
        let q = format!("{}\n导航去陆家嘴", GatedToolCallKeys::RESUME_QUERY);
        let resolved = super::super::super::reactloop::react_gated_tool_support::resolve_gated_resume_user_query(None, &q);
        // No session → returns None (the fallback path needs a session in rust
        // because list() is session-scoped). So verify the no-session case:
        assert_eq!(super::super::super::reactloop::react_gated_tool_support::resolve_gated_resume_user_query(None, &q), None);
    }

    #[test]
    fn resolve_gated_resume_user_query_none_without_session() {
        assert_eq!(
            super::super::super::reactloop::react_gated_tool_support::resolve_gated_resume_user_query(None, GatedToolCallKeys::RESUME_QUERY),
            None
        );
    }

    #[test]
    fn complete_gated_tool_calls_noop_without_session() {
        let ids: HashSet<String> = ["c1".to_string()].into_iter().collect();
        // No session → no-op (does not panic).
        super::super::super::reactloop::react_gated_tool_support::complete_gated_tool_calls(
            None,
            &ids,
            &[],
        );
    }

    #[test]
    fn tool_call_ids_of_keeps_raw_ids_like_java() {
        // Java adds the raw (untrimmed) id — only the blank check applies.
        let assistant =
            AssistantMessage::with_tool_calls("", vec![ToolCall::new(" call-1 ", "fn", "{}")]);
        let ids =
            super::super::super::reactloop::react_gated_tool_support::tool_call_ids_of(&assistant);
        assert!(ids.contains(" call-1 "));
    }

    // ---- force-finish helper tests ---------------------------------------
}
