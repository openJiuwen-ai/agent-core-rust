//! Data types and traits for the context-engine subsystem.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context` data carriers:
//! - `ContextWindow` / `ContextStats` / `ContextEvent` (POJOs)
//! - `OffloadCapableContext` / `StatefulContext` (Java interfaces → Rust traits)
//!
//! These are pure data/contract types — no behavior beyond accessors. They
//! decouple the context processors (`compressor`/`offloader`) from the concrete
//! `SessionModelContext`, so the processor subsystem can be unit-tested against
//! a minimal mock context.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::foundation::llm::message::BaseMessage;
use crate::foundation::tool::tool_info::ToolInfo;

/// A processor to attach to a context, mirroring Java
/// `ContextEngine.ProcessorSpec(String processorType, Object config)`.
///
/// `config` is a JSON value so it crosses the JNI boundary cleanly: the Java
/// host serializes its processor-config record to JSON, and the registered
/// rust factory deserializes it into the concrete rust config type (or a
/// JNI-bridge processor holds the Java config opaquely). Pure-rust callers
/// can also build a `ProcessorSpec` directly with `serde_json::Value`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProcessorSpec {
    /// `alias = "processorType"` so the Java `ContextEngine.ProcessorSpec` record
    /// (Jackson-serialized as `{processorType, config}`) deserializes cleanly across
    /// the JNI boundary; rust callers still use `processor_type` for serialize.
    #[serde(default, alias = "processorType")]
    pub processor_type: String,
    #[serde(default)]
    pub config: Value,
}

impl ProcessorSpec {
    pub fn new(processor_type: impl Into<String>, config: Value) -> Self {
        Self {
            processor_type: processor_type.into(),
            config,
        }
    }
}

/// Token-usage snapshot for a context container. Mirrors Java `ContextStats`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContextStats {
    pub total_messages: i32,
    pub total_tokens: i32,
    pub total_dialogues: i32,
    // message counts
    pub system_messages: i32,
    pub user_messages: i32,
    pub assistant_messages: i32,
    pub tool_messages: i32,
    pub tools: i32,
    // token counts
    pub system_message_tokens: i32,
    pub user_message_tokens: i32,
    pub assistant_message_tokens: i32,
    pub tool_message_tokens: i32,
    pub tool_tokens: i32,
}

impl ContextStats {
    pub fn new() -> Self {
        Self::default()
    }
}

/// A serializable snapshot of messages + tools sent to the LLM endpoint.
/// Mirrors Java `ContextWindow`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContextWindow {
    pub system_messages: Vec<BaseMessage>,
    pub context_messages: Vec<BaseMessage>,
    pub tools: Vec<ToolInfo>,
    pub statistic: ContextStats,
}

impl ContextWindow {
    pub fn new() -> Self {
        Self::default()
    }

    /// All messages (system + context) for sending to the model.
    pub fn get_messages(&self) -> Vec<BaseMessage> {
        let mut all = Vec::with_capacity(self.system_messages.len() + self.context_messages.len());
        all.extend(self.system_messages.iter().cloned());
        all.extend(self.context_messages.iter().cloned());
        all
    }

    pub fn get_tool_list(&self) -> &[ToolInfo] {
        &self.tools
    }
}

/// Event emitted by a `ContextProcessor` describing what was modified.
/// Mirrors Java `ContextEvent`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContextEvent {
    pub event_type: Option<String>,
    pub messages_to_modify: Vec<i32>,
}

impl ContextEvent {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_event_type(event_type: impl Into<String>) -> Self {
        Self {
            event_type: Some(event_type.into()),
            messages_to_modify: Vec::new(),
        }
    }
}

/// Trait for context implementations that support in-memory message offloading.
/// Mirrors Java `OffloadCapableContext`. `Send` so a `&mut dyn
/// OffloadCapableContext` is `Send` (required because `ProcessorContext` is
/// `Send` and the offload hook runs inside an `async` processor future
/// that may be `tokio::spawn`ed from the JNI layer). `Sync` is not required:
/// the hook only holds `&mut dyn OffloadCapableContext` across `.await`, and
/// `&mut T: Send` needs only `T: Send`.
pub trait OffloadCapableContext: Send {
    /// Offload messages to the in-memory buffer under `offload_handle`.
    fn offload_messages(&mut self, offload_handle: &str, messages: Vec<BaseMessage>);
}

