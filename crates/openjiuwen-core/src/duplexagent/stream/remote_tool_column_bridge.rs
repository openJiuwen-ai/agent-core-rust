//! Cross-thread bridge so A2A streaming frames can reach the SA tool column
//! while the remote invoke runs on a nested `block_on` / Java callback path
//! where the React `task_local` emitter is not visible.
//!
//! Bind from the React tool-invoke site (same OS thread that later re-enters
//! via JNI). Forward from the A2A client poll loop.

use std::cell::RefCell;
use std::sync::Arc;

use serde_json::Value;

use crate::duplexagent::base::remote_tool_stream_tracker::RemoteToolStreamTracker;
use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter;

thread_local! {
    static BRIDGE_EMITTER: RefCell<Option<Arc<AgentStreamEventEmitter>>> = const { RefCell::new(None) };
    static BRIDGE_TOOL_CALL_ID: RefCell<String> = const { RefCell::new(String::new()) };
    static BRIDGE_TOOL_NAME: RefCell<String> = const { RefCell::new(String::new()) };
    static BRIDGE_TRACKER: RefCell<RemoteToolStreamTracker> = RefCell::new(RemoteToolStreamTracker::new());
}

/// Bind the current tool call + emitter for A2A frame forwarding on this OS thread.
pub fn bind(
    emitter: Option<Arc<AgentStreamEventEmitter>>,
    tool_call_id: &str,
    tool_name: &str,
) {
    BRIDGE_EMITTER.with(|c| *c.borrow_mut() = emitter);
    BRIDGE_TOOL_CALL_ID.with(|c| *c.borrow_mut() = tool_call_id.to_string());
    BRIDGE_TOOL_NAME.with(|c| *c.borrow_mut() = tool_name.to_string());
    BRIDGE_TRACKER.with(|c| *c.borrow_mut() = RemoteToolStreamTracker::new());
}

/// Clear bridge state (always call in a `finally` / RAII drop).
pub fn clear() {
    BRIDGE_EMITTER.with(|c| *c.borrow_mut() = None);
    BRIDGE_TOOL_CALL_ID.with(|c| c.borrow_mut().clear());
    BRIDGE_TOOL_NAME.with(|c| c.borrow_mut().clear());
    BRIDGE_TRACKER.with(|c| *c.borrow_mut() = RemoteToolStreamTracker::new());
}

/// Whether an emitter is currently bound on this thread.
pub fn has_emitter() -> bool {
    BRIDGE_EMITTER.with(|c| c.borrow().is_some())
}

/// Forward one host-shaped A2A event (`A2ATransformer.fromA2aResponse` map) into
/// the tool column as `tool_result_text_delta`.
/// (Former Java `RemoteA2aStreamBridge.forward`; Java bridge deleted.)
pub fn forward_host_event(event: &Value, fallback_tool_name: &str) {
    let emitter = match BRIDGE_EMITTER.with(|c| c.borrow().clone()) {
        Some(e) => e,
        None => return,
    };
    if !should_forward_to_tool_column(event) {
        return;
    }
    let text = match extract_artifact_text(event) {
        Some(t) if !t.trim().is_empty() => t,
        _ => return,
    };
    let tool_call_id = BRIDGE_TOOL_CALL_ID.with(|c| c.borrow().clone());
    let mut tool_name = BRIDGE_TOOL_NAME.with(|c| c.borrow().clone());
    if tool_name.trim().is_empty() {
        tool_name = fallback_tool_name.to_string();
    }
    if tool_name.trim().is_empty() {
        return;
    }
    let delta = BRIDGE_TRACKER.with(|c| {
        c.borrow_mut()
            .to_incremental_delta(&tool_call_id, &text)
    });
    if delta.trim().is_empty() {
        return;
    }
    let display_style = resolve_display_style(event);
    emitter.tool_result_text_delta(
        &tool_call_id,
        &tool_name,
        &delta,
        display_style.as_deref(),
        None,
    );
}

