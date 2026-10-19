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
    /// Default `apply` wire value for deltas without an explicit stream
    /// identity — mirrors Java `AgentStreamEvent.APPLY_DELTA`.
    pub const APPLY_DELTA: &'static str = "delta";
    /// Snapshot apply value used by `agent_result` — mirrors Java
    /// `AgentStreamEvent.APPLY_SNAPSHOT`.
    pub const APPLY_SNAPSHOT: &'static str = "snapshot";
    /// Payload key for the stream sequence — mirrors Java
    /// `AgentStreamEvent.PAYLOAD_SEQ`.
    pub const PAYLOAD_SEQ: &'static str = "seq";
    /// Payload key for the apply mode — mirrors Java
    /// `AgentStreamEvent.PAYLOAD_APPLY`.
    pub const PAYLOAD_APPLY: &'static str = "apply";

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

    /// Write the stream identity keys onto a delta payload — mirrors Java
    /// `putStreamIdentity(payload, seq, apply)`: `seq` only when non-null,
    /// `apply` only when non-blank.
    fn put_stream_identity(payload: &mut Map<String, Value>, seq: Option<i64>, apply: Option<&str>) {
        if let Some(seq) = seq {
            payload.insert(Self::PAYLOAD_SEQ.into(), Value::from(seq));
        }
        if let Some(apply) = apply.filter(|a| !a.trim().is_empty()) {
            payload.insert(Self::PAYLOAD_APPLY.into(), Value::String(apply.to_string()));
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

    /// The `text` payload entry, or `None` - mirrors Java `getText`: a null
    /// entry yields `None`, an empty string yields `Some("")`, non-string
    /// values stringify (`String.valueOf`).
    pub fn text(&self) -> Option<String> {
        match self.payload.get("text") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Null) | None => None,
            Some(other) => Some(other.to_string()),
        }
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
        // Java `payload.put(PAYLOAD_APPLY, APPLY_SNAPSHOT)`.
        payload.insert(Self::PAYLOAD_APPLY.into(), Value::String(Self::APPLY_SNAPSHOT.into()));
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
        Self::text_block_delta_with_seq(reply_id, block_id, text, None, Some(Self::APPLY_DELTA))
    }

    /// Full-arity text delta with stream identity (`seq` / `apply`) — mirrors
    /// Java `textBlockDelta(replyId, blockId, text, seq, apply)`; the 3-arity
    /// overload delegates here with `seq=null, apply=APPLY_DELTA`.
    pub fn text_block_delta_with_seq(
        reply_id: &str,
        block_id: Option<&str>,
        text: &str,
        seq: Option<i64>,
        apply: Option<&str>,
    ) -> Self {
        let mut payload = Map::new();
        payload.insert(
            "block_id".into(),
            Value::String(block_id.unwrap_or("text").to_string()),
        );
        payload.insert("text".into(), Value::String(text.to_string()));
        Self::put_stream_identity(&mut payload, seq, apply);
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
    /// Java's overload chain (which ends in `seq=null, apply=APPLY_DELTA`).
    pub fn tool_result_text_delta(
        reply_id: &str,
        tool_call_id: &str,
        tool_name: &str,
        text: &str,
        display_style: Option<&str>,
        status: Option<i64>,
    ) -> Self {
        Self::tool_result_text_delta_with_seq(
            reply_id,
            tool_call_id,
            tool_name,
            text,
            display_style,
            status,
            None,
            Some(Self::APPLY_DELTA),
        )
    }

    /// Full-arity tool-result text delta with stream identity (`seq` /
    /// `apply`) — mirrors Java
    /// `toolResultTextDelta(replyId, toolCallId, toolName, text, displayStyle,
    /// status, seq, apply)`.
    pub fn tool_result_text_delta_with_seq(
        reply_id: &str,
        tool_call_id: &str,
        tool_name: &str,
        text: &str,
        display_style: Option<&str>,
        status: Option<i64>,
        seq: Option<i64>,
        apply: Option<&str>,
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
        Self::put_stream_identity(&mut payload, seq, apply);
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
        // Java `state != null ? state : "success"` — an empty string stays
        // empty (only null falls back).
        payload.insert("state".into(), Value::String(state.to_string()));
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
        // Java `data.get("reply_id") != null ? String.valueOf(...) : null` —
        // non-string values stringify and an empty string stays `Some("")`.
        let reply_id = match data.get("reply_id") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Null) | None => None,
            Some(other) => Some(other.to_string()),
        };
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

        // Java `state != null ? state : "success"` — an empty state stays "".
        let e2 = AgentStreamEvent::tool_result_end("r1", "tc1", "search", "");
        assert_eq!(e2.payload()["state"], "");
        let e3 = AgentStreamEvent::tool_result_end("r1", "tc1", "search", "success");
        assert_eq!(e3.payload()["state"], "success");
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
    fn text_delta_defaults_apply_delta_without_seq() {
        // Java `textBlockDelta(replyId, blockId, text)` →
        // `(…, null, APPLY_DELTA)`: apply=delta, no seq key.
        let e = AgentStreamEvent::text_block_delta("r1", None, "hi");
        assert_eq!(e.payload()[AgentStreamEvent::PAYLOAD_APPLY], "delta");
        assert!(!e.payload().contains_key(AgentStreamEvent::PAYLOAD_SEQ));
    }

    #[test]
    fn text_delta_with_seq_writes_seq_and_apply_keys() {
        let e = AgentStreamEvent::text_block_delta_with_seq("r1", None, "hi", Some(7), Some("replace"));
        assert_eq!(e.payload()[AgentStreamEvent::PAYLOAD_SEQ], 7);
        assert_eq!(e.payload()[AgentStreamEvent::PAYLOAD_APPLY], "replace");
        // seq alone (blank apply omitted).
        let e2 = AgentStreamEvent::text_block_delta_with_seq("r1", None, "hi", Some(8), None);
        assert_eq!(e2.payload()[AgentStreamEvent::PAYLOAD_SEQ], 8);
        assert!(!e2.payload().contains_key(AgentStreamEvent::PAYLOAD_APPLY));
        // Blank apply string omitted (java `!apply.isBlank()`).
        let e3 = AgentStreamEvent::text_block_delta_with_seq("r1", None, "hi", None, Some("  "));
        assert!(!e3.payload().contains_key(AgentStreamEvent::PAYLOAD_APPLY));
        assert!(!e3.payload().contains_key(AgentStreamEvent::PAYLOAD_SEQ));
    }

    #[test]
    fn tool_result_text_delta_default_and_full_identity() {
        // Default overload chain ends in apply=delta (java).
        let e = AgentStreamEvent::tool_result_text_delta("r1", "tc1", "search", "hit", None, None);
        assert_eq!(e.payload()[AgentStreamEvent::PAYLOAD_APPLY], "delta");
        assert!(!e.payload().contains_key(AgentStreamEvent::PAYLOAD_SEQ));
        // Full arity carries both keys next to the text/display/status keys.
        let full = AgentStreamEvent::tool_result_text_delta_with_seq(
            "r1",
            "tc1",
            "search",
            "hit",
            Some("markdown"),
            Some(200),
            Some(9),
            Some("replace"),
        );
        assert_eq!(full.payload()["tool_call_id"], "tc1");
        assert_eq!(full.payload()["display_style"], "markdown");
        assert_eq!(full.payload()["status"], 200);
        assert_eq!(full.payload()[AgentStreamEvent::PAYLOAD_SEQ], 9);
        assert_eq!(full.payload()[AgentStreamEvent::PAYLOAD_APPLY], "replace");
    }

    #[test]
    fn to_output_schema_carries_event() {
        let e = AgentStreamEvent::agent_start("r1");
        let frame = e.to_output_schema();
        assert_eq!(frame.type_, "agent_stream_event");
        assert_eq!(frame.payload["type"], "AGENT_START");
    }

    #[test]
    fn agent_result_carries_apply_snapshot() {
        // Java `payload.put(PAYLOAD_APPLY, APPLY_SNAPSHOT)`.
        let e = AgentStreamEvent::agent_result("r1", Map::new());
        assert_eq!(e.payload()["apply"], "snapshot");
    }

    #[test]
    fn text_keeps_empty_and_skips_null() {
        // Java getText: empty string stays "", only null yields null.
        let mut payload = Map::new();
        payload.insert("text".into(), Value::String(String::new()));
        let e = AgentStreamEvent::new(AgentStreamEventType::TextBlockDelta, None, payload);
        assert_eq!(e.text().as_deref(), Some(""));
        let mut payload = Map::new();
        payload.insert("text".into(), Value::Null);
        let e = AgentStreamEvent::new(AgentStreamEventType::TextBlockDelta, None, payload);
        assert_eq!(e.text(), None);
    }

    #[test]
    fn tool_result_end_keeps_empty_state() {
        // Java `state != null ? state : "success"` — an empty state stays "".
        let e = AgentStreamEvent::tool_result_end("r1", "tc1", "t", "");
        assert_eq!(e.payload()["state"], "");
    }

    #[test]
    fn from_map_stringifies_non_string_reply_id() {
        let mut data = Map::new();
        data.insert("type".into(), Value::String("AGENT_START".into()));
        data.insert("reply_id".into(), Value::from(123));
        let e = AgentStreamEvent::from_map(&data).unwrap();
        assert_eq!(e.reply_id().as_deref(), Some("123"));
    }
}
