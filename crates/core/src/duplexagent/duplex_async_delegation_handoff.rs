//! Public facade for deferred A2A handoff settle, MCP↔A2A bridge correlation,
//! and remote/MCP progress stage constants - mirrors Java
//! `com.openjiuwen.core.duplexagent.DuplexAsyncDelegationHandoff` (a final
//! class of static methods -> a unit struct of associated functions).
//!
//! Java class comment: *prefer this over `DeferredA2aHandoffSettle` /
//! `AsyncDelegationBridgeRegistry` / `RemoteDelegationProgressPayload` stage
//! constants / `McpAsyncTaskProgressSupport`.* It is a pure facade: zero own
//! state, forwarding to those internals. Demo / application layer should go
//! through this type (or the JNI thin shell), not the schema internals.
//!
//! Port mapping:
//! - `DeferredA2aHandoffSettle.currentA2aTaskId` ->
//!   [`settle::current_a2a_task_id`]
//! - `AsyncDelegationBridgeRegistry` -> the process-wide
//!   `crate::duplexagent::schema::async_delegation_bridge::default_registry`
//! - `McpAsyncTaskProgressSupport.resolveProgressPayload` ->
//!   `crate::duplexagent::schema::react_round_context::get_mcp_async_task_progress_payload`
//!   first, then `McpAsyncTaskProgressHolder` poll/peek
//! - `McpAsyncTaskOperations.cancelTask` ->
//!   `McpAsyncTaskContext::cancel_by_task_id`
//! - `McpAsyncTaskOperations.refreshDelegationA2aTaskId` ->
//!   [`DuplexAsyncDelegationHandoff::refresh_bridge_a2a_task_id`]

use serde_json::Value;

use crate::duplexagent::async_tasks::api::mcp_async_task_contracts::McpAsyncTaskContracts;
use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::async_tasks::progress::mcp_async_task_progress_delivery_latch as delivery_latch;
use crate::duplexagent::async_tasks::progress::mcp_async_task_progress_holder::McpAsyncTaskProgressHolder;
use crate::duplexagent::async_tasks::runner::mcp_async_task_context::McpAsyncTaskContext;
use crate::duplexagent::schema::async_delegation_bridge::AsyncDelegationBridge;
use crate::duplexagent::schema::async_delegation_bridge_registry::default_registry as bridge_registry;
use crate::duplexagent::schema::deferred_a2a_handoff_settle as settle;
use crate::duplexagent::schema::pending_remote_delegation_keys::PendingRemoteDelegationKeys;
use crate::duplexagent::schema::react_round_context;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;

/// Public facade - mirrors Java `DuplexAsyncDelegationHandoff`.
pub struct DuplexAsyncDelegationHandoff;

impl DuplexAsyncDelegationHandoff {
    // --- re-exported constants ---

    pub const RESULT_TYPE_DELEGATION_PROGRESS: &'static str = "delegation_progress";

    pub const ASYNC_TASK_ID_KEY: &'static str = McpAsyncTaskContracts::ASYNC_TASK_ID_KEY;
    pub const TASK_LOST_MESSAGE: &'static str = McpAsyncTaskContracts::TASK_LOST_MESSAGE;

    pub const STAGE_WORKING: &'static str = RemoteDelegationProgressPayload::STAGE_WORKING;
    pub const STAGE_INPUT_REQUIRED: &'static str =
        RemoteDelegationProgressPayload::STAGE_INPUT_REQUIRED;
    pub const STAGE_COMPLETED: &'static str = RemoteDelegationProgressPayload::STAGE_COMPLETED;
    pub const STAGE_CANCELLED: &'static str = RemoteDelegationProgressPayload::STAGE_CANCELLED;
    pub const STAGE_FAILED: &'static str = RemoteDelegationProgressPayload::STAGE_FAILED;

    // --- deferred settle ---

    pub fn current_a2a_task_id() -> Option<String> {
        settle::current_a2a_task_id()
    }

    pub fn register_deferred_settle(a2a_task_id: &str) {
        let _ = settle::register(a2a_task_id);
    }

    pub fn has_pending_settle(a2a_task_id: &str) -> bool {
        settle::has_pending(a2a_task_id)
    }

    pub fn complete_settle(a2a_task_id: &str, result: Option<Value>) -> bool {
        settle::complete(a2a_task_id, result)
    }

