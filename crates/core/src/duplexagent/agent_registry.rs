//! Agent registry for the A2A server — maps `agent_id` to the Rust agent
//! instances the demo registers via the JNI bridge.
//!
//! Mirrors Java `com.openjiuwen.extensions.a2a.server.registry.AgentRegistry`
//! by capability equivalence: Java's interface registers the published agent
//! card into an *external* registry, which rust has no concept of — the rust
//! registry is the internal lookup table the server resolves agents through
//! (report: "rust 无外部注册概念…能力等价"). Java `AgentRegistryService`'s
//! rust mirror lives beside the a2a server registry (`agent_registry_service`).
//!
//! Sunk from `openjiuwen-jni/src/registry.rs` (path ② of the A2A alignment):
//! the registry stores core types (`DuplexReActAgent` / `ControllerAgent` /
//! `ReActAgent`) and the A2A server executor (`RustA2aExecutor`, now in
//! `openjiuwen_a2a_agent_executor.rs`) resolves agents through it, so the registry belongs in core
//! and the JNI layer only forwards native registrations here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
use crate::single_agent::controller_agent::ControllerAgent;
use crate::single_agent::react_agent::ReActAgent;

fn react_registry() -> &'static Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ReActAgent>>>>> =
        OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn controller_registry() -> &'static Mutex<HashMap<String, Arc<tokio::sync::Mutex<ControllerAgent>>>>
{
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ControllerAgent>>>>> =
        OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn duplex_registry() -> &'static Mutex<HashMap<String, Arc<DuplexReActAgent>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<DuplexReActAgent>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register_react_agent(id: &str, agent: ReActAgent) {
    let mut registry = react_registry().lock().unwrap();
    registry.insert(id.to_string(), Arc::new(tokio::sync::Mutex::new(agent)));
}

pub fn get_react_agent(id: &str) -> Option<Arc<tokio::sync::Mutex<ReActAgent>>> {
    let registry = react_registry().lock().unwrap();
    registry.get(id).cloned()
}

pub fn remove_react_agent(id: &str) -> bool {
    let mut registry = react_registry().lock().unwrap();
    registry.remove(id).is_some()
}

pub fn register_controller_agent(id: &str, agent: ControllerAgent) {
    let mut registry = controller_registry().lock().unwrap();
    registry.insert(id.to_string(), Arc::new(tokio::sync::Mutex::new(agent)));
}

pub fn get_controller_agent(id: &str) -> Option<Arc<tokio::sync::Mutex<ControllerAgent>>> {
    let registry = controller_registry().lock().unwrap();
    registry.get(id).cloned()
}

pub fn remove_controller_agent(id: &str) -> bool {
    let mut registry = controller_registry().lock().unwrap();
    registry.remove(id).is_some()
}

pub fn register_duplex_react_agent(id: &str, agent: Arc<DuplexReActAgent>) {
    let mut registry = duplex_registry().lock().unwrap();
    registry.insert(id.to_string(), agent);
}

pub fn get_duplex_react_agent(id: &str) -> Option<Arc<DuplexReActAgent>> {
    let registry = duplex_registry().lock().unwrap();
    registry.get(id).cloned()
}

pub fn list_duplex_react_agents() -> Vec<Arc<DuplexReActAgent>> {
    let registry = duplex_registry().lock().unwrap();
    registry.values().cloned().collect()
}

pub fn take_duplex_react_agent(id: &str) -> Option<Arc<DuplexReActAgent>> {
    let mut registry = duplex_registry().lock().unwrap();
    registry.remove(id)
}

pub fn remove_duplex_react_agent(id: &str) -> bool {
    let mut registry = duplex_registry().lock().unwrap();
    registry.remove(id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::config::ControllerConfig;
    use crate::single_agent::agent_card::AgentCard;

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

    #[test]
    fn duplex_agent_registry_empty_lookup_returns_none() {
        // DuplexReActAgent::new is async (card + runtime config) — not worth
        // constructing in a registry unit test. Cover the lookup contract on
        // the empty registry; the register path is exercised end-to-end by the
        // JNI duplex_native_create flow.
        assert!(get_duplex_react_agent("navi").is_none());
        assert!(remove_duplex_react_agent("navi") == false);
    }
}
