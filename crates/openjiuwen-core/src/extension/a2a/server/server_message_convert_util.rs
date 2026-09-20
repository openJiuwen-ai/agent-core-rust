//! Converts between SDK `Message` and openJiuwen map payloads — mirrors Java
//! `com.openjiuwen.extensions.a2a.server.ServerMessageConvertUtil`.
//!
//! Consolidated from the implementations previously inlined in
//! `openjiuwen_a2a_agent_executor` (message↔wire / message→inputs), `stream_settle`
//! (result→Message) and `stream_mapper` (`isInternalAgentStreamEventText`), so
//! the Java-gold server message conversion has a single rust home.

use a2a::Message;
use serde_json::{json, Map, Value};

use crate::extension::a2a::transformer::from_a2a_message;

/// Wire-shaped map of an inbound A2A [`Message`] (`message_id` / `context_id` /
/// `task_id` / `metadata` / `parts`), used for `[A2A-MSG]` assembled inbound
/// tracing — mirrors Java `ServerMessageConvertUtil.messageToWireMap`.
pub fn message_to_wire_map(message: &Message) -> Option<Map<String, Value>> {
    wire_map_with_fallback(message, None, None)
}

/// Wire-shaped inbound message with executor ids used as fallbacks.
///
/// Java's executor logs the SDK message after the request task/context have
/// been established.  The Rust SDK does not always copy the generated task id
/// back onto that message, so the executor supplies the same ids explicitly
/// for the assembled Media-A2A view.
pub fn message_to_wire_map_with_fallback(
    message: &Message,
    task_id: &str,
    context_id: &str,
) -> Option<Map<String, Value>> {
    wire_map_with_fallback(message, Some(task_id), Some(context_id))
}

/// Convert an inbound [`Message`] to the openjiuwen agent inputs — mirrors Java
/// `ServerMessageConvertUtil.messageToInputs` (`fromA2aMessage(messageToWireMap(message))`).
///
/// Rust extension over Java gold: when the wire message omits `task_id` /
/// `context_id`, the executor's task id / context id are substituted before the
/// `fromA2aMessage` conversion, so the duplex/controller session continuity
/// holds even when the SA did not echo the ids back. Java gold does not do this
/// substitution (its executor reads `message.contextId()` directly); kept here
/// to preserve the rust behavior until the session wiring is revisited.
pub fn message_to_inputs(message: &Message, task_id: &str, context_id: &str) -> Value {
    let wire = match wire_map_with_fallback(message, Some(task_id), Some(context_id)) {
        Some(w) => Value::Object(w),
        None => Value::Object(Map::new()),
    };
    match from_a2a_message(&wire) {
        Ok(inputs) => inputs,
        Err(e) => {
            log::warn!(
                "A2aServerMessageConvertUtil: from_a2a_message failed ({}); falling back to parts text",
                e.message()
            );
            let query = message
                .parts
                .iter()
                .find_map(|p| p.as_text().map(|s| s.to_string()))
                .unwrap_or_default();
            json!({ "query": query })
        }
    }
}

/// First non-blank text among the values — mirrors Java
/// `ServerMessageConvertUtil.firstNonBlankText` (used for `output` /
/// `response` fallbacks when mapping a result map to message parts).
pub fn first_non_blank_text<'a>(values: &[Option<&'a str>]) -> Option<&'a str> {
    values
        .iter()
        .flatten()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
}

/// Java `ServerMessageConvertUtil.isInternalAgentStreamEventText` — an
/// `AgentStreamEvent{...}` debug dump from the java stream bridge that must not
/// surface to SA as user-visible text.
pub fn is_internal_agent_stream_event_text(text: &str) -> bool {
    text.starts_with("AgentStreamEvent{")
}

