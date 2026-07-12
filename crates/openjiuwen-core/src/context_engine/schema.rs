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
use crate::foundation::tool::schema::ToolInfo;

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
/// Mirrors Java `OffloadCapableContext`.
pub trait OffloadCapableContext {
    /// Offload messages to the in-memory buffer under `offload_handle`.
    fn offload_messages(&mut self, offload_handle: &str, messages: Vec<BaseMessage>);
}

/// Trait for context implementations that support state persistence.
/// Mirrors Java `StatefulContext`.
pub trait StatefulContext {
    /// Save internal state to a serialisable map.
    fn save_state(&self) -> HashMap<String, Value>;

    /// Load internal state from a previously-saved map.
    fn load_state(&mut self, state: &HashMap<String, Value>);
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
}
