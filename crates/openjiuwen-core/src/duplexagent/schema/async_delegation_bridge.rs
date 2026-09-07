//! Async delegation bridge: links a host (SA) session to a delegated child
//! session / remote agent.
//!
//! Mirrors Java `AsyncDelegationBridge` (1:1 file mirror, immutable value
//! object). The process-wide registry lives in the sibling
//! [`super::async_delegation_bridge_registry`].

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::pending_remote_delegation_keys::PendingRemoteDelegationKeys;

/// Immutable link between a host session and a delegated child/remote session
/// - mirrors Java `AsyncDelegationBridge`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct AsyncDelegationBridge {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sa_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegate_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a2a_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegate_call_id: Option<String>,
}

impl AsyncDelegationBridge {
    /// True iff both `sa_session_id` and `delegate_session_id` are non-blank.
    pub fn is_delegated(&self) -> bool {
        fn non_blank(s: Option<&String>) -> bool {
            s.map(|s| !s.trim().is_empty()).unwrap_or(false)
        }
        non_blank(self.sa_session_id.as_ref()) && non_blank(self.delegate_session_id.as_ref())
    }

    /// Insertion-ordered map with snake_case keys (mirrors Java `toMap`,
    /// which puts null values rather than skipping them).
    pub fn to_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("sa_session_id".into(), opt_to_value(&self.sa_session_id));
        m.insert(
            "delegate_session_id".into(),
            opt_to_value(&self.delegate_session_id),
        );
        m.insert(
            "remote_agent_id".into(),
            opt_to_value(&self.remote_agent_id),
        );
        m.insert("a2a_task_id".into(), opt_to_value(&self.a2a_task_id));
        m.insert("mcp_task_id".into(), opt_to_value(&self.mcp_task_id));
        m.insert(
            "delegate_call_id".into(),
            opt_to_value(&self.delegate_call_id),
        );
        m
    }

    /// Extract the host (SA) session id from a delegate session id by splitting
    /// on the [`PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX`] delimiter
    /// - mirrors Java `resolveSaSessionId`. Returns `None` if the delimiter is
    /// absent or at the start (no SA prefix).
    pub fn resolve_sa_session_id(delegate_session_id: &str) -> Option<String> {
        if delegate_session_id.trim().is_empty() {
            return None;
        }
        let idx = delegate_session_id.find(PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX)?;
        if idx == 0 {
            return None;
        }
        Some(delegate_session_id[..idx].to_string())
    }

    /// Extract the remote agent id (the segment after the delegate infix) -
    /// mirrors Java `resolveRemoteAgentId`. Returns `None` if the delimiter is
    /// absent or at the end (no agent suffix).
    pub fn resolve_remote_agent_id(delegate_session_id: &str) -> Option<String> {
        if delegate_session_id.trim().is_empty() {
            return None;
        }
        let infix = PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX;
        let idx = delegate_session_id.find(infix)?;
        let start = idx + infix.len();
        if start >= delegate_session_id.len() {
            return None;
        }
        Some(delegate_session_id[start..].to_string())
    }
}

fn opt_to_value(s: &Option<String>) -> Value {
    match s {
        Some(v) => Value::String(v.clone()),
        None => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_splits_delegate_session() {
        let id = "sa-123:delegate:agent-9";
        assert_eq!(
            AsyncDelegationBridge::resolve_sa_session_id(id),
            Some("sa-123".into())
        );
        assert_eq!(
            AsyncDelegationBridge::resolve_remote_agent_id(id),
            Some("agent-9".into())
        );
    }

    #[test]
    fn resolve_returns_none_for_edge_cases() {
        // infix at start -> no SA prefix
        assert_eq!(
            AsyncDelegationBridge::resolve_sa_session_id(":delegate:agent"),
            None
        );
        // infix at end -> no agent suffix
        assert_eq!(
            AsyncDelegationBridge::resolve_remote_agent_id("sa:delegate:"),
            None
        );
        // no infix
        assert_eq!(
            AsyncDelegationBridge::resolve_sa_session_id("no-infix"),
            None
        );
    }

    #[test]
    fn is_delegated_requires_both_ids() {
        let mut b = AsyncDelegationBridge::default();
        assert!(!b.is_delegated());
        b.sa_session_id = Some("sa".into());
        assert!(!b.is_delegated());
        b.delegate_session_id = Some("  ".into());
        assert!(!b.is_delegated());
        b.delegate_session_id = Some("ds".into());
        assert!(b.is_delegated());
    }

    #[test]
    fn to_map_includes_nulls() {
        let b = AsyncDelegationBridge {
            sa_session_id: Some("sa".into()),
            ..Default::default()
        };
        let m = b.to_map();
        assert_eq!(m["sa_session_id"], Value::String("sa".into()));
        assert_eq!(m["delegate_session_id"], Value::Null);
    }
}
