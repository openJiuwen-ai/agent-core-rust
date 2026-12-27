//! McpTaskRpcSteps - step-wise MCP task RPC primitives for async task runners.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskRpcSteps`,
//! but drives every RPC via [`McpClient::send_custom_request`] instead of the
//! Java SDK's `McpSyncClient` + reflection (`McpSdkRpcSupport`). This keeps the
//! core transport-agnostic: any client that opts into `send_custom_request`
//! (stdio / streamable_http) gains full task support with no SDK coupling.
//! File name mirrors Java `McpTaskRpcSteps.java` (snake_case).
//!
//! Like Java, the four lifecycle RPC bodies live here **once**: the trait
//! implementors ([`super::mcp_task_client::McpTaskClient`], the facade's
//! `SdkMcpClient`) delegate to these primitives; the async runner reuses the
//! elicitation helpers below.
//!
//! Lifecycle:
//! - [`create_task`] issues a task-augmented `tools/call`. A direct
//!   `CallToolResult` (server skipped the task lifecycle) is folded into a
//!   terminal completed state with the result inlined as `final_result`.
//! - [`get_task`] polls state via `tasks/get`.
//! - [`submit_task_update`] answers an `input_required` prompt via
//!   `tasks/update`, carrying `inputResponses` for each outstanding
//!   elicitation key.
//! - [`fetch_final_result`] reads the terminal `CallToolResult`: prefers an
//!   inlined `final_result`, falls back to `tasks/result`.
//!
//! Elicitation helpers mirror the Java elicitation flow: an `input_required`
//! task carries `inputRequests` keyed by request id; each entry's
//! `elicitation/create` method+params are surfaced to the host, and the host's
//! `ElicitResult` is folded back into `inputResponses` keyed by the same id.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::tools::mcp::McpClient;
use crate::tools::mcp::NO_TIMEOUT;

use super::mcp_elicit_support::{form_request, ElicitFormRequest, ElicitResult};
use super::mcp_task_json_rpc as json_rpc;
use super::mcp_task_state::McpTaskState;
use super::mcp_task_status::McpTaskStatus;
use super::DEFAULT_TASK_TTL_MS;

/// 解析 Java 的毫秒生存期。接受数值与整数字符串，不把小数截断到另一生存期。
pub(crate) fn task_ttl_ms(raw: Option<&Value>) -> Result<i64, BaseError> {
    let value = match raw {
        Some(Value::String(s)) => exact_positive_integer(s.trim()),
        Some(Value::Number(n)) => exact_positive_integer(&n.to_string()),
        None | Some(Value::Null) => return Ok(DEFAULT_TASK_TTL_MS as i64),
        _ => None,
    };
    value.ok_or_else(|| {
        build_error(
            StatusCode::ConfigError,
            "MCP params.task_ttl_ms must be a positive integer in milliseconds",
        )
    })
}

fn exact_positive_integer(text: &str) -> Option<i64> {
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().ok()?),
        None => (text, 0),
    };
    let mantissa = mantissa.strip_prefix('+').unwrap_or(mantissa);
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if !whole
        .bytes()
        .chain(fraction.bytes())
        .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let digits = format!("{whole}{fraction}");
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return None;
    }
    let scale = i32::try_from(fraction.len()).ok()?.checked_sub(exponent)?;
    let n = if scale > 0 {
        let (integer, tail) = digits.split_at_checked(digits.len().checked_sub(scale as usize)?)?;
        if !tail.bytes().all(|b| b == b'0') {
            return None;
        }
        integer.parse::<i64>().ok()?
    } else {
        let zeros = scale.unsigned_abs();
        if zeros > 18 {
            return None;
        }
        digits.parse::<i64>().ok()?.checked_mul(10i64.pow(zeros))?
    };
    (n > 0).then_some(n)
}

