//! Tool list / invoke helpers extracted from
//! [`crate::duplexagent::react::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop.ReactToolInvoke`.

use crate::foundation::llm::message::{BaseMessage, ToolMessage};
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::tool::tool_info::ToolInfo;
use crate::single_agent::rail::AgentCallbackContext;

use super::react_loop_stream_support as stream;
use super::react_loop_utils as utils;

/// Mirror Java `ReactLoop.invokeTools(...)`. Dispatch the planned tool calls
/// through `AbilityManager`; fires `tool_call_start` / `tool_call_end` /
/// `tool_result_end(success)` on the bound stream emitters.
///
/// **Rust deviation**: `AbilityManager::execute(&[ToolCall], Option<&Session>)`
/// takes no `ctx` / `agentTag`; rust dispatches tool instances by name only.
pub(crate) async fn invoke_tools(
    ctx: &mut AgentCallbackContext<'_>,
    ability_manager: &dyn crate::single_agent::ability::AbilityManager,
    tool_calls: &[ToolCall],
    session: Option<&crate::session::agent_session::AgentSessionApi>,
    agent_tag: Option<&str>,
) -> Vec<ToolMessage> {
    let mut owned_calls: Vec<ToolCall> = tool_calls.to_vec();
    utils::ensure_tool_call_ids(&mut owned_calls);
    let tool_calls = owned_calls.as_slice();
    let session_id = session
        .map(|s| s.session_id().to_string())
        .unwrap_or_default();

    let event_emitter = stream::resolve_stream_event_emitter(ctx);
    let async_emitter = stream::resolve_background_async_event_emitter(ctx);
    if event_emitter.is_some() || async_emitter.is_some() {
        for tool_call in tool_calls {
            let id = tool_call.id.as_deref().unwrap_or("");
            let name = &tool_call.name;
            if let Some(emitter) = &event_emitter {
                emitter.tool_call_start(id, name);
            }
            if let Some(emitter) = &async_emitter {
                emitter.tool_call_start(id, name);
            }
        }
    }
    for tool_call in tool_calls {
        log::info!(
            "[TOOL-CALL] start tool={}, callId={}, args={}",
            tool_call.name,
            // Java slf4j prints a null id as "null".
            tool_call.id.as_deref().unwrap_or("null"),
            tool_call.arguments
        );
    }
    for tool_call in tool_calls {
        crate::duplexagent::remote_a2a_stream_bridge::bind(
            event_emitter.clone(),
            &session_id,
            tool_call.id.as_deref().unwrap_or(""),
            &tool_call.name,
        );
    }
    let entries = ability_manager
        .execute(ctx, tool_calls, None, agent_tag)
        .await;
    // Mirror Java `DuplexAbilityManager.mergeExtra(toolCtx, parentCtx)`: the
    // execute path stashed the tool ctx's extra onto rail_writeback; merge it
    // onto the live loop ctx (ctx is `&mut` here).
    crate::single_agent::rail_writeback::apply_pending_extra(ctx);
    if let Some(ff) = crate::single_agent::rail_writeback::take_parent_force_finish() {
        ctx.request_force_finish(ff);
    }
    for tool_call in tool_calls {
        crate::duplexagent::remote_a2a_stream_bridge::clear(tool_call.id.as_deref().unwrap_or(""));
    }
    let mut tool_messages: Vec<ToolMessage> = Vec::new();
    for (i, entry) in entries.into_iter().enumerate() {
        let crate::single_agent::ability::ToolExecutionEntry {
            result,
            tool_message,
        } = entry;
        // Java `preview(entry.toolMessage() != null ?
        // String.valueOf(toolMessage.getContent()) : String.valueOf(entry.result()))`
        // — the tool-message CONTENT when present, else the raw result
        // stringified (null → "null"). Computed before the move below.
        let preview_text = match &tool_message {
            Some(tm) => value_text(&tm.content),
            None => value_text(&result),
        };
        if let Some(tm) = tool_message {
            tool_messages.push(tm);
        }
        if i < tool_calls.len() {
            let tool_call = &tool_calls[i];
            log::info!(
                "[TOOL-CALL] done tool={}, callId={}, result={}",
                tool_call.name,
                tool_call.id.as_deref().unwrap_or("null"),
                utils::preview(&preview_text)
            );
            let id = tool_call.id.as_deref().unwrap_or("");
            let name = &tool_call.name;
            if let Some(emitter) = &event_emitter {
                emitter.tool_call_end(id, name);
                emitter.tool_result_end(id, name, "success");
            }
            if let Some(emitter) = &async_emitter {
                emitter.tool_call_end(id, name);
                emitter.tool_result_end(id, name, "success");
            }
        }
    }
    tool_messages
}

/// Mirror Java `ReactLoop.logTools(iteration, tools)`.
pub(crate) fn log_tools(iteration: i32, tools: &[ToolInfo]) {
    if tools.is_empty() {
        log::warn!("ReactLoop iteration {}: no tools available", iteration + 1);
        return;
    }
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    log::info!(
        "ReactLoop iteration {}: tools=[{}]",
        iteration + 1,
        names.join(", ")
    );
}

/// Mirror Java `ReactLoop.filterValidToolCalls(List<ToolCall>)`. Keeps tool
/// calls whose `name` is non-blank.
pub(crate) fn filter_valid_tool_calls(tool_calls: &[ToolCall]) -> Vec<ToolCall> {
    utils::filter_valid_tool_calls(tool_calls)
}

/// Mirror Java `ReactLoop.refineToolCallsBeforeExecution(...)`. Default refine
/// hook: planned toolCalls always execute (including same tool+query while
/// another call is open); duplicate filtering must not drop handoff of
/// barge-interrupted remote delegations.
pub(crate) fn refine_tool_calls_before_execution(
    tool_calls: Vec<ToolCall>,
    _ctx: &AgentCallbackContext<'_>,
    _user_query: &str,
) -> Vec<ToolCall> {
    tool_calls
}

/// Stringify a tool message content / entry result the way Java
/// `String.valueOf(Object)` does: null → "null", strings pass through.
fn value_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

/// Convert a `ToolMessage` to a `BaseMessage` (role = "tool") for context
/// staging. Rust has no `From<ToolMessage> for BaseMessage`; the staging
/// path (UA-atomicity) only needs role + content + tool_call_id.
pub(crate) fn tool_message_to_base(tm: &ToolMessage) -> BaseMessage {
    BaseMessage {
        role: "tool".to_string(),
        content: tm.content.clone(),
        name: tm.name.clone(),
        tool_call_id: Some(tm.tool_call_id.clone()),
        tool_calls: None,
        reasoning_content: None,
        metadata: tm.metadata.clone(),
    }
}

#[cfg(test)]
mod tests_moved {
    use super::*;
    use crate::duplexagent::react::react_loop::ReactLoop;
    use crate::foundation::llm::message::BaseMessage;
    use crate::foundation::llm::tool_call::ToolCall;
    use crate::foundation::tool::tool_info::ToolInfo;
    use ::serde_json::Value;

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
    fn log_tools_smoke() {
        // No assertions — just exercises the log path (does not panic).
        super::super::super::reactloop::react_tool_invoke::log_tools(0, &[]);
        super::super::super::reactloop::react_tool_invoke::log_tools(
            0,
            &[ToolInfo::new(
                "search",
                "search the web",
                serde_json::json!({}),
            )],
        );
    }
}
