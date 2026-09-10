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
//!
//! The splice replaces isolated persisted rows with the shared buffer —
//! `[leading system] + [shared] + [ephemeral tail]` (java 2ccd1bc6
//! "splice shared history without duplicating isolated UA") — so
//! `MAIN_SHARED`-mirrored UA/TA pairs are not duplicated at the model call.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::context_engine::engine::ContextEngine;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::ua::session_shared_context_buffer;
use crate::duplexagent::schema::message_metadata_keys::MessageMetadataKeys;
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
            let mut engine = self.context_engine.lock().await;
            let raw = match engine.get_context(session.session_id()) {
                Some(shared) => {
                    let raw = shared.get_messages().to_vec();
                    log::info!(
                        "[BG-HISTORY] loadSharedHistory sessionId={}, mode={:?}, sharedSize={}, reloadedFromSession=false",
                        session.session_id(),
                        self.mode,
                        raw.len()
                    );
                    raw
                }
                None => {
                    // Java falls back to `createContext(null, session, ...)`:
                    // a fresh context seeded from `session.getState("context")`
                    // (the shared checkpoint buffer in rust) and registered in
                    // the engine pool. Mirror both halves.
                    let loaded = session_shared_context_buffer::load_messages(
                        session.session_id(),
                        "default_context_id",
                    )
                    .or_else(|| {
                        session_shared_context_buffer::load_any_messages(session.session_id())
                    });
                    let Some(raw) = loaded.filter(|m| !m.is_empty()) else {
                        log::info!(
                            "[BG-HISTORY] skip merge: shared context unavailable sessionId={}, mode={:?}",
                            session.session_id(),
                            self.mode
                        );
                        return;
                    };
                    log::info!(
                        "[BG-HISTORY] loadSharedHistory sessionId={}, mode={:?}, sharedSize={}, reloadedFromSession=true",
                        session.session_id(),
                        self.mode,
                        raw.len()
                    );
                    let mut fresh = engine.create_context(session.session_id());
                    fresh.set_messages(raw.clone());
                    engine.update_context(session.session_id(), fresh);
                    raw
                }
            };
            if raw.is_empty() {
                return;
            }
            match self.mode {
                BackgroundHistoryMode::SincePlaceholder => filter_since_placeholder(&raw),
                _ => raw,
            }
        };
        if shared_history.is_empty() {
            return;
        }
        // Mirrors Java `spliceSharedHistory`: `[leading system] + [shared] +
        // [ephemeral tail]`. Isolated persisted UA/TA rows are omitted so
        // `MAIN_SHARED` mirrors are not duplicated at the splice — only the
        // model-call scratch (deferred U*, staging T) survives from the
        // isolated inputs.
        let merged = splice_shared_history(&messages, &shared_history);
        let mut inputs = ctx.inputs.clone();
        inputs["messages"] = Value::Array(merged);
        crate::single_agent::rail_writeback::stash_inputs(inputs);
    }
}

/// Java `BackgroundHistoryRail.spliceSharedHistory`: leading system messages
/// are kept, the shared history is spliced in, and only
/// `model_call_ephemeral` rows are carried over from the isolated tail.
fn splice_shared_history(messages: &[Value], shared_history: &[BaseMessage]) -> Vec<Value> {
    let mut systems: Vec<Value> = Vec::new();
    let mut ephemeral: Vec<Value> = Vec::new();
    let mut in_leading_systems = true;
    for message in messages {
        let is_system = message
            .get("role")
            .and_then(|r| r.as_str())
            .map(|r| r == "system")
            .unwrap_or(false);
        if in_leading_systems && is_system {
            systems.push(message.clone());
            continue;
        }
        in_leading_systems = false;
        if is_ephemeral_value(message) {
            ephemeral.push(message.clone());
        }
    }
    let mut merged = Vec::with_capacity(systems.len() + shared_history.len() + ephemeral.len());
    merged.extend(systems);
    merged.extend(
        shared_history
            .iter()
            .map(|m| serde_json::to_value(m).unwrap_or(Value::Null))
            .filter(|v| !v.is_null()),
    );
    merged.extend(ephemeral);
    merged
}

/// Java `BackgroundHistoryRail.isEphemeral`: metadata
/// `model_call_ephemeral == true` (deferred U* / staging T rows).
fn is_ephemeral_value(message: &Value) -> bool {
    message
        .get("metadata")
        .and_then(|m| m.as_object())
        .and_then(|meta| meta.get(MessageMetadataKeys::MODEL_CALL_EPHEMERAL_KEY))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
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

    fn json_message(role: &str, content: &str, ephemeral: bool) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        m.insert("role".to_string(), serde_json::json!(role));
        m.insert("content".to_string(), serde_json::json!(content));
        if ephemeral {
            m.insert(
                "metadata".to_string(),
                serde_json::json!({
                    MessageMetadataKeys::MODEL_CALL_EPHEMERAL_KEY: true
                }),
            );
        }
        serde_json::Value::Object(m)
    }

    /// Mirrors java `fullSessionDropsDuplicatedIsolatedPersistedPairs`:
    /// `[system] + [shared rows] + [ephemeral staging T + deferred U]` — the
    /// non-ephemeral isolated middle rows (mirrored UA/TA) are dropped.
    #[test]
    fn splice_drops_isolated_middle_and_keeps_ephemeral_tail() {
        let shared = vec![
            msg_of("user", "打开QQ音乐"),
            msg_of("assistant", "已提交"),
            msg_of("user", "MCP 异步任务进度通知：stage=completed"),
            msg_of("assistant", ""),
        ];
        let system = json_message("system", "bg rules", false);
        let isolated_user = json_message("user", "MCP 异步任务进度通知：stage=completed", false);
        let isolated_assistant = json_message("assistant", "", false);
        let staging_t = json_message("tool", "pending choice", true);
        let deferred_u = json_message("user", "progress next=notify", true);
        let inputs = vec![
            system.clone(),
            isolated_user,
            isolated_assistant,
            staging_t.clone(),
            deferred_u.clone(),
        ];

        let merged = splice_shared_history(&inputs, &shared);
        assert_eq!(merged.len(), 7);
        assert_eq!(merged[0], system);
        // shared rows 1-4 spliced in after the system.
        assert_eq!(merged[1]["content"], "打开QQ音乐");
        assert_eq!(merged[2]["content"], "已提交");
        assert_eq!(merged[3]["content"], "MCP 异步任务进度通知：stage=completed");
        assert_eq!(merged[4]["content"], "");
        // ephemeral tail preserved (staging T then deferred U).
        assert_eq!(merged[5], staging_t);
        assert_eq!(merged[6], deferred_u);
    }

    /// Leading systems only: a system message after non-system content is not
    /// part of the leading run (and is not ephemeral → dropped).
    #[test]
    fn splice_only_keeps_leading_systems() {
        let shared = vec![msg_of("user", "Q1")];
        let inputs = vec![
            json_message("system", "rules", false),
            json_message("user", "U1", false),
            json_message("system", "late system", false),
            json_message("user", "U2", true),
        ];
        let merged = splice_shared_history(&inputs, &shared);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0]["content"], "rules");
        assert_eq!(merged[1]["content"], "Q1");
        assert_eq!(merged[2]["content"], "U2");
    }

    fn msg_of(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.to_string(),
            content: serde_json::Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }
}
