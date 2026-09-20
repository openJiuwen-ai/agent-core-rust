//! `ToolCallInputs` extension carrying MCP request/response `_meta`.
//!
//! Mirrors Java `com.openjiuwen.core.singleagent.rail.ToolCallInputsWithMeta`
//! (its only leaf under the `rail` package). Extracted into an independent
//! file so the rust path mirrors the Java package layout
//! (`single_agent/rail/`).
//!
//! The struct flattens `ToolCallInputs` fields plus two MCP `_meta` maps into
//! one struct (rust has no inheritance); it (de)serializes the same JSON shape
//! as the java subclass, so `ctx.inputs` (a `Value`) round-trips through it.

use serde::{Deserialize, Serialize};

use super::{EventInputs, ToolCallInputs};

/// Extension of [`ToolCallInputs`] carrying MCP request/response `_meta`.
///
/// Mirrors Java `ToolCallInputsWithMeta` (and the near-identical
/// `CockpitToolCallInputs`), which `extends ToolCallInputs` adding
/// `toolRequestMeta` (outbound MCP `_meta`, e.g. `{"session": sessionMap}`)
/// and `toolResponseMeta` (inbound MCP `_meta` from the server response). Rust
/// has no inheritance, so this flattens the `ToolCallInputs` fields plus the
/// two meta maps into one struct; it (de)serializes the same JSON shape as the
/// java subclass, so `ctx.inputs` (a `Value`) round-trips through it.
///
/// The duplex ability manager (Chunk C) reads `tool_request_meta` from
/// `ctx.inputs` (java `ctx.getInputs() instanceof ToolCallInputsWithMeta`) in
/// `assembleToolKwargs` to seed the `mcp_request_meta` kwarg, and writes
/// `tool_response_meta` back after the tool runs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCallInputsWithMeta {
    #[serde(flatten)]
    pub base: ToolCallInputs,
    /// Outbound MCP `_meta` (java `toolRequestMeta`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_request_meta: Option<serde_json::Map<String, serde_json::Value>>,
    /// Inbound MCP `_meta` from the server response (java `toolResponseMeta`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_response_meta: Option<serde_json::Map<String, serde_json::Value>>,
}

impl EventInputs for ToolCallInputsWithMeta {}

impl ToolCallInputsWithMeta {
    /// Mirror Java `ToolCallInputsWithMeta.from(ToolCall)`: seed `tool_call`,
    /// `tool_name`, and `tool_args` from the call, leaving both `_meta` maps
    /// unset (java leaves them null). `tool_call` is serialized to a JSON value
    /// to match the `ToolCallInputs.tool_call: Option<Value>` storage shape.
    pub fn from_tool_call(tool_call: &crate::foundation::llm::tool_call::ToolCall) -> Self {
        Self {
            base: ToolCallInputs {
                tool_call: serde_json::to_value(tool_call).ok(),
                tool_name: tool_call.name.clone(),
                tool_args: serde_json::Value::String(tool_call.arguments.clone()),
                tool_result: None,
                tool_msg: None,
            },
            tool_request_meta: None,
            tool_response_meta: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::tool_call::ToolCall;

    /// `ToolCallInputsWithMeta::from_tool_call` seeds the base fields and leaves
    /// both `_meta` maps unset (java `from` leaves them null).
    #[test]
    fn tool_call_inputs_with_meta_from_tool_call() {
        let tc = ToolCall::new("tc-1", "search", r#"{"q": "rust"}"#);
        let inputs = ToolCallInputsWithMeta::from_tool_call(&tc);
        assert_eq!(inputs.base.tool_name, "search");
        assert_eq!(
            inputs.base.tool_args,
            serde_json::Value::String(r#"{"q": "rust"}"#.to_string())
        );
        assert!(inputs.base.tool_result.is_none());
        assert!(inputs.tool_request_meta.is_none());
        assert!(inputs.tool_response_meta.is_none());
    }

    /// The struct round-trips through JSON with the same shape the java
    /// subclass produces, so `ctx.inputs` (`Value`) can be deserialized back.
    #[test]
    fn tool_call_inputs_with_meta_json_roundtrip() {
        let tc = ToolCall::new("tc-2", "echo", "{}");
        let mut inputs = ToolCallInputsWithMeta::from_tool_call(&tc);
        let mut req = serde_json::Map::new();
        req.insert("session".to_string(), serde_json::json!({"id": "s1"}));
        inputs.tool_request_meta = Some(req);
        let json = serde_json::to_value(&inputs).expect("serialize");
        // Flattened base fields are top-level, meta maps are siblings.
        assert_eq!(json["tool_name"], "echo");
        assert_eq!(json["tool_request_meta"]["session"]["id"], "s1");
        let back: ToolCallInputsWithMeta = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back.base.tool_name, "echo");
        assert_eq!(back.tool_request_meta.unwrap()["session"]["id"], "s1");
    }
}