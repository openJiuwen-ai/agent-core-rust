use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::foundation::tool::base::{Tool, ToolCard};
use crate::sys_operation::card::SysOperationCard;
use crate::sys_operation::runtime::SysOperationRuntime;

/// Resource manager — shared process-global state for tool/sys_operation registration.
///
/// In the Python version, `Runner.resource_mgr` is a singleton.
/// In Rust, we use an Arc<RwLock> for thread-safe shared access.
///
/// `sys_operations` stores live `SysOperationRuntime` handles (not just the
/// card JSON) so the PyO3 `SysOperation.fs().read_file()` bridge can call the
/// runtime's async methods directly. The Java/JNI side keeps its own separate
/// `sysOpRegistry` (Java `ConcurrentHashMap<String, SysOperation>` backed by a
/// JNI handle) and never touches this map, so changing the stored type here
/// does not affect Java E2E.
pub struct ResourceMgr {
    tools: HashMap<String, Arc<dyn Tool>>,
    sys_operations: HashMap<String, Arc<SysOperationRuntime>>,
}

impl ResourceMgr {
    pub fn new() -> Self {
        Self {
            tools: HashMap::new(),
            sys_operations: HashMap::new(),
        }
    }

    /// Add a tool to the global registry.
    pub fn add_tool(&mut self, tool: Arc<dyn Tool>, _refresh: bool) {
        let card = tool.card().clone();
        let name = card.name().to_string();
        self.tools.insert(name, tool);
    }

    /// Get a tool by name.
    pub fn get_tool(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    /// Build a `SysOperationRuntime` from the card and store it keyed by
    /// `card.id`. The Python bridge (`Runner.resource_mgr.add_sys_operation`)
    /// and any future Rust caller use this; the Java JNI side has its own
    /// `SYSOP_REGISTRY` and does NOT call this.
    pub fn add_sys_operation(&mut self, card: SysOperationCard) {
        let id = card.id.clone();
        let runtime = Arc::new(SysOperationRuntime::new(card));
        self.sys_operations.insert(id, runtime);
    }

    /// Get a sys_operation runtime by id.
    pub fn get_sys_operation(&self, id: &str) -> Option<Arc<SysOperationRuntime>> {
        self.sys_operations.get(id).cloned()
    }

    /// List all registered tools.
    pub fn list_tools(&self) -> Vec<&str> {
        self.tools.keys().map(|s| s.as_str()).collect()
    }
}

impl Default for ResourceMgr {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::tool::function::LocalFunction;

    #[test]
    fn resource_mgr_new_empty() {
        let mgr = ResourceMgr::new();
        assert!(mgr.list_tools().is_empty());
    }

    #[test]
    fn resource_mgr_add_tool() {
        let mut mgr = ResourceMgr::new();
        let card = ToolCard::new("t1", "search", "search the web");
        let func = LocalFunction::new(card, |_inputs| Ok(serde_json::json!({"result": "ok"})));
        mgr.add_tool(std::sync::Arc::new(func), false);
        assert_eq!(mgr.list_tools().len(), 1);
        assert!(mgr.get_tool("search").is_some());
    }

    #[test]
    fn resource_mgr_get_tool_missing() {
        let mgr = ResourceMgr::new();
        assert!(mgr.get_tool("missing").is_none());
    }

    #[test]
    fn resource_mgr_add_sys_operation() {
        let mut mgr = ResourceMgr::new();
        let card = SysOperationCard::new(
            crate::sys_operation::card::OperationMode::Local,
            serde_json::json!({"work_dir": "/tmp"}),
        );
        let id = card.id.clone();
        mgr.add_sys_operation(card);
        assert!(mgr.get_sys_operation(&id).is_some());
    }

    #[test]
    fn resource_mgr_get_sys_operation_missing() {
        let mgr = ResourceMgr::new();
        assert!(mgr.get_sys_operation("nope").is_none());
    }
}
