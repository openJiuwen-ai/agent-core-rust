//! Async delegation bridge: links a host (SA) session to a delegated child
//! session / remote agent, indexed by MCP task id and delegate session id.
//!
//! Mirrors Java `AsyncDelegationBridge` (immutable value object) and
//! `AsyncDelegationBridgeRegistry` (process-wide `ConcurrentHashMap`-backed
//! registry). The registry is ported as a struct holding two
//! `RwLock<HashMap>` indexes; a process-wide singleton is exposed via
//! [`default_registry`] (matching the other schema registries), with
//! [`AsyncDelegationBridgeRegistry::new`] available for scoped/test use.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::keys::PendingRemoteDelegationKeys;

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

/// Process-wide registry linking MCP async task ids / delegate sessions to SA
/// delegation context - mirrors Java `AsyncDelegationBridgeRegistry`.
pub struct AsyncDelegationBridgeRegistry {
    inner: RwLock<RegistryInner>,
}

struct RegistryInner {
    by_mcp_task_id: HashMap<String, AsyncDelegationBridge>,
    by_delegate_session: HashMap<String, AsyncDelegationBridge>,
}

impl AsyncDelegationBridgeRegistry {
    /// Create an independent registry instance (for scoped/test use; production
    /// should use [`default_registry`]).
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(RegistryInner {
                by_mcp_task_id: HashMap::new(),
                by_delegate_session: HashMap::new(),
            }),
        }
    }

    /// Register a bridge under its MCP task id (and delegate session id when
    /// present). No-op when the bridge lacks a non-blank MCP task id - mirrors
    /// Java `register`.
    pub fn register(&self, bridge: &AsyncDelegationBridge) {
        let mcp = bridge
            .mcp_task_id
            .as_deref()
            .filter(|s| !s.trim().is_empty());
        let mcp = match mcp {
            Some(m) => m,
            None => return,
        };
        let mut g = self.inner.write().unwrap();
        g.by_mcp_task_id.insert(mcp.to_string(), bridge.clone());
        if let Some(ds) = bridge
            .delegate_session_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            g.by_delegate_session.insert(ds.to_string(), bridge.clone());
        }
    }

    /// Look up a bridge by MCP task id - mirrors Java `getByMcpTaskId`.
    pub fn get_by_mcp_task_id(&self, mcp_task_id: &str) -> Option<AsyncDelegationBridge> {
        if mcp_task_id.trim().is_empty() {
            return None;
        }
        self.inner
            .read()
            .unwrap()
            .by_mcp_task_id
            .get(mcp_task_id)
            .cloned()
    }

    /// Look up a bridge by delegate session id - mirrors Java
    /// `getByDelegateSessionId`.
    pub fn get_by_delegate_session_id(
        &self,
        delegate_session_id: &str,
    ) -> Option<AsyncDelegationBridge> {
        if delegate_session_id.trim().is_empty() {
            return None;
        }
        self.inner
            .read()
            .unwrap()
            .by_delegate_session
            .get(delegate_session_id)
            .cloned()
    }

    /// Whether any bridge still points at `a2a_task_id` (stream should stay
    /// open for progress/terminal MCP stages) - mirrors Java
    /// `hasBridgeForA2aTaskId`.
    pub fn has_bridge_for_a2a_task_id(&self, a2a_task_id: &str) -> bool {
        if a2a_task_id.trim().is_empty() {
            return false;
        }
        self.inner
            .read()
            .unwrap()
            .by_mcp_task_id
            .values()
            .any(|b| b.a2a_task_id.as_deref() == Some(a2a_task_id))
    }

    /// Resolve the live A2A host on `delegate_session_id` when an older
    /// `superseded_mcp_task_id` was cancelled - returns the newer bridge's
    /// task id, or `None` when the live bridge is the superseded one itself -
    /// mirrors Java `resolveLiveA2aTaskId`.
    pub fn resolve_live_a2a_task_id(
        &self,
        delegate_session_id: &str,
        superseded_mcp_task_id: Option<&str>,
    ) -> Option<String> {
        let live = self.get_by_delegate_session_id(delegate_session_id)?;
        let a2a = live
            .a2a_task_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())?;
        if let Some(sup) = superseded_mcp_task_id {
            if live.mcp_task_id.as_deref() == Some(sup) {
                return None;
            }
        }
        Some(a2a.to_string())
    }

    /// Remove the bridge for `mcp_task_id` from both indexes (conditional
    /// remove on the delegate index, matching Java's `remove(key, value)`) -
    /// mirrors Java `remove`.
    pub fn remove(&self, mcp_task_id: &str) {
        if mcp_task_id.trim().is_empty() {
            return;
        }
        let mut g = self.inner.write().unwrap();
        if let Some(removed) = g.by_mcp_task_id.remove(mcp_task_id) {
            if let Some(ds) = removed.delegate_session_id.as_deref() {
                if g.by_delegate_session.get(ds) == Some(&removed) {
                    g.by_delegate_session.remove(ds);
                }
            }
        }
    }

    /// Clear all entries - test only, mirrors Java `clearForTests`.
    pub fn clear_for_tests(&self) {
        let mut g = self.inner.write().unwrap();
        g.by_mcp_task_id.clear();
        g.by_delegate_session.clear();
    }
}

impl Default for AsyncDelegationBridgeRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Process-wide singleton registry - mirrors Java's static maps.
pub fn default_registry() -> &'static AsyncDelegationBridgeRegistry {
    static R: OnceLock<AsyncDelegationBridgeRegistry> = OnceLock::new();
    R.get_or_init(AsyncDelegationBridgeRegistry::new)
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

    #[test]
    fn registry_register_and_lookup() {
        let r = AsyncDelegationBridgeRegistry::new();
        let b = AsyncDelegationBridge {
            sa_session_id: Some("sa".into()),
            delegate_session_id: Some("ds".into()),
            mcp_task_id: Some("m1".into()),
            a2a_task_id: Some("a1".into()),
            ..Default::default()
        };
        r.register(&b);
        assert_eq!(
            r.get_by_mcp_task_id("m1").unwrap().a2a_task_id,
            Some("a1".into())
        );
        assert_eq!(
            r.get_by_delegate_session_id("ds").unwrap().mcp_task_id,
            Some("m1".into())
        );
        assert!(r.has_bridge_for_a2a_task_id("a1"));
        assert!(!r.has_bridge_for_a2a_task_id("a2"));
    }

    #[test]
    fn registry_resolve_live_skips_superseded() {
        let r = AsyncDelegationBridgeRegistry::new();
        let b = AsyncDelegationBridge {
            delegate_session_id: Some("ds".into()),
            mcp_task_id: Some("m1".into()),
            a2a_task_id: Some("a1".into()),
            ..Default::default()
        };
        r.register(&b);
        // live bridge IS the superseded one -> None
        assert_eq!(r.resolve_live_a2a_task_id("ds", Some("m1")), None);
        // different superseded -> live a2a
        assert_eq!(
            r.resolve_live_a2a_task_id("ds", Some("m0")),
            Some("a1".into())
        );
        assert_eq!(r.resolve_live_a2a_task_id("ds", None), Some("a1".into()));
    }

    #[test]
    fn registry_remove_clears_both_indexes() {
        let r = AsyncDelegationBridgeRegistry::new();
        let b = AsyncDelegationBridge {
            delegate_session_id: Some("ds".into()),
            mcp_task_id: Some("m1".into()),
            ..Default::default()
        };
        r.register(&b);
        r.remove("m1");
        assert!(r.get_by_mcp_task_id("m1").is_none());
        assert!(r.get_by_delegate_session_id("ds").is_none());
    }

    #[test]
    fn registry_register_skips_blank_mcp() {
        let r = AsyncDelegationBridgeRegistry::new();
        let b = AsyncDelegationBridge {
            delegate_session_id: Some("ds".into()),
            mcp_task_id: Some("   ".into()),
            ..Default::default()
        };
        r.register(&b);
        assert!(r.get_by_delegate_session_id("ds").is_none());
    }
}
