//! Local (non-remote) tool-call interrupt rail — mirrors Java
//! `InFlightLocalToolInterruptRail` (DA / worker side, priority 21).
//!
//! Registers a local (non-remote) tool call in the in-flight registry on
//! `beforeToolCall` (so a later barge can placeholder it) and settles it on
//! `afterToolCall` (complete / dispatch background completion / handoff). The
//! host-side rail ([`RemoteAgentDelegationRail`]) handles remote-agent tool
//! calls; this rail handles *local* (non-remote) tool calls — mirroring the
//! Java split where `InFlightLocalToolInterruptRail` and
//! `RemoteAgentDelegationRail` are sibling `AgentRail`s.
//!
//! [`RemoteAgentDelegationRail`]: crate::duplexagent::delegation::remote_agent_delegation_rail::RemoteAgentDelegationRail

use async_trait::async_trait;

use serde_json::{Map, Value};

use crate::duplexagent::delegation::delegation_tool_args_util::{is_remote_agent_tool, parse_args};
use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
use crate::duplexagent::delegation::in_flight_delegation_tool_call_filter::InFlightDelegationToolCallFilter;
use crate::duplexagent::delegation::remote_agent_delegation_rail::{
    self, complete_in_flight_delegation, register_in_flight_delegation, string_or_none,
    AfterToolCallOutcome,
};
use crate::duplexagent::schema::react_round_context as rrc;
use crate::session::agent_session::AgentSessionApi;
use crate::single_agent::rail::{AgentCallbackContext, AgentRail, ToolCallInputsWithMeta};

/// WORKER-side in-flight tool interrupt rail (DA). Mirrors Java
/// `InFlightLocalToolInterruptRail extends AgentRail` (priority 21). Wraps the
/// static `before_tool_call_da` / `after_tool_call_da` decision logic.
pub struct InFlightLocalToolInterruptRail;

#[async_trait]
impl AgentRail for InFlightLocalToolInterruptRail {
    fn priority(&self) -> i32 {
        21
    }

    async fn before_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
        let Some(inputs) = remote_agent_delegation_rail::parse_tool_inputs(ctx) else {
            return;
        };
        let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) else {
            return;
        };
        let tool_name = &inputs.base.tool_name;
        let tool_args = remote_agent_delegation_rail::tool_args_json(&inputs.base.tool_args);
        let call_id = remote_agent_delegation_rail::call_id_from_inputs(&inputs);
        Self::before_tool_call_da(session, tool_name, &tool_args, call_id);
    }

    async fn after_tool_call(&self, ctx: &AgentCallbackContext<'_>) {
        let Some(inputs) = remote_agent_delegation_rail::parse_tool_inputs(ctx) else {
            return;
        };
        let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) else {
            return;
        };
        let tool_name = &inputs.base.tool_name;
        let call_id = remote_agent_delegation_rail::call_id_from_inputs(&inputs);
        let Some(call_id) = call_id else {
            return;
        };
        // Registry flag OR transcript probe — mirrors Java `probePlaceholder`
        // (a synthetic in-flight ToolMessage in the model context promotes the
        // row even when the registry entry was completed earlier). Shared with
        // the host rail via `RemoteAgentDelegationRail::probe_placeholder`.
        let delegation = InFlightDelegationRegistry::get(session, &call_id);
        let had_placeholder = remote_agent_delegation_rail::RemoteAgentDelegationRail::probe_placeholder(
            ctx,
            session,
            Some(&call_id),
            delegation.as_ref(),
        );
        // Extract the user query from the tool args for the synthesize
        // fallback — mirrors Java passing `inputs` into
        // `resolveEffectiveDelegation` (`inputs.extractUserText`).
        let user_query = InFlightDelegationToolCallFilter::extract_query_from_tool_args(
            &remote_agent_delegation_rail::tool_args_json(&inputs.base.tool_args),
        );
        // Mirrors Java `toolResult = inputs.getToolResult(); if (toolResult ==
        // null && inputs.getToolMsg() != null) toolResult =
        // inputs.getToolMsg().getContent();` — an explicit JSON null counts as
        // absent too.
        let effective_tool_result = inputs
            .base
            .tool_result
            .as_ref()
            .filter(|v| !v.is_null())
            .or_else(|| inputs.base.tool_msg.as_ref().and_then(|v| v.get("content")));
        let outcome = Self::after_tool_call_da(
            session,
            tool_name,
            Some(&call_id),
            effective_tool_result,
            had_placeholder,
            remote_agent_delegation_rail::bg_completion_enabled(ctx),
            user_query.as_deref(),
        );
        // DA / worker: when the tool finished before any barge placeholder (no
        // placeholder committed), stash the real ToolMessage so a later barge
        // uses the real result instead of a synthetic placeholder. Mirrors Java
        // `resolveCompletedToolMessage`: prefer `toolMsg`; fall back to a
        // ToolMessage built from the raw tool result (Java covers the
        // tool-result-only shape).
        if matches!(outcome, AfterToolCallOutcome::Completed) && !had_placeholder {
            let stashed = if let Some(tm) = inputs.base.tool_msg.as_ref() {
                serde_json::from_value::<crate::foundation::llm::message::ToolMessage>(tm.clone())
                    .ok()
                    .map(|tool_message| crate::foundation::llm::message::BaseMessage {
                        role: "tool".to_string(),
                        content: tool_message.content.clone(),
                        name: tool_message.name.clone(),
                        tool_call_id: Some(tool_message.tool_call_id.clone()),
                        tool_calls: None,
                        reasoning_content: None,
                        metadata: tool_message.metadata.clone(),
                    })
            } else {
                inputs
                    .base
                    .tool_result
                    .as_ref()
                    .filter(|v| !v.is_null())
                    .map(|tool_result| crate::foundation::llm::message::BaseMessage {
                        role: "tool".to_string(),
                        // Java: `toolResult instanceof String ? (String) toolResult
                        // : String.valueOf(toolResult)`.
                        content: Value::String(match tool_result {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        }),
                        name: None,
                        tool_call_id: Some(call_id.to_string()),
                        tool_calls: None,
                        reasoning_content: None,
                        metadata: None,
                    })
            };
            if let Some(base) = stashed {
                super::in_flight_completed_tool_store::InFlightCompletedToolStore::put_tool(
                    session.session_id(),
                    base,
                );
            }
        }
        remote_agent_delegation_rail::apply_outcome(
            ctx,
            session,
            tool_name,
            Some(&call_id),
            outcome,
        )
        .await;
    }
}

impl InFlightLocalToolInterruptRail {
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
        user_query: Option<&str>,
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
        // Reuse the existing row (local copy with the committed flag) or
        // synthesize a committed row when the registry entry was completed /
        // never visible — mirrors Java `InFlightDelegationRailSupport
        // .resolveEffectiveDelegation` inside `settleAfterPlaceholder` (Java
        // does not write the promotion back into the registry).
        let delegation = super::in_flight_delegation_rail_support::resolve_effective_delegation(
            InFlightDelegationRegistry::get(session, call_id),
            call_id,
            tool_name,
            user_query,
        );
        let normalized = match tool_result {
            Some(Value::Object(obj)) => {
                let mut m = obj.clone();
                if !m.contains_key("output") {
                    m.insert("output".to_string(), Value::String(String::new()));
                }
                m
            }
            Some(other) => {
                // Java `String.valueOf(toolResult)`: a JSON string stays
                // unquoted.
                let mut m = Map::new();
                let content = match other {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                m.insert("output".to_string(), Value::String(content));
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

    }