/// Send a task-augmented `tools/call` and return the initial task state.
///
/// A direct `CallToolResult` (the server executed the tool inline rather than
/// entering the task lifecycle) is folded into a terminal completed state via
/// [`direct_as_completed_state`].
pub async fn create_task(
    client: &dyn McpClient,
    tool_name: &str,
    arguments: &Value,
    meta: Option<&Value>,
    timeout: f32,
) -> Result<McpTaskState, BaseError> {
    create_task_with_ttl(
        client,
        tool_name,
        arguments,
        meta,
        timeout,
        DEFAULT_TASK_TTL_MS,
    )
    .await
}

/// The server-side task lifetime is independent of the client RPC timeout.
pub async fn create_task_with_ttl(
    client: &dyn McpClient,
    tool_name: &str,
    arguments: &Value,
    meta: Option<&Value>,
    timeout: f32,
    task_ttl_ms: u64,
) -> Result<McpTaskState, BaseError> {
    if task_ttl_ms == 0 || task_ttl_ms > i64::MAX as u64 {
        return Err(build_error(
            StatusCode::ToolMcpExecutionError,
            "task_ttl_ms must be a positive integer".to_owned(),
        ));
    }
    let params = json_rpc::build_task_tool_call_params(tool_name, arguments, task_ttl_ms, meta);
    let response = normalize_response(
        client
            .send_custom_request("tools/call", &params, timeout)
            .await?,
    );
    if json_rpc::is_direct_tool_result(&response) {
        return Ok(direct_as_completed_state(response));
    }
    json_rpc::parse_task_state(&response)
        .map_err(|e| build_error(StatusCode::ToolMcpExecutionError, e))
}

/// Poll a task's state via `tasks/get`.
pub async fn get_task(client: &dyn McpClient, task_id: &str) -> Result<McpTaskState, BaseError> {
    let params = json_rpc::build_get_task_params(task_id);
    let response = normalize_response(
        client
            .send_custom_request("tasks/get", &params, NO_TIMEOUT)
            .await?,
    );
    json_rpc::parse_task_state(&response)
        .map_err(|e| build_error(StatusCode::ToolMcpExecutionError, e))
}

/// Submit client responses to outstanding `inputRequests` via `tasks/update`.
///
/// `tasks/update` returns an empty acknowledgement, so only transport errors
/// surface here.
pub async fn submit_task_update(
    client: &dyn McpClient,
    task_id: &str,
    input_responses: &Value,
) -> Result<(), BaseError> {
    let params = json_rpc::build_task_update_params(task_id, input_responses);
    client
        .send_custom_request("tasks/update", &params, NO_TIMEOUT)
        .await?;
    Ok(())
}

/// Read the terminal `CallToolResult` for a task - mirrors Java
/// `fetchFinalResult`.
///
/// For `failed`/`cancelled` tasks the status message (or a generic label) is
/// returned as an error `CallToolResult`. Otherwise prefers an inlined
/// `final_result` (object -> compacted, scalar -> text content), falling back
/// to `tasks/result` when absent.
pub async fn fetch_final_result(
    client: &dyn McpClient,
    task: &McpTaskState,
) -> Result<Value, BaseError> {
    if matches!(
        task.status,
        McpTaskStatus::Failed | McpTaskStatus::Cancelled
    ) {
        let message = task
            .status_message
            .as_deref()
            .filter(|m| !is_java_blank(m))
            .map(|m| m.to_string())
            .unwrap_or_else(|| format!("MCP task {}", task.status.value()));
        return Ok(serde_json::json!({
            "isError": true,
            "content": [{ "type": "text", "text": message }]
        }));
    }
    if let Some(final_result) = task.final_result.as_ref().filter(|v| !v.is_null()) {
        if let Some(map) = final_result.as_object() {
            if !map.is_empty() {
                return Ok(json_rpc::to_call_tool_result(final_result));
            }
        }
        return Ok(serde_json::json!({
            "isError": false,
            "content": [{ "type": "text", "text": scalar_text_content(final_result) }]
        }));
    }
    let params = json_rpc::build_task_result_params(&task.task_id);
    let response = normalize_response(
        client
            .send_custom_request("tasks/result", &params, NO_TIMEOUT)
            .await?,
    );
    Ok(json_rpc::to_call_tool_result(&response))
}

