//! Public session facade for pending remote delegation, live in-flight
//! visibility, and background-completion publish / handoff helpers.
//!
//! Mirrors Java
//! `com.openjiuwen.core.duplexagent.DuplexDelegationSession` (a final class of
//! static methods -> a unit struct of associated functions). Application /
//! demo code should use this (and [`PendingRemoteView`]) instead of the
//! persistence DTOs / stores under `delegation.*`.
//!
//! The class is a pure facade: zero own state, four clusters of forwards
//! (pending remote / gated park / live in-flight / background-handoff) plus a
//! couple of composed helpers ([`Self::other_live_remote_agent_ids`] and
//! [`Self::resolve_mcp_async_result_sink`]).

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::base::duplex_host_agent::DuplexHostAgent;
use crate::duplexagent::delegation::background_delegation_event_publisher::BackgroundDelegationEventPublisher;
use crate::duplexagent::delegation::in_flight_delegation::InFlightDelegation;
use crate::duplexagent::delegation::in_flight_delegation_registry::InFlightDelegationRegistry;
use crate::duplexagent::delegation::pending_remote_delegation::PendingRemoteDelegation;
use crate::duplexagent::delegation::pending_remote_delegation_store::PendingRemoteDelegationStore;
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::duplexagent::schema::background_delegation_handoff::BackgroundDelegationHandoff;
use crate::duplexagent::schema::gated_tool_call::GatedToolCall;
use crate::duplexagent::schema::gated_tool_call_status::GatedToolCallStatus;
use crate::duplexagent::schema::message_metadata_keys::MessageMetadataKeys;
use crate::duplexagent::schema::pending_remote_delegation_keys::PendingRemoteDelegationKeys;
use crate::duplexagent::schema::pending_remote_view::PendingRemoteView;
use crate::extension::a2a::agent_registry;
use crate::session::agent_session::{AgentSessionApi, TaskScopedAgentSessionApi};

/// Public facade - mirrors Java `DuplexDelegationSession`.
pub struct DuplexDelegationSession;

impl DuplexDelegationSession {
    /// Map key for sticky remote base URL on A2A / tool results.
    pub const REMOTE_BASE_URL: &str = PendingRemoteDelegationKeys::REMOTE_BASE_URL;

    // -----------------------------------------------------------------
    // pending remote (input_required / gated park sticky)
    // -----------------------------------------------------------------

    /// Read-only application view of the pending remote row, or `None`.
    pub fn pending(session: &AgentSessionApi) -> Option<PendingRemoteView> {
        PendingRemoteDelegationStore::get(session).map(|d| to_pending_view(&d))
    }

    pub fn has_pending(session: &AgentSessionApi, agent_id: &str) -> bool {
        PendingRemoteDelegationStore::has_pending_for_agent(session, agent_id)
    }

    /// Create or replace the pending remote row. Callers merge fields
    /// themselves when updating (read via [`Self::pending`], then pass the
    /// desired snapshot).
    pub fn upsert_pending(
        session: &AgentSessionApi,
        remote_agent_id: &str,
        child_conversation_id: Option<&str>,
        a2a_task_id: Option<&str>,
        mcp_task_id: Option<&str>,
        pending_prompt: Option<&str>,
        remote_base_url: Option<&str>,
        async_mcp_in_flight: bool,
    ) {
        if remote_agent_id.trim().is_empty() {
            return;
        }
        let delegation = PendingRemoteDelegation::builder()
            .remote_agent_id(remote_agent_id)
            .child_conversation_id(child_conversation_id.map(|s| s.to_string()))
            .a2a_task_id(a2a_task_id.map(|s| s.to_string()))
            .mcp_task_id(mcp_task_id.map(|s| s.to_string()))
            .pending_prompt(pending_prompt.map(|s| s.to_string()))
            .remote_base_url(remote_base_url.map(|s| s.to_string()))
            .async_mcp_in_flight(async_mcp_in_flight)
            .build()
            .expect("pending remote delegation requires non-blank remoteAgentId");
        PendingRemoteDelegationStore::save(session, &delegation);
    }

