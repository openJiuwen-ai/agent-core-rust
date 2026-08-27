//! Completes waiting MCP pending-input entries and helpers for
//! `submit_mcp_input_resp` resume. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.input.McpInputRespJsonUtil`.
//!
//! Java `Map<String, Object>` -> `serde_json::Value`; java `ObjectMapper` ->
//! `serde_json`. JSON-null is treated as absent (java `Map.get` returns null for
//! both).

use serde_json::{Map, Value};

use crate::duplexagent::async_tasks::input::mcp_input_resp_completion::McpInputRespCompletion;
use crate::duplexagent::async_tasks::input::mcp_pending_input_registry::McpPendingInputRegistry;
use crate::duplexagent::async_tasks::input::mcp_pending_input_resume_guard;
use crate::foundation::tool::mcp::task::McpTaskClientCapabilities;

/// Validate `input_resp` against a waiting pending entry and complete the
/// registry. Mirrors Java `tryCompletePending(Map, String, McpTaskClientCapabilities)`.
pub async fn try_complete_pending(
    input_resp: &Value,
    session_id: &str,
    task_client: Option<&dyn McpTaskClientCapabilities>,
) -> McpInputRespCompletion {
    if input_resp.as_object().map_or(true, |m| m.is_empty()) || session_id.is_empty() {
        return McpInputRespCompletion::no_match();
    }
    let correlation_id = match string_field(input_resp, "correlation_id") {
        Some(v) => v,
        None => return McpInputRespCompletion::no_match(),
    };
    let mcp_task_id = match string_field(input_resp, "mcp_task_id") {
        Some(v) => v,
        None => return McpInputRespCompletion::no_match(),
    };

    let registry = McpPendingInputRegistry::instance();
    let pending = match registry.find_by_correlation(&correlation_id) {
        Some(p) => p,
        None => return McpInputRespCompletion::no_match(),
    };
    if pending.completed() || pending.session_id() != session_id {
        return McpInputRespCompletion::no_match();
    }
    if pending.mcp_task_id() != mcp_task_id.as_str() {
        return McpInputRespCompletion::no_match();
    }

    if let Some(client) = task_client {
        if let Some(reason) =
            mcp_pending_input_resume_guard::validate_resume_target(Some(client), &mcp_task_id).await
        {
            return McpInputRespCompletion::rejected(reason);
        }
    }

    let content = match validate_and_extract_content(
        input_resp,
        Some(&correlation_id),
        Some(&mcp_task_id),
    ) {
        Some(c) => c,
        None => return McpInputRespCompletion::no_match(),
    };
    if registry.complete(&correlation_id, content.clone()) {
        McpInputRespCompletion::success(content)
    } else {
        McpInputRespCompletion::no_match()
    }
}

/// Prefer the real user/subtask reply; skip MCP progress synthetic user messages.
pub fn resume_text_from_user_message(user_text: &str) -> Option<String> {
    if user_text.trim().is_empty() {
        return None;
    }
    let trimmed = user_text.trim();
    if trimmed.starts_with("MCP 异步任务进度通知")
        || trimmed.starts_with("MCP异步任务进度通知")
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Mirrors Java `validateAndExtractContent(Map, String, String)`. `None`
/// expected ids skip the check (java `null` guard).
pub fn validate_and_extract_content(
    input_resp: &Value,
    expected_correlation_id: Option<&str>,
    expected_mcp_task_id: Option<&str>,
) -> Option<Value> {
    let _obj = input_resp.as_object().filter(|m| !m.is_empty())?;
    let correlation_id = string_field(input_resp, "correlation_id");
    let mcp_task_id = string_field(input_resp, "mcp_task_id");
    if let Some(expected) = expected_correlation_id {
        if correlation_id.as_deref() != Some(expected) {
            return None;
        }
    }
    if let Some(expected) = expected_mcp_task_id {
        if mcp_task_id.as_deref() != Some(expected) {
            return None;
        }
    }
    let content = extract_content(input_resp);
    if content.as_object().is_some_and(|m| m.is_empty()) {
        None
    } else {
        Some(content)
    }
}

/// Mirrors Java `extractContent(Map)` - delegates to [`parse_content_object`].
pub fn extract_content(input_resp: &Value) -> Value {
    input_resp
        .get("content")
        .and_then(parse_content_object)
        .map(Value::Object)
        .unwrap_or_else(|| Value::Object(Map::new()))
}

/// Skeleton JSON for hint examples: top-level `properties` only.
/// Mirrors Java `buildExampleContentJson`.
pub fn build_example_content_json(requested_schema: &Value) -> String {
    let mut example = Map::new();
    if let Some(Value::Object(properties)) = requested_schema.get("properties") {
        for (key, prop_schema) in properties {
            example.insert(key.clone(), placeholder_for_property(prop_schema));
        }
    }
    to_json(&Value::Object(example))
}

/// Mirrors Java `toJson(Object)`.
pub fn to_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string())
}

