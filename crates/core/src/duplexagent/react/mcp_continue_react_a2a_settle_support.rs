//! Closes deferred A2A slots when an MCP terminal `continue_react` progress
//! round finishes its background ReAct chain (answer, error, or
//! max-iterations).
//!
//! Mirrors Java `McpContinueReactA2aSettleSupport` (1:1 file mirror, in the
//! `react` package). Speak-only progress rounds settle via the MCP task
//! progress notify rail; terminal `continue_react` intentionally skips that
//! path so tools can keep running — this helper completes the slot when the
//! chain exits.

use serde_json::{Map, Value};

use crate::duplexagent::async_tasks::api::mcp_async_task_progress_payload::McpAsyncTaskProgressPayload;
use crate::duplexagent::async_tasks::runner::mcp_async_task_context::McpAsyncTaskContext;
use crate::duplexagent::duplex_async_delegation_handoff::DuplexAsyncDelegationHandoff;
use crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy;
use crate::duplexagent::schema::background_delegation_handoff::BackgroundDelegationHandoff;
use crate::duplexagent::schema::deferred_a2a_handoff_settle;

/// Settle the deferred A2A slot after a successful `continue_react` progress
/// round - mirrors Java `maybeSettleAfterProgressReact`.
pub async fn maybe_settle_after_progress_react(
    policy: &BackgroundCompletionPolicy,
    payload: Option<&McpAsyncTaskProgressPayload>,
    react_result: Option<&Map<String, Value>>,
) {
    if !should_settle(policy, payload, react_result).await {
        return;
    }
    let Some(payload) = payload else {
        return;
    };
    // Java logs the skip for a missing a2a id AND a missing pending slot
    // (`a2aTaskId == null || !hasPendingSettle(a2aTaskId)`); a null id logs
    // as "null".
    let a2a_task_id = resolve_a2a_task_id(Some(payload));
    let log_id = a2a_task_id.as_deref().unwrap_or("null");
    let pending = a2a_task_id
        .as_deref()
        .map_or(false, |id| DuplexAsyncDelegationHandoff::has_pending_settle(id));
    if !pending {
        log::info!(
            "[MCP-CONTINUE-REACT-A2A] skip settle: no pending slot a2aTaskId={}, mcpTaskId={}",
            log_id,
            payload.mcp_task_id().unwrap_or("null")
        );
        return;
    }
    let a2a_task_id = a2a_task_id.expect("pending check implies a resolved id");
    let settle = build_settle_payload(Some(payload), react_result);
    let settled = DuplexAsyncDelegationHandoff::complete_settle(
        &a2a_task_id,
        Some(Value::Object(settle.clone())),
    );
    if settled {
        log::info!(
            "[MCP-CONTINUE-REACT-A2A] A2A settle ok a2aTaskId={}, stage={}, mcpTaskId={}, resultType={}",
            a2a_task_id,
            payload.stage(),
            payload.mcp_task_id().unwrap_or("null"),
            settle.get("result_type").and_then(Value::as_str).unwrap_or("")
        );
    } else {
        log::warn!(
            "[MCP-CONTINUE-REACT-A2A] A2A settle dropped a2aTaskId={}, mcpTaskId={}",
            a2a_task_id,
            payload.mcp_task_id().unwrap_or("null")
        );
    }
    if let Some(mcp_task_id) = payload.mcp_task_id() {
        DuplexAsyncDelegationHandoff::after_progress_settled(mcp_task_id, payload.stage());
    }
}

/// Settle the deferred A2A slot with a failure answer after a
/// `continue_react` progress round errored - mirrors Java
/// `maybeFailAfterProgressReact`.
pub async fn maybe_fail_after_progress_react(
    policy: &BackgroundCompletionPolicy,
    payload: Option<&McpAsyncTaskProgressPayload>,
    error: Option<&str>,
) {
    if !should_settle(policy, payload, None).await {
        return;
    }
    let Some(payload) = payload else {
        return;
    };
    let Some(a2a_task_id) = resolve_a2a_task_id(Some(payload)) else {
        return;
    };
    if !DuplexAsyncDelegationHandoff::has_pending_settle(&a2a_task_id) {
        return;
    }
    let message = match error {
        Some(e) if !e.trim().is_empty() => e,
        _ => "continue_react background round failed",
    };
    let mut failure = Map::new();
    failure.insert(
        "result_type".to_string(),
        Value::String("answer".to_string()),
    );
    failure.insert(
        "output".to_string(),
        Value::String(format!("后台多媒体任务失败：{message}")),
    );
    failure.insert("error".to_string(), Value::Bool(true));
    let settle = build_settle_payload(Some(payload), Some(&failure));
    DuplexAsyncDelegationHandoff::complete_settle(&a2a_task_id, Some(Value::Object(settle)));
    if let Some(mcp_task_id) = payload.mcp_task_id() {
        DuplexAsyncDelegationHandoff::after_progress_settled(mcp_task_id, payload.stage());
    }
}

