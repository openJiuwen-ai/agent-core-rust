//! `DuplexReActAgent` registry — maps `agent_id` to live duplex host agents.
//!
//! Mirrors Java `com.openjiuwen.extensions.a2a.server.registry.AgentRegistry`
//! by capability equivalence: Java's interface registers the published agent
//! card into an *external* registry, which rust has no concept of — the rust
//! registry is the internal lookup table the server resolves agents through
//! (report: "rust 无外部注册概念…能力等价"). Java `AgentRegistryService`'s
//! rust mirror lives beside the a2a server registry (`agent_registry_service`).
//!
//! Sunk from `openjiuwen-jni/src/registry.rs` (path ② of the A2A alignment):
//! the registry stores core types and the A2A server executor (`RustA2aExecutor`,
//! now in `openjiuwen_a2a_agent_executor.rs`) resolves agents through it, so the
//! registry belongs in core and the JNI layer only forwards native
//! registrations here.
//!
//! 2026-11-01（C06）三拆：`ReActAgent` 与本文件原来的 controller 两半已分别
//! 迁到 `react_agent/agent_registry.rs` 与 `controller_agent/agent_registry.rs`
//! （注册表随所存类型归属），本文件只留 duplex 半边，随既有 `duplex_agent` 刀。
//! 对外路径不变：`openjiuwen_core::duplexagent::agent_registry::{…}`。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::duplexagent::duplex_react_agent::DuplexReActAgent;

fn duplex_registry() -> &'static Mutex<HashMap<String, Arc<DuplexReActAgent>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<DuplexReActAgent>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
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
