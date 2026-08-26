//! Local (non-remote) tool-call interrupt rail — mirrors Java
//! `InFlightLocalToolInterruptRail` (DA / worker side).
//!
//! Registers a local tool call in the in-flight registry on `beforeToolCall`
//! (so a later barge can placeholder it) and settles it on `afterToolCall`
//! (complete / dispatch background completion / handoff). The host-side rail
//! ([`RemoteAgentDelegationRail`]) handles remote-agent tool calls; this rail
//! handles *local* (non-remote) tool calls — mirroring the Java split where
//! `InFlightLocalToolInterruptRail` and `RemoteAgentDelegationRail` are sibling
//! `AgentRail`s.
//!
//! Rust models the rail as a struct with associated functions (the Java
//! instance rail's `beforeToolCall`/`afterToolCall` are called with explicit
//! session + tool args by the duplex ability manager, which dispatches both
//! rails in one `execute` path).
//!
//! [`RemoteAgentDelegationRail`]: crate::duplexagent::delegation::remote_agent_delegation_rail::RemoteAgentDelegationRail

use serde_json::{Map, Value};

use crate::duplexagent::delegation::delegation_tool_args_util::{is_remote_agent_tool, parse_args};
use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
use crate::duplexagent::delegation::remote_agent_delegation_rail::{
    complete_in_flight_delegation, register_in_flight_delegation, string_or_none,
    AfterToolCallOutcome,
};
use crate::duplexagent::schema::react_round_context as rrc;
use crate::session::agent_session::AgentSessionApi;

/// Local tool-call interrupt rail (DA / worker side) — mirrors Java
/// `InFlightLocalToolInterruptRail` (priority 21 `AgentRail`).
///
/// Rust calls its methods via the duplex ability manager's `execute` path (the
/// Java `AgentRail` lifecycle is driven by `RailExecutor`; rust dispatches
/// directly), so this is a unit struct — the methods are stateless.
pub struct InFlightLocalToolInterruptRail;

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
}
