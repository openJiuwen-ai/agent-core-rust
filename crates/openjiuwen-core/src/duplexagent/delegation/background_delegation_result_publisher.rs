//! Pushes background-delegation completion summaries (and MCP-cancelled
//! notices) to the demo async SSE channel (`McpAsyncTaskResultSink`), since the
//! originating user SSE may already be closed. Mirrors Java
//! `com.openjiuwen.core.duplexagent.delegation.BackgroundDelegationResultPublisher`.
//!
//! Java `resolveSink(AbilityManager)` does `abilityManager instanceof
//! McpAsyncTaskResultSinkSource`. The core `AbilityManager` does NOT implement
//! that interface (only a demo-layer subclass does), so the sink is a demo-layer
//! concern. Following the established "instanceof collapsed at call site"
//! pattern (cf. `BackgroundDelegationEventPublisher`, which collapses java's
//! `Object agent` instanceof to `Option<&dyn DuplexHostAgent>`), the rust port
//! takes the already-resolved `Option<&dyn McpAsyncTaskResultSink>` directly;
//! the caller resolves it from the host/ability manager. With no sink (core
//! layer) every method no-ops - matching java's `if (sink == null) return;`.
//!
//! Java's `Map<String, Object>` result/tool-result maps are `serde_json::Value`
//! objects in rust - the only JSON-able carrier in the core layer. Java's
//! `String.valueOf(x)` (stringification of arbitrary values) is mirrored by
//! [`value_to_string`], which treats `null` as absent (java `Map.get` returns
//! `null` for both absent keys and JSON-null values).
//!
//! Java's final class of static methods -> a unit struct of associated
//! functions, for call-site parity with
//! `BackgroundDelegationResultPublisher::publish_completion(...)`.

use serde_json::{Map, Value};

use crate::controller::task::Task;
use crate::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;
use crate::session::agent_session::AgentSessionApi;

/// Rust port of Java `BackgroundDelegationResultPublisher` (final class of
/// static methods -> unit struct of associated functions).
pub struct BackgroundDelegationResultPublisher;

impl BackgroundDelegationResultPublisher {
    pub const STAGE_BACKGROUND_DELEGATION_COMPLETE: &'static str = "background_delegation_complete";

    /// Publish a background-delegation completion summary to the async sink.
    /// Mirrors java `publishCompletion(AbilityManager, AgentSessionApi, Task, Map)`.
    pub fn publish_completion(
        sink: Option<&dyn McpAsyncTaskResultSink>,
        session: &AgentSessionApi,
        task: &Task,
        result: &Value,
    ) {
        let Some(sink) = sink else {
            return;
        };
        let message = Self::extract_llm_message(result);
        if message.trim().is_empty() {
            log::warn!(
                "Background delegation completion produced empty client message, sessionId={}",
                session.session_id()
            );
            return;
        }
        if Self::is_internal_failure_message(&message) {
            log::warn!(
                "Skip publishing internal background-completion failure to client sessionId={}, message={}",
                session.session_id(),
                message
            );
            return;
        }
        let message_len = message.len();
        let mut payload = Map::new();
        payload.insert(
            "stage".into(),
            Value::String(Self::STAGE_BACKGROUND_DELEGATION_COMPLETE.into()),
        );
        payload.insert("message".into(), Value::String(message));
        Self::copy_call_id(task, &mut payload);
        Self::copy_tool_name(task, &mut payload);
        sink.publish(session.session_id(), Value::Object(payload));
        log::info!(
            "Published background delegation completion to client sessionId={}, messageLen={}",
            session.session_id(),
            message_len
        );
    }

