//! Tool interruption types for the single-agent ReAct loop.
//!
//! Mirrors Java `com.openjiuwen.core.singleagent.interrupt` (5 classes,
//! `@since 0.1.7`). Used by the ReAct agent to suspend execution mid-tool,
//! persist the interruption across a session, and resume after the user
//! supplies input.
//!
//! # Divergence from Java
//! - No java `Serializable`/`serialVersionUID` (Rust serde is the wire
//!   format; the marker interface and version constant carry no behavior).
//! - `ToolCallInterruptRequest extends InterruptRequest` → composition:
//!   `ToolCallInterruptRequest` holds the base `InterruptRequest` fields inline
//!   (the java subclass only adds `tool_call_id`/`tool_name`, and `fromToolCall`
//!   copies the base fields verbatim — composition captures that without an
//!   inheritance hierarchy).
//! - `ToolInterruptException extends RuntimeException` → `ToolInterruptError`
//!   (`thiserror::Error`) carrying the request + tool call, with a
//!   `From<&ToolInterruptError> for BaseError` bridge so the ReAct loop can
//!   surface it through the `Result<_, BaseError>` boundary like other Java
//!   runtime exceptions.

use serde::{Deserialize, Serialize};
use std::fmt;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::llm::tool_call::ToolCall;

/// Request payload describing a pending tool interruption.
///
/// Java `com.openjiuwen.core.singleagent.interrupt.InterruptRequest`
/// (`@Data @Builder`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct InterruptRequest {
    pub interrupt_id: Option<String>,
    pub message: Option<String>,
    /// Multilingual/payload context (java `Map<String,Object>` = LinkedHashMap).
    #[serde(default)]
    pub context: serde_json::Map<String, serde_json::Value>,
    /// Schema describing expected resume input (java `Map<String,Object>`).
    #[serde(default)]
    pub payload_schema: serde_json::Map<String, serde_json::Value>,
    pub auto_confirm_key: Option<String>,
}

impl InterruptRequest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_message(message: impl Into<String>) -> Self {
        Self {
            message: Some(message.into()),
            ..Default::default()
        }
    }

    pub fn interrupt_id(&self) -> Option<&str> {
        self.interrupt_id.as_deref()
    }
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
    pub fn context(&self) -> &serde_json::Map<String, serde_json::Value> {
        &self.context
    }
    pub fn payload_schema(&self) -> &serde_json::Map<String, serde_json::Value> {
        &self.payload_schema
    }
    pub fn auto_confirm_key(&self) -> Option<&str> {
        self.auto_confirm_key.as_deref()
    }
}

/// Interrupt request enriched with tool-call metadata.
///
/// Java `com.openjiuwen.core.singleagent.interrupt.ToolCallInterruptRequest`
/// (extends `InterruptRequest`, adds `toolCallId`/`toolName`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ToolCallInterruptRequest {
    #[serde(flatten)]
    pub base: InterruptRequest,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
}

impl ToolCallInterruptRequest {
    /// Build a tool-call-aware request from a plain interruption request.
    /// Mirrors java `fromToolCall(request, toolCall)`.
    pub fn from_tool_call(
        request: Option<&InterruptRequest>,
        tool_call: Option<&ToolCall>,
    ) -> Self {
        let mut result = Self::default();
        if let Some(req) = request {
            result.base = req.clone();
        }
        if let Some(tc) = tool_call {
            result.tool_call_id = tc.id.clone();
            result.tool_name = Some(tc.name.clone());
        }
        result
    }

    pub fn tool_call_id(&self) -> Option<&str> {
        self.tool_call_id.as_deref()
    }
    pub fn tool_name(&self) -> Option<&str> {
        self.tool_name.as_deref()
    }
}

/// Persisted interrupted tool entry for resume support.
///
/// Java `com.openjiuwen.core.singleagent.interrupt.ToolInterruptEntry`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ToolInterruptEntry {
    pub tool_call: Option<ToolCall>,
    pub request: Option<InterruptRequest>,
}

