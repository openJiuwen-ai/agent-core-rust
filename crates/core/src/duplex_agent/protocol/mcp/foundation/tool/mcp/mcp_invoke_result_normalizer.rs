//! McpInvokeResultNormalizer - normalizes raw MCP client tool results into
//! compact invoke content plus an optional response `_meta`.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.McpInvokeResultNormalizer`.
//! The raw `CallToolResult` from a client is `{content: [...], _meta?: {...},
//! isError?: bool}`. This module extracts:
//! - 聚合文本、多块内容列表或单块中的文本和数据（图片使用占位符）。
//! - the **response `_meta`**: passthrough when present, empty object
//!   otherwise.
//!
//! Non-object responses (e.g. a bare string from a misbehaving client) pass
//! through unchanged as the content.
//! File name mirrors Java `McpInvokeResultNormalizer.java` (snake_case).

use super::normalized_mcp_invoke_result::NormalizedMcpInvokeResult;
use serde_json::{Map, Value, Value as Object};

pub use super::normalized_mcp_invoke_result::NormalizedMcpInvokeResult as Normalized;

/// Normalize a raw client result into content + response `_meta` - mirrors
/// Java `McpInvokeResultNormalizer.normalize`.
pub fn normalize(raw_from_client: &Object) -> NormalizedMcpInvokeResult {
    if raw_from_client.is_object() {
        return Normalized {
            content: extract_tool_result_content(raw_from_client),
            response_meta: extract_response_meta_from_normalized(raw_from_client),
            error: is_tool_result_error(raw_from_client),
        };
    }
    Normalized {
        content: raw_from_client.clone(),
        response_meta: serde_json::json!({}),
        error: false,
    }
}

/// Read both MCP result error spellings (`is_error` and `isError`).
/// Mirrors Java `McpInvokeResultNormalizer.isToolResultError`.
pub fn is_tool_result_error(normalized: &Value) -> bool {
    let Some(obj) = normalized.as_object() else {
        return false;
    };
    obj.get("is_error").and_then(Value::as_bool) == Some(true)
        || obj.get("isError").and_then(Value::as_bool) == Some(true)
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
/// Resolves the content array using Java's aggregate/list/single-item rules:
/// - non-blank top-level `text` -> the aggregate text;
/// - multiple content items -> a copied list;
/// - one content item: `text` -> the text value;
/// - `data` with an image `mimeType` -> a `[image content: <type>, <n>
///   base64 chars]` placeholder (mirrors Java, which does not inline binaries
///   into LLM text);
/// - `data` without an image type -> the data value itself;
/// - otherwise -> the item object with `data` removed (avoids dumping large
///   binaries as JSON).
///
/// Falls back to a top-level `text` field, then the whole result, when the
/// `content` array is missing/empty.
pub fn extract_tool_result_content(tool_result: &Object) -> Object {
    let obj = match tool_result.as_object() {
        Some(o) => o,
        None => return tool_result.clone(),
    };
    let content_arr = match obj.get("content").and_then(|v| v.as_array()) {
        Some(arr) if !arr.is_empty() => arr,
        _ => {
            // Java `return text != null ? text : toolResult;` — an explicit
            // JSON null falls back to the whole result, not to null.
            match obj.get("text") {
                Some(v) if !v.is_null() => return v.clone(),
                _ => return tool_result.clone(),
            }
        }
    };
    // Java prefers an aggregate top-level text value, then preserves all
    // content items when there is more than one block.
    if obj
        .get("text")
        .and_then(Value::as_str)
        .is_some_and(|text| !text.trim().is_empty())
    {
        return obj.get("text").cloned().unwrap_or(Value::Null);
    }
    if content_arr.len() > 1 {
        return Value::Array(content_arr.to_vec());
    }

    let item = &content_arr[0];
    let item_map = to_string_map(item);
    if item_map.is_empty() {
        return match item {
            Value::Null | Value::String(_) => item.clone(),
            _ => Value::String(item.to_string()),
        };
    }
    if let Some(text) = item_map.get("text").filter(|v| !v.is_null()) {
        return text.clone();
    }
    let mime_type = item_map
        .get("mimeType")
        .or_else(|| item_map.get("mime_type"));
    if let Some(data) = item_map.get("data").filter(|v| !v.is_null()) {
        if let Some(mt) = mime_type.and_then(|v| v.as_str()) {
            if mt.starts_with("image/") {
                return Value::String(format!(
                    "[image content: {}, {} base64 chars]",
                    mt,
                    value_display_len(data)
                ));
            }
        }
        return data.clone();
    }
    let mut dumped: Map<String, Value> = item_map.clone();
    dumped.remove("data");
    Value::Object(dumped)
}

// JSON 对象的键均为字符串。借用只读映射，避免为读取图片长度复制整个内容块。
fn to_string_map(item: &Object) -> &Map<String, Object> {
    static EMPTY: std::sync::LazyLock<Map<String, Object>> = std::sync::LazyLock::new(Map::new);
    item.as_object().unwrap_or(&EMPTY)
}

fn value_display_len(value: &Value) -> usize {
    value.as_str().map_or_else(
        || value.to_string().encode_utf16().count(),
        |s| s.encode_utf16().count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_multiple_content_items_without_aggregate_text() {
        let raw = serde_json::json!({
            "content": [
                { "type": "text", "text": "first" },
                { "type": "text", "text": "last" }
            ],
            "_meta": { "trace": "x" }
        });
        let n = normalize(&raw);
        assert_eq!(n.content, raw["content"]);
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
        assert!(!n.error);
    }

    #[test]
    fn preserves_aggregate_text_and_multiple_content_blocks() {
        let aggregate = serde_json::json!({
            "text": "aggregate",
            "content": [{"text": "first"}, {"text": "second"}]
        });
        assert_eq!(
            normalize(&aggregate).content,
            serde_json::json!("aggregate")
        );

        let blocks = serde_json::json!({
            "content": [{"text": "first"}, {"text": "second"}]
        });
        assert_eq!(normalize(&blocks).content, blocks["content"]);
    }

    #[test]
    fn recognizes_snake_and_camel_error_flags() {
        assert!(normalize(&serde_json::json!({"is_error": true})).error);
        assert!(normalize(&serde_json::json!({"isError": true})).error);
        assert!(!normalize(&serde_json::json!({"is_error": false})).error);
    }

    #[test]
    fn preserves_null_content_item_as_null() {
        let raw = serde_json::json!({"content": [null]});
        assert_eq!(normalize(&raw).content, Value::Null);
    }

    #[test]
    fn explicit_null_text_falls_back_to_whole_result() {
        // Java `text != null ? text : toolResult` — a JSON null text returns
        // the whole result map, not null.
        let raw = serde_json::json!({"text": null, "content": []});
        assert_eq!(normalize(&raw).content, raw);
    }
}

#[test]
fn null_single_item_fields_fall_through_and_scalar_strings_remain_unquoted() {
    use serde_json::json;
    assert_eq!(normalize(&json!({"content":["plain"]})).content, "plain");
    assert_eq!(
        normalize(&json!({"content":[{"text":null,"data":"ok"}]})).content,
        "ok"
    );
    assert_eq!(
        normalize(&json!({"content":[{"type":"resource","data":null}]})).content,
        json!({"type":"resource"})
    );
    assert_eq!(
        normalize(&json!({"content":[{"mime_type":"image/png","data":"文😀"}]})).content,
        "[image content: image/png, 3 base64 chars]"
    );
}
