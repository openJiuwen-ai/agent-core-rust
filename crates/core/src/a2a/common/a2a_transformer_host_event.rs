//! Wire A2A event → host-shaped tool-column event.
//!
//! The SA tool column (`remote_a2a_stream_bridge`) consumes host-shaped
//! events with `metadata.display_style` (status / result) and `output` /
//! `response` text. This module converts raw wire events (artifact_update /
//! status_update / task / message shapes) into that shape on the rust side —
//! the rust client path no longer needs the JVM `A2ATransformer` round-trip.
//!
//! Format contract: [`remote_a2a_stream_bridge::forward_host_event`] is the
//! only consumer; `should_forward_to_tool_column` filters on
//! `metadata.display_style`, `extract_artifact_text` reads `output` /
//! `response` / `artifacts`.

use serde_json::{json, Map, Value};

/// Convert a raw wire event into a host-shaped tool-column event.
/// Returns `None` when the wire shape is unrecognized or carries no text.
pub fn to_host_event(wire: &Value) -> Option<Value> {
    let obj = wire.as_object()?;
    // artifact_update: { artifact_update: { task_id, artifact: {...}, metadata } }
    if let Some(update) = obj.get("artifact_update").and_then(|v| v.as_object()) {
        let text = artifact_text(update.get("artifact"))?;
        let mut metadata = update
            .get("metadata")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        let mut meta = Map::new();
        if let Some(style) = metadata.remove("display_style") {
            meta.insert("display_style".to_string(), style);
        }
        if let Some(name) = metadata.remove("tool_name") {
            meta.insert("tool_name".to_string(), name);
        }
        return Some(json!({ "output": text, "metadata": Value::Object(meta) }));
    }
    // status_update: { status_update: { status: { message: {...} }, task_id, context_id } }
    if let Some(update) = obj.get("status_update").and_then(|v| v.as_object()) {
        let text = status_message_text(update.get("status"))?;
        return Some(json!({ "output": text, "metadata": Value::Object(Map::new()) }));
    }
    // task: { task: { id, status, artifacts, metadata } }
    if let Some(task) = obj.get("task").and_then(|v| v.as_object()) {
        return task_text(task);
    }
    // Flat task/message shapes: { artifacts, status, parts, task_id }
    if obj.contains_key("artifacts") || obj.contains_key("status") {
        return task_text(obj);
    }
    if obj.contains_key("parts") || obj.contains_key("task_id") {
        let text = parts_text(obj.get("parts"))?;
        return Some(json!({ "output": text, "metadata": Value::Object(Map::new()) }));
    }
    None
}

/// Text from an artifact (parts → text).
fn artifact_text(artifact: Option<&Value>) -> Option<String> {
    let artifact = artifact?.as_object()?;
    let parts = artifact.get("parts")?;
    parts_text(Some(parts))
}

/// Text from a status message: status.message.parts → text.
fn status_message_text(status: Option<&Value>) -> Option<String> {
    let status = status?.as_object()?;
    let message = status.get("message")?.as_object()?;
    parts_text(message.get("parts"))
}

/// Flat task shape → tool-column event with display_style from metadata.
fn task_text(task: &Map<String, Value>) -> Option<Value> {
    let text = if let Some(artifacts) = task.get("artifacts").and_then(|v| v.as_array()) {
        let mut joined = String::new();
        for artifact in artifacts {
            if let Some(t) = artifact_text(Some(artifact)) {
                if !joined.is_empty() {
                    joined.push('\n');
                }
                joined.push_str(&t);
            }
        }
        if joined.is_empty() {
            None
        } else {
            Some(joined)
        }
    } else {
        status_message_text(task.get("status"))
    }?;
    let mut meta = Map::new();
    if let Some(md) = task.get("metadata").and_then(|v| v.as_object()) {
        if let Some(style) = md.get("display_style") {
            meta.insert("display_style".to_string(), style.clone());
        }
    }
    Some(json!({ "output": text, "metadata": Value::Object(meta) }))
}

/// Extract plain text from an A2A `parts` array (text / file-uri parts).
fn parts_text(parts: Option<&Value>) -> Option<String> {
    let parts = parts?.as_array()?;
    let mut text = String::new();
    for part in parts {
        if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(t);
        }
    }
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn artifact_update_with_text() {
        let wire = json!({
            "artifact_update": {
                "task_id": "t-1",
                "artifact": { "artifact_id": "msg", "parts": [{"text": "正在导航到陆家嘴"}] },
                "metadata": { "display_style": "status" }
            }
        });
        let host = to_host_event(&wire).unwrap();
        assert_eq!(host["output"], "正在导航到陆家嘴");
        assert_eq!(host["metadata"]["display_style"], "status");
    }

    #[test]
    fn status_update_message_text() {
        let wire = json!({
            "status_update": {
                "task_id": "t-1",
                "status": { "state": "working", "message": { "parts": [{"text": "帮你搜索陆家嘴"}] } }
            }
        });
        let host = to_host_event(&wire).unwrap();
        assert_eq!(host["output"], "帮你搜索陆家嘴");
    }

    #[test]
    fn task_with_artifacts_joins_text() {
        let wire = json!({
            "task": {
                "id": "t-1",
                "status": { "state": "completed" },
                "artifacts": [
                    { "artifact_id": "a1", "parts": [{"text": "第一行"}] },
                    { "artifact_id": "a2", "parts": [{"text": "第二行"}] }
                ]
            }
        });
        let host = to_host_event(&wire).unwrap();
        assert_eq!(host["output"], "第一行\n第二行");
    }

    #[test]
    fn flat_message_shape() {
        let wire = json!({ "task_id": "t-1", "parts": [{"text": "结果文本"}] });
        let host = to_host_event(&wire).unwrap();
        assert_eq!(host["output"], "结果文本");
    }

    #[test]
    fn unrecognized_returns_none() {
        assert!(to_host_event(&json!({"other": 1})).is_none());
        assert!(to_host_event(&json!({"artifact_update": {"task_id": "t"}})).is_none());
    }
}
