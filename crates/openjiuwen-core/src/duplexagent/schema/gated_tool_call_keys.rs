//! Key constants + helpers for gated tool calls.
//! Mirrors Java `GatedToolCallKeys` (1:1 file mirror) - final class holding
//! `public static final String` constants plus static helpers
//! (`resolveReleaseTimeoutMs` / `isResumeQuery` / `formatGatedOutput` /
//! `looksLikeGatedOutput` / `isTaskTrue` / `isGatedResult`).

use std::sync::OnceLock;

use serde_json::{Map, Value};

/// Runtime override injected by the JNI shell from the Java system property
/// `openjiuwen.gated-tool.release-timeout-ms` (core has no JVM property
/// access). Mirrors the deferred-settle timeout bridge.
static RELEASE_TIMEOUT_OVERRIDE_MS: OnceLock<u64> = OnceLock::new();

/// Key constants + helpers for gated tool calls - mirrors Java
/// `GatedToolCallKeys`.
pub struct GatedToolCallKeys;
impl GatedToolCallKeys {
    pub const RESUME_QUERY: &str = "__GATED_TOOL_APPROVE__";
    pub const RESULT_TYPE_TOOL_CALL_GATED: &str = "tool_call_gated";
    pub const OUTPUT_MARKER: &str = "【tool_call_gated】";
    pub const META_PLANNED_TOOL_CALLS: &str = "planned_tool_calls";
    pub const META_GATE_KIND: &str = "gate_kind";
    pub const GATE_KIND_TOOL_CALL: &str = "tool_call_gated";
    pub const META_IS_TASK: &str = "is_task";
    pub const META_PEER_TOOLS: &str = "peer_tools";
    pub const META_PARK_TOOLS: &str = "park_tools";
    pub const RELEASE_TIMEOUT_MS_PROPERTY: &str = "openjiuwen.gated-tool.release-timeout-ms";
    const DEFAULT_RELEASE_TIMEOUT_MS: u64 = 5_000;

    /// Inject the release-timeout override (ms) from the JNI shell (Java
    /// system property `openjiuwen.gated-tool.release-timeout-ms`). First call
    /// wins.
    pub fn set_release_timeout_override_ms(timeout_ms: u64) {
        let _ = RELEASE_TIMEOUT_OVERRIDE_MS.set(timeout_ms);
    }

