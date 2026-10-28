//! Duplex worker progress modes, sinks and controller-frame mapping.

use std::sync::{Arc, Mutex as StdMutex, OnceLock};

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::duplexagent::duplex_controller::StreamFrame;
use crate::multi_agent_bridge::{self, TeamEvent, TeamEventPayload};

/// How much progress a duplex worker reports (P3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DuplexProgressMode {
    /// No progress events (single-result contract only).
    Off,
    /// Tool / status / terminal events; token deltas are suppressed.
    #[default]
    Steps,
    /// Steps plus token-level `llm` deltas.
    Tokens,
}

impl DuplexProgressMode {
    /// Parse the wire spelling (`off` / `steps` / `tokens`).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "steps" => Some(Self::Steps),
            "tokens" => Some(Self::Tokens),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Steps => "steps",
            Self::Tokens => "tokens",
        }
    }
}

/// Sink for duplex worker progress. The default forwards to the process-global
/// team callback framework ([`multi_agent_bridge::events`]) as
/// [`TeamEvent::AgentProgress`]; tests inject a recorder.
#[async_trait]
pub trait DuplexProgressSink: Send + Sync {
    async fn emit(&self, event: Value);
}

/// Default sink: `AGENT_PROGRESS` through the team callback framework.
struct BridgeProgressSink;

#[async_trait]
impl DuplexProgressSink for BridgeProgressSink {
    async fn emit(&self, event: Value) {
        forward_progress_event_to_team_events(&event).await;
    }
}

/// Forward one `AGENT_PROGRESS` JSON event to the process team callback
/// framework. Public so FFI hosts can wrap the default sink (JNI also sends
/// the event to its Java listener).
pub async fn forward_progress_event_to_team_events(event: &Value) {
    let Some(events) = multi_agent_bridge::events() else {
        return;
    };
    let mut payload = TeamEventPayload::new();
    if let Value::Object(map) = event {
        for (key, value) in map {
            payload.insert(key.clone(), value.clone());
        }
    }
    events.emit(TeamEvent::AgentProgress, payload).await;
}

static GLOBAL_PROGRESS_SINK: OnceLock<StdMutex<Option<Arc<dyn DuplexProgressSink>>>> =
    OnceLock::new();

/// Install (or clear) a process-wide progress sink used by newly built duplex
/// agents. Per-agent [`DuplexTeamAgent::with_progress_sink`] still wins.
pub fn set_global_progress_sink(sink: Option<Arc<dyn DuplexProgressSink>>) {
    let slot = GLOBAL_PROGRESS_SINK.get_or_init(|| StdMutex::new(None));
    *slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = sink;
}

pub(super) fn default_progress_sink() -> Arc<dyn DuplexProgressSink> {
    GLOBAL_PROGRESS_SINK
        .get_or_init(|| StdMutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .unwrap_or_else(|| Arc::new(BridgeProgressSink))
}

/// Preserve the original payload shape (top-level `tool_name`, ...) while
/// adding the underlying stream event type, so consumers can distinguish
/// `TOOL_CALL_START` from `TOOL_CALL_END` instead of seeing two identical
/// `tool_call` lines.
fn with_event(event_type: &str, payload: Value) -> Value {
    match payload {
        Value::Object(mut map) => {
            map.insert(
                "event".to_string(),
                Value::String(event_type.to_string()),
            );
            Value::Object(map)
        }
        other => json!({"event": event_type, "payload": other}),
    }
}

/// Map one controller stream frame to an `AGENT_PROGRESS` stage/payload pair
/// (P3.3). `Steps` drops token deltas; `Tokens` keeps them.
pub(super) fn progress_for_frame(
    mode: DuplexProgressMode,
    frame: &StreamFrame,
) -> Option<(&'static str, Value)> {
    if mode == DuplexProgressMode::Off {
        return None;
    }
    match frame {
        StreamFrame::Raw(schema) => match schema.type_.as_str() {
            "agent_stream_event" => {
                let event_type = schema.payload.get("type").and_then(Value::as_str)?;
                let payload = schema
                    .payload
                    .get("payload")
                    .cloned()
                    .unwrap_or(Value::Null);
                match event_type {
                    "TOOL_CALL_START" | "TOOL_CALL_END" => {
                        Some(("tool_call", with_event(event_type, payload)))
                    }
                    "TOOL_RESULT_START" | "TOOL_RESULT_END" => {
                        Some(("tool_result", with_event(event_type, payload)))
                    }
                    "MODEL_CALL_START" | "MODEL_CALL_END" | "AGENT_START" | "AGENT_END" => {
                        Some(("status", json!({"event": event_type, "payload": payload})))
                    }
                    // The controller's task_completion/task_failed chunk is
                    // the authoritative terminal below; AGENT_RESULT is a
                    // status signal to avoid duplicate terminal events.
                    "AGENT_RESULT" => {
                        Some(("status", json!({"event": event_type, "payload": payload})))
                    }
                    "TEXT_BLOCK_DELTA" | "TOOL_RESULT_TEXT_DELTA"
                        if mode == DuplexProgressMode::Tokens =>
                    {
                        Some(("llm", payload))
                    }
                    _ => None,
                }
            }
            "llm_output" | "llm_reasoning" if mode == DuplexProgressMode::Tokens => {
                Some(("llm", schema.payload.clone()))
            }
            _ => None,
        },
        StreamFrame::Chunk(chunk) => {
            let payload = serde_json::to_value(&chunk.controller_payload).unwrap_or(Value::Null);
            match chunk.controller_payload.type_.as_str() {
                "task_completion" => Some((
                    "terminal",
                    json!({"event": "TASK_COMPLETION", "status": "completed"}),
                )),
                "task_failed" => Some((
                    "terminal",
                    json!({"event": "TASK_FAILED", "status": "failed", "payload": payload}),
                )),
                "task_interaction" => Some((
                    "terminal",
                    json!({"event": "TASK_INTERACTION", "status": "input_required", "payload": payload}),
                )),
                "processing" => Some(("partial", payload)),
                "llm_output" | "llm_reasoning" if mode == DuplexProgressMode::Tokens => {
                    Some(("llm", payload))
                }
                "all_tasks_processed" => None,
                _ => None,
            }
        }
    }
}
