//! Parses `input_resp` JSON from LLM assistant text or tool-call arguments.
//! Shared by Path A/B routing (`McpInputRespRail`, not yet ported) and planned
//! Path C virtual tool. Mirrors Java
//! `com.openjiuwen.core.duplexagent.async.input.McpInputRespJsonUtil` (final
//! class with static methods -> free functions + a `pub const`, matching
//! `McpAsyncTaskPollFailures`).
//!
//! Java `Map<String, Object>` -> `serde_json::Value` (Object variant); java
//! `ObjectMapper` -> `serde_json`; java `LinkedHashMap` insertion order is NOT
//! preserved (rust `serde_json::Map` is a `BTreeMap` without the `preserve_order`
//! feature) - documented divergence; the parsed content compares equal as a
//! `Value` regardless of key order. Java null-guards collapse (rust `Value`/`&str`
//! non-null); JSON-null is treated as absent (java `Map.get` returns null for both).

use serde_json::{Map, Value};

use crate::duplexagent::async_tasks::input::mcp_input_resp_completion::McpInputRespCompletion;
use crate::duplexagent::async_tasks::input::mcp_pending_input_registry::McpPendingInputRegistry;
use crate::duplexagent::async_tasks::input::mcp_pending_input_resume_guard;
use crate::foundation::tool::mcp::task::McpTaskClientCapabilities;

