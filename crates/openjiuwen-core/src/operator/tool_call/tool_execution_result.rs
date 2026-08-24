//! Result wrapper for router-mode tool execution.
//!
//! Ported from `com.openjiuwen.core.operator.tool_call.ToolExecutionResult`
//! (Java record). The result payload is carried as an opaque `serde_json::Value`
//! (Java `Object`); the tool message is a typed [`ToolMessage`].

use crate::foundation::llm::message::ToolMessage;
use serde_json::Value;

/// Result wrapper for router-mode tool execution (Java `ToolExecutionResult` record).
///
/// - `result` — tool execution payload (opaque `Value`)
/// - `tool_message` — tool response message emitted alongside the payload
#[derive(Debug, Clone, serde::Serialize)]
pub struct ToolExecutionResult {
    pub result: Value,
    pub tool_message: ToolMessage,
}

impl ToolExecutionResult {
    pub fn new(result: Value, tool_message: ToolMessage) -> Self {
        Self {
            result,
            tool_message,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construct_and_access() {
        let tm = ToolMessage::new("call-1", "tool result text");
        let r = ToolExecutionResult::new(Value::String("payload".into()), tm);
        assert_eq!(r.result, Value::String("payload".into()));
        assert_eq!(r.tool_message.tool_call_id, "call-1");
        assert_eq!(
            r.tool_message.content,
            Value::String("tool result text".into())
        );
    }
}
