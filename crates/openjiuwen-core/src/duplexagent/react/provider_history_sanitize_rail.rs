//! Provider history sanitize rail.
//!
//! Mirrors Java `ProviderHistorySanitizeRail` (priority 12): before each model
//! call, (1) double-encode assistant `tool_calls` arguments via
//! `normalize_tool_calls_for_history` (prevents a next-round HTTP 400 from
//! un-escaped JSON), and (2) insert an empty assistant message between a
//! `ToolMessage` and a following `UserMessage` (a tool→user adjacency is
//! rejected by some providers — same root cause as
//! `finish_forced`'s `closeNonUaToolResults` closing A).
//!
//! Written back via `rail_writeback` (same channel as the other model-call
//! rails), since `before_model_call` receives `&AgentCallbackContext`.

use async_trait::async_trait;
use serde_json::Value;

use crate::duplexagent::ability::tool_call_json_support::normalize_tool_calls_for_history;
use crate::foundation::llm::message::BaseMessage;
use crate::single_agent::rail::{AgentCallbackContext, AgentRail};

/// Foreground/background provider-history sanitize rail (priority 12).
pub struct ProviderHistorySanitizeRail;

impl Default for ProviderHistorySanitizeRail {
    fn default() -> Self {
        Self
    }
}

/// Whether two tool-call lists carry identical arguments — mirrors Java
/// `sameToolCallArgs` (which compares **only** `arguments`; id/name may
/// legitimately differ between the original and normalized copies).
fn same_tool_call_args(
    left: &[crate::foundation::llm::tool_call::ToolCall],
    right: &[crate::foundation::llm::tool_call::ToolCall],
) -> bool {
    if left.len() != right.len() {
        return false;
    }
    for (a, b) in left.iter().zip(right.iter()) {
        if a.arguments != b.arguments {
            return false;
        }
    }
    true
}

/// Normalize one assistant message's tool-call arguments — mirrors Java
/// `normalizeAssistantToolArgs` (returns `None` when unchanged).
fn normalize_assistant_tool_args(message: Value) -> Option<Value> {
    let base: BaseMessage = match serde_json::from_value(message.clone()) {
        Ok(b) => b,
        Err(_) => return None,
    };
    if base.role != "assistant" {
        return None;
    }
    let Some(tool_calls) = base.tool_calls.as_ref().filter(|tc| !tc.is_empty()) else {
        return None;
    };
    let normalized = normalize_tool_calls_for_history(tool_calls);
    if same_tool_call_args(tool_calls, &normalized) {
        return None;
    }
    serde_json::to_value(BaseMessage {
        tool_calls: Some(normalized),
        ..base
    })
    .ok()
}

/// Rewrite the message list — mirrors Java `ProviderHistorySanitizeRail.rewrite`
/// (normalize assistant tool args + insert empty assistant between tool →
/// user).
fn rewrite(messages: &[Value]) -> Vec<Value> {
    let mut changed = false;
    let mut out = Vec::with_capacity(messages.len() + 2);
    for (i, message) in messages.iter().enumerate() {
        let normalized =
            normalize_assistant_tool_args(message.clone()).unwrap_or_else(|| message.clone());
        if !changed
            && !serde_json::to_string(&normalized)
                .map(|n| n == serde_json::to_string(message).unwrap_or_default())
                .unwrap_or(true)
        {
            changed = true;
        }
        out.push(normalized);
        let is_tool = message
            .get("role")
            .and_then(|r| r.as_str())
            .map(|r| r == "tool")
            .unwrap_or(false);
        let next_is_user = messages
            .get(i + 1)
            .and_then(|m| m.get("role"))
            .and_then(|r| r.as_str())
            .map(|r| r == "user")
            .unwrap_or(false);
        if is_tool && next_is_user {
            // Insert an empty assistant so the provider does not see tool→user
            // adjacency (mirrors Java `AssistantMessage.builder().content("")`).
            out.push(serde_json::json!({
                "role": "assistant",
                "content": "",
            }));
            changed = true;
        }
    }
    out
}

#[async_trait]
impl AgentRail for ProviderHistorySanitizeRail {
    fn priority(&self) -> i32 {
        12
    }

    async fn before_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        let messages = match ctx.inputs.get("messages") {
            Some(Value::Array(arr)) if !arr.is_empty() => arr.clone(),
            _ => return,
        };
        let rewritten = rewrite(&messages);
        if rewritten == messages {
            return;
        }
        let mut inputs = ctx.inputs.clone();
        inputs["messages"] = Value::Array(rewritten);
        crate::single_agent::rail_writeback::stash_inputs(inputs);
    }
}
