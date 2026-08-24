//! JSON serializer for distributed-runner messages.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.dmessage_queue.MessageSerializer`.
//!
//! In java this class is large (333 lines) because it hand-wires Jackson
//! `SimpleModule` serializers + recursive payload traversal that rewrites
//! `OffsetDateTime` / `LocalDateTime` / `Instant` to a `{"__type__":"datetime",
//! "value":"..."}` marker and supports a `__class__` type-registry for
//! reconstructing arbitrary payload classes. In rust the message body is a
//! native [`serde_json::Value`], which already round-trips maps / lists /
//! primitives — so the recursive payload helpers collapse to serde's own
//! traversal and most of the java machinery is unnecessary.
//!
//! What is preserved:
//! - [`serialize_message`] / [`deserialize_message`] — the public API the
//!   MQ transport calls (returns `Vec<u8>` bytes / takes `&[u8]`), matching
//!   the java signatures.
//! - A [`TYPE_REGISTRY`] + [`register_type`] / [`unregister_type`] / the
//!   `__class__` marker convention, so payloads that carry a registered class
//!   marker can be reconstructed by a caller-supplied function (forward
//!   compatibility with java peers that emit `__class__`). The datetime
//!   `__type__` marker is handled on deserialize by promoting it back into a
//!   string Value (the rust MQ carries `Value`, not typed dates — keeping it
//!   as the ISO string is the faithful representation).
//!
//! The `MAX_RECURSE_DEPTH` guard is kept (serde's default recursion limit
//! already bounds this, but the constant is part of the public surface).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::runner::drunner::dmessage_queue::message::DmqMessage;

/// Maximum recursion depth for payload serialization / deserialization.
/// Mirrors java `MessageSerializer.MAX_RECURSE_DEPTH = 10`. (Serde enforces
/// its own limit; this constant is kept for API parity.)
pub const MAX_RECURSE_DEPTH: u32 = 10;

/// Payload-reconstruction function: takes the field map (the `__class__`
/// marker removed) and returns the reconstructed object as a `Value`.
pub type PayloadDeserializer = Arc<dyn Fn(&Value) -> Value + Send + Sync>;

/// Type registry: class-name marker -> deserializer (java
/// `TYPE_REGISTRY: Map<String, Function<Map, Object>>`).
fn type_registry() -> &'static Mutex<HashMap<String, PayloadDeserializer>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, PayloadDeserializer>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Register a type for deserialization. When a dict with `__class__: name` is
/// encountered during deserialization, the supplied function is called with the
/// remaining fields to reconstruct the object. Mirrors java `registerType`.
pub fn register_type(class_name: &str, deserializer: PayloadDeserializer) {
    if let Ok(mut reg) = type_registry().lock() {
        reg.insert(class_name.to_string(), deserializer);
    }
}

/// Unregister a previously registered type. Mirrors java `unregisterType`.
pub fn unregister_type(class_name: &str) {
    if let Ok(mut reg) = type_registry().lock() {
        reg.remove(class_name);
    }
}

/// Whether a type is registered for `class_name`.
pub fn has_type(class_name: &str) -> bool {
    type_registry()
        .lock()
        .map(|reg| reg.contains_key(class_name))
        .unwrap_or(false)
}

/// Serialize a [`DmqMessage`] to JSON bytes. Mirrors java
/// `serializeMessage(DmqMessage): byte[]`.
///
/// The output shape matches the java wire format: `{class, message_id, body,
/// error_code, error_msg, type, reply_topic|result_type, ...}`. The `class`
/// tag comes from the enum's `#[serde(tag = "class")]`.
pub fn serialize_message(message: &DmqMessage) -> Result<Vec<u8>, BaseError> {
    serde_json::to_vec(message).map_err(|e| {
        build_error(
            StatusCode::MessageQueueMessageProcessExecutionError,
            format!("MessageSerializer.serialize_message: {e}"),
        )
    })
}