/// Validate `input_resp` against a waiting pending entry and complete the
/// registry — mirrors Java `tryCompletePending(Map, String,
/// McpTaskClientCapabilities)`. Returns the three-state [`McpInputRespCompletion`]:
/// no-match on missing/mismatched pending, rejected when the optional client's
/// resume-target probe fails (Java only probes when `taskClient != null`),
/// success when the registry slot completed.
pub async fn try_complete_pending(
    input_resp: &Value,
    session_id: &str,
    task_client: Option<&dyn McpTaskClientCapabilities>,
) -> McpInputRespCompletion {
    // Java guards `sessionId == null` only (a blank id still runs the lookup).
    if input_resp.as_object().map_or(true, |m| m.is_empty()) {
        return McpInputRespCompletion::no_match();
    }
    let correlation_id = string_field(input_resp, "correlation_id");
    let mcp_task_id = string_field(input_resp, "mcp_task_id");
    let (Some(correlation_id), Some(mcp_task_id)) = (correlation_id, mcp_task_id) else {
        return McpInputRespCompletion::no_match();
    };
    let registry = McpPendingInputRegistry::instance();
    let Some(pending) = registry.find_by_correlation(&correlation_id) else {
        return McpInputRespCompletion::no_match();
    };
    if pending.completed() || pending.session_id() != session_id {
        return McpInputRespCompletion::no_match();
    }
    if pending.mcp_task_id() != mcp_task_id.as_str() {
        return McpInputRespCompletion::no_match();
    }
    // Optional resume-target probe (Java `taskClient != null` guard).
    if let Some(client) = task_client {
        if let Some(reason) =
            mcp_pending_input_resume_guard::validate_resume_target(Some(client), &mcp_task_id)
                .await
        {
            return McpInputRespCompletion::rejected(reason);
        }
    }
    let Some(content) =
        validate_and_extract_content(input_resp, Some(&correlation_id), Some(&mcp_task_id))
    else {
        return McpInputRespCompletion::no_match();
    };
    if registry.complete(&correlation_id, content.clone()) {
        McpInputRespCompletion::success(content)
    } else {
        McpInputRespCompletion::no_match()
    }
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

/// Mirrors Java `extractContent(Map)` =
/// `parseContentObject(content).orElse(Map.of())` — only a non-empty JSON
/// object map is returned; a scalar/blank `content` yields an empty object.
pub fn extract_content(input_resp: &Value) -> Value {
    let Some(content) = input_resp.get("content") else {
        return Value::Object(Map::new());
    };
    match parse_content_object(content) {
        Some(m) => Value::Object(m),
        None => Value::Object(Map::new()),
    }
}

/// Mirrors Java `buildExampleContentJson(Map)`. Skeleton JSON for hint
/// examples: top-level `properties` only, each placeholder derived from the
/// property's schema `type`; nested `object` fields are `{}`; empty / missing
/// schema is `{}` (no `required` filtering — Java iterates every property).
pub fn build_example_content_json(requested_schema: &Value) -> String {
    let mut example = Map::new();
    if let Some(Value::Object(properties)) = requested_schema.get("properties") {
        for (key, schema) in properties {
            example.insert(key.clone(), placeholder_for_property(schema));
        }
    }
    serde_json::to_string(&Value::Object(example)).unwrap_or_else(|_| "{}".to_string())
}

/// Placeholder value for one property schema — mirrors Java
/// `placeholderForProperty`: `string` → `"<string>"`, `integer`/`number` → `0`,
/// `boolean` → `false`, `array` → `[]`, `object` → `{}`, anything else
/// (non-map schema, missing/unknown type) → `"<value>"`.
fn placeholder_for_property(property_schema: &Value) -> Value {
    let Some(map) = property_schema.as_object() else {
        return Value::String("<value>".to_string());
    };
    match map.get("type").and_then(Value::as_str).unwrap_or("") {
        "string" => Value::String("<string>".to_string()),
        "integer" | "number" => Value::Number(0.into()),
        "boolean" => Value::Bool(false),
        "array" => Value::Array(Vec::new()),
        "object" => Value::Object(Map::new()),
        _ => Value::String("<value>".to_string()),
    }
}

/// Mirrors Java `stringField(Map, String)` - the field as a string, or `None`
/// when absent / JSON-null (java `Map.get` returns null for both).
pub fn string_field(map: &Value, key: &str) -> Option<String> {
    map.get(key).and_then(value_to_string)
}

/// Mirrors Java `resumeTextFromUserMessage(String)` - prefers the real
/// user/subtask reply; skips MCP progress synthetic user messages. The trim
/// matches Java's `userText.trim()` before both the blank check and the
/// prefix checks.
pub fn resume_text_from_user_message(user_text: &str) -> Option<String> {
    let trimmed = user_text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("MCP 异步任务进度通知")
        || trimmed.starts_with("MCP异步任务进度通知")
    {
        return None;
    }
    Some(trimmed.to_string())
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

/// Mirrors Java `missingRequiredKeys(Map, Map)`: the required keys of the
/// `requestedSchema` that are missing from `content` (a null content value
/// also counts as missing). Blank required-key entries are skipped. When the
/// schema carries no `required` list, the result is empty (java returns the
/// empty list — no property fallback).
pub fn missing_required_keys(
    requested_schema: &Value,
    content: &Map<String, Value>,
) -> Vec<String> {
    let Some(schema) = requested_schema.as_object() else {
        return Vec::new();
    };
    let Some(Value::Array(required)) = schema.get("required") else {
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
            Some(v) if !v.is_null() => {}
            _ => missing.push(key),
        }
    }
    missing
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
    /// Compare a serialized JSON string against an expected `Value` (key-order
    /// insensitive — rust `serde_json::Map` is a `BTreeMap`).
    fn parsed_eq(actual: &str, expected: Value) -> bool {
        serde_json::from_str::<Value>(actual).map(|v| v == expected).unwrap_or(false)
    }

    use super::*;
    use crate::common::exception::{build_error, StatusCode};
    use crate::duplexagent::async_tasks::api::mcp_async_task_contracts::McpAsyncTaskContracts;
    use crate::duplexagent::async_tasks::input::PendingMcpInput;
    use crate::foundation::tool::mcp::task::mcp_task_state::McpTaskState;
    use crate::foundation::tool::mcp::task::McpTaskStatus;
    use crate::foundation::tool::mcp::task::mcp_elicit_support::form_request;
    use async_trait::async_trait;
    use serde_json::json;
    fn extract_content_object_scalar_and_empty() {
        assert_eq!(
            extract_content(&json!({"content": {"text": "hi"}})),
            json!({"text": "hi"})
        );
        assert_eq!(
            extract_content(&json!({"content": "plain"})),
            json!({"text": "plain"})
        );
        assert_eq!(
            extract_content(&json!({"content": 42})),
            json!({"text": "42"})
        );
        // blank scalar -> empty
        assert_eq!(extract_content(&json!({"content": "  "})), json!({}));
        // absent -> empty
        assert_eq!(extract_content(&json!({})), json!({}));
    }

    #[test]
    fn validate_and_extract_content_checks_ids() {
        let input_resp =
            json!({"correlation_id": "c1", "mcp_task_id": "t1", "content": {"text": "x"}});
        // matching ids -> content
        assert_eq!(
            validate_and_extract_content(&input_resp, Some("c1"), Some("t1")),
            Some(json!({"text": "x"}))
        );
        // mismatched correlation -> None
        assert!(validate_and_extract_content(&input_resp, Some("other"), Some("t1")).is_none());
        // mismatched task -> None
        assert!(validate_and_extract_content(&input_resp, Some("c1"), Some("other")).is_none());
        // None expected -> skip check
        assert_eq!(
            validate_and_extract_content(&input_resp, None, None),
            Some(json!({"text": "x"}))
        );
        // empty content -> None
        let empty = json!({"correlation_id": "c1", "mcp_task_id": "t1"});
        assert!(validate_and_extract_content(&empty, Some("c1"), Some("t1")).is_none());
    }

    #[test]
    fn build_example_content_json_uses_type_placeholders_for_top_level_properties() {
        // Mirrors Java McpInputRespJsonUtilTest
        // buildExampleContentJson_usesTypePlaceholdersForTopLevelProperties.
        let schema = json!({
            "type": "object",
            "properties": {
                "confirmation": {"type": "string"},
                "remember_choice": {"type": "boolean"},
                "wait_seconds": {"type": "integer"},
                "tags": {"type": "array"},
                "meta": {"type": "object", "properties": {"nested": {"type": "string"}}}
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
        // Mirrors Java buildExampleContentJson_emptySchemaIsEmptyObject.
        assert_eq!(build_example_content_json(&Value::Null), "{}");
        assert_eq!(build_example_content_json(&json!({})), "{}");
    }

    #[test]
    fn placeholder_falls_back_to_value_marker() {
        // number alias + unknown/missing type + non-map schema -> "<value>".
        let schema = json!({"properties": {
            "count": {"type": "number"},
            "weird": {"type": "uuid"},
            "bare": "just-a-string"
        }});
        let result = build_example_content_json(&schema);
        assert!(parsed_eq(
            &result,
            json!({"count": 0, "weird": "<value>", "bare": "<value>"})
        ));
    }

    #[test]
    fn resume_text_skips_synthetic_progress_and_returns_real_replies() {
        // Mirrors Java McpInputRespJsonUtilTest.resumeTextFromUserMessage_skipsProgressNotify.
        assert_eq!(
            resume_text_from_user_message(
                "MCP 异步任务进度通知：stage=input_required，mcp_task_id=mock-ui-1。"
            ),
            None
        );
        // Compact prefix variant (Java checks both spellings).
        assert_eq!(
            resume_text_from_user_message("MCP异步任务进度通知：stage=working"),
            None
        );
        assert_eq!(
            resume_text_from_user_message("打开爱奇艺").as_deref(),
            Some("打开爱奇艺")
        );
        assert_eq!(resume_text_from_user_message("第一个").as_deref(), Some("第一个"));
        // Blank / whitespace-only input mirrors Java `isBlank()` → null.
        assert_eq!(resume_text_from_user_message(""), None);
        assert_eq!(resume_text_from_user_message("   "), None);
    }

    #[test]
    fn string_field_handles_absent_and_null() {
        let m = json!({"a": "x", "b": 5, "c": null});
        assert_eq!(string_field(&m, "a"), Some("x".to_string()));
        assert_eq!(string_field(&m, "b"), Some("5".to_string()));
        assert_eq!(string_field(&m, "c"), None); // JSON-null treated as absent
        assert_eq!(string_field(&m, "missing"), None);
    }

    struct StubTaskClient {
        status: McpTaskStatus,
    }

    #[async_trait]
    impl McpTaskClientCapabilities for StubTaskClient {
        async fn call_tool_with_meta(
            &self,
            _tool_name: &str,
            _arguments: &Value,
            _meta: Option<&Value>,
            _timeout: f32,
        ) -> Result<Value, crate::common::exception::BaseError> {
            Err(build_error(StatusCode::Error, "unused"))
        }

        async fn create_task(
            &self,
            _tool_name: &str,
            _arguments: &Value,
            _meta: Option<&Value>,
            _timeout: f32,
        ) -> Result<McpTaskState, crate::common::exception::BaseError> {
            Err(build_error(StatusCode::Error, "unused"))
        }

        async fn get_task(
            &self,
            _task_id: &str,
        ) -> Result<McpTaskState, crate::common::exception::BaseError> {
            Ok(McpTaskState::new(
                "t-try".into(),
                self.status,
                None,
                0,
                None,
                json!({}),
                None,
            ))
        }

        async fn submit_task_result(
            &self,
            _task_id: &str,
            _response_payload: &Value,
        ) -> Result<McpTaskState, crate::common::exception::BaseError> {
            Err(build_error(StatusCode::Error, "unused"))
        }

        async fn fetch_final_result(
            &self,
            _task_id: &str,
        ) -> Result<Value, crate::common::exception::BaseError> {
            Err(build_error(StatusCode::Error, "unused"))
        }
    }

    #[tokio::test]
    #[serial_test::serial(mcp_pending_registry)]
    async fn try_complete_pending_completes_registry() {
        // try_complete_pending resolves the process-wide singleton, so test
        // against it and clean up after.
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
        // The singleton entry is now completed.
        let pending = singleton.find_by_correlation("c-try").expect("present");
        assert!(pending.completed());
        assert_eq!(
            singleton.get_completed_content("c-try"),
            Some(json!({"text": "answer"}))
        );
        // Second try -> NoMatch (already completed).
        assert!(matches!(
            try_complete_pending(&input_resp, "s-try", None).await,
            McpInputRespCompletion::NoMatch
        ));
        // Wrong session -> NoMatch (re-register a fresh open entry).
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

    #[tokio::test]
    #[serial_test::serial(mcp_pending_registry)]
    async fn try_complete_pending_rejects_when_probe_finds_terminal_task() {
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
        let terminal = StubTaskClient {
            status: McpTaskStatus::Completed,
        };
        let completion = try_complete_pending(&input_resp, "s-try", Some(&terminal)).await;
        assert!(completion.is_rejected());
        assert_eq!(
            completion.reject_reason(),
            Some(McpAsyncTaskContracts::TASK_UNAVAILABLE_MESSAGE)
        );
        // The pending slot must remain open (rejected ≠ completed).
        let pending = singleton.find_by_correlation("c-try").expect("present");
        assert!(!pending.completed());
        singleton.clear_for_tests();
    }

    #[tokio::test]
    #[serial_test::serial(mcp_pending_registry)]
    async fn try_complete_pending_succeeds_when_probe_sees_input_required() {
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
        let alive = StubTaskClient {
            status: McpTaskStatus::InputRequired,
        };
        let completion = try_complete_pending(&input_resp, "s-try", Some(&alive)).await;
        assert!(completion.succeeded());
        singleton.clear_for_tests();
    }
}