/// Whether this round must settle: `continue_react` policy + terminal payload,
/// no nested handoff in the result, and no in-flight delegated MCP task for
/// the a2a id. Mirrors Java `shouldSettle`.
async fn should_settle(
    policy: &BackgroundCompletionPolicy,
    payload: Option<&McpAsyncTaskProgressPayload>,
    react_result: Option<&Map<String, Value>>,
) -> bool {
    if !policy.continues_react_on_mcp_terminal() {
        return false;
    }
    let Some(payload) = payload else {
        return false;
    };
    if !payload.is_terminal() {
        return false;
    }
    if let Some(result) = react_result {
        // Java `stringOrNull` trims the value before comparing.
        if let Some(result_type) = string_or_null(result.get("result_type")) {
            if result_type.eq_ignore_ascii_case(BackgroundDelegationHandoff::RESULT_TYPE) {
                log::info!(
                    "[MCP-CONTINUE-REACT-A2A] skip settle: nested MCP handoff in flight, mcpTaskId={}",
                    payload.mcp_task_id().unwrap_or("null")
                );
                return false;
            }
        }
    }
    // Java passes the possibly-null a2a id to `hasLiveDelegatedTaskForA2a`
    // (null-safe -> false) and still returns true afterwards.
    let a2a_task_id = resolve_a2a_task_id(Some(payload)).unwrap_or_default();
    let log_id = if a2a_task_id.is_empty() {
        "null"
    } else {
        a2a_task_id.as_str()
    };
    if McpAsyncTaskContext::has_live_delegated_task_for_a2a(&a2a_task_id).await {
        log::info!(
            "[MCP-CONTINUE-REACT-A2A] skip settle: in-flight MCP for a2aTaskId={}, completedMcpTaskId={}",
            log_id,
            payload.mcp_task_id().unwrap_or("null")
        );
        return false;
    }
    true
}