/// Shared wire-map construction. `task_id` / `context_id` — when present —
/// act as fallbacks for ids the wire message omits (the rust extension kept by
/// [`message_to_inputs`]); pass `None` for the pure wire view.
fn wire_map_with_fallback(
    message: &Message,
    task_id: Option<&str>,
    context_id: Option<&str>,
) -> Option<Map<String, Value>> {
    let mut wire = Map::new();
    wire.insert(
        "role".to_string(),
        Value::String(match message.role {
            a2a::Role::User => "ROLE_USER",
            a2a::Role::Agent => "ROLE_AGENT",
            a2a::Role::Unspecified => "ROLE_UNSPECIFIED",
        }
        .to_string()),
    );
    if !message.message_id.is_empty() {
        wire.insert(
            "message_id".to_string(),
            Value::String(message.message_id.clone()),
        );
    }
    let cid = message
        .context_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(context_id);
    if let Some(cid) = cid.filter(|s| !s.is_empty()) {
        wire.insert("context_id".to_string(), Value::String(cid.to_string()));
    }
    let tid = message
        .task_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(task_id);
    if let Some(tid) = tid.filter(|s| !s.is_empty()) {
        wire.insert("task_id".to_string(), Value::String(tid.to_string()));
    }
    if let Some(meta) = message.metadata.as_ref() {
        let meta_obj: Map<String, Value> =
            meta.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        wire.insert("metadata".to_string(), Value::Object(meta_obj));
    }
    let parts: Vec<Value> = message
        .parts
        .iter()
        .filter_map(|p| p.as_text().map(|t| json!({ "text": t })))
        .collect();
    if !parts.is_empty() {
        wire.insert("parts".to_string(), Value::Array(parts));
    }
    if wire.is_empty() {
        None
    } else {
        Some(wire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn text_message(text: &str) -> Message {
        let mut m = Message::new(
            a2a::Role::User,
            vec![a2a::Part::text(text.to_string())],
        );
        m.message_id = "msg-1".to_string();
        m
    }

    #[test]
    fn message_to_wire_map_includes_fields() {
        let mut m = text_message("hi");
        m.context_id = Some("ctx-1".to_string());
        m.task_id = Some("task-1".to_string());
        let mut meta = HashMap::new();
        meta.insert("deviceId".to_string(), json!("dev-1"));
        m.metadata = Some(meta);
        let wire = message_to_wire_map(&m).expect("wire");
        assert_eq!(wire.get("message_id"), Some(&json!("msg-1")));
        assert_eq!(wire.get("role"), Some(&json!("ROLE_USER")));
        assert_eq!(wire.get("context_id"), Some(&json!("ctx-1")));
        assert_eq!(wire.get("task_id"), Some(&json!("task-1")));
        assert_eq!(wire.get("metadata"), Some(&json!({"deviceId": "dev-1"})));
        assert_eq!(wire.get("parts"), Some(&json!([{"text": "hi"}])));
    }

    #[test]
    fn message_to_inputs_passes_ids_through() {
        let mut m = text_message("导航去陆家嘴");
        m.context_id = Some("ctx-9".to_string());
        let inputs = message_to_inputs(&m, "task-fallback", "ctx-fallback");
        assert_eq!(inputs.get("query").and_then(|v| v.as_str()), Some("导航去陆家嘴"));
        assert_eq!(
            inputs.get("conversation_id").and_then(|v| v.as_str()),
            Some("ctx-9")
        );
    }

    #[test]
    fn message_to_inputs_falls_back_to_ctx_ids() {
        // SA omitted context/task → executor ids substitute (rust extension).
        let m = text_message("hi");
        let inputs = message_to_inputs(&m, "task-fallback", "ctx-fallback");
        assert_eq!(
            inputs.get("conversation_id").and_then(|v| v.as_str()),
            Some("ctx-fallback")
        );
        assert_eq!(
            inputs.get("sessionId").and_then(|v| v.as_str()),
            Some("ctx-fallback")
        );
        assert_eq!(
            inputs.get("task_id").and_then(|v| v.as_str()),
            Some("task-fallback")
        );
    }

    #[test]
    fn message_to_wire_map_falls_back_to_executor_ids() {
        let m = text_message("hi");
        let wire = message_to_wire_map_with_fallback(&m, "task-fallback", "ctx-fallback")
            .expect("wire");
        assert_eq!(wire.get("task_id"), Some(&json!("task-fallback")));
        assert_eq!(wire.get("context_id"), Some(&json!("ctx-fallback")));
    }

    #[test]
    fn first_non_blank_text_skips_blanks() {
        assert_eq!(first_non_blank_text(&[Some("  "), None, Some("x")]), Some("x"));
        assert_eq!(first_non_blank_text(&[None, Some("")]), None);
        assert_eq!(first_non_blank_text(&[]), None);
    }

    #[test]
    fn internal_agent_stream_event_detected() {
        assert!(is_internal_agent_stream_event_text("AgentStreamEvent{...}"));
        assert!(!is_internal_agent_stream_event_text("normal text"));
        assert!(!is_internal_agent_stream_event_text(""));
    }
}
