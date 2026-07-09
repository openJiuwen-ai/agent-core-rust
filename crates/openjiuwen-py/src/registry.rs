use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use openjiuwen_core::single_agent::react_agent::ReActAgent;

lazy_static::lazy_static! {
    pub static ref AGENT_REGISTRY: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

pub fn register_agent(id: &str, agent: ReActAgent) {
    let mut registry = AGENT_REGISTRY.lock().unwrap();
    registry.insert(id.to_string(), Arc::new(tokio::sync::Mutex::new(agent)));
}

pub fn get_agent(id: &str) -> Option<Arc<tokio::sync::Mutex<ReActAgent>>> {
    let registry = AGENT_REGISTRY.lock().unwrap();
    registry.get(id).cloned()
}

pub fn remove_agent(id: &str) -> bool {
    let mut registry = AGENT_REGISTRY.lock().unwrap();
    registry.remove(id).is_some()
}