    pub fn is_delegation_progress_type(result_type: Option<&Value>) -> bool {
        settle::is_delegation_progress_type(result_type)
    }

    // --- MCP ↔ A2A bridge ---

    /// Refresh the bridge row's `a2a_task_id` after a deferred settle slot is
    /// registered for an existing MCP task (or its delegate session). No-op when
    /// no row exists - mirrors Java `refreshBridgeA2aTaskId`.
    pub fn refresh_bridge_a2a_task_id(
        mcp_task_id: &str,
        delegate_session_id: &str,
        a2a_task_id: &str,
    ) {
        let registry = bridge_registry();
        let mut existing = registry.get_by_mcp_task_id(mcp_task_id);
        if existing.is_none() {
            existing = registry.get_by_delegate_session_id(delegate_session_id);
        }
        let Some(existing) = existing else {
            return;
        };
        let next = AsyncDelegationBridge {
            sa_session_id: existing.sa_session_id.clone(),
            delegate_session_id: existing.delegate_session_id.clone(),
            remote_agent_id: existing.remote_agent_id.clone(),
            a2a_task_id: Some(a2a_task_id.to_string()),
            mcp_task_id: Some(mcp_task_id.to_string()),
            delegate_call_id: existing.delegate_call_id.clone(),
        };
        registry.register(&next);
    }

    pub fn a2a_task_id_for_mcp(mcp_task_id: &str) -> Option<String> {
        let bridge = bridge_registry().get_by_mcp_task_id(mcp_task_id)?;
        bridge
            .a2a_task_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    }

    /// MCP async task id still bridged for this DA delegate session, if any —
    /// mirrors Java `mcpTaskIdForDelegateSession` (blank MCP id → `None`).
    pub fn mcp_task_id_for_delegate_session(delegate_session_id: &str) -> Option<String> {
        let bridge = bridge_registry().get_by_delegate_session_id(delegate_session_id)?;
        bridge
            .mcp_task_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    }

    pub fn live_a2a_task_id(
        delegate_session_id: &str,
        superseded_mcp_task_id: Option<&str>,
    ) -> Option<String> {
        bridge_registry().resolve_live_a2a_task_id(delegate_session_id, superseded_mcp_task_id)
    }

    pub fn remove_bridge(mcp_task_id: &str) {
        bridge_registry().remove(mcp_task_id);
    }

    /// Resolve the DA child conversation id for bridge lookups. Prefer the
    /// bridge's own `delegate_session_id` when the MCP row exists; otherwise
    /// synthesize from SA + agent - mirrors Java `resolveDelegateSessionId`
    /// (a small composition over the registry + `PendingRemoteDelegationKeys`).
    pub fn resolve_delegate_session_id(
        mcp_task_id: Option<&str>,
        sa_session_id: Option<&str>,
        source_agent: Option<&str>,
    ) -> Option<String> {
        if let Some(mcp) = mcp_task_id {
            if !mcp.trim().is_empty() {
                if let Some(bridge) = bridge_registry().get_by_mcp_task_id(mcp) {
                    if let Some(ds) = bridge
                        .delegate_session_id
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                    {
                        return Some(ds.to_string());
                    }
                }
            }
        }
        // Java checks null only (blank inputs still synthesize a delegate id).
        match (sa_session_id, source_agent) {
            (Some(sa), Some(agent)) => {
                let delegate_session_id = format!(
                    "{}{}{}",
                    sa,
                    PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX,
                    agent
                );
                if let Some(live) =
                    bridge_registry().get_by_delegate_session_id(&delegate_session_id)
                {
                    if live
                        .delegate_session_id
                        .as_deref()
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
                    {
                        return live.delegate_session_id;
                    }
                }
                Some(delegate_session_id)
            }
            _ => None,
        }
    }

    // --- MCP progress resolve / settle helpers ---

    /// Resolve the progress payload for a background completion round - mirrors
    /// Java `resolveProgressPayload` (task-bound payload first, then holder
    /// poll, then holder peek).
    pub fn resolve_progress_payload(
        mcp_task_id: Option<&str>,
    ) -> Option<McpAsyncTaskProgressPayload> {
        let mut payload = react_round_context::get_mcp_async_task_progress_payload();
        if payload.is_none() {
            if let Some(id) = mcp_task_id {
                if !id.trim().is_empty() {
                    payload = McpAsyncTaskProgressHolder::poll(id);
                }
            }
        }
        if payload.is_none() {
            if let Some(id) = mcp_task_id {
                if !id.trim().is_empty() {
                    payload = McpAsyncTaskProgressHolder::peek(id);
                }
            }
        }
        payload
    }

