//! Normalizes raw MCP client tool results into compact invoke content plus an
//! optional response `_meta`.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.McpInvokeResultNormalizer`.
//! The raw `CallToolResult` from a client is `{content: [...], _meta?: {...},
//! isError?: bool}`. This module extracts:
//! - the **content**: the last content item's `text`, or its `data` (image
//!   placeholder when `mimeType` is an image type), or the item sans `data`;
//! - the **response `_meta`**: passthrough when present, empty object
//!   otherwise.
//!
//! Non-object responses (e.g. a bare string from a misbehaving client) pass
//! through unchanged as the content.

use serde_json::{Map, Value};

/// Normalized MCP tool output - mirrors Java `record Normalized`.
#[derive(Debug, Clone)]
pub struct Normalized {
    pub content: Value,
    pub response_meta: Value,
}

/// Normalize a raw client result into content + response `_meta` - mirrors
/// Java `McpInvokeResultNormalizer.normalize`.
pub fn normalize(raw_from_client: &Value) -> Normalized {
    if raw_from_client.is_object() {
        return Normalized {
            content: extract_tool_result_content(raw_from_client),
            response_meta: extract_response_meta_from_normalized(raw_from_client),
        };
    }
    Normalized {
        content: raw_from_client.clone(),
        response_meta: serde_json::json!({}),
    }
}

/// Extract the response `_meta` from a normalized result - mirrors Java
/// `extractResponseMetaFromNormalized`. Returns an empty object when absent.
pub fn extract_response_meta_from_normalized(normalized: &Value) -> Value {
    let obj = match normalized.as_object() {
        Some(o) if !o.is_empty() => o,
        _ => return serde_json::json!({}),
    };
    match obj.get("_meta") {
        Some(meta) if meta.is_object() && !meta.as_object().unwrap().is_empty() => meta.clone(),
        _ => serde_json::json!({}),
    }
}

/// Extract the compact content from a `CallToolResult` - mirrors Java
/// `extractToolResultContent`.
///
/// Resolves the last `content` array item:
/// - `text` -> the text value;
/// - `data` with an image `mimeType` -> a `[image content: <type>, <n>
///   base64 chars]` placeholder (mirrors Java, which does not inline binaries
///   into LLM text);
/// - `data` without an image type -> the data value itself;
/// - otherwise -> the item object with `data` removed (avoids dumping large
///   binaries as JSON).
///
/// Falls back to a top-level `text` field, then the whole result, when the
/// `content` array is missing/empty.
pub fn extract_tool_result_content(tool_result: &Value) -> Value {
    let obj = match tool_result.as_object() {
        Some(o) => o,
        None => return tool_result.clone(),
    };
    let content_arr = match obj.get("content").and_then(|v| v.as_array()) {
        Some(arr) if !arr.is_empty() => arr,
        _ => {
            if let Some(text) = obj.get("text") {
                return text.clone();
            }
            return tool_result.clone();
        }
    };
    let item = &content_arr[content_arr.len() - 1];
    let item_map = match item.as_object() {
        Some(m) => m,
        None => return Value::String(item.to_string()),
    };
    if item_map.is_empty() {
        return Value::String(item.to_string());
    }
    if let Some(text) = item_map.get("text") {
        return text.clone();
    }
    let mime_type = item_map
        .get("mimeType")
        .or_else(|| item_map.get("mime_type"));
    if let Some(data) = item_map.get("data") {
        if let Some(mt) = mime_type.and_then(|v| v.as_str()) {
            if mt.starts_with("image/") {
                return Value::String(format!(
                    "[image content: {}, {} base64 chars]",
                    mt,
                    data.to_string().len()
                ));
            }
        }
        return data.clone();
    }
    let mut dumped: Map<String, Value> = item_map.clone();
    dumped.remove("data");
    Value::Object(dumped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_last_text_content() {
        let raw = serde_json::json!({
            "content": [
                { "type": "text", "text": "first" },
                { "type": "text", "text": "last" }
            ],
            "_meta": { "trace": "x" }
        });
        let n = normalize(&raw);
        assert_eq!(n.content, Value::String("last".to_string()));
        assert_eq!(n.response_meta["trace"], "x");
    }

    #[test]
    fn image_becomes_placeholder() {
        let raw = serde_json::json!({
            "content": [{ "type": "image", "mimeType": "image/png", "data": "iVBORw0KGgo=" }]
        });
        let n = normalize(&raw);
        assert!(n
            .content
            .as_str()
            .unwrap()
            .starts_with("[image content: image/png,"));
    }

    #[test]
    fn non_image_data_returned_raw() {
        let raw = serde_json::json!({
            "content": [{ "type": "resource", "mimeType": "text/plain", "data": "hello" }]
        });
        let n = normalize(&raw);
        assert_eq!(n.content, Value::String("hello".to_string()));
    }

    #[test]
    fn empty_meta_when_absent() {
        let raw = serde_json::json!({ "content": [{ "type": "text", "text": "x" }] });
        assert_eq!(normalize(&raw).response_meta, serde_json::json!({}));
    }

    #[test]
    fn bare_string_passes_through() {
        let raw = Value::String("oops".to_string());
        let n = normalize(&raw);
        assert_eq!(n.content, Value::String("oops".to_string()));
        assert!(n.response_meta.as_object().unwrap().is_empty());
    }
}
