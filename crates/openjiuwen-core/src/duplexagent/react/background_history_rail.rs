//! Background-completion round history visibility rail.
//!
//! Mirrors Java `BackgroundHistoryRail`: a BG round normally sees only the
//! isolated `background-{taskId}` buffer; registering this rail merges the
//! shared session buffer history into the model-call messages (inserted after
//! the system messages) so the BG round can see the user-turn context.
//!
//! Rust deviation: the rail holds the `ContextEngine` (Java resolves it from
//! `ctx.extra[_react_context_engine]`, which rust cannot carry across the
//! JSON extra); the merged messages are written back via `rail_writeback`
//! (same channel as `TaskScopedModelFilterRail`), since
//! `before_model_call` receives `&AgentCallbackContext`.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::context_engine::engine::ContextEngine;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::foundation::llm::message::BaseMessage;
use crate::single_agent::rail::{AgentCallbackContext, AgentRail};

/// Which shared-buffer history to merge — mirrors Java
/// `BackgroundHistoryRail.Mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundHistoryMode {
    /// Registering with this mode is a no-op (no merge).
    Isolated,
    /// Merge the full shared session history after system messages.
    FullSession,
    /// Like `FullSession` but drop synthetic in-flight T*/A* rows and trim
    /// assistant `tool_calls` that only those placeholders closed.
    SincePlaceholder,
}

/// Background-completion history merge rail (priority 12).
pub struct BackgroundHistoryRail {
    mode: BackgroundHistoryMode,
    context_engine: Arc<Mutex<ContextEngine>>,
}

impl BackgroundHistoryRail {
    pub fn new(mode: BackgroundHistoryMode, context_engine: Arc<Mutex<ContextEngine>>) -> Self {
        Self {
            mode,
            context_engine,
        }
    }
}

/// Whether a message is a synthetic in-flight placeholder — mirrors Java
/// `BackgroundHistoryRail.isSyntheticInFlightPlaceholder` (only ToolMessage /
/// AssistantMessage, metadata `synthetic` + `in_flight`).
fn is_synthetic_in_flight_placeholder(message: &BaseMessage) -> bool {
    if message.role != "tool" && message.role != "assistant" {
        return false;
    }
    let Some(metadata) = message.metadata.as_ref().and_then(|m| m.as_object()) else {
        return false;
    };
    metadata
        .get(InFlightDelegationKeys::METADATA_SYNTHETIC)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        && metadata
            .get(InFlightDelegationKeys::METADATA_IN_FLIGHT)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
}