    /// When a superseded MCP task closes its original deferred A2A with
    /// `result_type=answer`, the cancelled notice no longer flows through the
    /// in-flight `delegation_progress` channel. Push it to the demo async SSE
    /// channel so the UI still shows the MCP cancel. Mirrors java
    /// `publishMcpCancelledFromToolResult`.
    pub fn publish_mcp_cancelled_from_tool_result(
        sink: Option<&dyn McpAsyncTaskResultSink>,
        session: &AgentSessionApi,
        tool_result: &Value,
        tool_name: Option<&str>,
        call_id: Option<&str>,
    ) {
        if !Self::is_mcp_cancelled_tool_result(tool_result) {
            return;
        }
        let Some(sink) = sink else {
            return;
        };
        let message = Self::extract_tool_result_message(tool_result);
        if message.trim().is_empty() {
            return;
        }
        let message_len = message.len();
        let mut payload = Map::new();
        payload.insert(
            "stage".into(),
            Value::String(RemoteDelegationProgressPayload::STAGE_CANCELLED.into()),
        );
        payload.insert("message".into(), Value::String(message));
        if let Some(mcp_task_id) = Self::extract_meta_string(tool_result, "mcp_task_id") {
            payload.insert("mcp_task_id".into(), Value::String(mcp_task_id));
        }
        if let Some(name) = tool_name.map(str::trim).filter(|s| !s.is_empty()) {
            payload.insert("tool_name".into(), Value::String(name.into()));
        }
        if let Some(cid) = call_id.map(str::trim).filter(|s| !s.is_empty()) {
            payload.insert("call_id".into(), Value::String(cid.into()));
        }
        sink.publish(session.session_id(), Value::Object(payload));
        log::info!(
            "Published MCP cancelled async progress sessionId={}, messageLen={}",
            session.session_id(),
            message_len
        );
    }

    /// Whether `tool_result` carries `_meta.stage == cancelled`. Mirrors java
    /// `isMcpCancelledToolResult`.
    pub fn is_mcp_cancelled_tool_result(tool_result: &Value) -> bool {
        Self::extract_meta_string(tool_result, "stage")
            .map(|s| s.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_CANCELLED))
            .unwrap_or(false)
    }

    /// Publish a background-delegation failure to the async sink. Mirrors java
    /// `publishFailure`.
    pub fn publish_failure(
        sink: Option<&dyn McpAsyncTaskResultSink>,
        session: &AgentSessionApi,
        task: &Task,
        error_message: Option<&str>,
    ) {
        let Some(sink) = sink else {
            return;
        };
        let message = match error_message.map(str::trim).filter(|s| !s.is_empty()) {
            Some(m) => m.to_string(),
            None => "后台委派完成轮次执行失败".to_string(),
        };
        let message_for_log = message.clone();
        let mut payload = Map::new();
        payload.insert(
            "stage".into(),
            Value::String(Self::STAGE_BACKGROUND_DELEGATION_COMPLETE.into()),
        );
        payload.insert("message".into(), Value::String(message));
        payload.insert("error".into(), Value::Bool(true));
        Self::copy_call_id(task, &mut payload);
        Self::copy_tool_name(task, &mut payload);
        sink.publish(session.session_id(), Value::Object(payload));
        log::warn!(
            "Published background delegation completion failure to client sessionId={}, message={}",
            session.session_id(),
            message_for_log
        );
    }

    /// Extract the LLM message from a react-loop result. Mirrors java
    /// `extractLlmMessage` (delegates to `extractToolResultMessage`).
    fn extract_llm_message(result: &Value) -> String {
        Self::extract_tool_result_message(result)
    }

    /// Only `output` is read — mirrors java `extractToolResultMessage`
    /// ("Do not guess content/response"); anything else yields `""`.
    fn extract_tool_result_message(result: &Value) -> String {
        match result.get("output") {
            Some(v) => value_to_string(v)
                .map(|s| s.trim().to_string())
                .unwrap_or_default(),
            None => String::new(),
        }
    }

    /// Mirrors java `isInternalFailureMessage`: ReactLoop / schema failures
    /// must not surface as "后台委派·汇总" in the demo UI.
    fn is_internal_failure_message(message: &str) -> bool {
        let trimmed = message.trim();
        trimmed.starts_with("Max iterations reached")
            || trimmed.contains("validate data with schema failed")
            || trimmed.starts_with("Tool execution error:")
    }

    /// Read `_meta[key]` as a trimmed string, `None` when absent/blank/null.
    /// Mirrors java `extractMetaString`.
    fn extract_meta_string(tool_result: &Value, key: &str) -> Option<String> {
        let meta = tool_result.get("_meta")?.as_object()?;
        let v = meta.get(key)?;
        let s = value_to_string(v)?;
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    /// Read `task.metadata[key]` as a trimmed string, `""` when absent/null.
    /// Mirrors java `readTaskMetadata`.
    fn read_task_metadata(task: &Task, key: &str) -> String {
        task.metadata
            .as_ref()
            .and_then(|m| m.get(key))
            .and_then(value_to_string)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }

    /// Copy `task.metadata[call_id]` into the payload if present. Mirrors java
    /// `copyCallId` (no trim - matches java `callId.toString()`).
    fn copy_call_id(task: &Task, payload: &mut Map<String, Value>) {
        let Some(m) = task.metadata.as_ref() else {
            return;
        };
        if let Some(v) = m.get(InFlightDelegationKeys::METADATA_EVENT_CALL_ID) {
            if let Some(s) = value_to_string(v) {
                payload.insert("call_id".into(), Value::String(s));
            }
        }
    }

    /// Copy `task.metadata[tool_name]` into the payload if non-blank. Mirrors
    /// java `copyToolName`.
    fn copy_tool_name(task: &Task, payload: &mut Map<String, Value>) {
        let tool_name =
            Self::read_task_metadata(task, InFlightDelegationKeys::METADATA_EVENT_TOOL_NAME);
        if !tool_name.is_empty() {
            payload.insert("tool_name".into(), Value::String(tool_name));
        }
    }
}