/// Java `McpSdkRpcSupport.sendRequest` maps a null SDK result to an empty map
/// before any consumer parses it (the reflection `sendRequest` returns
/// `Map.of()`); rust responses are already `serde_json::Value`, so this only
/// normalizes `null` to an empty object. Applied by every lifecycle step that
/// parses its response, mirroring the Java layer placement.
pub(crate) fn normalize_response(response: Value) -> Value {
    if response.is_null() {
        return serde_json::json!({});
    }
    response
}

// ---------------------------------------------------------------------------
// Elicitation helpers
// ---------------------------------------------------------------------------

/// Build an `ElicitFormRequest` from a task's first outstanding elicitation -
/// mirrors Java `buildElicitRequest`. Falls back to a generic message + empty
/// schema when the server sent no usable params.
pub fn build_elicit_request(task: &McpTaskState) -> ElicitFormRequest {
    match json_rpc::first_elicitation_request(&task.input_requests) {
        None => form_request(
            &format!("MCP task {} requires input", task.task_id),
            serde_json::json!({}),
        ),
        Some(entry) => {
            let params = &entry.params;
            let message = params
                .get("message")
                .and_then(|v| v.as_str())
                .filter(|m| !is_java_blank(m))
                .map(|m| m.to_string())
                .unwrap_or_else(|| format!("MCP task {} requires input", task.task_id));
            let requested_schema = params
                .get("requestedSchema")
                .cloned()
                .filter(|v| v.is_object())
                .unwrap_or(serde_json::json!({}));
            form_request(&message, requested_schema)
        }
    }
}

/// First outstanding elicitation entry, or `None` - mirrors Java
/// `firstElicitation`.
pub fn first_elicitation(task: &McpTaskState) -> Option<json_rpc::InputRequestEntry> {
    json_rpc::first_elicitation_request(&task.input_requests)
}

/// Whether the task is waiting on an elicitation response - mirrors Java
/// `hasOutstandingElicitation`.
pub fn has_outstanding_elicitation(task: &McpTaskState) -> bool {
    first_elicitation(task).is_some()
}

/// Key of the first outstanding elicitation, or `None` - mirrors Java
/// `firstElicitationKey`.
pub fn first_elicitation_key(task: &McpTaskState) -> Option<String> {
    first_elicitation(task).map(|e| e.key)
}

/// Build the full `inputResponses` payload for a task's first outstanding
/// elicitation from an `ElicitResult` - mirrors Java
/// `inputResponsesForElicitResult`. Returns an empty object when the task has
/// no outstanding elicitation (defensive; callers gate on
/// [`has_outstanding_elicitation`]).
pub fn input_responses_for_elicit_result(task: &McpTaskState, result: &ElicitResult) -> Value {
    match first_elicitation(task) {
        None => serde_json::json!({}),
        Some(entry) => elicit_response_for_key(&entry, result),
    }
}

/// Build a single-key `inputResponses` payload for one elicitation entry -
/// mirrors Java `elicitResponseForKey`.
pub fn elicit_response_for_key(
    elicitation: &json_rpc::InputRequestEntry,
    result: &ElicitResult,
) -> Value {
    let mut payload = Map::new();
    payload.insert(
        elicitation.key.clone(),
        json_rpc::elicit_result_to_input_response(result),
    );
    Value::Object(payload)
}

// ---------------------------------------------------------------------------
// Direct-result folding
// ---------------------------------------------------------------------------

