//! Process-wide registry linking MCP async task ids / delegate sessions to SA
//! delegation context.
//!
//! Mirrors Java `AsyncDelegationBridgeRegistry` (1:1 file mirror — the
//! `ConcurrentHashMap`-backed registry). The bridge value object lives in the
//! sibling [`super::async_delegation_bridge`]. Ported as a struct holding two
//! `RwLock<HashMap>` indexes; a process-wide singleton is exposed via
//! [`default_registry`] (matching the other schema registries), with
//! [`AsyncDelegationBridgeRegistry::new`] available for scoped/test use.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use super::async_delegation_bridge::AsyncDelegationBridge;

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
