//! MCP SDK 工具结果映射。原生 SDK 和 JSON 调用共用文本聚合和输出字段规则。
//! 原始 JSON 可能含有未知内容块，不经 SDK 反序列化，保留扩展字段及任务信封。
use rmcp::model::{CallToolResult, Content};
use serde_json::{Map, Value, Value as Object};

/// 将 rmcp 的工具结果转换成异步任务归一化器使用的映射。
pub struct SdkMcpToolResultMapper;

impl SdkMcpToolResultMapper {
    /// 从 SDK 结果保留多段内容、结构化结果、错误状态和响应元数据。
    pub fn map(tool_name: &str, result: &CallToolResult) -> Map<String, Object> {
        let content = Self::map_content(&result.content);
        let text = Self::extract_text(&content);
        normalized(
            tool_name,
            text,
            content.into_iter().map(Value::Object).collect(),
            result.structured_content.as_ref(),
            result.is_error.unwrap_or_default(),
            result.meta.as_ref().map(|meta| &meta.0),
        )
    }

    fn map_content(content_items: &[Content]) -> Vec<Map<String, Object>> {
        content_items.iter().map(Self::convert_content).collect()
    }

    fn convert_content(content_item: &Content) -> Map<String, Object> {
        // rmcp 的 RawContent 是带 type 标签的联合类型，展开后仍保留 annotations。
        let Value::Object(fields) =
            serde_json::to_value(content_item).expect("MCP SDK content must be JSON serializable")
        else {
            unreachable!("MCP SDK content must serialize as an object")
        };
        fields
    }

    fn extract_text(content_items: &[Map<String, Object>]) -> String {
        join_text(content_items.iter().filter_map(|item| item.get("text")))
    }
}

fn join_text<'a>(values: impl Iterator<Item = &'a Value>) -> String {
    values
        .filter_map(|value| match value {
            Value::Null => None,
            Value::String(s) => (!s.chars().all(|c| {
                matches!(c, '\u{1c}'..='\u{1f}')
                    || (c.is_whitespace()
                        && !matches!(c, '\u{85}' | '\u{a0}' | '\u{2007}' | '\u{202f}'))
            }))
            .then(|| s.clone()),
            other => Some(other.to_string()),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn normalized(
    tool_name: &str,
    text: String,
    content: Vec<Value>,
    structured: Option<&Value>,
    is_error: bool,
    meta: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("tool_name".into(), Value::String(tool_name.to_owned()));
    fields.insert("text".into(), Value::String(text));
    fields.insert("content".into(), Value::Array(content));
    fields.insert(
        "structured_content".into(),
        structured.cloned().unwrap_or(Value::Null),
    );
    fields.insert("is_error".into(), Value::Bool(is_error));
    if let Some(meta) = meta.filter(|m| !m.is_empty()) {
        fields.insert("_meta".into(), Value::Object(meta.clone()));
    }
    fields
}

/// 兼容原有 JSON 入口。任务信封和裸值原样透传。
pub fn map(tool_name: &str, raw: &Value) -> Value {
    let Some(obj) = raw.as_object() else {
        return raw.clone();
    };
    let Some(items) = obj.get("content").and_then(Value::as_array) else {
        return raw.clone();
    };
    let text = join_text(items.iter().filter_map(|item| item.get("text")));
    let content = items
        .iter()
        .cloned()
        .map(|mut item| {
            if let Some(fields) = item.as_object_mut() {
                fields.entry("type").or_insert(Value::Null);
            }
            item
        })
        .collect();
    let is_error = obj.get("is_error").and_then(Value::as_bool) == Some(true)
        || obj.get("isError").and_then(Value::as_bool) == Some(true);
    Value::Object(normalized(
        tool_name,
        text,
        content,
        obj.get("structured_content")
            .or_else(|| obj.get("structuredContent")),
        is_error,
        obj.get("_meta")
            .or_else(|| obj.get("meta"))
            .and_then(Value::as_object),
    ))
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

#[test]
fn native_sdk_and_json_results_agree_on_structured_output_and_metadata() {
    use serde_json::json;
    let raw = json!({
        "content":[{"type":"text","text":" one "},{"type":"text","text":"  "},
            {"type":"image","mimeType":"image/png","data":"aGk="},{"type":"text","text":"two"}],
        "structuredContent":{"a":1},"isError":true,"_meta":{"trace":"abc"}
    });
    let result: CallToolResult = serde_json::from_value(raw.clone()).unwrap();
    let mapped = Value::Object(SdkMcpToolResultMapper::map("go", &result));
    assert_eq!(mapped, map("go", &raw));
    assert_eq!(mapped["structured_content"], json!({"a":1}));
    assert_eq!(mapped["text"], " one \ntwo");
    let normalized = crate::tools::mcp::mcp_invoke_result_normalizer::normalize(&mapped);
    assert!(normalized.error);
    assert_eq!(normalized.response_meta["trace"], "abc");
    assert_eq!(normalized.content, mapped["text"]);
}