    /// Read the release timeout (ms): JNI-injected override (Java `-D`
    /// property) → env override → 5000ms default, clamped to >= 0 - mirrors
    /// Java `resolveReleaseTimeoutMs`.
    pub fn resolve_release_timeout_ms() -> u64 {
        if let Some(ms) = RELEASE_TIMEOUT_OVERRIDE_MS.get() {
            return *ms;
        }
        std::env::var("OPENJIUWEN_GATED_TOOL_RELEASE_TIMEOUT_MS")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|v| v.max(0))
            .unwrap_or(Self::DEFAULT_RELEASE_TIMEOUT_MS)
    }

    /// Whether `query` is (or starts with) the gated-tool resume sentinel -
    /// mirrors Java `isResumeQuery`.
    pub fn is_resume_query(query: &str) -> bool {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return false;
        }
        trimmed == Self::RESUME_QUERY || trimmed.starts_with(Self::RESUME_QUERY)
    }

    /// Format the gated-output placeholder text - mirrors Java
    /// `formatGatedOutput`.
    pub fn format_gated_output(summary: Option<&str>) -> String {
        let body = summary.unwrap_or("").trim();
        if body.is_empty() {
            return format!("{}等待中控门控批准", Self::OUTPUT_MARKER);
        }
        if body.contains(Self::OUTPUT_MARKER) {
            return body.to_string();
        }
        format!(
            "{}计划执行工具，等待中控门控批准：{}",
            Self::OUTPUT_MARKER,
            body
        )
    }

    /// Whether an output value looks like gated output - mirrors Java
    /// `looksLikeGatedOutput` (marker substring only).
    pub fn looks_like_gated_output(output: &Value) -> bool {
        let s = value_to_string(output);
        s.contains(Self::OUTPUT_MARKER)
    }

    /// Whether an `is_task` metadata value is truthy - mirrors Java
    /// `isTaskTrue`: `Boolean` -> bool, else
    /// `String.valueOf(value).trim()` equals `"true"` (case-insensitive) or
    /// `"1"`.
    pub fn is_task_true(value: &Value) -> bool {
        match value {
            Value::Bool(b) => *b,
            Value::Null => false,
            other => {
                let text = value_to_string(other).trim().to_string();
                text.eq_ignore_ascii_case("true") || text == "1"
            }
        }
    }

    /// Whether a result map represents a gated result - mirrors Java
    /// `isGatedResult` (`String.valueOf(resultType).trim()` compared
    /// case-insensitively).
    pub fn is_gated_result(result_map: &Map<String, Value>) -> bool {
        if result_map.is_empty() {
            return false;
        }
        if let Some(rt) = result_map.get("result_type") {
            if !rt.is_null() {
                let text = value_to_string(rt).trim().to_string();
                if text.eq_ignore_ascii_case(Self::RESULT_TYPE_TOOL_CALL_GATED) {
                    return true;
                }
            }
        }
        if Self::has_gate_kind(result_map.get("_meta"))
            || Self::has_gate_kind(result_map.get("metadata"))
        {
            return true;
        }
        Self::looks_like_gated_output(result_map.get("output").unwrap_or(&Value::Null))
            || Self::looks_like_gated_output(result_map.get("response").unwrap_or(&Value::Null))
    }

    fn has_gate_kind(meta: Option<&Value>) -> bool {
        let map = match meta {
            Some(Value::Object(m)) if !m.is_empty() => m,
            _ => return false,
        };
        if let Some(kind) = map.get(Self::META_GATE_KIND) {
            if kind
                .as_str()
                .map(|s| s.eq_ignore_ascii_case(Self::GATE_KIND_TOOL_CALL))
                .unwrap_or(false)
            {
                return true;
            }
        }
        // Java trims `String.valueOf(nestedType)` before comparing.
        map.get("result_type")
            .filter(|v| !v.is_null())
            .map(value_to_string)
            .map(|s| s.trim().eq_ignore_ascii_case(Self::RESULT_TYPE_TOOL_CALL_GATED))
            .unwrap_or(false)
    }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_query_detection() {
        assert!(GatedToolCallKeys::is_resume_query("__GATED_TOOL_APPROVE__"));
        assert!(GatedToolCallKeys::is_resume_query(
            "__GATED_TOOL_APPROVE__ extra"
        ));
        assert!(!GatedToolCallKeys::is_resume_query("nope"));
        assert!(!GatedToolCallKeys::is_resume_query("   "));
    }

    #[test]
    fn format_gated_output_variants() {
        assert!(GatedToolCallKeys::format_gated_output(None).contains("等待中控门控批准"));
        let with_marker =
            GatedToolCallKeys::format_gated_output(Some("【tool_call_gated】already"));
        assert_eq!(with_marker, "【tool_call_gated】already");
        let plain = GatedToolCallKeys::format_gated_output(Some("do thing"));
        assert!(plain.contains("计划执行工具，等待中控门控批准：do thing"));
    }

    #[test]
    fn is_task_true_variants() {
        assert!(GatedToolCallKeys::is_task_true(&Value::Bool(true)));
        assert!(GatedToolCallKeys::is_task_true(&serde_json::json!("TRUE")));
        assert!(GatedToolCallKeys::is_task_true(&serde_json::json!("1")));
        assert!(!GatedToolCallKeys::is_task_true(&Value::Bool(false)));
        assert!(!GatedToolCallKeys::is_task_true(&Value::Null));
    }
}
