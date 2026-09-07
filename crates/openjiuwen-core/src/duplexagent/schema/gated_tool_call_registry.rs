//! Session-keyed registry of gated tool calls.
//! Mirrors Java `GatedToolCallRegistry` (1:1 file mirror). The Java
//! `ConcurrentHashMap`-backed registry is ported as a struct holding a
//! `RwLock<HashMap<..>>` (matching the crate's existing concurrent-map idiom)
//! injected by the controller/agent rather than a global static.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use super::gated_tool_call::GatedToolCall;
use super::gated_tool_call_status::GatedToolCallStatus;

/// Session-keyed registry of gated tool calls - mirrors Java
/// `GatedToolCallRegistry`. Outer map keyed by session id, inner by call id.
#[derive(Debug, Default)]
pub struct GatedToolCallRegistry {
    inner: RwLock<HashMap<String, HashMap<String, GatedToolCall>>>,
}

impl GatedToolCallRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Park a gated call. Status is normalized to `Waiting` unless already
    /// `Approved` (mirrors Java `park`).
    pub fn park(&self, session_id: &str, mut gated: GatedToolCall) {
        if session_id.trim().is_empty() || gated.call_id.trim().is_empty() {
            return;
        }
        if gated.status != GatedToolCallStatus::Approved {
            gated.status = GatedToolCallStatus::Waiting;
        }
        let mut map = self.inner.write().unwrap();
        map.entry(session_id.to_string())
            .or_default()
            .insert(gated.call_id.clone(), gated);
    }

    /// Atomically mark a parked call `Approved`.
    pub fn approve(&self, session_id: &str, call_id: &str) {
        let mut map = self.inner.write().unwrap();
        if let Some(inner) = map.get_mut(session_id) {
            if let Some(g) = inner.get_mut(call_id) {
                g.status = GatedToolCallStatus::Approved;
            }
        }
    }

    /// Mark a parked call `Background` (does not downgrade `Approved`).
    pub fn mark_background(&self, session_id: &str, call_id: &str) {
        let mut map = self.inner.write().unwrap();
        if let Some(inner) = map.get_mut(session_id) {
            if let Some(g) = inner.get_mut(call_id) {
                if g.status != GatedToolCallStatus::Approved {
                    g.status = GatedToolCallStatus::Background;
                }
            }
        }
    }

    /// Remove a completed call; drops the inner map if empty (mirrors Java
    /// `complete`).
    pub fn complete(&self, session_id: &str, call_id: &str) {
        let mut map = self.inner.write().unwrap();
        if let Some(inner) = map.get_mut(session_id) {
            inner.remove(call_id);
            if inner.is_empty() {
                map.remove(session_id);
            }
        }
    }

    pub fn get(&self, session_id: &str, call_id: &str) -> Option<GatedToolCall> {
        let map = self.inner.read().unwrap();
        map.get(session_id)?.get(call_id).cloned()
    }

    pub fn is_gated(&self, session_id: &str, call_id: &str) -> bool {
        self.get(session_id, call_id).is_some()
    }
    pub fn is_waiting(&self, session_id: &str, call_id: &str) -> bool {
        self.get(session_id, call_id)
            .map_or(false, |g| g.is_waiting())
    }
    pub fn is_approved(&self, session_id: &str, call_id: &str) -> bool {
        self.get(session_id, call_id)
            .map_or(false, |g| g.is_approved())
    }

    /// Whether a call may execute: `true` when not gated, else only if
    /// approved (mirrors Java `mayExecute` default-allow semantic).
    pub fn may_execute(&self, session_id: &str, call_id: &str) -> bool {
        match self.get(session_id, call_id) {
            None => true,
            Some(g) => g.is_approved(),
        }
    }

    /// Snapshot of all gated calls for a session.
    pub fn list(&self, session_id: &str) -> Vec<GatedToolCall> {
        let map = self.inner.read().unwrap();
        map.get(session_id)
            .map_or(Vec::new(), |inner| inner.values().cloned().collect())
    }

    pub fn list_waiting_for_host(
        &self,
        session_id: &str,
        host_task_id: &str,
    ) -> Vec<GatedToolCall> {
        if host_task_id.trim().is_empty() {
            return Vec::new();
        }
        self.list(session_id)
            .into_iter()
            .filter(|g| g.is_waiting() && g.host_task_id.as_deref() == Some(host_task_id))
            .collect()
    }
    pub fn has_waiting_for_host(&self, session_id: &str, host_task_id: &str) -> bool {
        !self
            .list_waiting_for_host(session_id, host_task_id)
            .is_empty()
    }
    pub fn list_approved_for_host(
        &self,
        session_id: &str,
        host_task_id: &str,
    ) -> Vec<GatedToolCall> {
        if host_task_id.trim().is_empty() {
            return Vec::new();
        }
        self.list(session_id)
            .into_iter()
            .filter(|g| g.is_approved() && g.host_task_id.as_deref() == Some(host_task_id))
            .collect()
    }
    pub fn list_resumable(&self, session_id: &str) -> Vec<GatedToolCall> {
        self.list(session_id)
            .into_iter()
            .filter(|g| g.is_resumable())
            .collect()
    }

    pub fn clear_session(&self, session_id: &str) {
        self.inner.write().unwrap().remove(session_id);
    }
}

/// Process-wide default registry (mirrors Java's static singleton). Prefer
/// injecting a [`GatedToolCallRegistry`] via the controller/agent; this is
/// kept for transitional call sites.
pub fn default_registry() -> &'static GatedToolCallRegistry {
    static REGISTRY: OnceLock<GatedToolCallRegistry> = OnceLock::new();
    REGISTRY.get_or_init(GatedToolCallRegistry::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_park_normalize_and_approve() {
        let reg = GatedToolCallRegistry::new();
        let mut g = GatedToolCall::new("c1");
        g.status = GatedToolCallStatus::Background;
        reg.park("s1", g);
        // Background coerced to Waiting on park
        assert!(reg.is_waiting("s1", "c1"));
        reg.approve("s1", "c1");
        assert!(reg.is_approved("s1", "c1"));
        assert!(reg.may_execute("s1", "c1"));
        // not gated -> allowed
        assert!(reg.may_execute("s1", "unknown"));
        reg.complete("s1", "c1");
        assert!(!reg.is_gated("s1", "c1"));
    }
}
