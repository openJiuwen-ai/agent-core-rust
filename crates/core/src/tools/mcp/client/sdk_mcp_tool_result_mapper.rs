//! SdkMcpToolResultMapper - maps a raw MCP `CallToolResult` into the
//! normalized map contract consumed by `McpInvokeResultNormalizer`.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.client.SdkMcpToolResultMapper`
//! (1:1 file mirror under `client/`). Java maps the official SDK
//! `McpSchema.CallToolResult` into `{tool_name, text, content,
//! structured_content, is_error, _meta?}`; the rust invoke path receives the
//! equivalent shape as a `serde_json::Value` (rmcp-serialized result), so this
//! module performs the same normalization at the same boundary: the
//! async-mcp-tool invoke path maps before feeding `mcp_invoke_result_normalizer`.
//!
//! The added aggregate `text` is load-bearing: Java's normalizer prefers the
//! aggregate text over the raw content array for multi-block results (join
//! `"\n"`), which is what makes rust multi-block invoke results match the Java
//! gold output.

use serde_json::{Map, Value};

/// Map a raw `CallToolResult`-shaped value into the normalized map contract.
/// Mirrors Java `SdkMcpToolResultMapper.map(String toolName, CallToolResult
/// result)`.
///
/// Non-object inputs (e.g. a bare string from a misbehaving client, or a
/// task-mode envelope that is not a direct `CallToolResult`) pass through
/// unchanged — Java only ever maps SDK `CallToolResult` instances; the rust
/// pass-through keeps every other invoke shape byte-identical.
pub fn map(tool_name: &str, raw: &Value) -> Value {
    let Some(obj) = raw.as_object() else {
        return raw.clone();
    };
    let Some(content_arr) = obj.get("content").and_then(Value::as_array) else {
        return raw.clone();
    };

    let content = map_content(content_arr);
    let mut normalized = Map::new();
    normalized.insert("tool_name".to_string(), Value::String(tool_name.to_string()));
    normalized.insert("text".to_string(), extract_text(&content));
    normalized.insert("content".to_string(), Value::Array(content));
    normalized.insert(
        "structured_content".to_string(),
        obj.get("structured_content")
            .cloned()
            .unwrap_or(Value::Null),
    );
    let is_error = obj.get("is_error").and_then(Value::as_bool) == Some(true)
        || obj.get("isError").and_then(Value::as_bool) == Some(true);
    normalized.insert("is_error".to_string(), Value::Bool(is_error));
    if let Some(meta) = obj.get("_meta").or_else(|| obj.get("meta")) {
        let empty = meta.as_object().map_or(false, |m| m.is_empty());
        if !empty {
            normalized.insert("_meta".to_string(), meta.clone());
        }
    }
    Value::Object(normalized)
}

/// Copy each content item with the SDK shape preserved, adding the item's
/// `type` only when absent (mirrors Java `convertContent`'s
/// `putIfAbsent("type", contentItem.type())` — a null SDK type inserts a null
/// value, `HashMap.putIfAbsent` does insert nulls).
fn map_content(content_items: &[Value]) -> Vec<Value> {
    content_items
        .iter()
        .map(|item| match item.as_object() {
            Some(m) => {
                let mut cloned = m.clone();
                if !cloned.contains_key("type") {
                    cloned.insert(
                        "type".to_string(),
                        item_type_of(m).unwrap_or(Value::Null),
                    );
                }
                Value::Object(cloned)
            }
            None => item.clone(),
        })
        .collect()
}

fn item_type_of(item: &Map<String, Value>) -> Option<Value> {
    item.get("type").cloned()
}

/// Join non-blank text fields of the content items with `"\n"` — mirrors
/// Java `extractText` (empty list → `""`). Java stringifies any non-null
/// text value (`String.valueOf`) and joins the RAW value; only null items
/// are skipped.
fn extract_text(content_items: &[Value]) -> Value {
    if content_items.is_empty() {
        return Value::String(String::new());
    }
    let mut parts: Vec<String> = Vec::new();
    for item in content_items {
        match item.get("text") {
            Some(Value::Null) | None => {}
            Some(Value::String(s)) => {
                if !s.trim().is_empty() {
                    parts.push(s.clone());
                }
            }
            Some(other) => {
                let s = other.to_string();
                if !s.trim().is_empty() {
                    parts.push(s);
                }
            }
        }
    }
    Value::String(parts.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_single_text_item_with_tool_name() {
        let raw = serde_json::json!({
            "content": [{ "type": "text", "text": "hello" }],
            "is_error": false
        });
        let mapped = map("my_tool", &raw);
        assert_eq!(mapped["tool_name"], "my_tool");
        assert_eq!(mapped["text"], "hello");
        assert_eq!(mapped["content"][0]["type"], "text");
        assert_eq!(mapped["is_error"], false);
        assert_eq!(mapped["structured_content"], Value::Null);
    }

    #[test]
    fn joins_multi_block_text_with_newline() {
        let raw = serde_json::json!({
            "content": [
                { "type": "text", "text": "first" },
                { "type": "text", "text": "last" }
            ]
        });
        let mapped = map("t", &raw);
        assert_eq!(mapped["text"], "first\nlast");
    }

    #[test]
    fn blank_text_skipped_in_aggregate() {
        let raw = serde_json::json!({
            "content": [
                { "type": "text", "text": "  " },
                { "type": "text", "text": "real" }
            ]
        });
        assert_eq!(map("t", &raw)["text"], "real");
    }

    #[test]
    fn adds_type_when_absent_and_preserves_existing() {
        let raw = serde_json::json!({
            "content": [
                { "text": "no-type" },
                { "type": "image", "mimeType": "image/png", "data": "aGk=" }
            ]
        });
        let mapped = map("t", &raw);
        // Java `putIfAbsent("type", contentItem.type())` inserts a null value
        // when the SDK type accessor is null (HashMap.putIfAbsent inserts
        // nulls) — no "text" fallback.
        assert_eq!(mapped["content"][0]["type"], Value::Null);
        assert_eq!(mapped["content"][1]["type"], "image");
    }

    #[test]
    fn reads_error_from_either_spelling_and_passes_meta() {
        let raw = serde_json::json!({
            "content": [{ "type": "text", "text": "x" }],
            "isError": true,
            "_meta": { "trace": "abc" }
        });
        let mapped = map("t", &raw);
        assert_eq!(mapped["is_error"], true);
        assert_eq!(mapped["_meta"]["trace"], "abc");
    }

    #[test]
    fn empty_meta_omitted_but_error_false_kept() {
        let raw = serde_json::json!({
            "content": [{ "type": "text", "text": "x" }],
            "_meta": {}
        });
        let mapped = map("t", &raw);
        assert!(mapped.get("_meta").is_none());
        assert_eq!(mapped["is_error"], false);
    }

    #[test]
    fn non_object_passes_through() {
        let raw = Value::String("oops".to_string());
        assert_eq!(map("t", &raw), raw);
    }

    #[test]
    fn object_without_content_passes_through() {
        let raw = serde_json::json!({ "finalResult": { "content": [] } });
        assert_eq!(map("t", &raw), raw);
    }
}