/// After streaming ends, emit any final `output`/`response` not already pushed.
/// (Former Java `RemoteA2aStreamBridge.flushFinalOutput`; Java bridge deleted.)
pub fn flush_final_output(result: &Value, fallback_tool_name: &str) {
    let mut event = serde_json::Map::new();
    if let Some(output) = result.get("output") {
        event.insert("output".to_string(), output.clone());
    } else if let Some(response) = result.get("response") {
        event.insert("output".to_string(), response.clone());
    } else {
        return;
    }
    event.insert(
        "metadata".to_string(),
        serde_json::json!({"display_style": "result"}),
    );
    forward_host_event(&Value::Object(event), fallback_tool_name);
}

fn should_forward_to_tool_column(event: &Value) -> bool {
    let metadata = collect_metadata(event);
    let result_type = metadata
        .get("result_type")
        .cloned()
        .or_else(|| event.get("result_type").and_then(|v| v.as_str()).map(|s| s.to_string()));
    let Some(result_type) = result_type.filter(|s| !s.trim().is_empty()) else {
        return true;
    };
    let result_type_value = Value::String(result_type.clone());
    if crate::duplexagent::schema::deferred_a2a_handoff_settle::is_delegation_progress_type(
        Some(&result_type_value),
    ) {
        let stage = metadata.get("stage").map(|s| s.as_str()).unwrap_or("");
        return stage.eq_ignore_ascii_case("working") || stage.eq_ignore_ascii_case("cancelled");
    }
    if result_type.eq_ignore_ascii_case("answer")
        || result_type.eq_ignore_ascii_case("complete")
        || result_type.eq_ignore_ascii_case("completed")
    {
        return true;
    }
    metadata
        .get("display_style")
        .map(|s| s.eq_ignore_ascii_case("result"))
        .unwrap_or(false)
}

fn collect_metadata(event: &Value) -> std::collections::HashMap<String, String> {
    let mut metadata = std::collections::HashMap::new();
    if let Some(obj) = event.get("metadata").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                metadata.insert(k.clone(), s.to_string());
            } else if !v.is_null() {
                metadata.insert(k.clone(), v.to_string());
            }
        }
    }
    if let Some(obj) = event.get("_meta").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            metadata.entry(k.clone()).or_insert_with(|| {
                v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string())
            });
        }
    }
    if let Some(arts) = event.get("artifacts").and_then(|v| v.as_array()) {
        for art in arts {
            if let Some(nested) = art.get("metadata").and_then(|v| v.as_object()) {
                for (k, v) in nested {
                    metadata.entry(k.clone()).or_insert_with(|| {
                        v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string())
                    });
                }
            }
        }
    }
    metadata
}

fn extract_artifact_text(event: &Value) -> Option<String> {
    if let Some(output) = event.get("output").and_then(|v| v.as_str()) {
        if !output.trim().is_empty() {
            return Some(output.to_string());
        }
    }
    if let Some(response) = event.get("response").and_then(|v| v.as_str()) {
        if !response.trim().is_empty() {
            return Some(response.to_string());
        }
    }
    let arts = event.get("artifacts")?.as_array()?;
    let mut builder = String::new();
    for art in arts {
        if let Some(parts) = art.get("parts") {
            if let Some(t) = extract_text_from_parts(parts) {
                builder.push_str(&t);
            }
        }
    }
    if builder.is_empty() {
        None
    } else {
        Some(builder)
    }
}

fn extract_text_from_parts(parts: &Value) -> Option<String> {
    let arr = parts.as_array()?;
    let mut out = String::new();
    for part in arr {
        if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
            out.push_str(t);
        } else if let Some(t) = part.as_str() {
            out.push_str(t);
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn resolve_display_style(event: &Value) -> Option<String> {
    if let Some(style) = event
        .get("metadata")
        .and_then(|m| m.get("display_style"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        return Some(style.to_string());
    }
    if let Some(arts) = event.get("artifacts").and_then(|v| v.as_array()) {
        for art in arts {
            if let Some(style) = art
                .get("metadata")
                .and_then(|m| m.get("display_style"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(style.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_without_emitter_is_noop() {
        clear();
        forward_host_event(&serde_json::json!({"output": "hi"}), "navi-agent");
    }

    #[test]
    fn extract_output_text() {
        let t = extract_artifact_text(&serde_json::json!({"output": "陆家嘴"}));
        assert_eq!(t.as_deref(), Some("陆家嘴"));
    }
}
