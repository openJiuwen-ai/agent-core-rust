//! `ReActAgent` registry — maps `agent_id` to live `ReActAgent` instances.
//!
//! 2026-11-01（C06）从 `duplexagent/agent_registry.rs` 三拆而来：注册表随所存
//! 类型归属，本半只认 `ReActAgent`（原文件里同列了 controller / duplex 两半）。
//! 语义与原实现逐字一致（两份 `OnceLock` 各自独立，无跨表耦合）。
//!
//! 对外路径：`openjiuwen_core::agents::agent_registry::{…}`（门面在
//! `src/agents.rs`，条目随 `react_agent` 刀门控）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::react_agent::ReActAgent;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_base::agent_card::AgentCard;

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
}
