//! Tool list / invoke helpers extracted from
//! [`crate::duplexagent::react::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop.ReactToolInvoke`.

use crate::models::message::{BaseMessage, ToolMessage};
use crate::models::tool_call::ToolCall;
use crate::session::session::Session;
use crate::session::SessionApi;
use crate::tools::tool_info::ToolInfo;
use crate::session::stream::OutputSchema;
use crate::agent_base::rail::AgentCallbackContext;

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
    ability_manager: &dyn crate::agent_base::ability::AbilityManager,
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
    // P5: `AbilityManager` takes the single-agent `Session`; build one from
    // the task-scoped session (id + `team.turnId`) so P2P dispatch can carry
    // the turn id on the envelope metadata.
    let dispatch_session = session.map(|agent_session| {
        let dispatch = Session::with_agent(
            Some(agent_session.session_id()),
            agent_tag.unwrap_or_default(),
        );
        if let Some(turn_id) = agent_session.get_state(
            crate::duplexagent::duplex_react_agent::TEAM_TURN_ID_STATE_KEY,
        ) {
            let mut state = std::collections::HashMap::new();
            state.insert(
                crate::duplexagent::duplex_react_agent::TEAM_TURN_ID_STATE_KEY.to_string(),
                turn_id,
            );
            let _ = dispatch.update_state(&state);
        }
        dispatch
    });
    let entries = ability_manager
        .execute(ctx, tool_calls, dispatch_session.as_ref(), agent_tag)
        .await;
    // Mirror Java `DuplexAbilityManager.mergeExtra(toolCtx, parentCtx)`: the
    // execute path stashed the tool ctx's extra onto rail_writeback; merge it
    // onto the live loop ctx (ctx is `&mut` here).
    crate::agent_base::rail_writeback::apply_pending_extra(ctx);
    if let Some(ff) = crate::agent_base::rail_writeback::take_parent_force_finish() {
        ctx.request_force_finish(ff);
    }
    for tool_call in tool_calls {
        crate::duplexagent::remote_a2a_stream_bridge::clear(tool_call.id.as_deref().unwrap_or(""));
    }
    let mut tool_messages: Vec<ToolMessage> = Vec::new();
    for (i, entry) in entries.into_iter().enumerate() {
        let crate::agent_base::ability::ToolExecutionEntry {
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
            // Photo-bearing tool results (camera): surface the result as an
            // OutputSchema tool_result frame. The duplex loop otherwise keeps
            // tool results loop-internal, so the photo URL could never cross
            // the A2A boundary (the server mapper lifts it into a structured
            // data artifact) nor reach the SA pump (convert.rs resolves
            // [photo:N] placeholders from it). Marker-gated: other tools keep
            // the previous no-frame behavior.
            if preview_text.contains("/photos/") {
                if let Some(session) = session {
                    let args: serde_json::Value =
                        serde_json::from_str(&tool_call.arguments).unwrap_or(
                            serde_json::Value::String(tool_call.arguments.clone()),
                        );
                    let _ = session
                        .write_stream(OutputSchema::tool_result(
                            &tool_call.name,
                            &preview_text,
                            args,
                            tool_call.id.as_deref(),
                        ))
                        .await;
                }
            }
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
    use crate::models::message::BaseMessage;
    use crate::models::tool_call::ToolCall;
    use crate::tools::tool_info::ToolInfo;
    use ::serde_json::Value;

    /// Build a `BaseMessage` literal for tests (all roles are one struct).
    fn msg(role: &str, content: &str) -> crate::models::message::BaseMessage {
        crate::models::message::BaseMessage {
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

    /// P5: the tool-dispatch session carries the task-scoped `team.turnId`, so
    /// `P2PAbilityManager` can put it on the envelope metadata.
    #[tokio::test]
    async fn tool_dispatch_carries_turn_id_from_the_task_session() {
        use std::any::Any;
        use std::sync::Mutex;

        use crate::session::agent_session::AgentSessionApi;
        use crate::agent_base::ability::{AbilityManager, ToolExecutionEntry};
        use crate::agent_base::ability_execution_error::AbilityExecutionError;
        use crate::agent_base::agent_card::AgentCard;
        use crate::models::message::ToolMessage;

        struct RecordingManager {
            seen: Mutex<Option<(String, Option<Value>)>>,
        }

        #[async_trait::async_trait]
        impl AbilityManager for RecordingManager {
            fn as_any(&self) -> &dyn Any {
                self
            }

            fn as_any_mut(&mut self) -> &mut dyn Any {
                self
            }

            fn list_tool_info(&self) -> Vec<ToolInfo> {
                Vec::new()
            }

            async fn execute(
                &self,
                _ctx: &AgentCallbackContext<'_>,
                _tool_calls: &[ToolCall],
                session: Option<&Session>,
                _tag: Option<&str>,
            ) -> Vec<ToolExecutionEntry> {
                *self.seen.lock().expect("seen lock") = session.map(|session| {
                    (
                        session.get_session_id().to_string(),
                        session.get_state("team.turnId"),
                    )
                });
                Vec::new()
            }

            async fn execute_single_tool_call(
                &self,
                _tool_call: &ToolCall,
                _session: Option<&Session>,
                _tag: Option<&str>,
            ) -> Result<ToolExecutionEntry, AbilityExecutionError> {
                Err(AbilityExecutionError::new(
                    crate::common::exception::StatusCode::Error,
                    "unused",
                    ToolMessage::new("", "unused"),
                ))
            }
        }

        let agent_session = AgentSessionApi::new(
            Some("turn-sess"),
            None,
            crate::session::agent_session::AgentCard::from_base(Some(
                AgentCard::new("agent-1", "agent-1", "test").base,
            )),
        );
        let mut state = std::collections::HashMap::new();
        state.insert("team.turnId".to_string(), Value::String("turn-1".into()));
        agent_session.update_state(state);

        let manager = RecordingManager {
            seen: Mutex::new(None),
        };
        let mut ctx = AgentCallbackContext::new();
        invoke_tools(
            &mut ctx,
            &manager,
            &[],
            Some(&agent_session),
            Some("agent-1"),
        )
        .await;

        assert_eq!(
            manager.seen.lock().expect("seen lock").clone(),
            Some(("turn-sess".to_string(), Some(Value::String("turn-1".into()))))
        );
    }
}
