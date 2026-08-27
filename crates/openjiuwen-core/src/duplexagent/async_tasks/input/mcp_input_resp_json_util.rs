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

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::duplexagent::async_tasks::input::mcp_pending_input_registry::McpPendingInputRegistry;

/// Mirrors Java `INPUT_RESP_KEY`.
pub const INPUT_RESP_KEY: &str = "input_resp";

/// Mirrors Java `NESTED_PAYLOAD_FIELDS` - tool-arg payload nesting keys checked
/// after the direct `input_resp` key.
const NESTED_PAYLOAD_FIELDS: [&str; 4] = ["actionInfo", "sopInfo", "action_info", "sop_info"];

/// Mirrors Java `parseRootInputResp(String)`. Tries fenced ```json blocks first,
/// then the whole text; returns the first `input_resp` object found.
pub fn parse_root_input_resp(assistant_text: &str) -> Option<Value> {
    if assistant_text.trim().is_empty() {
        return None;
    }
    let trimmed = assistant_text.trim();
    for candidate in candidate_json_bodies(trimmed) {
        if let Some(parsed) = parse_json_object(&candidate) {
            if let Some(input_resp) = extract_input_resp_map(&parsed) {
                return Some(input_resp);
            }
        }
    }
    None
}

/// Mirrors Java `parseInputRespFromToolArgs(Map)`. Extracts `input_resp` from
/// the direct key, then from the nested payload fields.
pub fn parse_input_resp_from_tool_args(args: &Value) -> Option<Value> {
    let obj = args.as_object().filter(|m| !m.is_empty())?;
    if let Some(r) = obj.get(INPUT_RESP_KEY).and_then(parse_input_resp_value) {
        return Some(r);
    }
    for field in NESTED_PAYLOAD_FIELDS {
        if let Some(r) = obj.get(field).and_then(parse_input_resp_value) {
            return Some(r);
        }
    }
    None
}