/// Filter shared history since the placeholder — mirrors extension
/// `BackgroundHistoryRail.filterSincePlaceholder`: drop synthetic in-flight
/// T*/A*, collect call ids only from synthetic ToolMessages, trim those ids
/// from assistant `tool_calls` (null-id calls dropped; assistant dropped
/// entirely when no tool_calls remain — **no** text-keep).
fn filter_since_placeholder(messages: &[BaseMessage]) -> Vec<BaseMessage> {
    let synthetic_call_ids: std::collections::HashSet<String> = messages
        .iter()
        .filter(|m| is_synthetic_in_flight_placeholder(m) && m.role == "tool")
        .filter_map(|m| m.tool_call_id.as_deref())
        .filter(|id| !id.trim().is_empty())
        .map(|id| id.to_string())
        .collect();
    let mut filtered = Vec::with_capacity(messages.len());
    for message in messages {
        if is_synthetic_in_flight_placeholder(message) {
            continue;
        }
        let has_tool_calls = message
            .tool_calls
            .as_ref()
            .map(|tc| !tc.is_empty())
            .unwrap_or(false);
        if has_tool_calls {
            let kept: Vec<_> = message
                .tool_calls
                .as_ref()
                .unwrap()
                .iter()
                .filter(|tc| {
                    tc.id
                        .as_deref()
                        .map(|id| !synthetic_call_ids.contains(id))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            if kept.is_empty() {
                // Extension gold: tool-call-only assistant closed solely by
                // synthetic T* — drop entirely (even if content is non-empty).
                continue;
            }
            if kept.len() != message.tool_calls.as_ref().map(|tc| tc.len()).unwrap_or(0) {
                filtered.push(BaseMessage {
                    tool_calls: Some(kept),
                    ..message.clone()
                });
            } else {
                filtered.push(message.clone());
            }
            continue;
        }
        filtered.push(message.clone());
    }
    filtered
}

#[async_trait]
impl AgentRail for BackgroundHistoryRail {
    fn priority(&self) -> i32 {
        12
    }

    async fn before_model_call(&self, ctx: &AgentCallbackContext<'_>) {
        if !rrc::is_background_completion_round() || self.mode == BackgroundHistoryMode::Isolated {
            return;
        }
        // Speak-only progress rounds stay isolated: only true background
        // completion / MCP terminal continue_react rounds bind the merge flag
        // (mirrors Java BackgroundHistoryRail gate on
        // ReactRoundContext.shouldMergeSharedSessionHistory).
        if !rrc::should_merge_shared_session_history() {
            log::info!(
                "[BG-HISTORY] skip merge: speak-only progress round, mode={:?}",
                self.mode
            );
            return;
        }
        let messages = match ctx.inputs.get("messages") {
            Some(Value::Array(arr)) if !arr.is_empty() => arr.clone(),
            _ => return,
        };
        let Some(session) = ctx.session.and_then(|s| s.as_agent_session_api()) else {
            return;
        };
        let shared_history: Vec<BaseMessage> = {
            let engine = self.context_engine.lock().await;
            match engine.get_context(session.session_id()) {
                Some(shared) => {
                    let raw = shared.get_messages().to_vec();
                    if raw.is_empty() {
                        return;
                    }
                    match self.mode {
                        BackgroundHistoryMode::SincePlaceholder => filter_since_placeholder(&raw),
                        _ => raw,
                    }
                }
                None => return,
            }
        };
        if shared_history.is_empty() {
            return;
        }
        // Insert shared history after the last system message (mirrors Java
        // iterating `messages` and tracking `insertIndex`).
        let mut merged = Vec::with_capacity(messages.len() + shared_history.len());
        let mut insert_index = 0;
        for message in messages {
            let is_system = message
                .get("role")
                .and_then(|r| r.as_str())
                .map(|r| r == "system")
                .unwrap_or(false);
            merged.push(message);
            if is_system {
                insert_index = merged.len();
            }
        }
        let mut history_values: Vec<Value> = shared_history
            .into_iter()
            .map(|m| serde_json::to_value(m).unwrap_or(Value::Null))
            .filter(|v| !v.is_null())
            .collect();
        merged.splice(insert_index..insert_index, history_values.drain(..));
        let mut inputs = ctx.inputs.clone();
        inputs["messages"] = Value::Array(merged);
        crate::single_agent::rail_writeback::stash_inputs(inputs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::tool_call::ToolCall;

    fn synthetic_meta() -> serde_json::Value {
        serde_json::json!({
            InFlightDelegationKeys::METADATA_SYNTHETIC: true,
            InFlightDelegationKeys::METADATA_IN_FLIGHT: true,
        })
    }

    fn tool(call_id: &str, synthetic: bool) -> BaseMessage {
        BaseMessage {
            role: "tool".to_string(),
            content: serde_json::Value::String("t*".to_string()),
            name: None,
            tool_call_id: Some(call_id.to_string()),
            tool_calls: None,
            reasoning_content: None,
            metadata: if synthetic {
                Some(synthetic_meta())
            } else {
                None
            },
        }
    }

    fn assistant(content: &str, call_ids: &[&str]) -> BaseMessage {
        BaseMessage {
            role: "assistant".to_string(),
            content: serde_json::Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: Some(
                call_ids
                    .iter()
                    .map(|id| ToolCall::new(id, "fn", "{}"))
                    .collect(),
            ),
            reasoning_content: None,
            metadata: None,
        }
    }

    fn synthetic_assistant() -> BaseMessage {
        BaseMessage {
            role: "assistant".to_string(),
            content: serde_json::Value::String("a*".to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: Some(synthetic_meta()),
        }
    }

    #[test]
    fn since_drops_synthetic_even_without_call_ids() {
        let messages = vec![
            BaseMessage {
                role: "user".to_string(),
                content: serde_json::Value::String("hi".to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            synthetic_assistant(),
        ];
        let out = filter_since_placeholder(&messages);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].role, "user");
    }

    #[test]
    fn since_drops_assistant_when_all_tool_calls_are_synthetic_even_with_text() {
        let messages = vec![assistant("keep this text?", &["c1"]), tool("c1", true)];
        let out = filter_since_placeholder(&messages);
        assert!(
            out.is_empty(),
            "extension gold drops the assistant entirely"
        );
    }

    #[test]
    fn since_trims_only_synthetic_tool_calls() {
        let messages = vec![
            assistant("ok", &["keep", "drop"]),
            tool("drop", true),
            tool("keep", false),
        ];
        let out = filter_since_placeholder(&messages);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].role, "assistant");
        let ids: Vec<_> = out[0]
            .tool_calls
            .as_ref()
            .unwrap()
            .iter()
            .filter_map(|tc| tc.id.clone())
            .collect();
        assert_eq!(ids, vec!["keep".to_string()]);
        assert_eq!(out[1].tool_call_id.as_deref(), Some("keep"));
    }

    #[test]
    fn since_drops_null_id_tool_calls() {
        let mut a = assistant("x", &["keep"]);
        a.tool_calls.as_mut().unwrap().push(ToolCall {
            id: None,
            type_: "function".to_string(),
            name: "orphan".to_string(),
            arguments: "{}".to_string(),
            index: None,
        });
        let out = filter_since_placeholder(&[a]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].tool_calls.as_ref().unwrap().len(), 1);
        assert_eq!(
            out[0].tool_calls.as_ref().unwrap()[0].id.as_deref(),
            Some("keep")
        );
    }
}