/// Stringify a JSON value the way java's `String.valueOf` does: `null` ->
/// `None` (java `Map.get` returns `null` for both absent keys and JSON-null
/// values, so a null value is treated as absent everywhere it is read), a JSON
/// string -> its bytes, anything else -> its `serde_json` string form
/// (`123`, `true`, ...).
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
    use crate::common::exception::BaseError;
    use serde_json::json;
    use std::sync::Mutex;

    /// Recording sink that captures every published `(session_id, payload)`.
    struct RecordingSink {
        published: Mutex<Vec<(String, Value)>>,
    }
    impl RecordingSink {
        fn new() -> Self {
            Self {
                published: Mutex::new(Vec::new()),
            }
        }
    }
    impl McpAsyncTaskResultSink for RecordingSink {
        fn publish(&self, session_id: &str, data: Value) {
            self.published
                .lock()
                .unwrap()
                .push((session_id.to_string(), data));
        }
        fn publish_error(&self, _session_id: &str, _error: &BaseError) {}
        fn close(&self, _session_id: &str) {}
    }

    fn session() -> AgentSessionApi {
        AgentSessionApi::with_id(Some("bg-sid"))
    }

    fn task_with_metadata(meta: Value) -> Task {
        Task::new("bg-sid", "task-1", "react").with_metadata(meta)
    }

    #[test]
    fn publish_completion_noops_when_no_sink() {
        // No sink -> resolve returns None -> no panic, nothing published.
        BackgroundDelegationResultPublisher::publish_completion(
            None,
            &session(),
            &task_with_metadata(json!({})),
            &json!({"output": "done"}),
        );
    }

    #[test]
    fn publish_completion_publishes_message_call_id_and_tool_name() {
        let sink = RecordingSink::new();
        let task = task_with_metadata(json!({
            "background_delegation_call_id": "call-9",
            "background_delegation_tool_name": "search",
        }));
        BackgroundDelegationResultPublisher::publish_completion(
            Some(&sink),
            &session(),
            &task,
            &json!({"output": "  done  "}),
        );
        let published = sink.published.lock().unwrap();
        assert_eq!(published.len(), 1);
        let (sid, payload) = &published[0];
        assert_eq!(sid, "bg-sid");
        assert_eq!(payload["stage"], "background_delegation_complete");
        assert_eq!(payload["message"], "done"); // trimmed
        assert_eq!(payload["call_id"], "call-9");
        assert_eq!(payload["tool_name"], "search");
    }

    #[test]
    fn publish_completion_skips_blank_message() {
        let sink = RecordingSink::new();
        BackgroundDelegationResultPublisher::publish_completion(
            Some(&sink),
            &session(),
            &task_with_metadata(json!({})),
            &json!({"output": "   "}),
        );
        assert!(sink.published.lock().unwrap().is_empty());
    }

    #[test]
    fn publish_completion_reads_output_only() {
        // Mirrors java extractToolResultMessage: content/response are never
        // guessed — only `output` (non-blank) is surfaced.
        let sink = RecordingSink::new();
        BackgroundDelegationResultPublisher::publish_completion(
            Some(&sink),
            &session(),
            &task_with_metadata(json!({})),
            &json!({"response": "from-response", "output": "from-output"}),
        );
        let published = sink.published.lock().unwrap();
        assert_eq!(published[0].1["message"], "from-output");

        let sink2 = RecordingSink::new();
        BackgroundDelegationResultPublisher::publish_completion(
            Some(&sink2),
            &session(),
            &task_with_metadata(json!({})),
            &json!({"content": "from-content"}),
        );
        assert!(sink2.published.lock().unwrap().is_empty());
    }

    #[test]
    fn publish_completion_skips_internal_failure_messages() {
        let sink = RecordingSink::new();
        BackgroundDelegationResultPublisher::publish_completion(
            Some(&sink),
            &session(),
            &task_with_metadata(json!({})),
            &json!({"output": "Max iterations reached (limit=5) after tool loop"}),
        );
        assert!(sink.published.lock().unwrap().is_empty());

        let sink2 = RecordingSink::new();
        BackgroundDelegationResultPublisher::publish_completion(
            Some(&sink2),
            &session(),
            &task_with_metadata(json!({})),
            &json!({"output": "Tool execution error: search failed"}),
        );
        assert!(sink2.published.lock().unwrap().is_empty());
    }

    #[test]
    fn publish_failure_uses_default_message_and_error_flag() {
        let sink = RecordingSink::new();
        BackgroundDelegationResultPublisher::publish_failure(
            Some(&sink),
            &session(),
            &task_with_metadata(json!({})),
            None,
        );
        let published = sink.published.lock().unwrap();
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].1["stage"], "background_delegation_complete");
        assert_eq!(published[0].1["message"], "后台委派完成轮次执行失败");
        assert_eq!(published[0].1["error"], true);
    }

    #[test]
    fn publish_failure_uses_given_message_when_non_blank() {
        let sink = RecordingSink::new();
        BackgroundDelegationResultPublisher::publish_failure(
            Some(&sink),
            &session(),
            &task_with_metadata(json!({})),
            Some("boom"),
        );
        assert_eq!(sink.published.lock().unwrap()[0].1["message"], "boom");
    }

    #[test]
    fn is_mcp_cancelled_tool_result_detects_cancelled_stage() {
        assert!(
            BackgroundDelegationResultPublisher::is_mcp_cancelled_tool_result(
                &json!({"_meta": {"stage": "cancelled"}})
            )
        );
        // case-insensitive
        assert!(
            BackgroundDelegationResultPublisher::is_mcp_cancelled_tool_result(
                &json!({"_meta": {"stage": "CANCELLED"}})
            )
        );
        assert!(
            !BackgroundDelegationResultPublisher::is_mcp_cancelled_tool_result(
                &json!({"_meta": {"stage": "working"}})
            )
        );
        assert!(
            !BackgroundDelegationResultPublisher::is_mcp_cancelled_tool_result(
                &json!({"output": "no meta"})
            )
        );
        assert!(
            !BackgroundDelegationResultPublisher::is_mcp_cancelled_tool_result(
                &json!({"_meta": {"stage": null}})
            )
        );
    }

    #[test]
    fn publish_mcp_cancelled_publishes_stage_mcp_task_id_tool_name_call_id() {
        let sink = RecordingSink::new();
        BackgroundDelegationResultPublisher::publish_mcp_cancelled_from_tool_result(
            Some(&sink),
            &session(),
            &json!({
                "output": "mcp cancelled",
                "_meta": {"stage": "cancelled", "mcp_task_id": "mt-1"}
            }),
            Some("search"),
            Some("c1"),
        );
        let published = sink.published.lock().unwrap();
        assert_eq!(published.len(), 1);
        let payload = &published[0].1;
        assert_eq!(payload["stage"], "cancelled");
        assert_eq!(payload["message"], "mcp cancelled");
        assert_eq!(payload["mcp_task_id"], "mt-1");
        assert_eq!(payload["tool_name"], "search");
        assert_eq!(payload["call_id"], "c1");
    }

    #[test]
    fn publish_mcp_cancelled_skips_non_cancelled_stage() {
        let sink = RecordingSink::new();
        BackgroundDelegationResultPublisher::publish_mcp_cancelled_from_tool_result(
            Some(&sink),
            &session(),
            &json!({"_meta": {"stage": "completed"}, "output": "x"}),
            Some("search"),
            Some("c1"),
        );
        assert!(sink.published.lock().unwrap().is_empty());
    }

    #[test]
    fn extract_meta_string_trims_and_treats_null_as_absent() {
        assert_eq!(
            BackgroundDelegationResultPublisher::extract_meta_string(
                &json!({"_meta": {"k": "  v  "}}),
                "k"
            ),
            Some("v".to_string())
        );
        assert_eq!(
            BackgroundDelegationResultPublisher::extract_meta_string(
                &json!({"_meta": {"k": "  "}}),
                "k"
            ),
            None
        );
        assert_eq!(
            BackgroundDelegationResultPublisher::extract_meta_string(
                &json!({"_meta": {"k": null}}),
                "k"
            ),
            None
        );
        assert_eq!(
            BackgroundDelegationResultPublisher::extract_meta_string(&json!({}), "k"),
            None
        );
    }
}
