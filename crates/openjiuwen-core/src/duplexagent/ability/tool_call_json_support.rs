//! Tool-call arguments / result JSON helpers extracted from Java
//! `DuplexAbilityManager` via `com.openjiuwen.core.duplexagent.ability.ToolCallJsonSupport`.
//!
//! Keeps history and provider replay free of double-encoded arguments and
//! `Map#toString` pollution.

use serde_json::{Map, Value};

use crate::foundation::llm::message::ToolMessage;
use crate::foundation::llm::tool_call::ToolCall;

/// Serialize helper used to re-emit canonical JSON.
fn to_json(value: &Value) -> String {
    value.to_string()
}

/// Mirror Java `unwrapToolArgsJson`: parse `args`, then descend up to 3 levels
/// when the parsed value is itself a JSON *string* wrapping another JSON
/// object/array/string (models emit `arguments` as `"\"{...}\""`). Returns the
/// outermost object only when it is a JSON object.
pub fn parse_tool_args_to_mutable_map(raw_args: &str) -> Map<String, Value> {
    match unwrap_tool_args_json(raw_args) {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// Unwrap a (possibly double-encoded) tool-args JSON string to a real JSON value.
fn unwrap_tool_args_json(raw_args: &str) -> Option<Value> {
    if raw_args.trim().is_empty() {
        return None;
    }
    let mut parsed = serde_json::from_str::<Value>(raw_args).ok();
    let mut guard = 0;
    while let Some(Value::String(text)) = parsed.as_ref() {
        if guard >= 3 {
            break;
        }
        let trimmed = text.trim();
        if trimmed.is_empty()
            || !(trimmed.starts_with('{') || trimmed.starts_with('[') || trimmed.starts_with('"'))
        {
            break;
        }
        parsed = serde_json::from_str::<Value>(trimmed).ok();
        guard += 1;
    }
    parsed
}

/// Canonical JSON-object string for history / provider replay. Models sometimes
/// emit `arguments` as a JSON string wrapping another JSON object
/// (`"\"{...}\""`); providers reject that shape on the next turn. Mirrors Java
/// `normalizeToolCallArgumentsJson`: only a JSON *object* is reserialized
/// canonically; any other shape (string / array / number / parse failure)
/// passes through `raw_args` untouched.
pub fn normalize_tool_call_arguments_json(raw_args: &str) -> String {
    if raw_args.trim().is_empty() {
        return "{}".to_string();
    }
    match unwrap_tool_args_json(raw_args) {
        Some(Value::Object(map)) => to_json(&Value::Object(map)),
        _ => raw_args.to_string(),
    }
}

/// Copy tool calls with `normalize_tool_call_arguments_json` applied to each
/// `arguments` field. Mirrors Java `normalizeToolCallsForHistory`, preserving
/// `id` / `type` / `name` / `index` on the re-emitted call.
pub fn normalize_tool_calls_for_history(tool_calls: &[ToolCall]) -> Vec<ToolCall> {
    if tool_calls.is_empty() {
        return tool_calls.to_vec();
    }
    let mut out = Vec::with_capacity(tool_calls.len());
    for call in tool_calls {
        let args = normalize_tool_call_arguments_json(&call.arguments);
        // Java compares the normalized args against the original (null
        // original counts as ""), so a blank original normalizes to "{}" and
        // rebuilds the call.
        if args == call.arguments {
            out.push(call.clone());
            continue;
        }
        // Preserve id/type/name/index — mirrors Java `ToolCall.builder()`
        // copying those fields onto a new call with the normalized arguments.
        out.push(ToolCall {
            id: call.id.clone(),
            type_: call.type_.clone(),
            name: call.name.clone(),
            arguments: args,
            index: call.index,
        });
    }
    out
}

/// Mirror Java `unwrapToolResult`: when `result` is a JSON object, prefer
/// `output` / `response` (non-blank) then `result`.
pub fn unwrap_tool_result(result: &Value) -> &Value {
    let Some(map) = result.as_object() else {
        return result;
    };
    for key in ["output", "response"] {
        if let Some(v) = map.get(key) {
            if !v.is_null() && !value_to_str(v).trim().is_empty() {
                return v;
            }
        }
    }
    // Java `if (inner != null) return inner;` — a JSON null `result` falls
    // through to the whole map.
    if let Some(inner) = map.get("result").filter(|v| !v.is_null()) {
        return inner;
    }
    result
}

/// Mirror Java `formatToolResultContent(result)`: strings pass through as-is;
/// everything else is serialized as JSON (never a debug/`toString` rendering).
pub fn format_tool_result_content(result: &Value) -> String {
    match result {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Mirror Java `buildToolMessageContent` =
/// `formatToolResultContent(unwrapToolResult(result))`.
pub fn build_tool_message_content(result: &Value) -> String {
    format_tool_result_content(unwrap_tool_result(result))
}

/// Mirror Java `stringifyRemoteResult`: prefer nested `output`/`response` on
/// remote-agent result maps — returns the RAW value (java returns the Object;
/// the consumer's `formatToolResultContent` then leaves strings unquoted),
/// falling back to the map itself.
pub fn stringify_remote_result(map: &Map<String, Value>) -> Value {
    for key in ["output", "response"] {
        if let Some(v) = map.get(key) {
            if !v.is_null() && !value_to_str(v).trim().is_empty() {
                return v.clone();
            }
        }
    }
    Value::Object(map.clone())
}

/// Mirror Java `buildErrorToolMessage(toolCall, message)`.
pub fn build_error_tool_message(tool_call: &ToolCall, message: &str) -> ToolMessage {
    ToolMessage::new(tool_call.id.as_deref().unwrap_or(""), message)
}

/// JSON stringify helper, mirrored from Java `String.valueOf` guards.
pub fn value_to_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unwraps_double_encoded_json_args() {
        let map = parse_tool_args_to_mutable_map("\"{\\\"a\\\":1}\"");
        assert_eq!(map.get("a"), Some(&json!(1)));
    }

    #[test]
    fn normalize_tool_call_arguments_canonicalizes() {
        let s = normalize_tool_call_arguments_json("\"{\\\"a\\\":1}\"");
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v, json!({"a": 1}));
    }

    #[test]
    fn stringify_remote_result_prefers_output() {
        let mut m = Map::new();
        m.insert("output".into(), json!("hello"));
        m.insert("result".into(), json!("hidden"));
        // Java returns the RAW output value (a String stays unquoted after
        // `formatToolResultContent`).
        assert_eq!(stringify_remote_result(&m), json!("hello"));
        assert_eq!(
            format_tool_result_content(&stringify_remote_result(&m)),
            "hello"
        );
    }

    /// Non-object shapes pass through raw (Java `normalizeToolCallArgumentsJson`
    /// only reserializes a JSON object; a wrapped *string* would otherwise be
    /// re-encoded and pollute history).
    #[test]
    fn normalize_non_object_passes_through_raw() {
        // A JSON string wrapping another string (not an object) must stay raw.
        assert_eq!(
            normalize_tool_call_arguments_json("\"\\\"hi\\\"\""),
            "\"\\\"hi\\\"\""
        );
        // Plain string args stay raw.
        assert_eq!(normalize_tool_call_arguments_json("\"text\""), "\"text\"");
        // Array args stay raw (Java non-Map branch returns rawArgs).
        assert_eq!(normalize_tool_call_arguments_json("[1,2]"), "[1,2]");
    }

    /// The re-emitted call uses the NORMALIZED arguments and preserves
    /// id/type/index (Java `ToolCall.builder()` copy); previously the fix used
    /// the original arguments, so normalization never took effect.
    #[test]
    fn normalize_tool_calls_for_history_applies_and_preserves_fields() {
        let raw = ToolCall {
            id: Some("c1".to_string()),
            type_: "function".to_string(),
            name: "search".to_string(),
            arguments: "\"{\\\"q\\\":1}\"".to_string(),
            index: Some(2),
        };
        let out = normalize_tool_calls_for_history(&[raw]);
        assert_eq!(out.len(), 1);
        // Arguments are now the canonical object JSON, not the double-encoded original.
        let parsed: Value = serde_json::from_str(&out[0].arguments).unwrap();
        assert_eq!(parsed, json!({"q": 1}), "arguments must be normalized");
        assert_ne!(out[0].arguments, "\"{\\\"q\\\":1}\"");
        // Field preservation.
        assert_eq!(out[0].id.as_deref(), Some("c1"));
        assert_eq!(out[0].type_, "function");
        assert_eq!(out[0].name, "search");
        assert_eq!(out[0].index, Some(2));

        // Unchanged arguments keep the original call identity.
        let keep = ToolCall::new("c2", "lookup", "{\"a\":1}");
        assert_eq!(normalize_tool_calls_for_history(&[keep.clone()]), vec![keep]);
    }
}