/// `ModelContext` stores offloaded messages in an owned
/// `HashMap<String, Vec<BaseMessage>>` keyed by offload handle; this impl lets
/// `ProcessorContext::as_offload_capable` hand processors a
/// `&mut dyn OffloadCapableContext` view of that buffer. Mirrors Java
/// `SessionModelContext implements OffloadCapableContext` (whose `offloadMessages`
/// is a no-op delegate; here the buffer is the real store so offload is
/// functional, not a stub).
impl OffloadCapableContext for HashMap<String, Vec<BaseMessage>> {
    fn offload_messages(&mut self, offload_handle: &str, messages: Vec<BaseMessage>) {
        self.insert(offload_handle.to_string(), messages);
    }
}

/// Trait for context implementations that support state persistence.
/// Mirrors Java `StatefulContext`.
pub trait StatefulContext {
    /// Save internal state to a serialisable map.
    fn save_state(&self) -> HashMap<String, Value>;

    /// Load internal state from a previously-saved map.
    fn load_state(&mut self, state: &HashMap<String, Value>);
}

/// Compression metric snapshot. Mirrors Java `ContextCompressionMetric`.
///
/// `context_percent` mirrors Java `Integer contextPercent`
/// (`@JsonProperty("context_percent")`, nullable); `messages`/`tokens` mirror
/// Java `int` (default 0).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContextCompressionMetric {
    pub time: Option<String>,
    #[serde(default)]
    pub messages: i32,
    #[serde(default)]
    pub tokens: i32,
    #[serde(
        default,
        rename = "context_percent",
        skip_serializing_if = "Option::is_none"
    )]
    pub context_percent: Option<i32>,
}

/// Saved context size summary. Mirrors Java `ContextCompressionSaved`
/// (`messages`/`tokens` default 0, `percent` default 0.0f).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContextCompressionSaved {
    #[serde(default)]
    pub messages: i32,
    #[serde(default)]
    pub tokens: i32,
    #[serde(default)]
    pub percent: f32,
}

/// `context_compression_state` type tag (Java `CONTEXT_COMPRESSION_STATE_TYPE`).
pub const CONTEXT_COMPRESSION_STATE_TYPE: &str = "context_compression_state";

/// Compression state event payload. Mirrors Java `ContextCompressionState`.
///
/// Nested types: `before`/`after` are [`ContextCompressionMetric`], `saved` is
/// [`ContextCompressionSaved`], `statistic` is [`ContextStats`]. Nullable Java
/// `String` fields become `Option<String>`; `@JsonProperty` snake_case renames
/// are applied for `operation_id`/`duration_ms`/`context_max`; `type` (a Rust
/// keyword) is renamed to `type_`. `type_` defaults to
/// [`CONTEXT_COMPRESSION_STATE_TYPE`] (Java `@Builder.Default`), so a manual
/// `Default` impl is provided instead of deriving it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContextCompressionState {
    #[serde(default = "default_compression_state_type", rename = "type")]
    pub type_: String,
    #[serde(
        default,
        rename = "operation_id",
        skip_serializing_if = "Option::is_none"
    )]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default)]
    pub processor: String,
    #[serde(default)]
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<ContextCompressionMetric>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<ContextCompressionMetric>,
    #[serde(default)]
    pub statistic: ContextStats,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<ContextCompressionSaved>,
    #[serde(
        default,
        rename = "duration_ms",
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_ms: Option<i32>,
    #[serde(
        default,
        rename = "context_max",
        skip_serializing_if = "Option::is_none"
    )]
    pub context_max: Option<i32>,
    #[serde(default)]
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn default_compression_state_type() -> String {
    CONTEXT_COMPRESSION_STATE_TYPE.to_string()
}

impl Default for ContextCompressionState {
    fn default() -> Self {
        Self {
            type_: CONTEXT_COMPRESSION_STATE_TYPE.to_string(),
            operation_id: None,
            status: None,
            phase: None,
            processor: String::new(),
            model: String::new(),
            before: None,
            after: None,
            statistic: ContextStats::default(),
            saved: None,
            duration_ms: None,
            context_max: None,
            summary: String::new(),
            error: None,
        }
    }
}

