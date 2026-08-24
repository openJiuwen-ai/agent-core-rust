//! Fine-grained lifecycle event emitted during agent streaming execution.
//! Mirrors Java `AgentStreamEvent` (immutable value object implementing
//! `StreamSchema`).
//!
//! Rust folding: the crate's `StreamWriter` writes `OutputSchema` frames only
//! (unlike Java's generic `StreamWriter<T>`), so an `AgentStreamEvent` folds
//! into an `OutputSchema` frame via [`AgentStreamEvent::to_output_schema`]
//! when written to the session stream.

use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::session::stream::{OutputSchema, StreamSchema};

use super::agent_stream_event_type::AgentStreamEventType;

/// Immutable agent stream lifecycle event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentStreamEvent {
    event_type: AgentStreamEventType,
    reply_id: Option<String>,
    payload: Map<String, Value>,
}

impl AgentStreamEvent {
    pub fn new(
        event_type: AgentStreamEventType,
        reply_id: Option<String>,
        payload: Map<String, Value>,
    ) -> Self {
        Self {
            event_type,
            reply_id,
            payload,
        }
    }

    pub fn event_type(&self) -> AgentStreamEventType {
        self.event_type
    }

    pub fn reply_id(&self) -> Option<&str> {
        self.reply_id.as_deref()
    }

    pub fn payload(&self) -> &Map<String, Value> {
        &self.payload
    }

