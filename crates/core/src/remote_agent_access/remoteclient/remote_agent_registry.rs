//! Process-wide remote-agent registry: `agentId → Arc<dyn A2aCapableRemoteAgent>`.
//!
//! Mirrors the Java `Runner.resourceMgr()` agent registry (the demo registers
//! `A2aCapableRemoteAgent.streaming(...)` into `RemoteAgentRegistry`). The JNI
//! host mirrors each constructed facade here (`nativeCreate` registers /
//! `nativeDestroy` unregisters) so the Rust direct-drive dispatch
//! (`remote_a2a_tool_executor`) can look the agent up by card id without a
//! `JniCallbackTool` round-trip. A registry miss falls back to the Java
//! dispatch path, which materializes the lazy supplier and (re)registers here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::A2aCapableRemoteAgent;

fn registry() -> &'static Mutex<HashMap<String, Arc<dyn A2aCapableRemoteAgent>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<dyn A2aCapableRemoteAgent>>>> =
        OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Register (or replace) a remote agent facade under its agent id.
pub fn register_remote_agent(agent_id: &str, agent: Arc<dyn A2aCapableRemoteAgent>) {
    let key = agent_id.trim().to_string();
    if key.is_empty() {
        return;
    }
    if let Ok(mut map) = registry().lock() {
        map.insert(key, agent);
    }
}

/// Look up a remote agent facade by agent id.
pub fn get_remote_agent(agent_id: &str) -> Option<Arc<dyn A2aCapableRemoteAgent>> {
    let key = agent_id.trim();
    if key.is_empty() {
        return None;
    }
    registry().lock().ok().and_then(|m| m.get(key).cloned())
}

/// Remove a remote agent facade by agent id.
pub fn unregister_remote_agent(agent_id: &str) {
    let key = agent_id.trim();
    if key.is_empty() {
        return;
    }
    if let Ok(mut map) = registry().lock() {
        map.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::common::exception::BaseError;
    use crate::remote_agent_access::remoteclient::{RemoteInvokeResult, RemoteStreamFrame};

    struct FakeAgent;
    #[async_trait::async_trait]
    impl A2aCapableRemoteAgent for FakeAgent {
        fn agent_id(&self) -> &str {
            "fake"
        }
        fn is_streaming_enabled(&self) -> bool {
            true
        }
        async fn invoke(
            &self,
            _inputs: HashMap<String, serde_json::Value>,
            _timeout_seconds: f64,
        ) -> Result<RemoteInvokeResult, BaseError> {
            Ok(HashMap::new())
        }
        async fn invoke_streaming(
            &self,
            _inputs: HashMap<String, serde_json::Value>,
            _sink: futures::channel::mpsc::Sender<RemoteStreamFrame>,
        ) -> Result<RemoteInvokeResult, BaseError> {
            Ok(HashMap::new())
        }
        async fn cancel_remote_task(&self, _task_id: &str) -> Result<bool, BaseError> {
            Ok(false)
        }
        async fn stop(&self) -> Result<(), BaseError> {
            Ok(())
        }
    }

    #[test]
    fn register_lookup_unregister_roundtrip() {
        let agent: Arc<dyn A2aCapableRemoteAgent> = Arc::new(FakeAgent);
        register_remote_agent("navi-agent", agent.clone());
        assert!(get_remote_agent("navi-agent").is_some());
        // Blank ids never register (mirrors Java getAgent(null) → null).
        register_remote_agent("  ", agent);
        assert!(get_remote_agent("").is_none());
        unregister_remote_agent("navi-agent");
        assert!(get_remote_agent("navi-agent").is_none());
    }
}