impl ToolInterruptEntry {
    pub fn new(tool_call: Option<ToolCall>, request: Option<InterruptRequest>) -> Self {
        Self { tool_call, request }
    }
}

/// Error used to signal a tool interruption inside the ReAct loop.
///
/// Java `com.openjiuwen.core.singleagent.interrupt.ToolInterruptException
/// extends RuntimeException`. Rust surfaces it as an `Error`; the `From`
/// bridge lets callers map it to `BaseError` at the agent boundary.
#[derive(Debug)]
pub struct ToolInterruptError {
    pub request: Option<InterruptRequest>,
    pub tool_call: Option<ToolCall>,
    message: String,
}

impl ToolInterruptError {
    /// Create a tool interruption exception. The message mirrors java's
    /// `super(request != null ? request.getMessage() : "Tool execution
    /// interrupted")`.
    pub fn new(request: Option<InterruptRequest>, tool_call: Option<ToolCall>) -> Self {
        let message = request
            .as_ref()
            .and_then(|r| r.message.clone())
            .unwrap_or_else(|| "Tool execution interrupted".to_string());
        Self {
            request,
            tool_call,
            message,
        }
    }

    pub fn request(&self) -> Option<&InterruptRequest> {
        self.request.as_ref()
    }
    pub fn tool_call(&self) -> Option<&ToolCall> {
        self.tool_call.as_ref()
    }
}

impl fmt::Display for ToolInterruptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ToolInterruptError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        None
    }
}

impl From<&ToolInterruptError> for BaseError {
    /// Bridge the interruption error to `BaseError` (parity with how java
    /// runtime exceptions surface through the agent's `Result` boundary).
    fn from(err: &ToolInterruptError) -> Self {
        build_error(StatusCode::AgentToolExecutionError, err.message.clone())
    }
}

/// Persisted single-agent interruption state.
///
/// Java `com.openjiuwen.core.singleagent.interrupt.ToolInterruptionState`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ToolInterruptionState {
    pub iteration: i32,
    #[serde(default)]
    pub interrupted_tools: Vec<ToolInterruptEntry>,
    pub original_query: Option<String>,
}

impl ToolInterruptionState {
    /// Session state key used to persist interruption metadata.
    pub const INTERRUPTION_KEY: &'static str = "__react_agent_interruption__";
    /// Callback extra key used to pass resume input back into a tool call.
    pub const RESUME_USER_INPUT_KEY: &'static str = "_resume_user_input";

