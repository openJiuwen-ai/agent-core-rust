//! McpTaskJsonRpc - MCP task wire codec: builds JSON-RPC params and parses
//! task state.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskJsonRpc`.
//! Honors the MCP Tasks extension specification: `pollIntervalMs`/`ttlMs` field
//! names, `inputRequests` on `input_required`, the inlined `result`/`error` on
//! terminal states, and `tasks/update` for submitting client responses.
//! Legacy payloads using the unsuffixed `pollInterval`/`ttl` names are still
//! accepted. User request `_meta` is merged with the task client-capability
//! declaration ("user intent wins").
//! File name mirrors Java `McpTaskJsonRpc.java` (snake_case).

use serde_json::{Map, Value};

use super::mcp_elicit_support::ElicitResult;
use super::mcp_task_state::McpTaskState;
use super::mcp_task_status::McpTaskStatus;

/// Capability declaration key placed under `_meta` for the tasks extension.
pub const CLIENT_CAPABILITIES_META_KEY: &str = "io.modelcontextprotocol/clientCapabilities";

/// Build task-augmented `tools/call` params - mirrors Java
/// `buildTaskToolCallParams`.
pub fn build_task_tool_call_params(
    tool_name: &str,
    arguments: &Value,
    ttl_ms: u64,
    meta: Option<&Value>,
) -> Value {
    let args = if arguments.is_null() {
        serde_json::json!({})
    } else {
        arguments.clone()
    };
    serde_json::json!({
        "name": tool_name,
        "arguments": args,
        "task": { "ttl": ttl_ms },
        "_meta": build_merged_meta(meta),
    })
}

/// Merge the user request `_meta` with the task client-capability declaration.
///
/// The capability declaration is always present so the server treats the
/// request as task-augmented. User keys are applied afterwards, so a caller may
/// override the capability key ("user intent wins").
fn build_merged_meta(user_meta: Option<&Value>) -> Value {
    let mut merged = Map::new();
    merged.insert(
        CLIENT_CAPABILITIES_META_KEY.to_string(),
        serde_json::json!({ "extensions": { "io.modelcontextprotocol/tasks": {} } }),
    );
    if let Some(user) = user_meta {
        if let Some(obj) = user.as_object() {
            for (k, v) in obj {
                merged.insert(k.clone(), v.clone());
            }
        }
    }
    Value::Object(merged)
}

/// 构造任务状态查询参数，保留服务端提供的任务 ID。
pub fn build_get_task_params(task_id: &str) -> Value {
    serde_json::json!({ "taskId": task_id })
}

/// 构造最终结果查询参数，不触发工具执行。
pub fn build_task_result_params(task_id: &str) -> Value {
    serde_json::json!({ "taskId": task_id })
}

/// Build `tasks/update` params carrying client responses to outstanding
/// `inputRequests` - mirrors Java `buildTaskUpdateParams`.
pub fn build_task_update_params(task_id: &str, input_responses: &Value) -> Value {
    let responses = if input_responses.is_null() {
        serde_json::json!({})
    } else {
        input_responses.clone()
    };
    serde_json::json!({ "taskId": task_id, "inputResponses": responses })
}

/// Whether a response is a direct `CallToolResult` (not a task state) -
/// mirrors Java `isDirectToolResult`.
pub fn is_direct_tool_result(response: &Value) -> bool {
    let obj = match response.as_object() {
        Some(o) if !o.is_empty() => o,
        _ => return false,
    };
    if obj
        .get("task")
        .and_then(|v| v.as_object())
        .map_or(false, |t| t.contains_key("taskId"))
    {
        return false;
    }
    // A CreateTaskResult / tasks/get response carries taskId + status at the
    // top level (no "task" wrapper), so it is not a direct CallToolResult.
    if obj.contains_key("taskId") && obj.contains_key("status") {
        return false;
    }
    obj.contains_key("content")
        || obj
            .get("isError")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
}