    pub fn clear_pending(session: &AgentSessionApi) {
        PendingRemoteDelegationStore::clear(session);
    }

    pub fn child_conversation_id(host_session_id: &str, agent_id: &str) -> String {
        PendingRemoteDelegation::build_child_conversation_id(host_session_id, agent_id)
    }

    /// True when `session_id` is a DA child conversation (`…:delegate:…`).
    pub fn is_delegate_session_id(session_id: &str) -> bool {
        !session_id.is_empty()
            && session_id.contains(PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX)
    }

    // -----------------------------------------------------------------
    // gated tool park (DA gate rail)
    // -----------------------------------------------------------------

    /// Park a planned toolCall until SA approves MCP. Prefer this over
    /// `GatedToolCallRegistry` / `GatedToolCall`.
    ///
    /// Mirrors Java `parkGatedTool(Session, callId, toolName, argumentsJson,
    /// hostTaskId, originalUserQuery)`: blank `argumentsJson` falls back to
    /// `"{}"` and blank `originalUserQuery` to `""`.
    pub fn park_gated_tool(
        session: &AgentSessionApi,
        call_id: &str,
        tool_name: &str,
        arguments_json: Option<&str>,
        host_task_id: Option<&str>,
        original_user_query: Option<&str>,
    ) {
        crate::duplexagent::schema::gated_tool_call_registry::default_registry().park(
            session.session_id(),
            GatedToolCall {
                call_id: call_id.to_string(),
                tool_name: Some(tool_name.to_string()),
                arguments_json: Some(arguments_json.unwrap_or("{}").to_string()),
                host_task_id: host_task_id.map(|s| s.to_string()),
                original_user_query: Some(original_user_query.unwrap_or("").to_string()),
                status: GatedToolCallStatus::Waiting,
            },
        );
    }

    /// Host task id stamped on the assistant message, or `None`.
    ///
    /// Mirrors Java `hostTaskRefFromMetadata(Map)`: reads
    /// `MessageStamper.TASK_REF_KEY` via `String.valueOf` (any scalar), blank
    /// -> `None`, non-blank returned UNtrimmed (Java returns the raw string).
    pub fn host_task_ref_from_metadata(
        assistant_metadata: Option<&Map<String, Value>>,
    ) -> Option<String> {
        let value = assistant_metadata?.get(MessageMetadataKeys::TASK_REF_KEY)?;
        if value.is_null() {
            return None;
        }
        let text = match value {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if text.trim().is_empty() {
            return None;
        }
        Some(text)
    }

    // -----------------------------------------------------------------
    // live in-flight (cross-DA gate)
    // -----------------------------------------------------------------

    pub fn has_live_open(session: &AgentSessionApi, agent_id: &str) -> bool {
        !InFlightDelegationRegistry::list_live_open_for_agent(session, agent_id).is_empty()
    }

    /// Test / fixture helper: register a live open in-flight row. Product
    /// rails should only query via [`Self::has_live_open`] /
    /// [`Self::other_live_remote_agent_ids`].
    pub fn register_live_open_for_tests(
        session: &AgentSessionApi,
        call_id: &str,
        tool_name: &str,
        user_query: Option<&str>,
        host_task_id: Option<&str>,
        ua_turn_seq: i32,
    ) {
        let delegation = InFlightDelegation::builder()
            .call_id(call_id.to_string())
            .tool_name(tool_name.to_string())
            .user_query(user_query.map(|s| s.to_string()))
            .host_task_id(host_task_id.map(|s| s.to_string()))
            .ua_turn_seq(ua_turn_seq)
            .build()
            .expect("in-flight delegation requires non-blank callId/toolName");
        InFlightDelegationRegistry::register(session, delegation);
    }

    /// Test helper: clear live in-flight rows for a session.
    pub fn clear_live_open_for_tests(session_id: &str) {
        InFlightDelegationRegistry::clear_live_session(session_id);
    }

    /// Other live `*-agent` tool names still open on the session (excludes
    /// `exclude_agent_id` and rows without a usable host task id).
    ///
    /// Mirrors Java `otherLiveRemoteAgentIds(Session, excludeAgentId)`: keeps
    /// rows whose `hostTaskId` is non-blank (`isUsableHostTaskId`), whose
    /// tool name ends in `-agent`, excludes `excludeAgentId`
    /// (case-insensitive), dedupes case-insensitively.
    pub fn other_live_remote_agent_ids(
        session: &AgentSessionApi,
        exclude_agent_id: Option<&str>,
    ) -> Vec<String> {
        let mut others: Vec<String> = Vec::new();
        for delegation in InFlightDelegationRegistry::list_open(session) {
            let host_task_id = delegation.host_task_id();
            if host_task_id.is_none_or(|s| s.trim().is_empty()) {
                continue;
            }
            let agent_id = delegation.tool_name();
            if !agent_id.ends_with("-agent") {
                continue;
            }
            if exclude_agent_id.is_some_and(|ex| ex.eq_ignore_ascii_case(agent_id)) {
                continue;
            }
            if !others
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(agent_id))
            {
                others.push(agent_id.to_string());
            }
        }
        others
    }

