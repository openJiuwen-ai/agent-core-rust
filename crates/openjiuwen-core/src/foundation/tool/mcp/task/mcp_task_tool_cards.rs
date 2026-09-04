//! Upgrade factory + per-tool-id `taskSupport` registry.
//!
//! Mirrors Java `McpTaskToolCards`.
//! File name mirrors Java `McpTaskToolCards.java` (snake_case).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::foundation::tool::mcp::McpToolCard;

use super::mcp_task_tool_card::McpTaskToolCard;

/// Process-wide registry of resolved `taskSupport` per tool id - mirrors Java
/// `McpTaskToolCards.TASK_SUPPORT_BY_TOOL_ID` (a `ConcurrentHashMap`).
static TASK_SUPPORT_BY_TOOL_ID: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn registry() -> &'static Mutex<HashMap<String, String>> {
    TASK_SUPPORT_BY_TOOL_ID.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Record the resolved task support for a tool id - mirrors Java
/// `McpTaskToolCards.registerTaskSupport`.
pub fn register_task_support(tool_id: &str, task_support: &str) {
    if !tool_id.trim().is_empty() && !task_support.trim().is_empty() {
        registry()
            .lock()
            .unwrap()
            .insert(tool_id.to_string(), task_support.to_string());
    }
}

/// Upgrade a base [`McpToolCard`] into a [`McpTaskToolCard`], copying every
/// card field and resolving `task_support` from the per-tool-id registry -
/// mirrors Java `McpTaskToolCards.upgrade(McpToolCard)`.
pub fn upgrade(base: McpToolCard) -> McpTaskToolCard {
    let task_support = if !base.id.is_empty() {
        registry().lock().unwrap().get(base.id.as_str()).cloned()
    } else {
        None
    };
    McpTaskToolCard { base, task_support }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_card(id: &str, server_id: &str) -> McpToolCard {
        McpToolCard {
            id: id.to_string(),
            name: "search".to_string(),
            server_name: server_id.to_string(),
            server_id: server_id.to_string(),
            description: "desc".to_string(),
            input_params: serde_json::json!({"type": "object"}),
        }
    }

    #[test]
    fn upgrade_uses_registered_support() {
        register_task_support("t3", "optional");
        let card = upgrade(base_card("t3", "srv"));
        assert_eq!(card.task_support.as_deref(), Some("optional"));
    }

    #[test]
    fn upgrade_without_registry_leaves_support_none() {
        let card = upgrade(base_card("no-such-id", "srv"));
        assert!(card.task_support.is_none());
        assert_eq!(card.base.name, "search");
    }

    #[test]
    fn flatten_serializes_base_fields_plus_task_support() {
        register_task_support("t4", "required");
        let card = upgrade(base_card("t4", "media-agent-mcp"));
        let json = serde_json::to_string(&card).unwrap();
        assert!(json.contains("\"name\":\"search\""));
        assert!(json.contains("\"task_support\":\"required\""));
    }
}