/// Parse a task state from a `tasks/get` / create response - mirrors Java
/// `parseTaskState`.
pub fn parse_task_state(response: &Value) -> Result<McpTaskState, String> {
    let task_map = extract_task_map(response);
    let obj = task_map
        .as_object()
        .ok_or_else(|| format!("Task response is not an object: {}", response))?;

    let task_id = obj.get("taskId").and_then(string_value).unwrap_or_default();
    if task_id.trim().is_empty() {
        return Err(format!("Task response missing taskId: {}", response));
    }
    let status_raw = obj.get("status").and_then(string_value).unwrap_or_default();
    // 部分 MCP 服务用排队状态表示任务已创建但尚未给出可展示的进度。
    let status = match status_raw.to_ascii_lowercase().as_str() {
        "pending" | "queued" | "processing" | "submitted" => McpTaskStatus::Working,
        _ => McpTaskStatus::from_value(&status_raw)?,
    };
    let poll_interval = first_present(obj, &["pollIntervalMs", "pollInterval"])
        .and_then(long_value)
        .unwrap_or(McpTaskState::DEFAULT_POLL_INTERVAL_MS);
    // Java reads `ttlMs` and only falls back to `ttl` when the value is
    // absent/null (`firstPresent` semantics — a JSON null `ttlMs` falls
    // through to `ttl`).
    // The Java API distinguishes a missing TTL from a malformed supplied value.
    let ttl = first_present(obj, &["ttlMs", "ttl"]).map(|v| long_value(v).unwrap_or_default());
    let status_message = obj.get("statusMessage").and_then(string_value);
    // Java `mapValue`: null / missing / non-map values all become an empty
    // map, so normalize here before constructing the state.
    let input_requests = map_value(obj.get("inputRequests"));
    // Java: `result` first; only when result is null does `error` take over.
    let final_result = match obj.get("result").filter(|v| !v.is_null()) {
        Some(r) => Some(r.clone()),
        None => obj.get("error").filter(|v| !v.is_null()).cloned(),
    };
    let pending_user_choice = boolean_or_null(obj.get("pending_user_choice"));

    let mut state = McpTaskState::new(
        task_id,
        status,
        status_message,
        poll_interval,
        ttl,
        input_requests,
        final_result,
    );
    state.pending_user_choice = pending_user_choice;
    Ok(state)
}

/// Extract the task map: honor a `task` wrapper, else treat the whole response
/// as the task map (spec inlines task fields at top level for tasks/get /
/// CreateTaskResult) - mirrors Java `extractTaskMap`.
pub fn extract_task_map(response: &Value) -> Value {
    if let Some(task) = response.get("task") {
        if task.is_object() {
            return to_plain_map(task);
        }
    }
    response.clone()
}

/// Convert a `tasks/result` response into a `CallToolResult`-shaped JSON -
/// mirrors Java `toCallToolResult`. An empty response becomes an error result.
pub fn to_call_tool_result(response: &Value) -> Value {
    let empty =
        response.is_null() || (response.is_object() && response.as_object().unwrap().is_empty());
    if empty {
        return serde_json::json!({
            "isError": true,
            "content": [{ "type": "text", "text": "Empty tool result" }]
        });
    }
    response.clone()
}

/// Extract the first `elicitation/create` entry from `inputRequests`
/// (key + params), or `None` - mirrors Java `firstElicitationRequest`.
pub fn first_elicitation_request(input_requests: &Value) -> Option<InputRequestEntry> {
    let obj = input_requests.as_object()?;
    if obj.is_empty() {
        return None;
    }
    for (key, value) in obj {
        let req = match value.as_object() {
            Some(r) => r,
            None => continue,
        };
        let method = req.get("method").and_then(string_value).unwrap_or_default();
        if method != "elicitation/create" {
            log::debug!(
                "[MCP-TASK] skipping non-elicitation inputRequest key={} method={}",
                key,
                method
            );
            continue;
        }
        // Java `mapValue(params)`: an object passes through; null / non-map
        // values coerce to an empty map.
        let params = match req.get("params") {
            Some(v) if v.is_object() => v.clone(),
            _ => serde_json::json!({}),
        };
        return Some(InputRequestEntry {
            key: key.clone(),
            params,
        });
    }
    None
}

/// Build the `inputResponses` payload for a single elicitation key from an
/// `ElicitResult` - mirrors Java `elicitResultToInputResponse`.
pub fn elicit_result_to_input_response(result: &ElicitResult) -> Value {
    let mut response = Map::new();
    response.insert(
        "action".to_string(),
        Value::String(result.action.as_str().to_string()),
    );
    // Java `result.content() != null && !result.content().isEmpty()` — an
    // empty content list is omitted.
    if let Some(content) = &result.content {
        let empty_list = content.as_array().map_or(false, |a| a.is_empty());
        if !content.is_null() && !empty_list {
            response.insert("content".to_string(), content.clone());
        }
    }
    Value::Object(response)
}

/// A single outstanding input request: its key (for matching the response) and
/// the deserialized `params` (carrying message/schema) - mirrors Java
/// `record InputRequestEntry`.
#[derive(Debug, Clone)]
pub struct InputRequestEntry {
    pub key: String,
    pub params: Value,
}

/// JSON object keys already have the String type required by the Java map view.
fn to_plain_map(v: &Value) -> Value {
    v.as_object()
        .cloned()
        .map(Value::Object)
        .unwrap_or_else(|| Value::Object(Map::new()))
}
fn map_value(v: Option<&Value>) -> Value {
    to_plain_map(v.unwrap_or(&Value::Null))
}

