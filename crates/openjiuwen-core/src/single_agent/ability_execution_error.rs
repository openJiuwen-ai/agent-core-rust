//! Unified error for ability execution failures.
//!
//! Mirrors Java `com.openjiuwen.core.singleagent.AbilityExecutionError`
//! (`extends AgentError`, 42 lines). Carries the originating `ToolMessage`
//! so the ReAct loop can surface the tool response alongside the error.
//!
//! # Divergence from Java
//! - Rust has no `AgentError` base class (the base error type is `BaseError`,
//!   a non-exhaustive `thiserror` enum). Rather than add a variant to that
//!   enum (which would force updating every exhaustive `match` on `BaseError`
//!   across the codebase), `AbilityExecutionError` is a standalone struct
//!   that wraps a `BaseError` + `ToolMessage`, with `#[error(transparent)]`
//!   delegating `Display`/`source` to the inner `BaseError`.
//! - `From<AbilityExecutionError> for BaseError` lets callers use `?` at the
//!   agent `Result<_, BaseError>` boundary (parity with how a java runtime
//!   exception surfaces). `From<BaseError> for AbilityExecutionError` lets the
//!   railed tool-call executor wrap a generic `BaseError` with a tool message.
//!
//! `StatusCode::AgentToolExecutionError` is the java `StatusCode.AGENT_TOOL_
//! EXECUTION_ERROR` parity used by the java ctor.

use std::fmt;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::foundation::llm::message::ToolMessage;

/// Unified exception for ability execution failures.
///
/// Java `com.openjiuwen.core.singleagent.AbilityExecutionError extends
/// AgentError`.
#[derive(Debug)]
pub struct AbilityExecutionError {
    /// The wrapped base error (java `super(status, msg, null, cause, {error_msg:
    /// msg})`).
    pub inner: BaseError,
    /// The tool message emitted alongside the failure (java `toolMessage`).
    pub tool_message: ToolMessage,
}

impl AbilityExecutionError {
    /// Create from a status + message + tool message (java 3-arg ctor).
    pub fn new(status: StatusCode, msg: impl Into<String>, tool_message: ToolMessage) -> Self {
        Self {
            inner: build_error(status, msg),
            tool_message,
        }
    }

    /// Create from a status + message + cause + tool message (java 4-arg ctor).
    /// Rust folds the `cause` into the message (no separate `cause` field on
    /// `BaseError` for the simple `build_error` path); callers that need a
    /// structured cause should construct the inner `BaseError` directly.
    pub fn with_cause(
        status: StatusCode,
        msg: impl Into<String>,
        cause_msg: impl Into<String>,
        tool_message: ToolMessage,
    ) -> Self {
        let message = format!("{}: {}", msg.into(), cause_msg.into());
        Self {
            inner: build_error(status, message),
            tool_message,
        }
    }

    /// Wrap an existing `BaseError` with a tool message.
    pub fn from_base_error(error: BaseError, tool_message: ToolMessage) -> Self {
        Self { inner: error, tool_message }
    }

    /// Return the interruption request. Mirrors java `getToolMessage()`.
    pub fn tool_message(&self) -> &ToolMessage {
        &self.tool_message
    }

    /// Borrow the wrapped base error.
    pub fn inner(&self) -> &BaseError {
        &self.inner
    }
}

impl fmt::Display for AbilityExecutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Delegate to the inner BaseError (java prints via AgentError ->
        // BaseError.toString()).
        self.inner.fmt(f)
    }
}

impl std::error::Error for AbilityExecutionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.inner)
    }
}

impl From<AbilityExecutionError> for BaseError {
    /// Bridge to `BaseError` at the agent `Result` boundary (parity with how
    /// java runtime exceptions surface).
    fn from(err: AbilityExecutionError) -> Self {
        err.inner
    }
}

impl From<&AbilityExecutionError> for BaseError {
    /// Borrowing bridge (parity with the `&ToolInterruptError`/`&GitHubError`
    /// bridges used elsewhere in `single_agent`): rebuilds a `BaseError`
    /// from the wrapped error's status + message (the `source`/`params`/
    /// `details` of the inner are not carried across the borrow boundary,
    /// matching the `build_error` pattern used by the other bridges).
    fn from(err: &AbilityExecutionError) -> Self {
        build_error(err.inner.status(), err.inner.message().to_string())
    }
}

impl From<BaseError> for AbilityExecutionError {
    /// Wrap a generic `BaseError` with a tool-message describing the failure.
    /// The tool message content is the error's rendered message, and the
    /// `tool_call_id` is carried via the caller-provided `tool_call_id`
    /// (java `AbilityExecutionError` is constructed with a pre-built
    /// `ToolMessage` by callers).
    fn from(error: BaseError) -> Self {
        let msg = error.message().to_string();
        let tool_message = ToolMessage::new("", &msg);
        Self { inner: error, tool_message }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_sets_status_and_message_and_tool_message() {
        let tm = ToolMessage::new("call_1", "tool failed");
        let err = AbilityExecutionError::new(
            StatusCode::AgentToolExecutionError,
            "boom",
            tm.clone(),
        );
        assert_eq!(err.inner.status(), StatusCode::AgentToolExecutionError);
        assert_eq!(err.inner.message(), "boom");
        assert_eq!(err.tool_message().tool_call_id, "call_1");
    }

    #[test]
    fn display_delegates_to_inner() {
        let tm = ToolMessage::new("c1", "msg");
        let err = AbilityExecutionError::new(
            StatusCode::AgentToolExecutionError,
            "displayed",
            tm,
        );
        assert!(err.to_string().contains("displayed"));
    }

    #[test]
    fn bridges_to_base_error() {
        let tm = ToolMessage::new("c1", "fail");
        let err = AbilityExecutionError::new(
            StatusCode::AgentToolExecutionError,
            "boom",
            tm,
        );
        let base: BaseError = err.into();
        assert_eq!(base.status(), StatusCode::AgentToolExecutionError);
        assert_eq!(base.message(), "boom");
    }

    #[test]
    fn from_base_error_wraps_with_tool_message() {
        let base = build_error(StatusCode::AgentToolExecutionError, "wrapped");
        let err: AbilityExecutionError = base.into();
        assert_eq!(err.inner.status(), StatusCode::AgentToolExecutionError);
        assert_eq!(err.inner.message(), "wrapped");
        // tool message content reflects the wrapped error message
        assert_eq!(err.tool_message.content, serde_json::Value::String("wrapped".into()));
    }

    #[test]
    fn with_cause_folds_cause_into_message() {
        let tm = ToolMessage::new("c1", "fail");
        let err = AbilityExecutionError::with_cause(
            StatusCode::AgentToolExecutionError,
            "outer",
            "inner cause",
            tm,
        );
        assert_eq!(err.inner.message(), "outer: inner cause");
    }

    #[test]
    fn borrow_bridge_to_base_error() {
        let tm = ToolMessage::new("c1", "fail");
        let err = AbilityExecutionError::new(
            StatusCode::AgentToolExecutionError,
            "boom",
            tm,
        );
        let base: BaseError = (&err).into();
        assert_eq!(base.message(), "boom");
    }
}