/// Validate `input_resp` against a waiting pending entry and complete the
/// registry. Mirrors Java `tryCompletePending(Map, String)`. Returns the
/// elicitation content when completion succeeded.
pub fn try_complete_pending(input_resp: &Value, session_id: &str) -> Option<Value> {
    if input_resp.as_object().map_or(true, |m| m.is_empty()) || session_id.is_empty() {
        return None;
    }
    let correlation_id = string_field(input_resp, "correlation_id")?;
    let mcp_task_id = string_field(input_resp, "mcp_task_id")?;
    let registry = McpPendingInputRegistry::instance();
    let pending = registry.find_by_correlation(&correlation_id)?;
    if pending.completed() || pending.session_id() != session_id {
        return None;
    }
    if pending.mcp_task_id() != mcp_task_id.as_str() {
        return None;
    }
    let content =
        validate_and_extract_content(input_resp, Some(&correlation_id), Some(&mcp_task_id))?;
    if registry.complete(&correlation_id, content.clone()) {
        Some(content)
    } else {
        None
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

/// Mirrors Java `extractContent(Map)` - the `content` field as an object, or
/// `{text: <stringified>}` for a non-blank scalar, or an empty object.
pub fn extract_content(input_resp: &Value) -> Value {
    if let Some(content) = input_resp.get("content") {
        if content.is_object() {
            return content.clone();
        }
        if let Some(s) = value_to_string(content) {
            if !s.trim().is_empty() {
                return Value::Object({
                    let mut m = Map::new();
                    m.insert("text".to_string(), Value::String(s));
                    m
                });
            }
        }
    }
    Value::Object(Map::new())
}

/// Mirrors Java `buildExampleContentJson(Map)`. Builds an example content object
/// from the schema's `required` keys (or the first property, or `{text}`).
pub fn build_example_content_json(requested_schema: &Value) -> String {
    let mut example = Map::new();
    let placeholder = Value::String("<填写该字段>".to_string());
    if let Some(Value::Array(required)) = requested_schema.get("required") {
        for key_val in required {
            if let Some(key) = value_to_string(key_val) {
                example.insert(key, placeholder.clone());
            }
        }
    }
    if example.is_empty() {
        if let Some(Value::Object(properties)) = requested_schema.get("properties") {
            if !properties.is_empty() {
                // NOTE: java takes the insertion-first property (LinkedHashMap);
                // rust takes the sorted-first (BTreeMap) without `preserve_order`.
                // Documented divergence - either yields a valid example.
                if let Some((first_key, _)) = properties.iter().next() {
                    example.insert(first_key.clone(), placeholder.clone());
                }
            }
        }
    }
    if example.is_empty() {
        example.insert(
            "text".to_string(),
            Value::String("<填写输入内容>".to_string()),
        );
    }
    serde_json::to_string(&Value::Object(example))
        .unwrap_or_else(|_| r#"{"text": "<填写输入内容>"}"#.to_string())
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

/// Mirrors Java `missingRequiredKeys(Map, Map)` - the required keys of the
/// `requestedSchema` not present in `content`. When the schema has no `required`
/// list, falls back to the first property key (matching
/// [`build_example_content_json`]'s property fallback).
pub fn missing_required_keys(
    requested_schema: &Value,
    content: &Map<String, Value>,
) -> Vec<String> {
    if requested_schema.is_object() {
        if let Some(Value::Array(required)) = requested_schema.get("required") {
            let mut missing = Vec::new();
            for key_val in required {
                if let Some(key) = value_to_string(key_val) {
                    if !content.contains_key(&key) {
                        missing.push(key);
                    }
                }
            }
            return missing;
        }
        if let Some(Value::Object(properties)) = requested_schema.get("properties") {
            if let Some((first_key, _)) = properties.iter().next() {
                if !content.contains_key(first_key) {
                    return vec![first_key.clone()];
                }
            }
        }
    }
    Vec::new()
}

/// Mirrors Java `parseInputRespValue(Object)` (private). `raw` is an object or a
/// JSON string.
fn parse_input_resp_value(raw: &Value) -> Option<Value> {
    match raw {
        Value::Object(_) => {
            if raw.get(INPUT_RESP_KEY).is_some() {
                return extract_input_resp_map(raw);
            }
            if raw.get("mcp_task_id").is_some() && raw.get("correlation_id").is_some() {
                return Some(raw.clone());
            }
            None
        }
        Value::String(s) if !s.trim().is_empty() => {
            let parsed = parse_json_object(s.trim())?;
            if parsed.get(INPUT_RESP_KEY).is_some() {
                return extract_input_resp_map(&parsed);
            }
            if parsed.get("mcp_task_id").is_some() && parsed.get("correlation_id").is_some() {
                return Some(parsed);
            }
            None
        }
        _ => None,
    }
}

/// Mirrors Java `extractInputRespMap(Map)` (private) - `root[input_resp]` as an
/// object.
fn extract_input_resp_map(root: &Value) -> Option<Value> {
    root.get(INPUT_RESP_KEY).filter(|v| v.is_object()).cloned()
}

/// Mirrors Java `candidateJsonBodies(String)` (private) - fenced ```json blocks
/// (trimmed, non-blank) followed by the whole text.
fn candidate_json_bodies(text: &str) -> Vec<String> {
    let mut candidates = Vec::new();
    let re = fence_regex();
    for caps in re.captures_iter(text) {
        if let Some(m) = caps.get(1) {
            let fenced = m.as_str().trim();
            if !fenced.is_empty() {
                candidates.push(fenced.to_string());
            }
        }
    }
    candidates.push(text.to_string());
    candidates
}

fn fence_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)```(?:json)?\s*([\s\S]*?)```").expect("valid fence regex"))
}

/// Mirrors Java `parseJsonObject(String)` (private) - parse to an object, or
/// `None` (java `readValue` to `Map` throws for non-objects).
fn parse_json_object(json: &str) -> Option<Value> {
    serde_json::from_str::<Value>(json)
        .ok()
        .filter(|v| v.is_object())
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
    fn parse_root_input_resp_from_fenced_block() {
        let text = "here is the response:\n```json\n{\"input_resp\": {\"mcp_task_id\": \"t1\", \"correlation_id\": \"c1\", \"content\": {\"text\": \"hi\"}}}\n```\n";
        let r = parse_root_input_resp(text).expect("parsed");
        assert_eq!(
            r,
            json!({"mcp_task_id": "t1", "correlation_id": "c1", "content": {"text": "hi"}})
        );
    }

    #[test]
    fn parse_root_input_resp_from_raw_text() {
        let text = "{\"input_resp\": {\"correlation_id\": \"c1\"}}";
        let r = parse_root_input_resp(text).expect("parsed");
        assert_eq!(r, json!({"correlation_id": "c1"}));
    }

    #[test]
    fn parse_root_input_resp_blank_returns_none() {
        assert!(parse_root_input_resp("   ").is_none());
        assert!(parse_root_input_resp("not json").is_none());
    }

    #[test]
    fn parse_input_resp_from_tool_args_direct_and_nested() {
        // direct input_resp (inner must carry both ids, mirroring java)
        let args = json!({"input_resp": {"mcp_task_id": "t1", "correlation_id": "c1"}});
        assert_eq!(
            parse_input_resp_from_tool_args(&args),
            Some(json!({"mcp_task_id": "t1", "correlation_id": "c1"}))
        );
        // direct input_resp missing mcp_task_id -> None (java requires both ids)
        let args = json!({"input_resp": {"correlation_id": "c1"}});
        assert!(parse_input_resp_from_tool_args(&args).is_none());
        // nested under actionInfo (stringified JSON)
        let args = json!({"actionInfo": "{\"input_resp\": {\"correlation_id\": \"c2\"}}"});
        assert_eq!(
            parse_input_resp_from_tool_args(&args),
            Some(json!({"correlation_id": "c2"}))
        );
        // nested object already carrying mcp_task_id + correlation_id
        let args = json!({"sop_info": {"mcp_task_id": "t1", "correlation_id": "c3"}});
        assert_eq!(
            parse_input_resp_from_tool_args(&args),
            Some(json!({"mcp_task_id": "t1", "correlation_id": "c3"}))
        );
        // empty args
        assert!(parse_input_resp_from_tool_args(&json!({})).is_none());
    }

    #[test]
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
    fn build_example_content_json_required_fields() {
        let schema = json!({"required": ["name", "age"], "properties": {}});
        let result = build_example_content_json(&schema);
        assert!(parsed_eq(
            &result,
            json!({"name": "<填写该字段>", "age": "<填写该字段>"})
        ));
    }

    #[test]
    fn build_example_content_json_properties_fallback() {
        // single property -> deterministic regardless of map ordering.
        let schema = json!({"properties": {"only_field": {"type": "string"}}});
        let result = build_example_content_json(&schema);
        assert!(parsed_eq(&result, json!({"only_field": "<填写该字段>"})));
    }

    #[test]
    fn build_example_content_json_empty_falls_back_to_text() {
        let result = build_example_content_json(&json!({}));
        assert!(parsed_eq(&result, json!({"text": "<填写输入内容>"})));
    }

    #[test]
    fn string_field_handles_absent_and_null() {
        let m = json!({"a": "x", "b": 5, "c": null});
        assert_eq!(string_field(&m, "a"), Some("x".to_string()));
        assert_eq!(string_field(&m, "b"), Some("5".to_string()));
        assert_eq!(string_field(&m, "c"), None); // JSON-null treated as absent
        assert_eq!(string_field(&m, "missing"), None);
    }

    #[test]
    fn try_complete_pending_completes_registry() {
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
        let content = try_complete_pending(&input_resp, "s-try").expect("completed");
        assert_eq!(content, json!({"text": "answer"}));
        // The singleton entry is now completed.
        let pending = singleton.find_by_correlation("c-try").expect("present");
        assert!(pending.completed());
        assert_eq!(
            singleton.get_completed_content("c-try"),
            Some(json!({"text": "answer"}))
        );
        // Second try returns None (already completed).
        assert!(try_complete_pending(&input_resp, "s-try").is_none());
        // Wrong session -> None (re-register a fresh open entry).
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
        assert!(try_complete_pending(&input_resp, "wrong-session").is_none());
        singleton.clear_for_tests();
    }
}