fn string_value(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Null => None,
        other => Some(other.to_string()),
    }
}

fn long_value(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| {
        v.as_i64()
            .filter(|i| *i >= 0)
            .map(|i| i as u64)
            .or_else(|| v.as_f64().map(|f| f as u64))
            .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
    })
}

fn first_present<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if !v.is_null() {
                return Some(v);
            }
        }
    }
    None
}

fn boolean_or_null(v: Option<&Value>) -> Option<bool> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(s)) => Some(s.eq_ignore_ascii_case("true")),
        Some(other) => Some(other.to_string().eq_ignore_ascii_case("true")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_tool_result_detected() {
        assert!(is_direct_tool_result(&serde_json::json!({
            "content": [{"type": "text", "text": "hi"}]
        })));
        assert!(is_direct_tool_result(
            &serde_json::json!({ "isError": true })
        ));
        // task-wrapped -> not direct
        assert!(!is_direct_tool_result(&serde_json::json!({
            "task": { "taskId": "t1" }
        })));
        // top-level taskId+status -> not direct
        assert!(!is_direct_tool_result(&serde_json::json!({
            "taskId": "t1", "status": "working"
        })));
    }

    #[test]
    fn ttl_default_depends_on_presence_and_value() {
        for (ttl, legacy, expected) in [
            (Value::Null, Value::Null, None),
            (Value::Null, 8.into(), Some(8)),
            ("bad".into(), 8.into(), Some(0)),
            (" 1".into(), 8.into(), Some(0)),
            ("5".into(), 8.into(), Some(5)),
        ] {
            let state =
                parse_task_state(&serde_json::json!({"task":{"taskId":"t","status":"working",
                "ttlMs":ttl,"ttl":legacy,"pollIntervalMs":-2,"inputRequests":"invalid",
                "pending_user_choice":"yes"}}))
                .unwrap();
            assert_eq!(state.ttl_ms, expected);
            assert_eq!(state.poll_interval_ms, 1000);
            assert_eq!(state.input_requests, serde_json::json!({}));
            assert_eq!(state.pending_user_choice, Some(false));
        }
    }

    #[test]
    fn queued_task_aliases_are_nonterminal_without_working_progress() {
        for status in ["pending", "QUEUED", "Processing", "submitted"] {
            let task = serde_json::json!({"taskId":"id","status":status});
            assert_eq!(
                parse_task_state(&task).unwrap().status,
                McpTaskStatus::Working
            );
        }
        assert!(parse_task_state(&serde_json::json!({"taskId":"id","status":"unknown"})).is_err());
    }

    #[test]
    fn parse_task_state_with_legacy_fields() {
        let resp = serde_json::json!({
            "taskId": "t1",
            "status": "WORKING",
            "pollInterval": 500,
            "ttl": 30000,
            "statusMessage": "running",
            "inputRequests": {},
            "result": { "content": [] }
        });
        let s = parse_task_state(&resp).unwrap();
        assert_eq!(s.task_id, "t1");
        assert_eq!(s.status, McpTaskStatus::Working);
        assert_eq!(s.poll_interval_ms, 500);
        assert_eq!(s.ttl_ms, Some(30000));
        assert!(s.final_result.is_some());
        assert!(s.pending_user_choice.is_none());
    }

    #[test]
    fn parse_task_state_reads_pending_user_choice() {
        let resp = serde_json::json!({
            "taskId": "t3",
            "status": "completed",
            "pending_user_choice": true
        });
        let s = parse_task_state(&resp).unwrap();
        assert_eq!(s.pending_user_choice, Some(true));
    }

    #[test]
    fn parse_task_state_error_fallback() {
        let resp = serde_json::json!({
            "taskId": "t2", "status": "failed", "error": "boom"
        });
        let s = parse_task_state(&resp).unwrap();
        assert_eq!(s.status, McpTaskStatus::Failed);
        assert_eq!(s.final_result.unwrap(), serde_json::json!("boom"));
    }

    #[test]
    fn first_elicitation_extracts_params() {
        let reqs = serde_json::json!({
            "k1": { "method": "elicitation/create", "params": { "message": "hi", "requestedSchema": {"type":"object"} } },
            "k2": { "method": "other" }
        });
        let e = first_elicitation_request(&reqs).unwrap();
        assert_eq!(e.key, "k1");
        assert_eq!(e.params["message"], "hi");
    }

    #[test]
    fn merged_meta_user_wins() {
        let user = serde_json::json!({ "io.modelcontextprotocol/clientCapabilities": {"x": 1} });
        let m = build_merged_meta(Some(&user));
        // user override wins
        assert_eq!(m["io.modelcontextprotocol/clientCapabilities"]["x"], 1);
        assert!(m.get("extensions").is_none());
    }
}
