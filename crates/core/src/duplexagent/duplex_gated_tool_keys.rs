//! Public wire keys/helpers for SA↔DA gated toolCall park / resume.
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.DuplexGatedToolKeys`: a thin
//! facade that forwards every constant and helper to [`GatedToolCallKeys`].
//! Prefer this over [`GatedToolCallKeys`] at call sites that match the Java
//! public API.

use serde_json::{Map, Value};

use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;

/// Public facade - mirrors Java `DuplexGatedToolKeys`.
pub struct DuplexGatedToolKeys;

impl DuplexGatedToolKeys {
    pub const RESUME_QUERY: &str = GatedToolCallKeys::RESUME_QUERY;
    pub const RESULT_TYPE_TOOL_CALL_GATED: &str = GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED;
    pub const OUTPUT_MARKER: &str = GatedToolCallKeys::OUTPUT_MARKER;
    pub const META_PLANNED_TOOL_CALLS: &str = GatedToolCallKeys::META_PLANNED_TOOL_CALLS;
    pub const META_GATE_KIND: &str = GatedToolCallKeys::META_GATE_KIND;
    pub const GATE_KIND_TOOL_CALL: &str = GatedToolCallKeys::GATE_KIND_TOOL_CALL;
    pub const META_IS_TASK: &str = GatedToolCallKeys::META_IS_TASK;
    pub const META_PEER_TOOLS: &str = GatedToolCallKeys::META_PEER_TOOLS;
    pub const META_PARK_TOOLS: &str = GatedToolCallKeys::META_PARK_TOOLS;
    pub const RELEASE_TIMEOUT_MS_PROPERTY: &str = GatedToolCallKeys::RELEASE_TIMEOUT_MS_PROPERTY;

    pub fn resolve_release_timeout_ms() -> u64 {
        GatedToolCallKeys::resolve_release_timeout_ms()
    }

    pub fn is_resume_query(query: &str) -> bool {
        GatedToolCallKeys::is_resume_query(query)
    }

    pub fn format_gated_output(summary: Option<&str>) -> String {
        GatedToolCallKeys::format_gated_output(summary)
    }

    pub fn looks_like_gated_output(output: &Value) -> bool {
        GatedToolCallKeys::looks_like_gated_output(output)
    }

    pub fn is_task_true(value: &Value) -> bool {
        GatedToolCallKeys::is_task_true(value)
    }

    pub fn is_gated_result(result_map: &Map<String, Value>) -> bool {
        GatedToolCallKeys::is_gated_result(result_map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn constants_match_gated_keys() {
        assert_eq!(
            DuplexGatedToolKeys::RESUME_QUERY,
            GatedToolCallKeys::RESUME_QUERY
        );
        assert_eq!(
            DuplexGatedToolKeys::OUTPUT_MARKER,
            GatedToolCallKeys::OUTPUT_MARKER
        );
    }

    #[test]
    fn helpers_delegate_to_gated_keys() {
        assert!(DuplexGatedToolKeys::is_resume_query(
            GatedToolCallKeys::RESUME_QUERY
        ));
        assert!(!DuplexGatedToolKeys::is_resume_query("hello"));
        let formatted = DuplexGatedToolKeys::format_gated_output(Some("do thing"));
        assert_eq!(
            formatted,
            GatedToolCallKeys::format_gated_output(Some("do thing"))
        );
        assert!(DuplexGatedToolKeys::is_task_true(&json!(true)));
        let mut map = serde_json::Map::new();
        map.insert(
            "result_type".into(),
            json!(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED),
        );
        assert!(DuplexGatedToolKeys::is_gated_result(&map));
    }
}
