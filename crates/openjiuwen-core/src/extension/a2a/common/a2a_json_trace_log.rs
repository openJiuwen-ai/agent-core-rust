//! A2A protocol JSON / assembled-message trace logs — mirrors Java
//! `com.openjiuwen.extensions.a2a.common.A2aJsonTraceLog`.
//!
//! Prefer `[A2A-MSG]` for end-to-end assembled SA↔DA traffic; keep `[A2A-JSON]`
//! for wire/stream diagnostics.
//!
//! Call sites (2026-08-31): client `A2aRemoteClient::{invoke,stream}`
//! (`runner/remoteclient/mod.rs`), server dispatch `json_rpc_transport_wrapper`
//! (`handle_jsonrpc_request` + `protojson_stream_with_trace`), and server
//! executor `RustA2aExecutor::execute` (`openjiuwen_a2a_agent_executor.rs`). Log markers
//! are first-class for the HTML A2A tab (see memory note on `[A2A-` JUL tags).

use serde_json::{Map, Value};

use super::a2a_map_utils;

/// Wire/stream diagnostic log ceiling (Java `MAX_LOG_CHARS`).
const MAX_LOG_CHARS: usize = 16_384;
/// Assembled SA↔DA messages need a higher ceiling (Java `MAX_ASSEMBLED_LOG_CHARS`).
const MAX_ASSEMBLED_LOG_CHARS: usize = 262_144;

/// DA view of SA→DA: inbound A2A message after parse + openJiuwen inputs assembly.
pub fn log_assembled_sa_to_da(
    task_id: Option<&str>,
    context_id: Option<&str>,
    a2a_message: Option<&Map<String, Value>>,
    inputs: Option<&Map<String, Value>>,
) {
    let mut payload = Map::new();
    if let Some(msg) = a2a_message {
        payload.insert("message".to_string(), Value::Object(msg.clone()));
    }
    if let Some(inp) = inputs {
        payload.insert("inputs".to_string(), Value::Object(inp.clone()));
    }
    let message_id = a2a_message
        .and_then(|m| m.get("message_id"))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    log::info!(
        "[A2A-MSG] SA→DA view=DA-assembled taskId={} contextId={} messageId={} payload={}",
        null_to_empty(task_id),
        null_to_empty(context_id),
        message_id,
        to_json_value(&Value::Object(payload), MAX_ASSEMBLED_LOG_CHARS)
    );
}

/// SA view of SA→DA: outbound message at client send.
pub fn log_assembled_sa_to_da_outbound(
    agent_name: Option<&str>,
    task_id: Option<&str>,
    context_id: Option<&str>,
    message_id: Option<&str>,
    sdk_message: &Value,
) {
    log::info!(
        "[A2A-MSG] SA→DA view=SA-outbound agent={} taskId={} contextId={} messageId={} payload={}",
        null_to_empty(agent_name),
        null_to_empty(task_id),
        null_to_empty(context_id),
        null_to_empty(message_id),
        to_json_value(sdk_message, MAX_ASSEMBLED_LOG_CHARS)
    );
}

/// SA view of DA→SA: client-side merger result after consuming the A2A stream.
pub fn log_assembled_da_to_sa(agent_name: Option<&str>, task_id: Option<&str>, merged: &Value) {
    log::info!(
        "[A2A-MSG] DA→SA view=SA-merged agent={} taskId={} payload={}",
        null_to_empty(agent_name),
        null_to_empty(task_id),
        to_json_value(merged, MAX_ASSEMBLED_LOG_CHARS)
    );
}

/// SA view of events fed into the event-result merger (raw envelope list snapshot).
pub fn log_merge_input(
    agent_name: Option<&str>,
    task_id: Option<&str>,
    events_for_merge: &[Value],
) {
    log::info!(
        "[A2A-MSG] DA→SA view=SA-merge-input agent={} taskId={} eventCount={} payload={}",
        null_to_empty(agent_name),
        null_to_empty(task_id),
        events_for_merge.len(),
        to_json_value(
            &Value::Array(events_for_merge.to_vec()),
            MAX_ASSEMBLED_LOG_CHARS
        )
    );
}

