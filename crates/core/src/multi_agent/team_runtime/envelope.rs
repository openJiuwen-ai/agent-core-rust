//! Message envelope - the lightweight container routed between team agents.
//!
//! Mirrors Python `openjiuwen.core.multi_agent.team_runtime.envelope`
//! (`MessageEnvelope`, a `frozen=True` dataclass).
//!
//! Two divergences are deliberate and worth naming up front (方案 §5.2):
//!
//! - **Payload domain.** Python's `message: Any` accepts any object; Rust's is
//!   [`Value`], because that is what the queue actually carries. Python shoves
//!   the *object* into `QueueMessage.payload`, Rust has to serialize - see
//!   below.
//! - **`frozen=True`.** Python raises on attribute assignment at runtime; the
//!   Rust counterpart is compile-time (no `mut` binding), which no runtime test
//!   can express. Fields stay public so producers build envelopes with struct
//!   literals / the `with_*` chainers; immutability is a construction
//!   convention, not a language guarantee.
//!
//! Serialization is required even though Python never serializes the envelope:
//! Rust's queue payload is a `serde_json::Value`
//! (`common/message_queue/message.rs`), so the bus round-trips envelopes through
//! `serde_json::to_value` / `from_value`. Absent optional keys deserialize to
//! `None` and are omitted again on the way out, so a minimal envelope stays
//! minimal on the wire.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Message envelope for routing between agents (Python `MessageEnvelope`).
///
/// Which of the two routing modes applies is derived, not stored: Python's
/// [`is_p2p`](Self::is_p2p) / [`is_pubsub`](Self::is_pubsub) read the optional
/// addressing fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MessageEnvelope {
    /// Unique message identifier (Python `message_id`).
    pub message_id: String,
    /// The message payload (Python `message: Any`).
    pub message: Value,
    /// Sender agent id (Python `sender`), absent for system-generated messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender: Option<String>,
    /// Recipient agent id (Python `recipient`); set means P2P.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipient: Option<String>,
    /// Topic id (Python `topic_id`); set means Pub-Sub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_id: Option<String>,
    /// Owning session id (Python `session_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Extra metadata (Python `metadata`; `default_factory=dict`, so an absent
    /// key on the wire means an empty map rather than an error).
    #[serde(default)]
    pub metadata: HashMap<String, Value>,
}

impl MessageEnvelope {
    /// The two fields Python requires; everything else keeps its dataclass
    /// default (all `None`, empty metadata).
    pub fn new(message_id: &str, message: Value) -> Self {
        Self {
            message_id: message_id.to_string(),
            message,
            sender: None,
            recipient: None,
            topic_id: None,
            session_id: None,
            metadata: HashMap::new(),
        }
    }

    /// Set the sender agent id.
    pub fn with_sender(mut self, sender: &str) -> Self {
        self.sender = Some(sender.to_string());
        self
    }

    /// Set the recipient - turns the envelope into a P2P message.
    pub fn with_recipient(mut self, recipient: &str) -> Self {
        self.recipient = Some(recipient.to_string());
        self
    }

    /// Set the topic id - turns the envelope into a Pub-Sub message.
    pub fn with_topic_id(mut self, topic_id: &str) -> Self {
        self.topic_id = Some(topic_id.to_string());
        self
    }

    /// Set the owning session id.
    pub fn with_session_id(mut self, session_id: &str) -> Self {
        self.session_id = Some(session_id.to_string());
        self
    }

    /// Replace the metadata map.
    pub fn with_metadata(mut self, metadata: HashMap<String, Value>) -> Self {
        self.metadata = metadata;
        self
    }

    /// Python `is_p2p`: true when a recipient is specified.
    pub fn is_p2p(&self) -> bool {
        self.recipient.is_some()
    }

