//! Shared support helpers for the migrated agent-core contract tests.
//!
//! The Java suites (`agent-core-contract` and `extension-contract`) were
//! separate Maven modules because they targeted two jars. Rust core has no
//! `extension` layer split, so all migrated tests live in this single package.
//! Integration tests live under `tests/`.

use openjiuwen_core::models::{BaseMessage, ToolCall};

pub fn user_message(content: &str) -> BaseMessage {
    BaseMessage {
        role: "user".to_string(),
        content: serde_json::Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

pub fn user_message_named(content: &str, name: &str) -> BaseMessage {
    BaseMessage {
        name: Some(name.to_string()),
        ..user_message(content)
    }
}

pub fn assistant_message(content: &str) -> BaseMessage {
    BaseMessage {
        role: "assistant".to_string(),
        content: serde_json::Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

pub fn system_message(content: &str) -> BaseMessage {
    BaseMessage {
        role: "system".to_string(),
        content: serde_json::Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

pub fn tool_message(content: &str, tool_call_id: &str, name: &str) -> BaseMessage {
    BaseMessage {
        role: "tool".to_string(),
        content: serde_json::Value::String(content.to_string()),
        name: Some(name.to_string()),
        tool_call_id: Some(tool_call_id.to_string()),
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

pub fn assistant_message_with_tools(
    content: &str,
    tool_calls: Vec<ToolCall>,
    finish_reason: Option<&str>,
) -> BaseMessage {
    BaseMessage {
        role: "assistant".to_string(),
        content: serde_json::Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: Some(tool_calls),
        reasoning_content: None,
        metadata: finish_reason.map(|r| serde_json::json!({"finish_reason": r})),
    }
}