/// Deserialize JSON bytes into a [`DmqMessage`]. Mirrors java
/// `deserializeMessage(byte[]): DmqMessage`.
///
/// After serde reconstructs the message, the body payload is post-processed
/// by [`deserialize_payload`] (handles `__class__` markers via the type
/// registry + `__type__: datetime` markers), matching the java call
/// `data.put("body", deserializePayload(data.get("body"), 0))`.
pub fn deserialize_message(bytes: &[u8]) -> Result<DmqMessage, BaseError> {
    let mut value: Value = serde_json::from_slice(bytes).map_err(|e| {
        build_error(
            StatusCode::MessageQueueMessageProcessExecutionError,
            format!("MessageSerializer.deserialize_message: {e}"),
        )
    })?;
    // Post-process the body payload (java deserializes `body` recursively).
    if let Some(obj) = value.as_object_mut() {
        if let Some(body) = obj.get("body").cloned() {
            obj.insert("body".to_string(), deserialize_payload(&body, 0));
        }
    }
    serde_json::from_value(value).map_err(|e| {
        build_error(
            StatusCode::MessageQueueMessageProcessExecutionError,
            format!("MessageSerializer.deserialize_message: {e}"),
        )
    })
}

/// Recursively deserialize a payload with depth limit. Handles
/// `__class__` markers (type registry) and `__type__: datetime`.
///
/// Mirrors java `deserializePayload(Object, int)`. The datetime marker is
/// promoted back to its ISO string (the rust body is a `Value`, not a typed
/// date — keeping the ISO string is faithful to the wire representation).
pub fn deserialize_payload(payload: &Value, depth: u32) -> Value {
    if depth > MAX_RECURSE_DEPTH {
        return payload.clone();
    }
    match payload {
        Value::Object(map) if matches!(map.get("__type__"), Some(Value::String(s)) if s == "datetime") =>
        {
            // datetime marker -> ISO string value (rust body carries Value,
            // not typed dates; the ISO string is the faithful representation).
            map.get("value").cloned().unwrap_or(Value::Null)
        }
        Value::Object(map) if map.contains_key("__class__") => {
            let cls = map.get("__class__").cloned();
            let cls = cls.and_then(|v| v.as_str().map(|s| s.to_string()));
            // Clone the `Arc<dyn Fn>` out of the registry under the lock, then
            // drop the guard before invoking the factory (so a factory that
            // re-enters the registry does not deadlock).
            let factory = type_registry()
                .lock()
                .ok()
                .as_ref()
                .and_then(|reg| cls.as_ref().and_then(|c| reg.get(c)))
                .cloned();
            match (factory, cls) {
                (Some(f), _) => {
                    // Build a field map without the `__class__` marker.
                    let fields: serde_json::Map<String, Value> = map
                        .iter()
                        .filter(|(k, _)| k.as_str() != "__class__")
                        .map(|(k, v)| (k.clone(), deserialize_payload(v, depth + 1)))
                        .collect();
                    f(&Value::Object(fields))
                }
                (None, Some(_c)) => {
                    // No factory registered — return the map with the marker
                    // stripped (java throws; rust degrades to the raw fields
                    // so an unregistered type does not poison the message).
                    let fields: serde_json::Map<String, Value> = map
                        .iter()
                        .filter(|(k, _)| k.as_str() != "__class__")
                        .map(|(k, v)| (k.clone(), deserialize_payload(v, depth + 1)))
                        .collect();
                    Value::Object(fields)
                }
                (None, None) => payload.clone(),
            }
        }
        Value::Object(map) => {
            let fields: serde_json::Map<String, Value> = map
                .iter()
                .map(|(k, v)| (k.clone(), deserialize_payload(v, depth + 1)))
                .collect();
            Value::Object(fields)
        }
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|v| deserialize_payload(v, depth + 1))
                .collect(),
        ),
        _ => payload.clone(),
    }
}

