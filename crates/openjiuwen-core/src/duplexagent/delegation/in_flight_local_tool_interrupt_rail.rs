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
use crate::duplexagent::delegation::in_flight_delegation::InFlightDelegation;
use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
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
        // row even when the registry entry was completed earlier).
        let delegation = InFlightDelegationRegistry::get(session, &call_id);
        let had_placeholder = Self::probe_placeholder(ctx, session, Some(&call_id), delegation.as_ref());
        let outcome = Self::after_tool_call_da(
            session,
            tool_name,
            Some(&call_id),
            inputs.base.tool_result.as_ref(),
            had_placeholder,
            remote_agent_delegation_rail::bg_completion_enabled(ctx),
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
        remote_agent_delegation_rail::apply_outcome(ctx, session, tool_name, &call_id, outcome);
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
        // Reuse the existing row (mark placeholder-committed if needed) or
        // synthesize a committed row when the registry entry was completed /
        // never visible — mirrors Java `InFlightDelegationRailSupport
        // .resolveEffectiveDelegation` inside `settleAfterPlaceholder`.
        let delegation = super::in_flight_delegation_rail_support::resolve_effective_delegation(
            session,
            InFlightDelegationRegistry::get(session, call_id),
            call_id,
            tool_name,
            None,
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

    /// Mirrors Java `probePlaceholder`: true when the delegation row is
    /// placeholder-committed, or when the transcript carries a synthetic
    /// in-flight `ToolMessage` for this call id (in which case the row is
    /// promoted so the settle path sees the placeholder). The message probe
    /// covers the case where the registry row was completed / never visible in
    /// this rail's snapshot while the synthetic placeholder already landed in
    /// the model context.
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