use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openjiuwen_core::single_agent::react_agent::ReActAgent;
use openjiuwen_core::single_agent::controller_agent::ControllerAgent;

lazy_static::lazy_static! {
    pub static ref REACT_AGENT_REGISTRY: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    pub static ref CONTROLLER_AGENT_REGISTRY: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ControllerAgent>>>>> =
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

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::single_agent::card::AgentCard;
    use openjiuwen_core::controller::config::ControllerConfig;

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
        let agent = ControllerAgent::new(AgentCard::new("ctrl1", "CtrlAgent", "test"), ControllerConfig::default());
        register_controller_agent("ctrl1", agent);
        assert!(get_controller_agent("ctrl1").is_some());
        assert!(remove_controller_agent("ctrl1"));
        assert!(get_controller_agent("ctrl1").is_none());
    }
}