/// Fold a direct `CallToolResult` into a terminal completed task state -
/// mirrors Java `directAsCompletedState`.
///
/// Java derives the synthetic task id from `"direct-" +
/// Integer.toHexString(response.hashCode())`. Rust has no `Object.hashCode`, so
/// a stable hash of the serialized response substitutes (the id is only used
/// to label a terminal state that is never polled).
pub fn direct_as_completed_state(direct_response: Value) -> McpTaskState {
    let suffix = deterministic_hash(&direct_response.to_string());
    McpTaskState::new(
        format!("direct-{:x}", suffix),
        McpTaskStatus::Completed,
        None,
        0,
        None,
        serde_json::json!({}),
        Some(direct_response),
    )
}

/// Stable hash of a string for synthetic task ids. `DefaultHasher` uses a
/// fixed seed, so identical inputs hash identically across calls.
fn deterministic_hash(s: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    hasher.finish()
}

/// Java `String.isBlank()` semantics for the message guard.
fn is_java_blank(s: &str) -> bool {
    s.is_empty() || s.chars().all(char::is_whitespace)
}

/// Java `String.valueOf(Object)` for the scalar `finalResult` text: a JSON
/// string is unwrapped (no quotes), everything else is stringified.
fn scalar_text_content(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_response_converts_null_to_empty_object() {
        assert_eq!(
            normalize_response(serde_json::Value::Null),
            serde_json::json!({})
        );
        let v = serde_json::json!({"a":1});
        assert_eq!(normalize_response(v.clone()), v);
    }

    #[test]
    fn direct_result_folds_to_completed() {
        let resp = serde_json::json!({
            "content": [{ "type": "text", "text": "done" }]
        });
        let state = direct_as_completed_state(resp.clone());
        assert_eq!(state.status, McpTaskStatus::Completed);
        assert!(state.task_id.starts_with("direct-"));
        assert_eq!(state.final_result, Some(resp));
    }

    #[test]
    fn direct_state_is_terminal_and_not_polled() {
        // direct ids are unique per distinct payload
        let a =
            direct_as_completed_state(serde_json::json!({"content":[{"type":"text","text":"a"}]}));
        let b =
            direct_as_completed_state(serde_json::json!({"content":[{"type":"text","text":"b"}]}));
        assert_ne!(a.task_id, b.task_id);
    }

    #[test]
    fn elicit_response_for_key_carries_action_and_content() {
        let entry = json_rpc::InputRequestEntry {
            key: "k1".to_string(),
            params: serde_json::json!({}),
        };
        let result = ElicitResult {
            action: super::super::mcp_elicit_support::ElicitAction::Accept,
            content: Some(serde_json::json!({"answer": 42})),
        };
        let payload = elicit_response_for_key(&entry, &result);
        assert_eq!(payload["k1"]["action"], "accept");
        assert_eq!(payload["k1"]["content"]["answer"], 42);
    }

    #[test]
    fn build_elicit_request_falls_back_when_no_input_requests() {
        let task = McpTaskState::new(
            "t1".to_string(),
            McpTaskStatus::InputRequired,
            None,
            0,
            None,
            serde_json::json!({}),
            None,
        );
        let req = build_elicit_request(&task);
        assert!(req.message.contains("t1"));
        assert!(req.requested_schema.is_object());
    }

    #[test]
    fn build_elicit_request_treats_blank_message_as_missing() {
        let task = McpTaskState::new(
            "t1".to_string(),
            McpTaskStatus::InputRequired,
            None,
            0,
            None,
            serde_json::json!({
                "k1": {
                    "method": "elicitation/create",
                    "params": { "message": "   " }
                }
            }),
            None,
        );
        let req = build_elicit_request(&task);
        assert_eq!(req.message, "MCP task t1 requires input");
    }

    #[test]
    fn scalar_text_content_matches_java_string_value_of() {
        assert_eq!(scalar_text_content(&serde_json::json!("done")), "done");
        assert_eq!(scalar_text_content(&serde_json::json!(42)), "42");
        assert_eq!(scalar_text_content(&serde_json::json!(true)), "true");
        assert_eq!(scalar_text_content(&serde_json::json!(null)), "null");
    }
}
