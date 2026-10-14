//! Controller agent registry — maps agent-id strings to live controller-agent
//! handles.
//!
//! The `controller_agent` half of the M2 file that used to be `napi_registry.rs`
//! (split at NB5, §15.4 (a): one file one knife). Its sibling
//! `napi_registry_react.rs` rides the `react_agent` knife.
//!
//! Same keying/shape/`dead_code` rationale as the React half, and the same
//! two-stage locking contract (clone the inner `Arc` out under the registry
//! lock, release it, then lock the tokio mutex separately) — the controller
//! agent is likewise locked across `.await` in `invoke`. Mirrors
//! `crates/openjiuwen-jni/src/registry.rs:11-12`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openjiuwen_core::agents::ControllerAgent;

lazy_static::lazy_static! {
    /// Controller agent registry. Keyed by agent id (the string returned by
    /// `controllerCreate`). One entry per live agent; `destroy` removes it.
    pub static ref CONTROLLER_AGENT_REGISTRY: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ControllerAgent>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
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

/// Clear every controller agent from the registry (env-teardown cleanup hook,
/// 7.4). Drops the stored `Arc<tokio::sync::Mutex<ControllerAgent>>` values —
/// the agent `Drop` impls run here (sync drop; the tokio runtime is
/// process-global so any Drop that needs it still finds it alive). Returns the
/// count cleared (for trace). Idempotent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn clear_controller_agent_registry() -> usize {
    let mut registry = CONTROLLER_AGENT_REGISTRY.lock().unwrap();
    let n = registry.len();
    registry.clear();
    n
}