impl ContextCompressionState {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Input snapshot for building a compression state event. Mirrors Java
/// `ContextProcessorStateInput` record (14 fields).
///
/// Note: the Java record carries a live `ContextProcessor processor` reference;
/// the rust mirror stores the processor's `processor_type` string instead. The
/// `ContextProcessorStateRecorder` only consumes the type name when building the
/// [`ContextCompressionState`] event payload (whose `processor` field is a
/// `String`) - the processor object itself is not serializable across the
/// boundary. This struct is the recorder's input; the wire payload is
/// [`ContextCompressionState`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ContextProcessorStateInput {
    pub operation_id: String,
    pub status: String,
    pub phase: String,
    pub trigger: String,
    pub processor_type: String,
    pub reason: String,
    pub before_messages: Vec<BaseMessage>,
    pub after_messages: Vec<BaseMessage>,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub error: Option<String>,
    pub messages_to_modify: Vec<i32>,
    pub is_force: bool,
    pub context_max: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_window_get_messages_concatenates() {
        let w = ContextWindow {
            system_messages: vec![BaseMessage {
                role: "system".into(),
                content: serde_json::Value::String("sys".into()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            }],
            context_messages: vec![BaseMessage {
                role: "user".into(),
                content: serde_json::Value::String("u".into()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            }],
            tools: vec![],
            statistic: ContextStats::default(),
        };
        assert_eq!(w.get_messages().len(), 2);
    }

    #[test]
    fn context_event_with_event_type() {
        let e = ContextEvent::with_event_type("MicroCompactProcessor");
        assert_eq!(e.event_type.as_deref(), Some("MicroCompactProcessor"));
        assert!(e.messages_to_modify.is_empty());
    }

    #[test]
    fn compression_metric_snake_case_round_trip() {
        let m = ContextCompressionMetric {
            time: Some("2026-07-25T12:00:00Z".into()),
            messages: 10,
            tokens: 512,
            context_percent: Some(42),
        };
        let json = serde_json::to_value(&m).unwrap();
        // snake_case @JsonProperty aliases.
        assert_eq!(json["context_percent"], 42);
        assert_eq!(json["messages"], 10);
        assert_eq!(json["time"], "2026-07-25T12:00:00Z");
        let back: ContextCompressionMetric = serde_json::from_value(json).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn compression_saved_defaults() {
        let s = ContextCompressionSaved::default();
        assert_eq!(s.messages, 0);
        assert_eq!(s.tokens, 0);
        assert_eq!(s.percent, 0.0);
    }

    #[test]
    fn compression_state_default_type_and_snake_case() {
        let s = ContextCompressionState::default();
        assert_eq!(s.type_, CONTEXT_COMPRESSION_STATE_TYPE);
        assert_eq!(s.processor, "");
        assert_eq!(s.model, "");
        assert_eq!(s.summary, "");
        // Serialize -> snake_case keys + type tag.
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["type"], CONTEXT_COMPRESSION_STATE_TYPE);
        // Optional fields with skip_serializing_if absent.
        assert!(json.get("operation_id").is_none());
        assert!(json.get("duration_ms").is_none());
        assert!(json.get("context_max").is_none());
        // Round-trip with snake_case aliases populated.
        let full = serde_json::json!({
            "type": "context_compression_state",
            "operation_id": "op-1",
            "status": "completed",
            "phase": "after",
            "processor": "RoundLevelCompressor",
            "model": "gpt-4",
            "duration_ms": 123,
            "context_max": 8000,
            "summary": "trimmed",
            "before": {"messages": 20, "tokens": 1000, "context_percent": 80},
            "after": {"messages": 8, "tokens": 400, "context_percent": 40},
            "saved": {"messages": 12, "tokens": 600, "percent": 60.0}
        });
        let parsed: ContextCompressionState = serde_json::from_value(full).unwrap();
        assert_eq!(parsed.operation_id.as_deref(), Some("op-1"));
        assert_eq!(parsed.duration_ms, Some(123));
        assert_eq!(parsed.context_max, Some(8000));
        assert_eq!(parsed.before.as_ref().unwrap().messages, 20);
        assert_eq!(parsed.after.as_ref().unwrap().context_percent, Some(40));
        assert_eq!(parsed.saved.as_ref().unwrap().percent, 60.0);
        // statistic omitted -> State's #[serde(default)] -> ContextStats::default().
        assert_eq!(parsed.statistic, ContextStats::default());
        // type_ default applies when missing.
        let no_type = serde_json::json!({"operation_id": "op-2"});
        let parsed2: ContextCompressionState = serde_json::from_value(no_type).unwrap();
        assert_eq!(parsed2.type_, CONTEXT_COMPRESSION_STATE_TYPE);
        assert_eq!(parsed2.operation_id.as_deref(), Some("op-2"));
    }

    #[test]
    fn processor_state_input_round_trip() {
        let input = ContextProcessorStateInput {
            operation_id: "op-1".into(),
            status: "running".into(),
            phase: "before".into(),
            trigger: "add_messages".into(),
            processor_type: "DialogueCompressor".into(),
            reason: "overflow".into(),
            before_messages: Vec::new(),
            after_messages: Vec::new(),
            started_at: 1.5,
            ended_at: Some(2.5),
            error: None,
            messages_to_modify: vec![0, 1],
            is_force: true,
            context_max: Some(4096),
        };
        let json = serde_json::to_string(&input).unwrap();
        let back: ContextProcessorStateInput = serde_json::from_str(&json).unwrap();
        assert_eq!(back, input);
        assert!(back.is_force);
        assert_eq!(back.processor_type, "DialogueCompressor");
    }
}

// —— migrate_tests（compression 部分）：原
// src/tests/rust/tests/migrate/context_engine/schema.rs 的 ContextCompressionState
// 4 用例挪入（context_engine 收私有化；迁移自 Java ContextCompressionStateTest）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

    #[test]
    fn compression_metric_defaults() {
        let metric = ContextCompressionMetric::default();
        assert!(metric.time.is_none());
        assert_eq!(metric.messages, 0);
        assert_eq!(metric.tokens, 0);
        assert!(metric.context_percent.is_none());
    }

    #[test]
    fn compression_saved_defaults() {
        let saved = ContextCompressionSaved::default();
        assert_eq!(saved.messages, 0);
        assert_eq!(saved.tokens, 0);
        assert_eq!(saved.percent, 0.0);
    }

    #[test]
    fn compression_state_defaults() {
        let state = ContextCompressionState::default();
        assert_eq!(state.type_, CONTEXT_COMPRESSION_STATE_TYPE);
        assert_eq!(state.processor, "");
        assert_eq!(state.model, "");
        assert_eq!(state.statistic, ContextStats::default());
        assert_eq!(state.summary, "");
        assert!(state.after.is_none());
        assert!(state.saved.is_none());
        assert!(state.duration_ms.is_none());
        assert!(state.context_max.is_none());
        assert!(state.error.is_none());
    }

    #[test]
    fn compression_state_json_properties_align_with_python_schema() {
        let state = ContextCompressionState {
            operation_id: Some("op-1".to_string()),
            status: Some("completed".to_string()),
            phase: Some("active_compress".to_string()),
            processor: "RoundLevelCompressor".to_string(),
            model: "demo-model".to_string(),
            before: Some(ContextCompressionMetric {
                time: Some("2026-05-08T12:00:00.000+08:00".to_string()),
                messages: 10,
                tokens: 2000,
                context_percent: Some(10),
            }),
            after: Some(ContextCompressionMetric {
                time: None,
                messages: 4,
                tokens: 500,
                context_percent: Some(2),
            }),
            statistic: ContextStats {
                total_messages: 4,
                total_tokens: 500,
                ..ContextStats::default()
            },
            saved: Some(ContextCompressionSaved {
                messages: 6,
                tokens: 1500,
                percent: 75.0,
            }),
            duration_ms: Some(1234),
            context_max: Some(20000),
            summary: "compressed".to_string(),
            error: Some("none".to_string()),
            ..ContextCompressionState::default()
        };

        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains("\"operation_id\":\"op-1\""));
        assert!(json.contains("\"duration_ms\":1234"));
        assert!(json.contains("\"context_max\":20000"));
        assert!(json.contains("\"context_percent\":10"));
        assert_eq!(state.status.as_deref(), Some("completed"));
        assert_eq!(state.phase.as_deref(), Some("active_compress"));
        assert_eq!(state.saved.as_ref().unwrap().percent, 75.0);
    }
}