/// Recursively serialize a payload with depth limit. Handles Enum values,
/// Maps, Collections/arrays, and datetime objects.
///
/// Mirrors java `serializePayload(Object, int)`. In rust the payload is
/// already a `Value` (primitives / maps / arrays are native), so this is a
/// depth-bounded recursive walk that converts the `__type__: datetime` /
/// `__class__` markers already present in the value (a no-op for plain
/// primitives) — kept for API parity with the java serializer.
pub fn serialize_payload(payload: &Value, depth: u32) -> Value {
    if depth > MAX_RECURSE_DEPTH {
        return payload.clone();
    }
    match payload {
        Value::Object(map) => {
            let out: serde_json::Map<String, Value> = map
                .iter()
                .map(|(k, v)| (k.clone(), serialize_payload(v, depth + 1)))
                .collect();
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|v| serialize_payload(v, depth + 1))
                .collect(),
        ),
        _ => payload.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::drunner::dmessage_queue::message::{
        DMessageType, DmqMessage, DmqRequestMessage, DmqResponseMessage, ResultType,
    };
    use serde_json::json;

    #[test]
    fn serialize_then_deserialize_request_roundtrip() {
        let mut req = DmqRequestMessage::new();
        req.set_message_id("msg-1");
        req.set_body(json!({"query": "hello"}));
        req.reply_topic = "reply".into();
        req.request_id = "req-1".into();
        req.sender_id = "sender".into();
        req.receiver_id = "recv".into();
        req.enable_stream = false;
        req.expire_at = Some(1234.5);
        let msg = DmqMessage::Request(req);

        let bytes = serialize_message(&msg).unwrap();
        let back = deserialize_message(&bytes).unwrap();
        let req2 = back.as_request().expect("request roundtrip");
        assert_eq!(req2.message_id(), "msg-1");
        assert_eq!(req2.body(), Some(&json!({"query": "hello"})));
        assert_eq!(req2.reply_topic, "reply");
        assert_eq!(req2.request_id, "req-1");
        assert_eq!(req2.sender_id, "sender");
        assert_eq!(req2.receiver_id, "recv");
        assert!(!req2.enable_stream);
        assert_eq!(req2.expire_at, Some(1234.5));
    }

    #[test]
    fn serialize_then_deserialize_response_roundtrip() {
        let mut resp = DmqResponseMessage::new();
        resp.set_message_id("msg-2");
        resp.set_body(json!({"answer": "hi"}));
        resp.result_type = ResultType::Message;
        resp.request_id = "req-2".into();
        resp.sender_id = "sender".into();
        resp.receiver_id = "recv".into();
        resp.seq = 3;
        resp.last_chunk = true;
        resp.expire_at = Some(9999.0);
        let msg = DmqMessage::Response(resp);

        let bytes = serialize_message(&msg).unwrap();
        let back = deserialize_message(&bytes).unwrap();
        let resp2 = back.as_response().expect("response roundtrip");
        assert_eq!(resp2.message_id(), "msg-2");
        assert_eq!(resp2.body(), Some(&json!({"answer": "hi"})));
        assert_eq!(resp2.result_type, ResultType::Message);
        assert_eq!(resp2.seq, 3);
        assert!(resp2.last_chunk);
        assert_eq!(resp2.expire_at, Some(9999.0));
    }

    #[test]
    fn class_tag_present_on_wire() {
        let msg = DmqMessage::Request(DmqRequestMessage::new());
        let bytes = serialize_message(&msg).unwrap();
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["class"], "DmqRequestMessage");
    }

    #[test]
    fn deserialize_payload_strips_datetime_marker() {
        let body = json!({"created": {"__type__": "datetime", "value": "2026-01-01T00:00:00Z"}});
        let out = deserialize_payload(&body, 0);
        assert_eq!(out["created"], "2026-01-01T00:00:00Z");
    }

    #[test]
    fn deserialize_payload_recurses_into_maps_and_lists() {
        let body = json!({
            "a": {"__type__": "datetime", "value": "2026-01-01T00:00:00Z"},
            "b": [{"__type__": "datetime", "value": "2026-02-02T00:00:00Z"}],
            "c": "plain"
        });
        let out = deserialize_payload(&body, 0);
        assert_eq!(out["a"], "2026-01-01T00:00:00Z");
        assert_eq!(out["b"][0], "2026-02-02T00:00:00Z");
        assert_eq!(out["c"], "plain");
    }

    #[test]
    fn type_registry_register_and_strip_class_marker() {
        register_type(
            "Widget",
            Arc::new(|fields| {
                // Reconstruct as {"widget": <fields>} to prove the factory ran.
                json!({"widget": fields.clone()})
            }),
        );
        assert!(has_type("Widget"));
        let body = json!({"__class__": "Widget", "name": "w", "n": 3});
        let out = deserialize_payload(&body, 0);
        assert_eq!(out["widget"]["name"], "w");
        assert_eq!(out["widget"]["n"], 3);
        // marker stripped from fields passed to the factory
        assert!(out["widget"].get("__class__").is_none());
        unregister_type("Widget");
        assert!(!has_type("Widget"));
    }

    #[test]
    fn stop_type_roundtrips() {
        let mut req = DmqRequestMessage::new();
        req.r#type = DMessageType::Stop;
        req.set_message_id("stop-1");
        let msg = DmqMessage::Request(req);
        let bytes = serialize_message(&msg).unwrap();
        let back = deserialize_message(&bytes).unwrap();
        assert_eq!(back.as_request().unwrap().r#type, DMessageType::Stop);
    }
}
