//! Message + MessageType + SpawnAgentKind + SpawnConfig.
//!
//! Rust port of Java `Message.java`, `MessageType.java`, `SpawnAgentKind.java`,
//! `SpawnConfig.java`. These are the wire-protocol primitives shared by the
//! parent (`SpawnProcesses`) and the child (`openjiuwen-spawn` / java
//! `ChildProcess`) over a JSON-line stream.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

/// Spawn protocol message type (Java `MessageType` enum).
///
/// Serialized as the SCREAMING_SNAKE_CASE wire string (`"INPUT"`, `"DONE"`,
/// ...), matching Java's `@JsonValue value()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MessageType {
    Input,
    Output,
    HealthCheck,
    HealthCheckResponse,
    Shutdown,
    ShutdownAck,
    Error,
    StreamChunk,
    Done,
}

impl MessageType {
    /// Lenient parse mirroring Java `MessageType.fromValue`: accepts the wire
    /// value or the enum name (case-insensitive). Returns `None` on unknown
    /// (Java throws; callers here treat unknown as a skipped non-JSON line).
    pub fn from_value(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_uppercase();
        match normalized.as_str() {
            "INPUT" => Some(Self::Input),
            "OUTPUT" => Some(Self::Output),
            "HEALTH_CHECK" => Some(Self::HealthCheck),
            "HEALTH_CHECK_RESPONSE" => Some(Self::HealthCheckResponse),
            "SHUTDOWN" => Some(Self::Shutdown),
            "SHUTDOWN_ACK" => Some(Self::ShutdownAck),
            "ERROR" => Some(Self::Error),
            "STREAM_CHUNK" => Some(Self::StreamChunk),
            "DONE" => Some(Self::Done),
            _ => None,
        }
    }
}

/// How a spawned child identifies + builds its agent (Java `SpawnAgentKind`).
///
/// Wire values are the snake_case strings (`"class_agent"`, `"team_agent"`),
/// matching Java's `@JsonValue value()`. `RustAgent` is the B1 extension: it
/// is only emitted/consumed on the rust-binary route and is never sent to the
/// java `ChildProcess` (which would reject it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpawnAgentKind {
    #[serde(rename = "class_agent")]
    ClassAgent,
    #[serde(rename = "team_agent")]
    TeamAgent,
    #[serde(rename = "rust_agent")]
    RustAgent,
}

impl SpawnAgentKind {
    /// Lenient parse mirroring Java `SpawnAgentKind.fromValue` (trimmed,
    /// lowercased; matches value or enum name). Returns `None` on unknown.
    pub fn from_value(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "class_agent" | "classagent" => Some(Self::ClassAgent),
            "team_agent" | "teamagent" => Some(Self::TeamAgent),
            "rust_agent" | "rustagent" => Some(Self::RustAgent),
            _ => None,
        }
    }

    pub fn value(&self) -> &'static str {
        match self {
            Self::ClassAgent => "class_agent",
            Self::TeamAgent => "team_agent",
            Self::RustAgent => "rust_agent",
        }
    }
}

/// Wire-protocol message (Java `Message`).
///
/// `type` + `payload` carry the request/response; `message_id` (Java
/// `@JsonProperty("message_id")`, default `UUID.randomUUID()`) ties a
/// `HEALTH_CHECK` to its `HEALTH_CHECK_RESPONSE`; `timestamp` (Java
/// `Instant.now().toString()`) is informational. `payload` is an arbitrary
/// JSON value (a map for `INPUT`/`DONE`, a raw chunk for `STREAM_CHUNK`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    #[serde(rename = "type")]
    pub message_type: MessageType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    #[serde(rename = "message_id", default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

impl Message {
    /// Build a message with a fresh `message_id` + `timestamp` (mirrors Java's
    /// `@Builder.Default` UUID + `Instant.now()`).
    pub fn new(message_type: MessageType, payload: Value) -> Self {
        Self {
            message_type,
            payload: Some(payload),
            timestamp: Some(now_iso()),
            message_id: Some(Uuid::new_v4().to_string()),
        }
    }

    /// Build a message that echoes back a caller-supplied `message_id` (used
    /// for `HEALTH_CHECK_RESPONSE` / `SHUTDOWN_ACK` / `DONE` / `ERROR`, which
    /// carry the originating `INPUT`/`HEALTH_CHECK` id).
    pub fn with_id(message_type: MessageType, payload: Value, message_id: &str) -> Self {
        Self {
            message_type,
            payload: Some(payload),
            timestamp: Some(now_iso()),
            message_id: Some(message_id.to_string()),
        }
    }

    /// Build a message with no payload (mirrors Java `Map.of()` payloads for
    /// `HEALTH_CHECK`/`SHUTDOWN_ACK`).
    pub fn empty(message_type: MessageType, message_id: &str) -> Self {
        Self {
            message_type,
            payload: Some(Value::Object(Map::new())),
            timestamp: Some(now_iso()),
            message_id: Some(message_id.to_string()),
        }
    }

    pub fn message_id(&self) -> &str {
        self.message_id.as_deref().unwrap_or("")
    }
}

/// Best-effort ISO-8601-ish timestamp. Java uses `Instant.now().toString()`
/// (e.g. `"2026-07-26T10:00:00Z"`); without `chrono`, we emit the epoch
/// seconds. The field is informational only - the parent/child never parse it
/// back - so an exact ISO string is not required for protocol correctness.
fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_type_roundtrip() {
        for t in [
            MessageType::Input,
            MessageType::Done,
            MessageType::HealthCheckResponse,
            MessageType::StreamChunk,
        ] {
            let s = serde_json::to_string(&t).unwrap();
            let back: MessageType = serde_json::from_str(&s).unwrap();
            assert_eq!(t, back);
        }
        assert_eq!(serde_json::to_string(&MessageType::Input).unwrap(), "\"INPUT\"");
    }

    #[test]
    fn message_type_from_value_lenient() {
        assert_eq!(MessageType::from_value("INPUT"), Some(MessageType::Input));
        assert_eq!(MessageType::from_value("health_check"), Some(MessageType::HealthCheck));
        assert_eq!(MessageType::from_value("done"), Some(MessageType::Done));
        assert_eq!(MessageType::from_value("nope"), None);
    }

    #[test]
    fn spawn_agent_kind_roundtrip_and_from_value() {
        assert_eq!(
            serde_json::to_string(&SpawnAgentKind::ClassAgent).unwrap(),
            "\"class_agent\""
        );
        assert_eq!(SpawnAgentKind::from_value("CLASS_AGENT"), Some(SpawnAgentKind::ClassAgent));
        assert_eq!(SpawnAgentKind::from_value("rust_agent"), Some(SpawnAgentKind::RustAgent));
        assert_eq!(SpawnAgentKind::from_value("x"), None);
    }

    #[test]
    fn message_serializes_message_id_field() {
        let m = Message::new(MessageType::Input, serde_json::json!({"q": 1}));
        let v: Value = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
        assert_eq!(v["type"], "INPUT");
        assert_eq!(v["payload"]["q"], 1);
        assert!(v["message_id"].is_string());
        assert!(m.message_id().len() > 0);
    }
}