/// Mirrors Java `stringField(Map, String)` - the field as a string, or `None`
/// when absent / JSON-null (java `Map.get` returns null for both).
pub fn string_field(map: &Value, key: &str) -> Option<String> {
    map.get(key).and_then(value_to_string)
}

/// Mirrors Java `parseContentObject(Object)` - the `content` tool arg as a JSON
/// object, whether supplied as an object or a JSON string.
pub fn parse_content_object(content_arg: &Value) -> Option<Map<String, Value>> {
    match content_arg {
        Value::Object(m) if !m.is_empty() => Some(m.clone()),
        Value::String(s) if !s.trim().is_empty() => {
            let parsed = serde_json::from_str::<Value>(s.trim()).ok()?;
            match parsed {
                Value::Object(m) if !m.is_empty() => Some(m),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Required keys from `requestedSchema` missing or null in `content`.
/// Mirrors Java `missingRequiredKeys`.
pub fn missing_required_keys(requested_schema: &Value, content: &Map<String, Value>) -> Vec<String> {
    let Some(Value::Array(required)) = requested_schema.get("required") else {
        return Vec::new();
    };
    let mut missing = Vec::new();
    for key_val in required {
        let Some(key) = value_to_string(key_val) else {
            continue;
        };
        if key.trim().is_empty() {
            continue;
        }
        match content.get(&key) {
            None | Some(Value::Null) => missing.push(key),
            Some(_) => {}
        }
    }
    missing
}

/// Mirrors Java `placeholderForProperty` (private).
fn placeholder_for_property(property_schema: &Value) -> Value {
    let Some(obj) = property_schema.as_object() else {
        return Value::String("<value>".to_string());
    };
    let type_name = obj
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("");
    match type_name {
        "string" => Value::String("<string>".to_string()),
        "integer" | "number" => Value::from(0),
        "boolean" => Value::Bool(false),
        "array" => Value::Array(vec![]),
        "object" => Value::Object(Map::new()),
        _ => Value::String("<value>".to_string()),
    }
}

/// Mirrors Java `String.valueOf` (private) - `Value::String` -> raw string,
/// `Value::Null` -> `None`, else `to_string()`.
fn value_to_string(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duplexagent::async_tasks::input::PendingMcpInput;
    use crate::foundation::tool::mcp::task::elicit::form_request;
    use serde_json::json;

    fn parsed_eq(actual: &str, expected: Value) -> bool {
        serde_json::from_str::<Value>(actual).ok() == Some(expected)
    }

    #[test]
    fn extract_content_object_map_string_and_empty() {
        assert_eq!(
            extract_content(&json!({"content": {"text": "hi"}})),
            json!({"text": "hi"})
        );
        assert_eq!(
            extract_content(&json!({"content": "{\"text\":\"hi\"}"})),
            json!({"text": "hi"})
        );
        assert_eq!(extract_content(&json!({"content": "plain"})), json!({}));
        assert_eq!(extract_content(&json!({"content": 42})), json!({}));
        assert_eq!(extract_content(&json!({"content": "  "})), json!({}));
        assert_eq!(extract_content(&json!({})), json!({}));
    }

    #[test]
    fn parse_content_object_accepts_json_string() {
        let parsed = parse_content_object(&json!(
            "{\"confirmation\":\"拼多多\",\"remember_choice\":false}"
        ))
        .expect("parsed");
        assert_eq!(parsed.get("confirmation"), Some(&json!("拼多多")));
        assert_eq!(parsed.get("remember_choice"), Some(&json!(false)));
    }

    #[test]
    fn validate_and_extract_content_checks_ids() {
        let input_resp =
            json!({"correlation_id": "c1", "mcp_task_id": "t1", "content": {"text": "x"}});
        assert_eq!(
            validate_and_extract_content(&input_resp, Some("c1"), Some("t1")),
            Some(json!({"text": "x"}))
        );
        assert!(validate_and_extract_content(&input_resp, Some("other"), Some("t1")).is_none());
        assert!(validate_and_extract_content(&input_resp, Some("c1"), Some("other")).is_none());
        assert_eq!(
            validate_and_extract_content(&input_resp, None, None),
            Some(json!({"text": "x"}))
        );
        let empty = json!({"correlation_id": "c1", "mcp_task_id": "t1"});
        assert!(validate_and_extract_content(&empty, Some("c1"), Some("t1")).is_none());
    }

    #[test]
    fn build_example_content_json_uses_type_placeholders_for_top_level_properties() {
        let schema = json!({
            "type": "object",
            "properties": {
                "confirmation": {"type": "string"},
                "remember_choice": {"type": "boolean"},
                "wait_seconds": {"type": "integer"},
                "tags": {"type": "array"},
                "meta": {
                    "type": "object",
                    "properties": {"nested": {"type": "string"}}
                }
            }
        });
        let result = build_example_content_json(&schema);
        assert!(parsed_eq(
            &result,
            json!({
                "confirmation": "<string>",
                "remember_choice": false,
                "wait_seconds": 0,
                "tags": [],
                "meta": {}
            })
        ));
    }

    #[test]
    fn build_example_content_json_empty_schema_is_empty_object() {
        assert_eq!(build_example_content_json(&json!({})), "{}");
        assert_eq!(build_example_content_json(&Value::Null), "{}");
    }

    #[test]
    fn missing_required_keys_reports_absent_fields() {
        let schema = json!({"required": ["confirmation", "remember_choice"]});
        let missing = missing_required_keys(&schema, &Map::from_iter([(
            "confirmation".to_string(),
            json!("拼多多"),
        )]));
        assert_eq!(missing, vec!["remember_choice".to_string()]);
        let complete = Map::from_iter([
            ("confirmation".to_string(), json!("拼多多")),
            ("remember_choice".to_string(), json!(false)),
        ]);
        assert!(missing_required_keys(&schema, &complete).is_empty());
        let null_value = Map::from_iter([
            ("confirmation".to_string(), json!("拼多多")),
            ("remember_choice".to_string(), Value::Null),
        ]);
        assert_eq!(
            missing_required_keys(&schema, &null_value),
            vec!["remember_choice".to_string()]
        );
    }

    #[test]
    fn string_field_handles_absent_and_null() {
        let m = json!({"a": "x", "b": 5, "c": null});
        assert_eq!(string_field(&m, "a"), Some("x".to_string()));
        assert_eq!(string_field(&m, "b"), Some("5".to_string()));
        assert_eq!(string_field(&m, "c"), None);
        assert_eq!(string_field(&m, "missing"), None);
    }

    #[test]
    fn resume_text_from_user_message_skips_progress_notify() {
        assert!(resume_text_from_user_message(
            "MCP 异步任务进度通知：stage=input_required，mcp_task_id=mock-ui-1。"
        )
        .is_none());
        assert_eq!(
            resume_text_from_user_message("打开爱奇艺"),
            Some("打开爱奇艺".to_string())
        );
    }

    #[tokio::test]
    async fn try_complete_pending_completes_registry() {
        let singleton = McpPendingInputRegistry::instance();
        singleton.clear_for_tests();
        singleton.register(PendingMcpInput::new(
            "c-try",
            "t-try",
            "s-try",
            "uiagent_action",
            "k",
            form_request("msg", Value::Null),
            None,
        ));
        let input_resp = json!({
            "correlation_id": "c-try",
            "mcp_task_id": "t-try",
            "content": {"text": "answer"}
        });
        let completion = try_complete_pending(&input_resp, "s-try", None).await;
        assert!(completion.succeeded());
        assert_eq!(completion.content(), Some(&json!({"text": "answer"})));
        let pending = singleton.find_by_correlation("c-try").expect("present");
        assert!(pending.completed());
        assert_eq!(
            singleton.get_completed_content("c-try"),
            Some(json!({"text": "answer"}))
        );
        assert!(matches!(
            try_complete_pending(&input_resp, "s-try", None).await,
            McpInputRespCompletion::NoMatch
        ));
        singleton.remove(Some("c-try"));
        singleton.register(PendingMcpInput::new(
            "c-try",
            "t-try",
            "s-try",
            "uiagent_action",
            "k",
            form_request("msg", Value::Null),
            None,
        ));
        assert!(matches!(
            try_complete_pending(&input_resp, "wrong-session", None).await,
            McpInputRespCompletion::NoMatch
        ));
        singleton.clear_for_tests();
    }
}