/// SA view of DA→SA mid-stream delta (progress/status artifact), before final merge.
pub fn log_assembled_da_to_sa_delta(
    agent_name: Option<&str>,
    task_id: Option<&str>,
    delta: &Map<String, Value>,
) {
    let text_preview = one_line_preview(&extract_delta_text_preview(delta), 240);
    log::info!(
        "[A2A-MSG] DA→SA view=SA-delta agent={} taskId={} text={} payload={}",
        null_to_empty(agent_name),
        null_to_empty(task_id),
        text_preview,
        to_json_value(&Value::Object(delta.clone()), MAX_ASSEMBLED_LOG_CHARS)
    );
}

pub fn log_server_request(body: &str) {
    log::info!(
        "[A2A-JSON] server <<< jsonrpc-request={}",
        truncate(body, MAX_LOG_CHARS)
    );
}

pub fn log_server_response(streaming: bool, event_index: i32, response: &Value) {
    if streaming {
        log::info!(
            "[A2A-JSON] server >>> jsonrpc-stream-event#{}={}",
            event_index,
            to_json_value(response, MAX_LOG_CHARS)
        );
    } else {
        log::info!(
            "[A2A-JSON] server >>> jsonrpc-response={}",
            to_json_value(response, MAX_LOG_CHARS)
        );
    }
}

pub fn log_server_error(error_response: &Value) {
    log::warn!(
        "[A2A-JSON] server >>> jsonrpc-error={}",
        to_json_value(error_response, MAX_LOG_CHARS)
    );
}

fn extract_delta_text_preview(delta: &Map<String, Value>) -> String {
    if let Some(Value::String(s)) = delta.get("output") {
        if !s.trim().is_empty() {
            return s.trim().to_string();
        }
    }
    a2a_map_utils::extract_text_from_artifacts(
        delta.get("artifacts").unwrap_or(&Value::Null),
    )
    .unwrap_or_default()
}

fn extract_text_from_artifacts(raw: Option<&Value>) -> Option<String> {
    let artifacts = raw?.as_array()?;
    let mut from_parts = String::new();
    for item in artifacts {
        let parts = item.get("parts").unwrap_or(&Value::Null);
        if let Some(text) = a2a_map_utils::extract_text_from_parts_pub(parts) {
            if text.trim().is_empty() {
                continue;
            }
            if !from_parts.is_empty() {
                from_parts.push('\n');
            }
            from_parts.push_str(&text);
        }
    }
    if !from_parts.trim().is_empty() {
        return Some(from_parts);
    }
    let mut from_meta = String::new();
    for item in artifacts {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(Value::Object(meta)) = obj.get("metadata") else {
            continue;
        };
        let Some(Value::String(msg)) = meta.get("message") else {
            continue;
        };
        if msg.trim().is_empty() {
            continue;
        }
        if !from_meta.is_empty() {
            from_meta.push('\n');
        }
        from_meta.push_str(msg.trim());
    }
    if from_meta.is_empty() {
        None
    } else {
        Some(from_meta)
    }
}

/// UTF-16 code-unit length of `text` — Java `String.length()` semantics (a
/// supplementary char / emoji costs 2 units). Rust's `chars().count()` counts
/// code points, which drifts once non-BMP text appears.
fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Cut `text` at a Java-`substring(0, max)`-style UTF-16 code-unit boundary
/// without splitting a surrogate pair (rust cannot hold a lone surrogate, so
/// the cut rounds down to the previous char boundary).
fn truncate_utf16(text: &str, max_units: usize) -> String {
    if utf16_len(text) <= max_units {
        return text.to_string();
    }
    let mut units = 0usize;
    let mut cut = 0usize;
    for (idx, ch) in text.char_indices() {
        let cost = ch.len_utf16();
        if units + cost > max_units {
            break;
        }
        units += cost;
        cut = idx + ch.len_utf8();
    }
    text[..cut].to_string()
}

