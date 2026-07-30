//! MCP elicitation helpers (`ElicitFormRequest` / `ElicitResult`).
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpElicitSupport`.
//! Rust defines lightweight elicitation structs instead of binding to the MCP
//! SDK's `McpSchema` types.

use serde_json::Value;

/// ElicitResult action - mirrors `McpSchema.ElicitResult.Action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElicitAction {
    Accept,
    Decline,
}

impl ElicitAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Decline => "decline",
        }
    }
}

/// ElicitResult - mirrors `McpSchema.ElicitResult` (action + optional content).
#[derive(Debug, Clone)]
pub struct ElicitResult {
    pub action: ElicitAction,
    pub content: Option<Value>,
}

/// ElicitFormRequest - mirrors `McpSchema.ElicitFormRequest`
/// (message + requestedSchema).
#[derive(Debug, Clone)]
pub struct ElicitFormRequest {
    pub message: String,
    pub requested_schema: Value,
}

/// Build an `ElicitFormRequest` - mirrors Java `McpElicitSupport.formRequest`.
pub fn form_request(message: &str, requested_schema: Value) -> ElicitFormRequest {
    ElicitFormRequest {
        message: message.to_string(),
        requested_schema,
    }
}

/// Extract `requestedSchema` from an `ElicitFormRequest` - mirrors Java
/// `McpElicitSupport.requestedSchema` (returns empty for non-form requests).
pub fn requested_schema(request: &ElicitFormRequest) -> Value {
    request.requested_schema.clone()
}

/// Decline elicitation - mirrors Java `McpElicitSupport.decline`.
pub fn decline() -> ElicitResult {
    ElicitResult {
        action: ElicitAction::Decline,
        content: None,
    }
}

/// Accept elicitation with content - mirrors Java `McpElicitSupport.accept`.
pub fn accept(content: Value) -> ElicitResult {
    ElicitResult {
        action: ElicitAction::Accept,
        content: Some(content),
    }
}