    /// Cancels a live async MCP task by its server task id. Returns `true` when
    /// a live context was found and cancelled - mirrors Java `cancelTask`
    /// (`McpAsyncTaskOperations.cancelTask`).
    pub async fn cancel_task(mcp_task_id: &str) -> bool {
        let id = if mcp_task_id.trim().is_empty() {
            None
        } else {
            Some(mcp_task_id)
        };
        McpAsyncTaskContext::cancel_by_task_id(id).await
    }

    /// Clean up holder state and release delivery latches after A2A settle -
    /// mirrors Java `afterProgressSettled` (`McpAsyncTaskProgressSupport`).
    pub fn after_progress_settled(mcp_task_id: &str, stage: &str) {
        if !mcp_task_id.trim().is_empty() {
            McpAsyncTaskProgressHolder::clear(mcp_task_id);
        }
        if RemoteDelegationProgressPayload::STAGE_INPUT_REQUIRED.eq_ignore_ascii_case(stage)
            && !mcp_task_id.trim().is_empty()
        {
            delivery_latch::complete(Some(mcp_task_id), stage);
        }
    }

    /// True when a delegated async MCP task is still running for
    /// `a2a_task_id` — mirrors Java `hasLiveMcpTaskForA2a`
    /// (`McpAsyncTaskContext.hasLiveDelegatedTaskForA2a`).
    pub async fn has_live_mcp_task_for_a2a(a2a_task_id: &str) -> bool {
        McpAsyncTaskContext::has_live_delegated_task_for_a2a(a2a_task_id).await
    }

    // --- test helpers ---

    pub fn clear_for_tests() {
        bridge_registry().clear_for_tests();
        settle::clear_all();
        McpAsyncTaskContext::clear_live_contexts_for_tests();
    }

