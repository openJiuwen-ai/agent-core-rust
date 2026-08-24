//! Helpers for reading task metadata from MCP tool listings.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskMetadata`.

use serde_json::Value;

use super::support_mode::McpTaskSupportMode;

/// Read `execution.taskSupport` (or `task_support`, incl. under `_meta.execution`)
/// from a tool listing map - mirrors Java `taskSupportFromToolMap`.
pub fn task_support_from_tool_map(tool_map: &Value) -> McpTaskSupportMode {
    let obj = match tool_map.as_object() {
        Some(o) if !o.is_empty() => o,
        _ => return McpTaskSupportMode::Forbidden,
    };

    if let Some(execution) = obj.get("execution").and_then(|v| v.as_object()) {
        let raw = execution
            .get("taskSupport")
            .or_else(|| execution.get("task_support"));
        if let Some(raw) = raw {
            return McpTaskSupportMode::from_value(&value_to_string(raw));
        }
    }

    if let Some(meta) = obj.get("_meta").and_then(|v| v.as_object()) {
        if let Some(execution) = meta.get("execution").and_then(|v| v.as_object()) {
            if let Some(raw) = execution.get("taskSupport") {
                return McpTaskSupportMode::from_value(&value_to_string(raw));
            }
        }
    }

    McpTaskSupportMode::Forbidden
}

/// Build the `tasks` client-capabilities declaration
/// (`{tasks:{list,cancel,requests:{tools:{call}}}}`) - mirrors Java
/// `buildTaskClientCapabilities`.
pub fn build_task_client_capabilities() -> Value {
    serde_json::json!({
        "tasks": {
            "list": {},
            "cancel": {},
            "requests": { "tools": { "call": {} } }
        }
    })
}

/// Stringify a JSON value the way Java `String.valueOf(Object)` does for the
/// task-support field: a JSON string is unwrapped to its raw text (no quotes);
/// any other type is stringified.
fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_execution_task_support() {
        let map = serde_json::json!({ "execution": { "taskSupport": "required" } });
        assert_eq!(
            task_support_from_tool_map(&map),
            McpTaskSupportMode::Required
        );

        let map = serde_json::json!({ "execution": { "task_support": "optional" } });
        assert_eq!(
            task_support_from_tool_map(&map),
            McpTaskSupportMode::Optional
        );
    }

    #[test]
    fn reads_meta_execution() {
        let map = serde_json::json!({ "_meta": { "execution": { "taskSupport": "optional" } } });
        assert_eq!(
            task_support_from_tool_map(&map),
            McpTaskSupportMode::Optional
        );
    }

    #[test]
    fn forbidden_when_absent() {
        assert_eq!(
            task_support_from_tool_map(&serde_json::json!({})),
            McpTaskSupportMode::Forbidden
        );
        assert_eq!(
            task_support_from_tool_map(&serde_json::Value::Null),
            McpTaskSupportMode::Forbidden
        );
    }

    #[test]
    fn capabilities_shape() {
        let caps = build_task_client_capabilities();
        assert_eq!(caps["tasks"]["list"], serde_json::json!({}));
        assert_eq!(caps["tasks"]["cancel"], serde_json::json!({}));
        assert_eq!(
            caps["tasks"]["requests"]["tools"]["call"],
            serde_json::json!({})
        );
    }
}
