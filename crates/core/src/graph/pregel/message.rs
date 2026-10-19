//! Pregel messages.
//!
//! Ported from Python `openjiuwen.core.graph.pregel.base` (v0.1.19):
//! `Message` / `TriggerMessage` / `BarrierMessage`.
//!
//! ## Python → Rust mapping
//!
//! Python models the three as a class hierarchy and discriminates them with
//! `isinstance` in the channel layer (`TriggerChannel.accept` accepts only
//! `TriggerMessage`; `BarrierChannel.accept` accepts only `BarrierMessage`).
//! Rust uses one enum with a `kind` tag; `is_trigger` / `is_barrier` replace the
//! `isinstance` checks. Serialization keeps the `kind` field so a persisted
//! `GraphState.pending_buffer` round-trips.
//!
//! `payload` is `Any = None` in Python — carried as `Option<Value>`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A message routed between nodes (Python `Message` hierarchy as an enum).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Message {
    /// Activate a target node next super-step (Python `TriggerMessage`).
    Trigger {
        sender: String,
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payload: Option<Value>,
    },
    /// N→1 fan-in signal carrying the sender identity (Python `BarrierMessage`).
    Barrier {
        sender: String,
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payload: Option<Value>,
    },
}

impl Message {
    /// A trigger message with no payload (the common case).
    pub fn trigger(sender: impl Into<String>, target: impl Into<String>) -> Self {
        Message::Trigger {
            sender: sender.into(),
            target: target.into(),
            payload: None,
        }
    }

    /// A barrier message with no payload.
    pub fn barrier(sender: impl Into<String>, target: impl Into<String>) -> Self {
        Message::Barrier {
            sender: sender.into(),
            target: target.into(),
            payload: None,
        }
    }

    pub fn sender(&self) -> &str {
        match self {
            Message::Trigger { sender, .. } | Message::Barrier { sender, .. } => sender,
        }
    }

    pub fn target(&self) -> &str {
        match self {
            Message::Trigger { target, .. } | Message::Barrier { target, .. } => target,
        }
    }

    pub fn payload(&self) -> Option<&Value> {
        match self {
            Message::Trigger { payload, .. } | Message::Barrier { payload, .. } => payload.as_ref(),
        }
    }

    /// Python `isinstance(msg, TriggerMessage)`.
    pub fn is_trigger(&self) -> bool {
        matches!(self, Message::Trigger { .. })
    }

    /// Python `isinstance(msg, BarrierMessage)`.
    pub fn is_barrier(&self) -> bool {
        matches!(self, Message::Barrier { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn trigger_accessors() {
        let m = Message::trigger("a", "b");
        assert_eq!(m.sender(), "a");
        assert_eq!(m.target(), "b");
        assert_eq!(m.payload(), None);
        assert!(m.is_trigger());
        assert!(!m.is_barrier());
    }

    #[test]
    fn barrier_accessors() {
        let m = Message::barrier("x", "y");
        assert_eq!(m.sender(), "x");
        assert_eq!(m.target(), "y");
        assert!(m.is_barrier());
        assert!(!m.is_trigger());
    }

    #[test]
    fn payload_round_trips() {
        let m = Message::Trigger {
            sender: "a".into(),
            target: "b".into(),
            payload: Some(json!({"k": 1})),
        };
        assert_eq!(m.payload(), Some(&json!({"k": 1})));
    }

    #[test]
    fn serde_tags_kind_and_omits_none_payload() {
        let m = Message::trigger("a", "b");
        let v = serde_json::to_value(&m).expect("serialize");
        assert_eq!(v["kind"], json!("trigger"));
        assert_eq!(v["sender"], json!("a"));
        assert_eq!(v["target"], json!("b"));
        assert!(
            v.get("payload").is_none(),
            "None payload must be skipped: {v}"
        );

        let b = Message::barrier("s", "t");
        let vb = serde_json::to_value(&b).expect("serialize");
        assert_eq!(vb["kind"], json!("barrier"));

        // round-trip
        let back: Message = serde_json::from_value(v).expect("deserialize");
        assert_eq!(back, Message::trigger("a", "b"));
    }
}
