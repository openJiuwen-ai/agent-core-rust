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

type ReActAgentHandle = Arc<tokio::sync::Mutex<ReActAgent>>;

#[derive(Default)]
struct ReActAgentRegistry {
    by_public_id: HashMap<String, (String, ReActAgentHandle)>,
    by_instance_id: HashMap<String, (String, ReActAgentHandle)>,
}

fn react_registry() -> &'static Mutex<ReActAgentRegistry> {
    static REGISTRY: OnceLock<Mutex<ReActAgentRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(ReActAgentRegistry::default()))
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

/// Register a ReAct agent if its public id is not already in use.
pub fn register_react_agent(id: &str, agent: ReActAgent) -> Result<(String, ReActAgentHandle), ()> {
    let mut registry = react_registry().lock().unwrap();
    if registry.by_public_id.contains_key(id) {
        return Err(());
    }
    let handle = Arc::new(tokio::sync::Mutex::new(agent));
    let instance_id = uuid::Uuid::new_v4().to_string();
    registry
        .by_public_id
        .insert(id.to_string(), (instance_id.clone(), handle.clone()));
    registry
        .by_instance_id
        .insert(instance_id.clone(), (id.to_string(), handle.clone()));
    Ok((instance_id, handle))
}

pub fn get_react_agent(id: &str) -> Option<Arc<tokio::sync::Mutex<ReActAgent>>> {
    let registry = react_registry().lock().unwrap();
    registry
        .by_public_id
        .get(id)
        .map(|(_, handle)| handle.clone())
}

pub fn get_react_agent_instance(id: &str) -> Option<ReActAgentHandle> {
    let registry = react_registry().lock().unwrap();
    registry
        .by_instance_id
        .get(id)
        .map(|(_, handle)| handle.clone())
}

pub fn remove_react_agent(id: &str) -> bool {
    take_react_agent(id).is_some()
}

/// Remove a ReAct agent from the registry and return the exact instance.
///
/// Callers that need to finish instance-scoped cleanup should take the agent
/// before awaiting on its mutex. This prevents new lookups from entering while
/// cleanup drains work already using the instance.
pub fn take_react_agent(id: &str) -> Option<Arc<tokio::sync::Mutex<ReActAgent>>> {
    let mut registry = react_registry().lock().unwrap();
    let (instance_id, handle) = registry.by_public_id.remove(id)?;
    registry.by_instance_id.remove(&instance_id);
    Some(handle)
}

/// Remove the agent owned by one JNI wrapper without affecting another
/// instance that may later reuse the same public card id.
pub fn take_react_agent_instance(id: &str) -> Option<ReActAgentHandle> {
    let mut registry = react_registry().lock().unwrap();
    let (public_id, handle) = registry.by_instance_id.remove(id)?;
    if registry
        .by_public_id
        .get(&public_id)
        .is_some_and(|(instance_id, registered)| {
            instance_id == id && Arc::ptr_eq(registered, &handle)
        })
    {
        registry.by_public_id.remove(&public_id);
    }
    Some(handle)
}

/// Remove the public-id entry only when it still points to the supplied instance.
pub fn take_react_agent_if_matches(
    id: &str,
    expected: &Arc<tokio::sync::Mutex<ReActAgent>>,
) -> Option<Arc<tokio::sync::Mutex<ReActAgent>>> {
    let mut registry = react_registry().lock().unwrap();
    if registry
        .by_public_id
        .get(id)
        .is_some_and(|(_, registered)| Arc::ptr_eq(registered, expected))
    {
        let (instance_id, handle) = registry.by_public_id.remove(id).expect("entry checked");
        registry.by_instance_id.remove(&instance_id);
        Some(handle)
    } else {
        None
    }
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
        assert!(register_react_agent("test1", agent).is_ok());
        assert!(get_react_agent("test1").is_some());
        assert!(remove_react_agent("test1"));
        assert!(get_react_agent("test1").is_none());
    }

    #[test]
    fn take_react_agent_returns_removed_instance() {
        let agent = ReActAgent::new(AgentCard::new("take-react", "TestAgent", "test"));
        let (instance_id, handle) = register_react_agent("take-react", agent).unwrap();
        let registered = get_react_agent("take-react").expect("registered agent");
        let taken = take_react_agent("take-react").expect("registered agent");
        assert!(get_react_agent("take-react").is_none());
        assert!(get_react_agent_instance(&instance_id).is_none());
        assert!(Arc::ptr_eq(&handle, &registered));
        assert!(Arc::ptr_eq(&taken, &registered));
    }

    #[test]
    fn duplicate_react_agent_registration_is_rejected() {
        let id = "replace-react";
        let first = ReActAgent::new(AgentCard::new(id, "First", "test"));
        let (_, first_handle) = register_react_agent(id, first).unwrap();

        let second = ReActAgent::new(AgentCard::new(id, "Second", "test"));
        assert!(register_react_agent(id, second).is_err());
        let current = get_react_agent(id).expect("first agent remains registered");
        assert!(Arc::ptr_eq(&first_handle, &current));
        take_react_agent(id);
    }

    #[test]
    fn take_react_agent_if_matches_preserves_reused_id() {
        let id = "conditional-take-react";
        let first = ReActAgent::new(AgentCard::new(id, "First", "test"));
        let (first_id, first_handle) = register_react_agent(id, first).unwrap();
        let removed = take_react_agent_if_matches(id, &first_handle).unwrap();
        assert!(Arc::ptr_eq(&first_handle, &removed));
        assert!(get_react_agent_instance(&first_id).is_none());

        let second = ReActAgent::new(AgentCard::new(id, "Second", "test"));
        let (second_id, second_handle) = register_react_agent(id, second).unwrap();
        assert!(take_react_agent_if_matches(id, &first_handle).is_none());
        assert!(take_react_agent_instance(&first_id).is_none());
        assert!(Arc::ptr_eq(
            &second_handle,
            &get_react_agent(id).expect("second agent remains registered")
        ));
        let taken = take_react_agent_instance(&second_id).expect("second instance removed");
        assert!(Arc::ptr_eq(&taken, &second_handle));
        assert!(get_react_agent(id).is_none());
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