    /// Python `is_pubsub`: true when a topic is specified.
    pub fn is_pubsub(&self) -> bool {
        self.topic_id.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Python `test_create_p2p_envelope`.
    #[test]
    fn create_p2p_envelope() {
        let envelope = MessageEnvelope::new("msg-001", json!("hello"))
            .with_sender("agent_a")
            .with_recipient("agent_b");
        assert_eq!(envelope.message_id, "msg-001");
        assert_eq!(envelope.message, json!("hello"));
        assert_eq!(envelope.sender.as_deref(), Some("agent_a"));
        assert_eq!(envelope.recipient.as_deref(), Some("agent_b"));
        assert!(envelope.topic_id.is_none());
        assert!(envelope.session_id.is_none());
        assert!(envelope.metadata.is_empty());
    }

    /// Python `test_create_pubsub_envelope`.
    #[test]
    fn create_pubsub_envelope() {
        let envelope = MessageEnvelope::new("msg-002", json!({"event": "done"}))
            .with_sender("agent_a")
            .with_topic_id("code_events");
        assert_eq!(envelope.topic_id.as_deref(), Some("code_events"));
        assert!(envelope.recipient.is_none());
    }

    /// Python `test_is_p2p_true_when_recipient_set`.
    #[test]
    fn is_p2p_true_when_recipient_set() {
        let envelope = MessageEnvelope::new("x", json!("payload")).with_recipient("agent_b");
        assert!(envelope.is_p2p());
        assert!(!envelope.is_pubsub());
    }

    /// Python `test_is_pubsub_true_when_topic_set`.
    #[test]
    fn is_pubsub_true_when_topic_set() {
        let envelope = MessageEnvelope::new("y", json!("payload")).with_topic_id("events");
        assert!(envelope.is_pubsub());
        assert!(!envelope.is_p2p());
    }

    /// Python `test_both_flags_can_be_false`.
    #[test]
    fn both_flags_can_be_false() {
        let envelope = MessageEnvelope::new("z", json!("payload"));
        assert!(!envelope.is_p2p());
        assert!(!envelope.is_pubsub());
    }

    /// Python `test_metadata_default_is_empty_dict`: two instances never share
    /// one map - mutating either leaves the other untouched.
    #[test]
    fn metadata_default_is_empty_and_per_instance() {
        let mut envelope = MessageEnvelope::new("id", json!("data"));
        let envelope2 = MessageEnvelope::new("id2", json!("data2"));
        assert!(envelope.metadata.is_empty());
        assert!(envelope2.metadata.is_empty());

        envelope
            .metadata
            .insert("only-here".to_string(), json!(true));
        assert_eq!(envelope.metadata.len(), 1);
        assert!(envelope2.metadata.is_empty());
    }

    /// Python `test_repr_contains_key_fields` (Rust side: `Debug`).
    #[test]
    fn debug_repr_contains_key_fields() {
        let envelope = MessageEnvelope::new("repr-test", json!("payload"))
            .with_sender("alice")
            .with_recipient("bob");
        let r = format!("{envelope:?}");
        assert!(r.contains("repr-test"), "{r}");
        assert!(r.contains("alice"), "{r}");
        assert!(r.contains("bob"), "{r}");
    }

    /// Python `test_session_id_stored`.
    #[test]
    fn session_id_stored() {
        let envelope = MessageEnvelope::new("s1", json!("data")).with_session_id("session-xyz");
        assert_eq!(envelope.session_id.as_deref(), Some("session-xyz"));
    }

    /// Python `test_message_can_be_any_type`, narrowed to the JSON domain: the
    /// Python case also feeds an arbitrary `object()`, which has no
    /// `serde_json::Value` counterpart (方案 §5.2).
    #[test]
    fn message_accepts_the_json_domain() {
        for payload in [json!(42), json!([1, 2]), json!({"a": 1}), Value::Null] {
            let envelope = MessageEnvelope::new("id", payload.clone());
            assert_eq!(envelope.message, payload);
        }
    }

    /// Python `test_metadata_custom`.
    #[test]
    fn metadata_custom_is_preserved() {
        let mut meta = HashMap::new();
        meta.insert("priority".to_string(), json!("high"));
        meta.insert("retry".to_string(), json!(3));
        let envelope = MessageEnvelope::new("m1", json!("x")).with_metadata(meta.clone());
        assert_eq!(envelope.metadata, meta);
    }

    /// Rust-only (方案 §5.2): the queue carries the envelope as a `Value`, so
    /// the full shape must survive `to_value` -> `from_value` unchanged.
    #[test]
    fn envelope_round_trips_through_the_wire_format() {
        let mut meta = HashMap::new();
        meta.insert("trace".to_string(), json!("abc"));
        let envelope = MessageEnvelope::new("msg-rt", json!({"k": [1, 2]}))
            .with_sender("a")
            .with_topic_id("topic.x")
            .with_session_id("s-1")
            .with_metadata(meta);

        let wire = serde_json::to_value(&envelope).unwrap();
        assert_eq!(wire["message_id"], "msg-rt");
        assert_eq!(wire["metadata"]["trace"], "abc");
        let back: MessageEnvelope = serde_json::from_value(wire).unwrap();
        assert_eq!(back, envelope);
    }

    /// Rust-only: a minimal envelope stays minimal on the wire (absent
    /// optionals are skipped, and default back to `None` on the way in).
    #[test]
    fn absent_optional_keys_omit_and_default_to_none() {
        let envelope = MessageEnvelope::new("msg-min", json!("hi"));
        let wire = serde_json::to_value(&envelope).unwrap();
        assert_eq!(
            wire,
            json!({"message_id": "msg-min", "message": "hi", "metadata": {}})
        );

        let back: MessageEnvelope = serde_json::from_value(json!({
            "message_id": "msg-min",
            "message": "hi"
        }))
        .unwrap();
        assert_eq!(back, envelope);
        assert!(back.sender.is_none());
        assert!(back.session_id.is_none());
    }
}
