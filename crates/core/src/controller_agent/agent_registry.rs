//! `ControllerAgent` registry — maps `agent_id` to live `ControllerAgent`
//! instances.
//!
//! 注册表按智能体类型独立维护。这里仅保存 `ControllerAgent` 实例。
//!
//! 对外路径：`openjiuwen_core::agents::agent_registry::{…}`（门面在
//! `src/agents.rs`，条目随 `controller_agent` 刀门控）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::controller_agent::ControllerAgent;

fn controller_registry() -> &'static Mutex<HashMap<String, Arc<tokio::sync::Mutex<ControllerAgent>>>>
{
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ControllerAgent>>>>> =
        OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_base::agent_card::AgentCard;
    use crate::controller::config::ControllerConfig;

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