fn one_line_preview(text: &str, max_chars: usize) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    let one: String = text
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if utf16_len(&one) <= max_chars {
        one
    } else {
        let truncated = truncate_utf16(&one, max_chars.saturating_sub(1));
        format!("{truncated}…")
    }
}

fn null_to_empty(value: Option<&str>) -> &str {
    value.unwrap_or("")
}

fn to_json_value(value: &Value, max_chars: usize) -> String {
    truncate(&value.to_string(), max_chars)
}

fn truncate(text: &str, max_chars: usize) -> String {
    if utf16_len(text) <= max_chars {
        return text.to_string();
    }
    let truncated = truncate_utf16(text, max_chars);
    format!(
        "{}...(truncated, totalChars={})",
        truncated,
        utf16_len(text)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn truncate_short_unchanged() {
        assert_eq!(truncate("abc", 10), "abc");
    }

    #[test]
    fn truncate_long_appends_marker() {
        let s = "x".repeat(20);
        let out = truncate(&s, 5);
        assert!(out.starts_with("xxxxx"));
        assert!(out.contains("truncated, totalChars=20"));
    }

    #[test]
    fn truncate_utf16_counts_supplementary_chars_as_two_units() {
        // "🙂" costs 2 UTF-16 units but 1 char; a code-point-based cap would
        // overrun the Java `substring(0, max)` unit budget once emoji appear:
        assert_eq!(utf16_len("ab🙂c"), 5); // a b 🙂(2) c
                                           // max 4 units fits exactly up to the emoji pair; "c" would be unit 5.
        assert_eq!(truncate_utf16("ab🙂c", 4), "ab🙂");
        // max 3 units: cannot fit the pair -> rounds down to "ab".
        assert_eq!(truncate_utf16("ab🙂c", 3), "ab");
        // surrogate pair never split: cut lands on the char before the pair.
        assert_eq!(truncate_utf16("ab🙂cd", 4), "ab🙂");
    }

    #[test]
    fn truncate_bounds_use_utf16_units() {
        let s = "🙂".repeat(10);
        let out = truncate(&s, 5);
        // 5 units = 2 full emoji + cut at 4 units (2 emoji); 5th unit cannot
        // fit a pair so the marker starts after 2 emoji (4 units).
        assert!(out.starts_with("🙂🙂..."));
        assert!(out.contains("totalChars=20"));
    }

    #[test]
    fn one_line_preview_collapses_whitespace() {
        assert_eq!(one_line_preview("a\n\nb  c", 100), "a b c");
    }

    #[test]
    fn extract_delta_prefers_output_string() {
        let mut delta = Map::new();
        delta.insert("output".to_string(), json!("hello"));
        delta.insert(
            "artifacts".to_string(),
            json!([{ "parts": [{ "text": "from-art" }] }]),
        );
        assert_eq!(extract_delta_text_preview(&delta), "hello");
    }

    #[test]
    fn extract_delta_falls_back_to_artifacts() {
        // Java `extractTextFromArtifacts`: the parts-shaped first pass over
        // the artifact list finds no text, then per-artifact `metadata.message`
        // is read — artifact `parts` are NOT walked per-artifact.
        let mut delta = Map::new();
        delta.insert(
            "artifacts".to_string(),
            json!([
                { "parts": [{ "text": "poi" }] },
                { "metadata": { "message": "from meta" } }
            ]),
        );
        assert_eq!(extract_delta_text_preview(&delta), "from meta");
    }

    #[test]
    fn to_json_nullish() {
        assert_eq!(to_json_value(&Value::Null, 10), "null");
    }
}