    // -----------------------------------------------------------------
    // background completion / DA handoff
    // -----------------------------------------------------------------

    pub fn publish_background_completion(
        agent: Option<&dyn DuplexHostAgent>,
        session: &Arc<TaskScopedAgentSessionApi>,
        payload: Option<&BackgroundDelegationCompletionPayload>,
    ) {
        BackgroundDelegationEventPublisher::publish(agent, session, payload);
    }

    /// Same map as [`BackgroundDelegationHandoff::force_finish_result`].
    pub fn handoff_force_finish_result() -> Map<String, Value> {
        BackgroundDelegationHandoff::force_finish_result()
    }

    /// Best-effort lookup of the host agent's MCP async result sink (for
    /// sticky UI publish).
    ///
    /// `host_agent_id` is the registered duplex host agent id (e.g. demo
    /// `system-agent`). Mirrors Java `resolveMcpAsyncResultSink(String)`
    /// which looks the host up via `Runner.resourceMgr().getAgent` and
    /// instanceof-checks `DuplexHostAgent` / `McpAsyncTaskResultSinkSource`;
    /// rust resolves through the core agent registry (the JNI-registered live
    /// `Arc`s) and the `DuplexHostAgent` / `DuplexReActAgent` sink override.
    pub fn resolve_mcp_async_result_sink(
        host_agent_id: &str,
    ) -> Option<Arc<dyn McpAsyncTaskResultSink>> {
        if host_agent_id.trim().is_empty() {
            return None;
        }
        agent_registry::get_duplex_react_agent(host_agent_id)
            .and_then(|agent| agent.get_mcp_async_task_result_sink())
    }
}

