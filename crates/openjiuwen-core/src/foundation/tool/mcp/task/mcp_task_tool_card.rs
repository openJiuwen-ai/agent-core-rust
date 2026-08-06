//! Extension MCP tool card carrying `execution.taskSupport`.
//!
//! Mirrors Java `McpTaskToolCard` (extends `McpToolCard`) +
//! `McpTaskToolCards` (upgrade factory + per-tool-id registry).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use crate::foundation::tool::mcp::McpToolCard;

use super::metadata::task_support_from_tool_map;
use super::support_mode::McpTaskSupportMode;

/// Extension MCP tool card - mirrors Java `McpTaskToolCard extends McpToolCard`.
///
/// `#[serde(flatten)]` on `base` mirrors the Java subclass serialization: the
/// `McpToolCard` fields are inlined alongside `task_support`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpTaskToolCard {
    #[serde(flatten)]
    pub base: McpToolCard,
    /// MCP `execution.taskSupport` value: required / optional / forbidden.
    #[serde(rename = "task_support", default, skip_serializing_if = "Option::is_none")]
    pub task_support: Option<String>,
}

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

/// Upgrade a base [`McpToolCard`] into a [`McpTaskToolCard`], resolving
/// `task_support` from (in order) the raw tool map, the per-tool-id registry,
/// or the hardcoded `media-agent-mcp` -> required rule - mirrors Java
/// `McpTaskToolCards.upgrade`.
pub fn upgrade(base: McpToolCard, raw_tool_map: Option<&serde_json::Value>) -> McpTaskToolCard {
    let mut task_support: Option<String> = None;

    if let Some(map) = raw_tool_map {
        if !map.is_null() {
            task_support = Some(task_support_from_tool_map(map).as_str().to_string());
        }
    }

    if task_support.is_none() && !base.id.is_empty() {
        task_support = registry()
            .lock()
            .unwrap()
            .get(base.id.as_str())
            .cloned();
    }

    if task_support.is_none() && base.server_id == "media-agent-mcp" {
        task_support = Some(McpTaskSupportMode::Required.as_str().to_string());
    }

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
    fn upgrade_from_raw_map() {
        let map = serde_json::json!({ "execution": { "taskSupport": "required" } });
        let card = upgrade(base_card("t1", "srv"), Some(&map));
        assert_eq!(card.task_support.as_deref(), Some("required"));
        assert_eq!(card.base.name, "search");
    }

    #[test]
    fn upgrade_media_agent_defaults_required() {
        let card = upgrade(base_card("t2", "media-agent-mcp"), None);
        assert_eq!(card.task_support.as_deref(), Some("required"));
    }

    #[test]
    fn upgrade_uses_registered_support() {
        register_task_support("t3", "optional");
        let card = upgrade(base_card("t3", "srv"), None);
        assert_eq!(card.task_support.as_deref(), Some("optional"));
    }

    #[test]
    fn flatten_serializes_base_fields_plus_task_support() {
        let card = upgrade(base_card("t4", "media-agent-mcp"), None);
        let json = serde_json::to_string(&card).unwrap();
        assert!(json.contains("\"name\":\"search\""));
        assert!(json.contains("\"task_support\":\"required\""));
    }
}
