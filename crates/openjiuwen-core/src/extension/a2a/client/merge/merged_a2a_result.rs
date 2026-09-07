//! Merge 主路径的定型结果 — mirrors Java
//! `com.openjiuwen.extensions.a2a.client.merge.MergedA2aResult`.
//!
//! 只承载定型字段（`A2aEventResultMerger` 填充）；`remote_base_url` 等非定型
//! 键由调用方后填，不经此类型 — 与 Java 类注释一致。

use serde_json::{Map, Value};

use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;

/// Mirrors Java `MergedA2aResult` (public fields, same names + normalization).
#[derive(Debug, Clone, Default)]
pub struct MergedA2aResult {
    pub task_id: Option<String>,
    pub session_id: Option<String>,
    pub status: Option<String>,
    pub artifacts: Vec<Map<String, Value>>,
    pub metadata: Map<String, Value>,
    pub result_type: Option<String>,
    pub output: Option<String>,
    pub error: Option<bool>,
    pub meta: Map<String, Value>,
    pub planned_tool_calls: Option<Value>,
}

impl MergedA2aResult {
    /// Mirrors Java `fromMap`: extracts the typed fields from the merged host
    /// map. Unknown/empty keys are ignored; artifacts / metadata / `_meta`
    /// are normalized into serializable map structures.
    pub fn from_map(map: &Map<String, Value>) -> Self {
        let mut r = Self::default();
        if map.is_empty() {
            return r;
        }
        r.task_id = str_of(map.get("task_id"));
        r.session_id = str_of(map.get("sessionId"));
        r.status = str_of(map.get("status"));
        r.artifacts = artifacts_of(map.get("artifacts"));
        r.metadata = map_of(map.get("metadata"));
        r.result_type = str_of(map.get("result_type"));
        r.output = str_of(map.get("output"));
        r.error = bool_of(map.get("error"));
        r.meta = map_of(map.get("_meta"));
        r.planned_tool_calls = map
            .get(GatedToolCallKeys::META_PLANNED_TOOL_CALLS)
            .filter(|v| !v.is_null())
            .cloned();
        r
    }

    /// Mirrors Java `toMap`: writes the typed fields back; only non-null
    /// fields are written (`_meta` only when non-empty) to avoid null-key
    /// pollution downstream. `artifacts` / `metadata` are always present
    /// (Java's field defaults `List.of()` / `Map.of()` are non-null).
    pub fn to_map(&self) -> Map<String, Value> {
        let mut out = Map::new();
        if let Some(v) = &self.task_id {
            out.insert("task_id".to_string(), Value::String(v.clone()));
        }
        if let Some(v) = &self.session_id {
            out.insert("sessionId".to_string(), Value::String(v.clone()));
        }
        if let Some(v) = &self.status {
            out.insert("status".to_string(), Value::String(v.clone()));
        }
        out.insert(
            "artifacts".to_string(),
            Value::Array(self.artifacts.iter().cloned().map(Value::Object).collect()),
        );
        out.insert("metadata".to_string(), Value::Object(self.metadata.clone()));
        if let Some(v) = &self.result_type {
            out.insert("result_type".to_string(), Value::String(v.clone()));
        }
        if let Some(v) = &self.output {
            out.insert("output".to_string(), Value::String(v.clone()));
        }
        if let Some(v) = self.error {
            out.insert("error".to_string(), Value::Bool(v));
        }
        if !self.meta.is_empty() {
            out.insert("_meta".to_string(), Value::Object(self.meta.clone()));
        }
        if let Some(v) = &self.planned_tool_calls {
            out.insert(
                GatedToolCallKeys::META_PLANNED_TOOL_CALLS.to_string(),
                v.clone(),
            );
        }
        out
    }
}