/// Mirror Java `DuplexDelegationSession.toView(PendingRemoteDelegation)` -
/// the private mapping from the persistence DTO to the read-only view.
fn to_pending_view(delegation: &PendingRemoteDelegation) -> PendingRemoteView {
    PendingRemoteView {
        remote_agent_id: Some(delegation.remote_agent_id().to_string()),
        child_conversation_id: delegation.child_conversation_id().map(|s| s.to_string()),
        remote_base_url: delegation.remote_base_url().map(|s| s.to_string()),
        a2a_task_id: delegation.a2a_task_id().map(|s| s.to_string()),
        mcp_task_id: delegation.mcp_task_id().map(|s| s.to_string()),
        pending_prompt: delegation.pending_prompt().map(|s| s.to_string()),
        async_mcp_in_flight: delegation.is_async_mcp_in_flight(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn unique(label: &str) -> String {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        format!("{}-{}", label, COUNTER.fetch_add(1, Ordering::SeqCst))
    }

    fn fresh_session() -> AgentSessionApi {
        AgentSessionApi::with_id(None)
    }

    // --- pending remote ---

    #[test]
    fn pending_upsert_clear_round_trip() {
        let session = fresh_session();
        assert!(DuplexDelegationSession::pending(&session).is_none());

        DuplexDelegationSession::upsert_pending(
            &session,
            "navi",
            Some("child-1"),
            Some("a2a-1"),
            Some("mcp-1"),
            Some("去哪"),
            Some("http://base"),
            true,
        );
        let view = DuplexDelegationSession::pending(&session).expect("pending after upsert");
        assert_eq!(view.remote_agent_id.as_deref(), Some("navi"));
        assert_eq!(view.child_conversation_id.as_deref(), Some("child-1"));
        assert_eq!(view.a2a_task_id.as_deref(), Some("a2a-1"));
        assert_eq!(view.mcp_task_id.as_deref(), Some("mcp-1"));
        assert_eq!(view.pending_prompt.as_deref(), Some("去哪"));
        assert_eq!(view.remote_base_url.as_deref(), Some("http://base"));
        assert!(view.async_mcp_in_flight);

        DuplexDelegationSession::clear_pending(&session);
        assert!(DuplexDelegationSession::pending(&session).is_none());
    }

    #[test]
    fn upsert_pending_blank_agent_is_noop() {
        let session = fresh_session();
        DuplexDelegationSession::upsert_pending(
            &session, "   ", None, None, None, None, None, false,
        );
        assert!(DuplexDelegationSession::pending(&session).is_none());
    }

    #[test]
    fn has_pending_matches_agent_case_insensitive() {
        let session = fresh_session();
        DuplexDelegationSession::upsert_pending(
            &session, "Navi", None, None, None, None, None, false,
        );
        assert!(DuplexDelegationSession::has_pending(&session, "navi"));
        assert!(!DuplexDelegationSession::has_pending(&session, "media"));
    }

    #[test]
    fn child_conversation_id_infix() {
        let child = DuplexDelegationSession::child_conversation_id("host-s", "navi");
        assert_eq!(child, "host-s:delegate:navi");
        assert!(DuplexDelegationSession::is_delegate_session_id(&child));
        assert!(!DuplexDelegationSession::is_delegate_session_id("host-s"));
        assert!(!DuplexDelegationSession::is_delegate_session_id(""));
    }

    // --- gated park ---

    #[test]
    fn park_gated_tool_defaults_blank_arguments_and_query() {
        let session = fresh_session();
        DuplexDelegationSession::park_gated_tool(
            &session,
            "call-1",
            "approve_mcp",
            None,
            Some("host-task-1"),
            None,
        );
        let reg = crate::duplexagent::schema::gated_tool_call_registry::default_registry();
        let parked = reg.get(session.session_id(), "call-1").expect("parked");
        assert_eq!(parked.call_id, "call-1");
        assert_eq!(parked.tool_name.as_deref(), Some("approve_mcp"));
        assert_eq!(parked.arguments_json.as_deref(), Some("{}"));
        assert_eq!(parked.host_task_id.as_deref(), Some("host-task-1"));
        assert_eq!(parked.original_user_query.as_deref(), Some(""));
        assert!(parked.is_waiting());
    }

    #[test]
    fn host_task_ref_from_metadata_reads_key_and_blank_is_none() {
        let mut meta = Map::new();
        meta.insert(
            MessageMetadataKeys::TASK_REF_KEY.to_string(),
            Value::String("t-42".into()),
        );
        assert_eq!(
            DuplexDelegationSession::host_task_ref_from_metadata(Some(&meta)),
            Some("t-42".to_string())
        );
        assert_eq!(
            DuplexDelegationSession::host_task_ref_from_metadata(None),
            None
        );
        let mut blank = Map::new();
        blank.insert(
            MessageMetadataKeys::TASK_REF_KEY.to_string(),
            Value::String("   ".into()),
        );
        assert_eq!(
            DuplexDelegationSession::host_task_ref_from_metadata(Some(&blank)),
            None
        );
    }

    // --- live in-flight ---

    #[test]
    fn has_live_open_true_after_register_for_agent() {
        let session = fresh_session();
        DuplexDelegationSession::register_live_open_for_tests(
            &session,
            "call-1",
            "navi-agent",
            Some("q"),
            Some("host-1"),
            1,
        );
        assert!(DuplexDelegationSession::has_live_open(
            &session,
            "navi-agent"
        ));
        assert!(!DuplexDelegationSession::has_live_open(
            &session,
            "media-agent"
        ));
    }

    #[test]
    fn has_live_open_false_when_placeholder_only() {
        let session = fresh_session();
        // Placeholder-only rows carry no real host task id (gold
        // `InFlightPlaceholderService` nulls it) => not a live dispatch.
        DuplexDelegationSession::register_live_open_for_tests(
            &session,
            "call-1",
            "navi-agent",
            Some("q"),
            None,
            1,
        );
        assert!(!DuplexDelegationSession::has_live_open(
            &session,
            "navi-agent"
        ));
    }

    #[test]
    fn other_live_remote_agent_ids_filters_excludes_dedupes() {
        let session = fresh_session();
        // live real dispatch
        DuplexDelegationSession::register_live_open_for_tests(
            &session,
            "c1",
            "navi-agent",
            Some("q1"),
            Some("host-1"),
            1,
        );
        // same agent, different host task => dedupe
        DuplexDelegationSession::register_live_open_for_tests(
            &session,
            "c2",
            "navi-agent",
            Some("q2"),
            Some("host-2"),
            2,
        );
        // placeholder-only (blank host task id) => skipped, not a live dispatch
        DuplexDelegationSession::register_live_open_for_tests(
            &session,
            "c3",
            "media-agent",
            Some("q3"),
            None,
            3,
        );
        // non `-agent` tool => skipped
        DuplexDelegationSession::register_live_open_for_tests(
            &session,
            "c4",
            "plain_tool",
            Some("q4"),
            Some("host-4"),
            4,
        );
        assert_eq!(
            DuplexDelegationSession::other_live_remote_agent_ids(&session, None),
            vec!["navi-agent"]
        );
        // exclude removes it (case-insensitive)
        assert!(
            DuplexDelegationSession::other_live_remote_agent_ids(&session, Some("Navi-Agent"))
                .is_empty()
        );
    }

    // --- background completion / handoff ---

    #[test]
    fn handoff_force_finish_result_two_keys() {
        let map = DuplexDelegationSession::handoff_force_finish_result();
        assert_eq!(
            map.get("result_type").and_then(|v| v.as_str()),
            Some("background_delegation_handoff")
        );
        assert_eq!(
            map.get("_force_finish").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn publish_background_completion_none_payload_noop() {
        // No host agent + None payload must not panic (mirrors Java early
        // return on null payload).
        let session = AgentSessionApi::with_id(None);
        let scoped = Arc::new(TaskScopedAgentSessionApi::from_inner(Arc::new(session)));
        DuplexDelegationSession::publish_background_completion(None, &scoped, None);
    }

    #[test]
    fn resolve_mcp_async_result_sink_blank_is_none_and_unknown_agent_safe() {
        assert!(DuplexDelegationSession::resolve_mcp_async_result_sink("  ").is_none());
        // Best-effort: unknown id resolves through the (empty) registry => None.
        assert!(DuplexDelegationSession::resolve_mcp_async_result_sink("system-agent").is_none());
    }
}