/// Mirror Java `stringOrNull`: `String.valueOf(value).trim()`, empty → null.
fn string_or_null(v: Option<&Value>) -> Option<String> {
    let text = match v? {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Resolve the a2a task id: the MCP bridge first, then the payload's own
/// field, then the task-scoped current. Mirrors Java `resolveA2aTaskId`.
fn resolve_a2a_task_id(payload: Option<&McpAsyncTaskProgressPayload>) -> Option<String> {
    let Some(payload) = payload else {
        return deferred_a2a_handoff_settle::current_a2a_task_id();
    };
    if let Some(mcp_task_id) = payload.mcp_task_id() {
        if let Some(from_bridge) = DuplexAsyncDelegationHandoff::a2a_task_id_for_mcp(mcp_task_id) {
            if !from_bridge.trim().is_empty() {
                return Some(from_bridge);
            }
        }
    }
    if let Some(a2a) = payload.a2a_task_id() {
        if !a2a.trim().is_empty() {
            return Some(a2a.to_string());
        }
    }
    deferred_a2a_handoff_settle::current_a2a_task_id()
}

/// Build the settle payload from the react result and progress payload -
/// mirrors Java `buildSettlePayload`.
pub fn build_settle_payload(
    payload: Option<&McpAsyncTaskProgressPayload>,
    react_result: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    let mut settle = Map::new();
    // Java `stringOrNull(reactResult.get("result_type"))` trims (and accepts
    // non-string values via `String.valueOf`).
    let result_type = react_result.and_then(|r| string_or_null(r.get("result_type")));
    let is_error = react_result
        .and_then(|r| r.get("error"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if result_type.is_some_and(|rt| rt.eq_ignore_ascii_case("input_required")) {
        settle.insert(
            "result_type".to_string(),
            Value::String("input_required".to_string()),
        );
    } else {
        settle.insert(
            "result_type".to_string(),
            Value::String("answer".to_string()),
        );
    }
    if is_error {
        settle.insert("error".to_string(), Value::Bool(true));
    }

    let output_value: Option<Value> = react_result
        .and_then(|r| r.get("output"))
        .filter(|v| !is_blank_value(v))
        .cloned()
        .or_else(|| {
            react_result
                .and_then(|r| r.get("response"))
                .filter(|v| !is_blank_value(v))
                .cloned()
        })
        .or_else(|| {
            payload
                .and_then(|p| p.message())
                .filter(|m| !m.trim().is_empty())
                .map(|m| Value::String(m.to_string()))
        });
    let output_text = match output_value {
        Some(v) => value_text(&v),
        None => "长程任务任务已完成".to_string(),
    };
    settle.insert("output".to_string(), Value::String(output_text.clone()));

    let mut meta = Map::new();
    if let Some(r) = react_result {
        if let Some(Value::Object(react_meta)) = r.get("_meta") {
            for (key, value) in react_meta {
                meta.insert(key.clone(), value.clone());
            }
        }
    }
    if let Some(p) = payload {
        meta.insert("stage".to_string(), Value::String(p.stage().to_string()));
        if let Some(v) = p.mcp_task_id() {
            meta.insert("mcp_task_id".to_string(), Value::String(v.to_string()));
        }
        if let Some(v) = p.correlation_id() {
            meta.insert("correlation_id".to_string(), Value::String(v.to_string()));
        }
        if let Some(v) = p.sa_session_id() {
            meta.insert("sessionId".to_string(), Value::String(v.to_string()));
        }
        if let Some(v) = p.source_agent() {
            meta.insert("source_agent".to_string(), Value::String(v.to_string()));
        }
        if let Some(v) = p.a2a_task_id() {
            meta.insert("a2a_task_id".to_string(), Value::String(v.to_string()));
        }
        if let Some(m) = p.message() {
            if !m.trim().is_empty() && !looks_like_notify_envelope(&output_text) {
                meta.insert("message".to_string(), Value::String(m.to_string()));
            }
        }
    }
    settle.insert("_meta".to_string(), Value::Object(meta));
    settle
}

fn looks_like_notify_envelope(output: &str) -> bool {
    if output.trim().is_empty() {
        return false;
    }
    let trimmed = output.trim();
    trimmed.starts_with('{') && trimmed.contains("\"msg\"")
}

fn is_blank_value(v: &Value) -> bool {
    match v {
        Value::String(s) => s.trim().is_empty(),
        Value::Null => true,
        _ => false,
    }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(stage: &str, message: &str) -> McpAsyncTaskProgressPayload {
        McpAsyncTaskProgressPayload::from_progress_fields(
            stage.to_string(),
            Some(message.to_string()),
            Some("mcp-1".to_string()),
        )
    }

    #[test]
    fn build_settle_answer_from_result_output() {
        let mut result = Map::new();
        result.insert(
            "result_type".to_string(),
            Value::String("answer".to_string()),
        );
        result.insert(
            "output".to_string(),
            Value::String("final text".to_string()),
        );
        let settle =
            build_settle_payload(Some(&payload("completed", "progress body")), Some(&result));
        assert_eq!(settle["result_type"], "answer");
        assert_eq!(settle["output"], "final text");
        let meta = settle["_meta"].as_object().unwrap();
        assert_eq!(meta["stage"], "completed");
        assert_eq!(meta["mcp_task_id"], "mcp-1");
        assert!(meta.contains_key("message"));
    }

    #[test]
    fn build_settle_input_required_keeps_type_and_error() {
        let mut result = Map::new();
        result.insert(
            "result_type".to_string(),
            Value::String("INPUT_REQUIRED".to_string()),
        );
        result.insert("error".to_string(), Value::Bool(true));
        let settle = build_settle_payload(
            Some(&payload("input_required", "progress body")),
            Some(&result),
        );
        assert_eq!(settle["result_type"], "input_required");
        assert_eq!(settle["error"], true);
        // no output/response -> payload message fallback
        assert_eq!(settle["output"], "progress body");
    }

    #[test]
    fn build_settle_trims_result_type_like_java() {
        // Java `stringOrNull` trims before the equalsIgnoreCase comparison.
        let mut result = Map::new();
        result.insert(
            "result_type".to_string(),
            Value::String(" input_required ".to_string()),
        );
        let settle = build_settle_payload(
            Some(&payload("completed", "body")),
            Some(&result),
        );
        assert_eq!(settle["result_type"], "input_required");
    }

    #[test]
    fn build_settle_output_falls_back_to_payload_message() {
        let settle = build_settle_payload(Some(&payload("completed", "body")), None);
        assert_eq!(settle["output"], "body");
    }

    #[test]
    fn build_settle_output_fallback_to_default_text() {
        let settle = build_settle_payload(Some(&payload("completed", "  ")), None);
        assert_eq!(settle["output"], "长程任务任务已完成");
    }

    #[test]
    fn notify_envelope_suppresses_message_meta() {
        let p = payload("completed", "{\"msg\":\"hi\"} envelope");
        let settle = build_settle_payload(Some(&p), None);
        let meta = settle["_meta"].as_object().unwrap();
        assert!(!meta.contains_key("message"));
    }
}