    /// The `text` payload entry, or `None` - mirrors Java `getText`.
    pub fn text(&self) -> Option<String> {
        self.payload
            .get("text")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                _ => v.to_string(),
            })
            .filter(|s| !s.is_empty())
    }

    pub fn agent_start(reply_id: &str) -> Self {
        Self::new(
            AgentStreamEventType::AgentStart,
            Some(reply_id.into()),
            Map::new(),
        )
    }

    pub fn agent_end(reply_id: &str) -> Self {
        Self::new(
            AgentStreamEventType::AgentEnd,
            Some(reply_id.into()),
            Map::new(),
        )
    }

    pub fn agent_result(reply_id: &str, result: Map<String, Value>) -> Self {
        let mut payload = Map::new();
        payload.insert("result".into(), Value::Object(result));
        Self::new(
            AgentStreamEventType::AgentResult,
            Some(reply_id.into()),
            payload,
        )
    }

    pub fn model_call_start(reply_id: &str) -> Self {
        Self::new(
            AgentStreamEventType::ModelCallStart,
            Some(reply_id.into()),
            Map::new(),
        )
    }

    pub fn model_call_end(reply_id: &str, usage: Map<String, Value>) -> Self {
        let mut payload = Map::new();
        if !usage.is_empty() {
            payload.insert("usage".into(), Value::Object(usage));
        }
        Self::new(
            AgentStreamEventType::ModelCallEnd,
            Some(reply_id.into()),
            payload,
        )
    }

    pub fn text_block_start(reply_id: &str, block_id: Option<&str>) -> Self {
        let mut payload = Map::new();
        payload.insert(
            "block_id".into(),
            Value::String(block_id.unwrap_or("text").to_string()),
        );
        Self::new(
            AgentStreamEventType::TextBlockStart,
            Some(reply_id.into()),
            payload,
        )
    }

    pub fn text_block_delta(reply_id: &str, block_id: Option<&str>, text: &str) -> Self {
        let mut payload = Map::new();
        payload.insert(
            "block_id".into(),
            Value::String(block_id.unwrap_or("text").to_string()),
        );
        payload.insert("text".into(), Value::String(text.to_string()));
        Self::new(
            AgentStreamEventType::TextBlockDelta,
            Some(reply_id.into()),
            payload,
        )
    }

    pub fn text_block_end(reply_id: &str, block_id: Option<&str>) -> Self {
        let mut payload = Map::new();
        payload.insert(
            "block_id".into(),
            Value::String(block_id.unwrap_or("text").to_string()),
        );
        Self::new(
            AgentStreamEventType::TextBlockEnd,
            Some(reply_id.into()),
            payload,
        )
    }

    pub fn tool_call_start(reply_id: &str, tool_call_id: &str, tool_name: &str) -> Self {
        let mut payload = Map::new();
        payload.insert("tool_call_id".into(), Value::String(tool_call_id.into()));
        payload.insert("tool_name".into(), Value::String(tool_name.into()));
        Self::new(
            AgentStreamEventType::ToolCallStart,
            Some(reply_id.into()),
            payload,
        )
    }

    pub fn tool_call_end(reply_id: &str, tool_call_id: &str, tool_name: &str) -> Self {
        let mut payload = Map::new();
        payload.insert("tool_call_id".into(), Value::String(tool_call_id.into()));
        payload.insert("tool_name".into(), Value::String(tool_name.into()));
        Self::new(
            AgentStreamEventType::ToolCallEnd,
            Some(reply_id.into()),
            payload,
        )
    }

    pub fn tool_result_start(reply_id: &str, tool_call_id: &str, tool_name: &str) -> Self {
        let mut payload = Map::new();
        payload.insert("tool_call_id".into(), Value::String(tool_call_id.into()));
        payload.insert("tool_name".into(), Value::String(tool_name.into()));
        Self::new(
            AgentStreamEventType::ToolResultStart,
            Some(reply_id.into()),
            payload,
        )
    }

    /// Tool-result text delta with optional display style / status - mirrors
    /// Java's full-arity overload (the 2/3-arg overloads delegate here).
    pub fn tool_result_text_delta(
        reply_id: &str,
        tool_call_id: &str,
        tool_name: &str,
        text: &str,
        display_style: Option<&str>,
        status: Option<i64>,
    ) -> Self {
        let mut payload = Map::new();
        payload.insert("tool_call_id".into(), Value::String(tool_call_id.into()));
        payload.insert("tool_name".into(), Value::String(tool_name.into()));
        payload.insert("text".into(), Value::String(text.to_string()));
        if let Some(ds) = display_style.filter(|s| !s.trim().is_empty()) {
            payload.insert("display_style".into(), Value::String(ds.to_string()));
        }
        if let Some(st) = status {
            payload.insert("status".into(), Value::from(st));
        }
        Self::new(
            AgentStreamEventType::ToolResultTextDelta,
            Some(reply_id.into()),
            payload,
        )
    }

    pub fn tool_result_end(
        reply_id: &str,
        tool_call_id: &str,
        tool_name: &str,
        state: &str,
    ) -> Self {
        let mut payload = Map::new();
        payload.insert("tool_call_id".into(), Value::String(tool_call_id.into()));
        payload.insert("tool_name".into(), Value::String(tool_name.into()));
        payload.insert(
            "state".into(),
            Value::String(if state.is_empty() { "success" } else { state }.to_string()),
        );
        Self::new(
            AgentStreamEventType::ToolResultEnd,
            Some(reply_id.into()),
            payload,
        )
    }

    /// Deserialize from a map - mirrors Java `fromMap`. `type` is required.
    pub fn from_map(data: &Map<String, Value>) -> Result<Self, BaseError> {
        let type_str = data
            .get("type")
            .ok_or_else(|| build_error(StatusCode::Error, "type is required"))?;
        let event_type = match type_str {
            Value::String(s) => AgentStreamEventType::from_name(s),
            _ => AgentStreamEventType::from_name(&type_str.to_string()),
        }
        .ok_or_else(|| build_error(StatusCode::Error, "unknown event type"))?;
        let reply_id = data
            .get("reply_id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        let payload = match data.get("payload") {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        Ok(Self::new(event_type, reply_id, payload))
    }

    /// Serialize to a map - mirrors Java `toMap`.
    pub fn to_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert(
            "type".into(),
            Value::String(self.event_type.name().to_string()),
        );
        if let Some(rid) = &self.reply_id {
            m.insert("reply_id".into(), Value::String(rid.clone()));
        }
        m.insert("payload".into(), Value::Object(self.payload.clone()));
        m
    }

    /// Fold into an `OutputSchema` frame for the session stream (rust unified
    /// frame; Java wrote the `AgentStreamEvent` directly via a generic
    /// `StreamWriter<T>`).
    pub fn to_output_schema(&self) -> OutputSchema {
        OutputSchema::new("agent_stream_event", 0, Value::Object(self.to_map()))
    }
}

impl StreamSchema for AgentStreamEvent {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factories_shape_payloads() {
        let e = AgentStreamEvent::tool_result_text_delta(
            "r1",
            "tc1",
            "search",
            "hit",
            Some("markdown"),
            Some(200),
        );
        assert_eq!(e.event_type(), AgentStreamEventType::ToolResultTextDelta);
        assert_eq!(e.payload()["tool_call_id"], "tc1");
        assert_eq!(e.payload()["display_style"], "markdown");
        assert_eq!(e.payload()["status"], 200);

        let e2 = AgentStreamEvent::tool_result_end("r1", "tc1", "search", "");
        assert_eq!(e2.payload()["state"], "success");
    }

    #[test]
    fn from_to_map_round_trip() {
        let e = AgentStreamEvent::text_block_delta("r1", None, "hello");
        let m = e.to_map();
        let back = AgentStreamEvent::from_map(&m).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn from_map_requires_type() {
        assert!(AgentStreamEvent::from_map(&Map::new()).is_err());
    }

    #[test]
    fn to_output_schema_carries_event() {
        let e = AgentStreamEvent::agent_start("r1");
        let frame = e.to_output_schema();
        assert_eq!(frame.type_, "agent_stream_event");
        assert_eq!(frame.payload["type"], "AGENT_START");
    }
}
