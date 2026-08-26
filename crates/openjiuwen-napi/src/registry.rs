//! Agent registry — maps agent-id strings to live agent handles.
//!
//! Mirrors `crates/openjiuwen-jni/src/registry.rs:8-30` verbatim (M2 scope:
//! ReAct only — the controller/duplex registries are M4+). The shape is
//! load-bearing:
//!
//! - Outer `Arc<Mutex<HashMap<…>>>` — the registry handle, lockable cheaply.
//! - Inner value `Arc<tokio::sync::Mutex<ReActAgent>>` — a **tokio** mutex, NOT
//!   `std::sync::Mutex`. The agent is locked inside `.await` calls in
//!   `invoke` (`react_agent.rs`); a std mutex would deadlock or panic across
//!   an `.await` boundary. Sync methods (`configure`/`getCard`/`addTool`) use
//!   `blocking_lock()` on this same tokio mutex, which is safe from a
//!   non-async context.
//!
//! Two-stage locking: `get_react_agent` clones the inner `Arc` out under the
//! registry lock, then drops it — the caller locks the tokio mutex
//! separately, so the registry lock is never held across an `.await`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openjiuwen_core::single_agent::controller_agent::ControllerAgent;
use openjiuwen_core::single_agent::react_agent::ReActAgent;

lazy_static::lazy_static! {
    /// ReAct agent registry. Keyed by agent id (the string returned by
    /// `createReActAgent`). One entry per live agent; `destroy` removes it.
    pub static ref REACT_AGENT_REGISTRY: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>> =
        Arc::new(Mutex::new(HashMap::new()));

    /// Controller agent registry (M4). Same keying/shape as the ReAct registry —
    /// the controller agent is also locked across `.await` in `invoke`, so the
    /// inner lock is a `tokio::sync::Mutex` (not `std`). Mirrors
    /// `crates/openjiuwen-jni/src/registry.rs:11-12`.
    pub static ref CONTROLLER_AGENT_REGISTRY: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ControllerAgent>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

/// Register a ReAct agent under `id`. Moves the agent in, wrapping it in an
/// `Arc<tokio::sync::Mutex<…>>`. Overwrites any prior entry with the same id.
///
/// `dead_code` on non-ohos: the only non-test consumer is the ohos-gated
/// `react_agent::napi_callbacks` module; host tests exercise the roundtrip.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn register_react_agent(id: &str, agent: ReActAgent) {
    let mut registry = REACT_AGENT_REGISTRY.lock().unwrap();
    registry.insert(id.to_string(), Arc::new(tokio::sync::Mutex::new(agent)));
}

/// Look up a ReAct agent by id. Clones the inner `Arc` out (cheap) under the
/// registry lock, then drops the lock — the caller locks the tokio mutex
/// separately. Returns `None` if no agent is registered under `id`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn get_react_agent(id: &str) -> Option<Arc<tokio::sync::Mutex<ReActAgent>>> {
    let registry = REACT_AGENT_REGISTRY.lock().unwrap();
    registry.get(id).cloned()
}

/// Remove a ReAct agent from the registry. Returns `true` if an entry was
/// removed, `false` if none existed under `id` (destroy is idempotent).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn remove_react_agent(id: &str) -> bool {
    let mut registry = REACT_AGENT_REGISTRY.lock().unwrap();
    registry.remove(id).is_some()
}

/// Register a controller agent under `id`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn register_controller_agent(id: &str, agent: ControllerAgent) {
    let mut registry = CONTROLLER_AGENT_REGISTRY.lock().unwrap();
    registry.insert(id.to_string(), Arc::new(tokio::sync::Mutex::new(agent)));
}

/// Look up a controller agent by id.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn get_controller_agent(id: &str) -> Option<Arc<tokio::sync::Mutex<ControllerAgent>>> {
    let registry = CONTROLLER_AGENT_REGISTRY.lock().unwrap();
    registry.get(id).cloned()
}

/// Remove a controller agent by id.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn remove_controller_agent(id: &str) -> bool {
    let mut registry = CONTROLLER_AGENT_REGISTRY.lock().unwrap();
    registry.remove(id).is_some()
}

/// Clear every ReAct agent from the registry (env-teardown cleanup hook,
/// 7.4). Drops the stored `Arc<tokio::sync::Mutex<ReActAgent>>` values — the
/// agent `Drop` impls run here (sync drop; the tokio runtime is process-
/// global so any Drop that needs it still finds it alive). Returns the count
/// cleared (for trace). Idempotent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn clear_react_agent_registry() -> usize {
    let mut registry = REACT_AGENT_REGISTRY.lock().unwrap();
    let n = registry.len();
    registry.clear();
    n
}

/// Clear every controller agent from the registry (env-teardown cleanup hook,
/// 7.4). Same drop semantics as `clear_react_agent_registry`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn clear_controller_agent_registry() -> usize {
    let mut registry = CONTROLLER_AGENT_REGISTRY.lock().unwrap();
    let n = registry.len();
    registry.clear();
    n
}

// ============================================================
// Host tests — pure Rust, no NAPI runtime. Mirrors
// `crates/openjiuwen-jni/src/registry.rs:90-96` (react roundtrip).
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::single_agent::agent_card::AgentCard;

    #[test]
    fn react_agent_registry_roundtrip() {
        let agent = ReActAgent::new(AgentCard::new("test1", "TestAgent", "test"));
        register_react_agent("test1", agent);
        assert!(get_react_agent("test1").is_some());
        assert!(remove_react_agent("test1"));
        assert!(get_react_agent("test1").is_none());
    }

    #[test]
    fn remove_missing_agent_is_idempotent_false() {
        // destroy must be idempotent: removing a never-registered id returns
        // false (not an error). This is the contract `native_destroy` relies
        // on (it discards the bool).
        assert!(!remove_react_agent("never-registered-id"));
    }

    #[test]
    fn register_overwrites_prior_entry() {
        // Re-registering under the same id replaces the prior agent (the
        // registry is a HashMap, insert-overwrites). The old Arc is dropped
        // if no other handle holds it.
        let a = ReActAgent::new(AgentCard::new("dup", "A", "test"));
        register_react_agent("dup", a);
        let first = get_react_agent("dup").unwrap();
        let b = ReActAgent::new(AgentCard::new("dup", "B", "test"));
        register_react_agent("dup", b);
        let second = get_react_agent("dup").unwrap();
        // Two distinct Arcs after the overwrite (first still points at the
        // old agent; second at the new one).
        assert!(!Arc::ptr_eq(&first, &second));
        remove_react_agent("dup");
    }
}