/// Mirrors Java `str(Object)`: `String.valueOf` then blank → null.
/// Rust adaptation: strings pass through untrimmed when non-blank; numbers /
/// booleans stringify; other shapes yield `None`.
fn str_of(v: Option<&Value>) -> Option<String> {
    let s = match v {
        None | Some(Value::Null) => return None,
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(_) => return None,
    };
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Mirrors Java `bool(Object)`: only a real Boolean passes.
fn bool_of(v: Option<&Value>) -> Option<bool> {
    match v {
        Some(Value::Bool(b)) => Some(*b),
        _ => None,
    }
}

/// Mirrors Java `mapOf(Object)`: maps pass through (rust maps are already
/// string-keyed), anything else yields the empty map.
fn map_of(v: Option<&Value>) -> Map<String, Value> {
    match v {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    }
}

/// Mirrors Java `artifacts(Object)`: each list item is normalized to a
/// string-keyed map; non-map items are dropped.
fn artifacts_of(v: Option<&Value>) -> Vec<Map<String, Value>> {
    let Some(Value::Array(list)) = v else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| match item {
            Value::Object(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn from_map_extracts_and_normalizes_typed_fields() {
        let map = json!({
            "task_id": "t1",
            "sessionId": "s1",
            "status": "completed",
            "artifacts": [{"artifactId": "a"}, "not-a-map", 7],
            "metadata": {"deviceId": "d"},
            "result_type": "answer",
            "output": "  你好  ",
            "error": true,
            "_meta": {"stage": "failed"},
            GatedToolCallKeys::META_PLANNED_TOOL_CALLS: [1, 2],
            "unknown_key": "dropped"
        })
        .as_object()
        .unwrap()
        .clone();

        let r = MergedA2aResult::from_map(&map);
        assert_eq!(r.task_id.as_deref(), Some("t1"));
        assert_eq!(r.session_id.as_deref(), Some("s1"));
        assert_eq!(r.status.as_deref(), Some("completed"));
        // Non-map artifacts dropped; output passes through untrimmed.
        assert_eq!(r.artifacts.len(), 1);
        assert_eq!(r.artifacts[0].get("artifactId"), Some(&json!("a")));
        assert_eq!(r.output.as_deref(), Some("  你好  "));
        assert_eq!(r.error, Some(true));
        assert_eq!(r.meta.get("stage"), Some(&json!("failed")));
        assert_eq!(r.planned_tool_calls, Some(json!([1, 2])));
    }

    #[test]
    fn from_map_blank_and_wrong_types_become_none_or_empty() {
        let map = json!({
            "task_id": "   ",
            "status": 5,
            "output": true,
            "error": "not-a-bool",
            "metadata": "not-a-map",
            "_meta": {},
            GatedToolCallKeys::META_PLANNED_TOOL_CALLS: null
        })
        .as_object()
        .unwrap()
        .clone();

        let r = MergedA2aResult::from_map(&map);
        // Java str(): blank → null; String.valueOf(5) is non-blank so status
        // becomes "5"; bool error → null (strict Boolean).
        assert!(r.task_id.is_none());
        assert_eq!(r.status.as_deref(), Some("5"));
        assert_eq!(r.output.as_deref(), Some("true"));
        assert!(r.error.is_none());
        assert!(r.metadata.is_empty());
        assert!(r.meta.is_empty());
        assert!(r.planned_tool_calls.is_none());
    }

    #[test]
    fn to_map_writes_non_null_only_and_keeps_artifacts_metadata() {
        let r = MergedA2aResult {
            task_id: Some("t1".to_string()),
            status: Some("working".to_string()),
            ..Default::default()
        };
        let out = r.to_map();
        assert_eq!(out.get("task_id"), Some(&json!("t1")));
        assert_eq!(out.get("status"), Some(&json!("working")));
        // Java field defaults are non-null, so these keys always appear.
        assert_eq!(out.get("artifacts"), Some(&json!([])));
        assert_eq!(out.get("metadata"), Some(&json!({})));
        // null / empty fields are omitted.
        assert!(!out.contains_key("sessionId"));
        assert!(!out.contains_key("result_type"));
        assert!(!out.contains_key("error"));
        assert!(!out.contains_key("_meta"));
        assert!(!out.contains_key(GatedToolCallKeys::META_PLANNED_TOOL_CALLS));
    }

    #[test]
    fn from_map_to_map_roundtrip_is_stable() {
        let map = json!({
            "task_id": "t1",
            "sessionId": "s1",
            "status": "completed",
            "artifacts": [{"artifactId": "a"}],
            "metadata": {"k": "v"},
            "result_type": "answer",
            "output": "text",
            "error": false,
            "_meta": {"stage": "failed"}
        })
        .as_object()
        .unwrap()
        .clone();

        let once = MergedA2aResult::from_map(&map).to_map();
        let twice = MergedA2aResult::from_map(&once).to_map();
        assert_eq!(once, twice);
    }
}