    pub fn register_bridge_for_tests(
        sa_session_id: &str,
        delegate_session_id: &str,
        remote_agent_id: &str,
        a2a_task_id: &str,
        mcp_task_id: &str,
    ) {
        bridge_registry().register(&AsyncDelegationBridge {
            sa_session_id: Some(sa_session_id.to_string()),
            delegate_session_id: Some(delegate_session_id.to_string()),
            remote_agent_id: Some(remote_agent_id.to_string()),
            a2a_task_id: Some(a2a_task_id.to_string()),
            mcp_task_id: Some(mcp_task_id.to_string()),
            delegate_call_id: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique(label: &str) -> String {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        format!(
            "handoff-{label}-{}",
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        )
    }

    #[test]
    fn constant_reexports_match_java() {
        assert_eq!(
            DuplexAsyncDelegationHandoff::RESULT_TYPE_DELEGATION_PROGRESS,
            "delegation_progress"
        );
        assert_eq!(
            DuplexAsyncDelegationHandoff::ASYNC_TASK_ID_KEY,
            "async_task_id"
        );
        assert_eq!(
            DuplexAsyncDelegationHandoff::TASK_LOST_MESSAGE,
            "MCP 服务重启导致任务丢失，请重新发起"
        );
        assert_eq!(DuplexAsyncDelegationHandoff::STAGE_WORKING, "working");
        assert_eq!(
            DuplexAsyncDelegationHandoff::STAGE_INPUT_REQUIRED,
            "input_required"
        );
        assert_eq!(DuplexAsyncDelegationHandoff::STAGE_COMPLETED, "completed");
        assert_eq!(DuplexAsyncDelegationHandoff::STAGE_CANCELLED, "cancelled");
        assert_eq!(DuplexAsyncDelegationHandoff::STAGE_FAILED, "failed");
    }

    #[test]
    #[serial_test::serial(duplex_handoff_globals)]
    fn refresh_bridge_preserves_fields_and_updates_a2a() {
        let mcp = unique("mcp");
        let ds = unique("ds");
        DuplexAsyncDelegationHandoff::register_bridge_for_tests(
            "sa-1", &ds, "agent-x", "old-a2a", &mcp,
        );
        DuplexAsyncDelegationHandoff::refresh_bridge_a2a_task_id(&mcp, &ds, "new-a2a");
        let b = bridge_registry().get_by_mcp_task_id(&mcp).unwrap();
        assert_eq!(b.a2a_task_id.as_deref(), Some("new-a2a"));
        assert_eq!(b.sa_session_id.as_deref(), Some("sa-1"));
        assert_eq!(b.delegate_session_id.as_deref(), Some(ds.as_str()));
        assert_eq!(b.remote_agent_id.as_deref(), Some("agent-x"));
        bridge_registry().remove(&mcp);
    }

    #[test]
    #[serial_test::serial(duplex_handoff_globals)]
    fn refresh_bridge_missing_row_is_noop() {
        let mcp = unique("mcp-missing");
        DuplexAsyncDelegationHandoff::refresh_bridge_a2a_task_id(&mcp, "no-such-ds", "a2a");
        assert!(bridge_registry().get_by_mcp_task_id(&mcp).is_none());
    }

    #[test]
    #[serial_test::serial(duplex_handoff_globals)]
    fn a2a_task_id_for_mcp_blank_a2a_returns_none() {
        let mcp = unique("mcp");
        assert!(DuplexAsyncDelegationHandoff::a2a_task_id_for_mcp(&mcp).is_none());
        DuplexAsyncDelegationHandoff::register_bridge_for_tests("sa-1", "ds-1", "ag", "   ", &mcp);
        assert!(DuplexAsyncDelegationHandoff::a2a_task_id_for_mcp(&mcp).is_none());
        bridge_registry().remove(&mcp);
    }

    #[test]
    #[serial_test::serial(duplex_handoff_globals)]
    fn mcp_task_id_for_delegate_session_returns_bridged_mcp() {
        let mcp = unique("mcp");
        let ds = unique("ds");
        DuplexAsyncDelegationHandoff::register_bridge_for_tests("sa-1", &ds, "agent-x", "a2a", &mcp);
        // Mirrors java `mcpTaskIdForDelegateSession`: bridged MCP id wins …
        assert_eq!(
            DuplexAsyncDelegationHandoff::mcp_task_id_for_delegate_session(&ds),
            Some(mcp.clone())
        );
        bridge_registry().remove(&mcp);
        // … a blank MCP id or a missing row yields None.
        let ds_blank = unique("ds-blank");
        DuplexAsyncDelegationHandoff::register_bridge_for_tests("sa-2", &ds_blank, "ag", "a2a", "   ");
        assert!(DuplexAsyncDelegationHandoff::mcp_task_id_for_delegate_session(&ds_blank).is_none());
        bridge_registry().remove("   ");
        assert!(DuplexAsyncDelegationHandoff::mcp_task_id_for_delegate_session("no-such-ds").is_none());
    }

    /// `has_live_mcp_task_for_a2a` routes to the context backend (blank id
    /// short-circuits false — the backend's live-bridge scan needs a real
    /// task context, covered by the context-layer tests).
    #[tokio::test]
    async fn has_live_mcp_task_for_a2a_blank_returns_false() {
        assert!(!DuplexAsyncDelegationHandoff::has_live_mcp_task_for_a2a("   ").await);
        assert!(!DuplexAsyncDelegationHandoff::has_live_mcp_task_for_a2a("no-such-a2a").await);
    }

    #[test]
    #[serial_test::serial(duplex_handoff_globals)]
    fn resolve_delegate_session_prefers_bridge_then_synthesizes() {
        let mcp = unique("mcp");
        let ds = unique("ds");
        DuplexAsyncDelegationHandoff::register_bridge_for_tests(
            "sa-1", &ds, "agent-x", "a2a", &mcp,
        );
        // bridge delegate session wins when an MCP row exists
        assert_eq!(
            DuplexAsyncDelegationHandoff::resolve_delegate_session_id(
                Some(&mcp),
                Some("sa-1"),
                Some("agent-x")
            ),
            Some(ds.clone())
        );
        bridge_registry().remove(&mcp);
        // no bridge row -> synthesize sa + infix + agent
        assert_eq!(
            DuplexAsyncDelegationHandoff::resolve_delegate_session_id(
                None,
                Some("sa-2"),
                Some("agent-y")
            ),
            Some("sa-2:delegate:agent-y".to_string())
        );
        // missing inputs -> None
        assert_eq!(
            DuplexAsyncDelegationHandoff::resolve_delegate_session_id(None, None, Some("ag")),
            None
        );
    }
}