    pub fn new() -> Self {
        Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tc(id: &str, name: &str) -> ToolCall {
        ToolCall::new(id, name, "{}")
    }

    #[test]
    fn interrupt_request_defaults_empty_maps() {
        let req = InterruptRequest::new();
        assert!(req.context.is_empty());
        assert!(req.payload_schema.is_empty());
        assert!(req.interrupt_id.is_none());
        assert!(req.auto_confirm_key.is_none());
    }

    #[test]
    fn from_tool_call_enriches_with_request_and_call() {
        let req = InterruptRequest {
            interrupt_id: Some("i1".into()),
            message: Some("confirm?".into()),
            auto_confirm_key: Some("y".into()),
            context: serde_json::Map::from_iter([("k".into(), json!("v"))]),
            payload_schema: serde_json::Map::new(),
        };
        let tool = tc("call_1", "search");
        let enriched = ToolCallInterruptRequest::from_tool_call(Some(&req), Some(&tool));
        assert_eq!(enriched.base.interrupt_id.as_deref(), Some("i1"));
        assert_eq!(enriched.base.message.as_deref(), Some("confirm?"));
        assert_eq!(enriched.base.auto_confirm_key.as_deref(), Some("y"));
        assert_eq!(enriched.base.context.get("k"), Some(&json!("v")));
        assert_eq!(enriched.tool_call_id.as_deref(), Some("call_1"));
        assert_eq!(enriched.tool_name.as_deref(), Some("search"));
    }

    #[test]
    fn from_tool_call_handles_none_inputs() {
        let enriched = ToolCallInterruptRequest::from_tool_call(None, None);
        assert!(enriched.tool_call_id.is_none());
        assert!(enriched.base.interrupt_id.is_none());
    }

    #[test]
    fn tool_interrupt_error_message_falls_back_when_no_request() {
        let err = ToolInterruptError::new(None, None);
        assert_eq!(err.to_string(), "Tool execution interrupted");
        assert!(err.request().is_none());
    }

    #[test]
    fn tool_interrupt_error_uses_request_message() {
        let req = InterruptRequest::with_message("need user input");
        let err = ToolInterruptError::new(Some(req.clone()), Some(tc("c1", "t")));
        assert_eq!(err.to_string(), "need user input");
        assert_eq!(
            err.request().unwrap().message.as_deref(),
            Some("need user input")
        );
        assert_eq!(err.tool_call().unwrap().name, "t");
    }

    #[test]
    fn tool_interrupt_error_bridges_to_base_error() {
        let err = ToolInterruptError::new(None, None);
        let base: BaseError = (&err).into();
        assert_eq!(base.status(), StatusCode::AgentToolExecutionError);
        assert_eq!(base.message(), "Tool execution interrupted");
    }

    #[test]
    fn interruption_keys_stable() {
        assert_eq!(
            ToolInterruptionState::INTERRUPTION_KEY,
            "__react_agent_interruption__"
        );
        assert_eq!(
            ToolInterruptionState::RESUME_USER_INPUT_KEY,
            "_resume_user_input"
        );
    }

    #[test]
    fn serde_roundtrip_interrupt_request() {
        let req = InterruptRequest {
            interrupt_id: Some("i1".into()),
            message: Some("hi".into()),
            context: serde_json::Map::from_iter([("a".into(), json!(1))]),
            payload_schema: serde_json::Map::from_iter([("b".into(), json!("x"))]),
            auto_confirm_key: Some("k".into()),
        };
        let s = serde_json::to_string(&req).unwrap();
        let back: InterruptRequest = serde_json::from_str(&s).unwrap();
        assert_eq!(req, back);
    }

    #[test]
    fn serde_roundtrip_tool_interrupt_entry() {
        let entry = ToolInterruptEntry::new(
            Some(tc("c1", "t")),
            Some(InterruptRequest::with_message("m")),
        );
        let s = serde_json::to_string(&entry).unwrap();
        let back: ToolInterruptEntry = serde_json::from_str(&s).unwrap();
        assert_eq!(entry, back);
    }

    #[test]
    fn serde_roundtrip_interruption_state() {
        let state = ToolInterruptionState {
            iteration: 3,
            interrupted_tools: vec![ToolInterruptEntry::new(Some(tc("c1", "t")), None)],
            original_query: Some("q".into()),
        };
        let s = serde_json::to_string(&state).unwrap();
        let back: ToolInterruptionState = serde_json::from_str(&s).unwrap();
        assert_eq!(state, back);
    }

    #[test]
    fn tool_call_interrupt_request_flattens_base_fields() {
        // base fields should appear at the top level of the serialized JSON
        // (java subclass serializes base fields inline), not nested under "base".
        let tool = tc("c1", "search");
        let enriched = ToolCallInterruptRequest::from_tool_call(
            Some(&InterruptRequest {
                interrupt_id: Some("i1".into()),
                ..Default::default()
            }),
            Some(&tool),
        );
        let s = serde_json::to_string(&enriched).unwrap();
        assert!(s.contains("\"interrupt_id\""), "base field flattened: {s}");
        assert!(s.contains("\"tool_call_id\""));
        assert!(!s.contains("\"base\""), "no nested base object: {s}");
    }
}
