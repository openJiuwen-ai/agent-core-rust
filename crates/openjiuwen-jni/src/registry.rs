use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openjiuwen_core::duplexagent::react::react_controller_agent::DuplexReActAgent;
use openjiuwen_core::single_agent::controller_agent::ControllerAgent;
use openjiuwen_core::single_agent::react_agent::ReActAgent;

lazy_static::lazy_static! {
    pub static ref REACT_AGENT_REGISTRY: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    pub static ref CONTROLLER_AGENT_REGISTRY: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ControllerAgent>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    pub static ref DUPLEX_REACT_AGENT_REGISTRY: Arc<Mutex<HashMap<String, Arc<DuplexReActAgent>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

pub fn register_react_agent(id: &str, agent: ReActAgent) {
    let mut registry = REACT_AGENT_REGISTRY.lock().unwrap();
    registry.insert(id.to_string(), Arc::new(tokio::sync::Mutex::new(agent)));
}

pub fn get_react_agent(id: &str) -> Option<Arc<tokio::sync::Mutex<ReActAgent>>> {
    let registry = REACT_AGENT_REGISTRY.lock().unwrap();
    registry.get(id).cloned()
}

pub fn remove_react_agent(id: &str) -> bool {
    let mut registry = REACT_AGENT_REGISTRY.lock().unwrap();
    registry.remove(id).is_some()
}

pub fn register_controller_agent(id: &str, agent: ControllerAgent) {
    let mut registry = CONTROLLER_AGENT_REGISTRY.lock().unwrap();
    registry.insert(id.to_string(), Arc::new(tokio::sync::Mutex::new(agent)));
}

pub fn get_controller_agent(id: &str) -> Option<Arc<tokio::sync::Mutex<ControllerAgent>>> {
    let registry = CONTROLLER_AGENT_REGISTRY.lock().unwrap();
    registry.get(id).cloned()
}

pub fn remove_controller_agent(id: &str) -> bool {
    let mut registry = CONTROLLER_AGENT_REGISTRY.lock().unwrap();
    registry.remove(id).is_some()
}

/// Register a duplex `DuplexReActAgent`. The duplex `new` returns
/// `Arc<Self>` (the host back-ref `init` requires the `Arc`-shared owner, with
/// the executor/handler holding `Weak` downgrades so the strong count stays 1).
/// We store the `Arc` directly - no inner `Mutex`: the hot path
/// (`invoke`/`stream`/`get_config`) uses `&self` methods on a cloned `Arc`
/// (shared refs only; background weak-upgrades also yield `&`, so no aliasing).
/// Only `configure` needs `&mut`, served by [`take_duplex_react_agent`] +
/// `Arc::get_mut` + re-insert (setup-time, no background tasks running).
pub fn register_duplex_react_agent(id: &str, agent: Arc<DuplexReActAgent>) {
    let mut registry = DUPLEX_REACT_AGENT_REGISTRY.lock().unwrap();
    registry.insert(id.to_string(), agent);
}

pub fn get_duplex_react_agent(id: &str) -> Option<Arc<DuplexReActAgent>> {
    let registry = DUPLEX_REACT_AGENT_REGISTRY.lock().unwrap();
    registry.get(id).cloned()
}

/// Snapshot of all registered duplex agents (for session_id → live session lookup).
pub fn list_duplex_react_agents() -> Vec<Arc<DuplexReActAgent>> {
    let registry = DUPLEX_REACT_AGENT_REGISTRY.lock().unwrap();
    registry.values().cloned().collect()
}

/// Remove and return the agent `Arc` (for `configure`: take it out so the
/// strong count drops to 1, `Arc::get_mut` yields `&mut`, run the async
/// `configure`, then re-`register`).
pub fn take_duplex_react_agent(id: &str) -> Option<Arc<DuplexReActAgent>> {
    let mut registry = DUPLEX_REACT_AGENT_REGISTRY.lock().unwrap();
    registry.remove(id)
}

pub fn remove_duplex_react_agent(id: &str) -> bool {
    let mut registry = DUPLEX_REACT_AGENT_REGISTRY.lock().unwrap();
    registry.remove(id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::controller::config::ControllerConfig;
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
    fn controller_agent_registry_roundtrip() {
        let agent = ControllerAgent::new(
            AgentCard::new("ctrl1", "CtrlAgent", "test"),
            ControllerConfig::default(),
        );
        register_controller_agent("ctrl1", agent);
        assert!(get_controller_agent("ctrl1").is_some());
        assert!(remove_controller_agent("ctrl1"));
        assert!(get_controller_agent("ctrl1").is_none());
    }
}
