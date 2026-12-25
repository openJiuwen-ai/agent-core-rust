//! Helpers for reading task metadata from MCP tool listings.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskMetadata`.
//! File name mirrors Java `McpTaskMetadata.java` (snake_case).

use serde_json::{Map, Value as Object};

use super::mcp_task_support_mode::McpTaskSupportMode;

/// Read `execution.taskSupport` (or `task_support`, incl. under `_meta.execution`)
/// from a tool listing map - mirrors Java `taskSupportFromToolMap`.
pub fn task_support_from_tool_map(tool_map: &Object) -> McpTaskSupportMode {
    match tool_map.as_object() {
        Some(map) => McpTaskMetadata::task_support_from_tool_map(map),
        None => McpTaskSupportMode::Forbidden,
    }
}

/// MCP 工具清单元数据。解析已解码的对象时不需要重新包装 JSON。
pub struct McpTaskMetadata;
impl McpTaskMetadata {
    /// 优先读取 execution，缺省时回退到 _meta.execution。
    /// 提取工具声明的任务模式，缺失时按旧工具约定禁用任务。
    pub fn task_support_from_tool_map(tool_map: &Map<String, Object>) -> McpTaskSupportMode {
        Self::declared_support(tool_map).unwrap_or(McpTaskSupportMode::Forbidden)
    }

    /// 区分未声明和明确禁止。工具自身的声明优先于元信息。
    pub(crate) fn declared_support(tool: &Map<String, Object>) -> Option<McpTaskSupportMode> {
        let mode = |execution: &Object| {
            execution
                .get("taskSupport")
                .filter(|v| !v.is_null())
                .or_else(|| execution.get("task_support").filter(|v| !v.is_null()))
                .map(|value| McpTaskSupportMode::from_value(&value_to_string(value)))
        };
        tool.get("execution")
            .and_then(mode)
            .or_else(|| tool.get("_meta")?.get("execution").and_then(mode))
    }
}

fn value_to_string(v: &Object) -> String {
    match v {
        Object::String(s) => s.clone(),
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

        // Java treats a null `taskSupport` as absent and falls through to
        // `task_support`; rust must not stringify null into Forbidden.
        let map = serde_json::json!({
            "execution": { "taskSupport": null, "task_support": "optional" }
        });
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
    fn direct_execution_takes_precedence_over_meta() {
        let data = serde_json::json!({"execution": {"taskSupport": "required"},
            "_meta": {"execution": {"taskSupport": "optional"}}});
        let map = data.as_object().unwrap();
        assert_eq!(
            McpTaskMetadata::task_support_from_tool_map(map),
            McpTaskSupportMode::Required
        );
        assert_eq!(
            task_support_from_tool_map(&data),
            McpTaskSupportMode::Required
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
}
