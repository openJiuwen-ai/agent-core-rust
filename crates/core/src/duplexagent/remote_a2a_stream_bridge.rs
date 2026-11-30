//! Cross-thread bridge for A2A streaming frames into the SA tool column.
//! Rust counterpart of the Java facade
//! `com.openjiuwen.core.duplexagent.RemoteA2aStreamBridge` (moved from
//! `duplexagent/stream` to the package root to mirror the Java file layout).
//!
//! Differs from the Java facade where the remote invoke runs on a nested
//! `block_on` / Java callback path where the React `task_local` emitter is not
//! visible.
//!
//! Bind from the React tool-invoke site. Forward from the A2A client poll loop
//! (often a different OS thread after `TOKIO_RUNTIME.block_on` / work-stealing).
//! Uses a process-scoped mutex — **not** `thread_local!` — so nested JNI→tokio
//! hops still see the bound emitter (see `react_round_context` notes on TLS).
//!
//! Slots are keyed by `tool_call_id` so overlapping barge turns do not overwrite
//! each other's emitters. `clear(call_id)` only removes that slot.
//!
//! After writing to the session emitter, an optional [`LivePushHandler`] can
//! also push the same delta to a demo SSE sink (e.g. `LiveChatToolColumnHub`)
//! so the client sees mid-flight tool text while the React worker is blocked
//! inside A2A invoke.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

use crate::duplexagent::base::remote_tool_stream_tracker::RemoteToolStreamTracker;
use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter;
use crate::a2a::common::a2a_map_utils;

/// `(session_id, tool_call_id, tool_name, delta, display_style) -> accepted`
pub type LivePushHandler =
    Arc<dyn Fn(&str, &str, &str, &str, Option<&str>) -> bool + Send + Sync + 'static>;

struct BridgeState {
    emitter: Option<Arc<AgentStreamEventEmitter>>,
    session_id: String,
    tool_call_id: String,
    tool_name: String,
    tracker: RemoteToolStreamTracker,
}

impl BridgeState {
    fn new(
        emitter: Option<Arc<AgentStreamEventEmitter>>,
        session_id: &str,
        tool_call_id: &str,
        tool_name: &str,
    ) -> Self {
        Self {
            emitter,
            session_id: session_id.to_string(),
            tool_call_id: tool_call_id.to_string(),
            tool_name: tool_name.to_string(),
            tracker: RemoteToolStreamTracker::new(),
        }
    }
}

fn bridges() -> &'static Mutex<HashMap<String, BridgeState>> {
    static CELL: OnceLock<Mutex<HashMap<String, BridgeState>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(HashMap::new()))
}

fn live_push_slot() -> &'static Mutex<Option<LivePushHandler>> {
    static CELL: OnceLock<Mutex<Option<LivePushHandler>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

/// Install a process-wide live SSE push handler (called from JNI OnLoad).
pub fn set_live_push_handler(handler: Option<LivePushHandler>) {
    *live_push_slot().lock().unwrap_or_else(|e| e.into_inner()) = handler;
}

/// Bind one tool call + emitter for A2A frame forwarding (any OS thread).
/// Overlapping barge turns each keep their own slot keyed by `tool_call_id`.
pub fn bind(
    emitter: Option<Arc<AgentStreamEventEmitter>>,
    session_id: &str,
    tool_call_id: &str,
    tool_name: &str,
) {
    // Idempotently install the process-wide final-output flush hook. This
    // inverts remote_agent_access's former direct call into this module
    // (dependency must stay duplexagent → remote_agent_access, never back).
    // Timing is safe: bind() runs at the start of every streaming invoke
    // (react_tool_invoke), and remoteclient's only flush point happens after
    // collection completes — so the hook is always installed before it fires.
    // 随 `a2a_remote` 刀：该 hook 的读者（remoteclient 的 A2A invoke 路径）
    // 只在同一刀内编译，`duplex_local` 档不需要它。
    #[cfg(feature = "a2a_remote")]
    let _ = crate::remote_agent_access::set_final_output_flush_hook(Arc::new(
        |result, fallback_tool_name, tool_call_id| {
            flush_final_output_for_call(result, fallback_tool_name, tool_call_id);
        },
    ));
    // Idempotently install the process-wide host-event forward hook. This
    // inverts extension/a2a/client's former direct call into this module
    // (same dependency direction as above). Timing is safe for the same
    // reason: every streaming invoke binds before any A2A event is consumed.
    let _ = crate::a2a::client::a2a_client_task_support::set_host_event_forward_hook(
        Arc::new(|event, fallback_tool_name, tool_call_id| {
            forward_host_event_for_call(event, fallback_tool_name, tool_call_id);
        }),
    );
    let key = slot_key(tool_call_id);
    let mut guard = bridges().lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(
        key,
        BridgeState::new(emitter, session_id, tool_call_id, tool_name),
    );
    let slots = guard.len();
    log::info!(
        "[BARGE-ATTR] bridge_bind sessionId={} toolCallId={} toolName={} slotCount={}",
        session_id,
        tool_call_id,
        tool_name,
        slots
    );
}

/// Clear one tool-call slot (always call in a `finally` / RAII drop for that call).
pub fn clear(tool_call_id: &str) {
    let key = slot_key(tool_call_id);
    let mut guard = bridges().lock().unwrap_or_else(|e| e.into_inner());
    let removed = guard.remove(&key).is_some();
    let slots = guard.len();
    log::info!(
        "[BARGE-ATTR] bridge_clear toolCallId={} removed={} slotCount={}",
        tool_call_id,
        removed,
        slots
    );
}

/// Clear all slots (tests / process teardown). Prefer [`clear`] per call_id.
pub fn clear_all() {
    bridges().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Whether any slot currently has an emitter.
pub fn has_emitter() -> bool {
    bridges()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .any(|s| s.emitter.is_some())
}

fn slot_key(tool_call_id: &str) -> String {
    // Empty call ids collapse to one anonymous slot (legacy single-tool path).
    if tool_call_id.is_empty() {
        "_anon".to_string()
    } else {
        tool_call_id.to_string()
    }
}

/// Pick a slot when the forward path has no explicit call_id (JNI host event).
/// Prefer a unique match; never guess across overlapping barge slots.
fn resolve_slot_key(
    map: &HashMap<String, BridgeState>,
    preferred_call_id: Option<&str>,
    fallback_tool_name: &str,
) -> Option<String> {
    if let Some(cid) = preferred_call_id.filter(|s| !s.is_empty()) {
        let key = slot_key(cid);
        if map.contains_key(&key) {
            return Some(key);
        }
    }
    if map.len() == 1 {
        return map.keys().next().cloned();
    }
    if !fallback_tool_name.trim().is_empty() {
        let matches: Vec<String> = map
            .iter()
            .filter(|(_, s)| s.tool_name.eq_ignore_ascii_case(fallback_tool_name))
            .map(|(k, _)| k.clone())
            .collect();
        if matches.len() == 1 {
            return Some(matches[0].clone());
        }
    }
    None
}

/// Forward one host-shaped A2A event (`A2ATransformer.fromA2aResponse` map) into
/// the tool column as `tool_result_text_delta`.
/// (Former Java `RemoteA2aStreamBridge.forward`; Java bridge deleted.)
pub fn forward_host_event(event: &Value, fallback_tool_name: &str) {
    forward_host_event_for_call(event, fallback_tool_name, None);
}

/// Like [`forward_host_event`] but routes to an explicit `tool_call_id` slot.
pub fn forward_host_event_for_call(
    event: &Value,
    fallback_tool_name: &str,
    tool_call_id: Option<&str>,
) {
    let mut guard = bridges().lock().unwrap_or_else(|e| e.into_inner());
    let Some(key) = resolve_slot_key(&guard, tool_call_id, fallback_tool_name) else {
        log::info!(
            "[BARGE-ATTR] bridge_forward miss reason=no_slot preferredCallId={:?} toolName={} slotCount={}",
            tool_call_id,
            fallback_tool_name,
            guard.len()
        );
        return;
    };
    let Some(state) = guard.get_mut(&key) else {
        return;
    };
    let emitter = match state.emitter.clone() {
        Some(e) => e,
        None => {
            log::info!(
                "[BARGE-ATTR] bridge_forward miss reason=no_emitter toolCallId={} toolName={}",
                key,
                fallback_tool_name
            );
            return;
        }
    };
    if !should_forward_to_tool_column(event) {
        log::info!(
            "[BARGE-ATTR] bridge_forward skip reason=filter toolCallId={} toolName={}",
            key,
            fallback_tool_name
        );
        return;
    }
    let text = match extract_artifact_text(event) {
        Some(t) if !t.trim().is_empty() => t,
        _ => {
            log::info!(
                "[BARGE-ATTR] bridge_forward skip reason=empty_text toolCallId={} toolName={}",
                key,
                fallback_tool_name
            );
            return;
        }
    };
    let session_id = state.session_id.clone();
    let call_id = state.tool_call_id.clone();
    let mut tool_name = state.tool_name.clone();
    if tool_name.trim().is_empty() {
        tool_name = fallback_tool_name.to_string();
    }
    if tool_name.trim().is_empty() {
        return;
    }
    // Mirrors Java `RemoteA2aStreamBridge.forward`: apply the delta under the
    // tracker's `(stream, seq, apply)` identity and skip when it produced no
    // visible chunk.
    let applied = state.tracker.apply_delta(&call_id, &text);
    if applied.is_blank() {
        return;
    }
    let display_style = resolve_display_style(event);
    let status = resolve_artifact_status(event);
    // Drop the lock before writing / JNI live push (may re-enter / block).
    drop(guard);
    // Prefer live SSE push when a host handler is registered (demo
    // LiveChatToolColumnHub). That path reaches the client while the React
    // worker is blocked in A2A; writing the same delta to the session emitter
    // would be drained later by streamAgentToClient and double-send.
    let live = invoke_live_push(
        &session_id,
        &call_id,
        &tool_name,
        &applied.text,
        display_style.as_deref(),
    );
    log::info!(
        "[BARGE-ATTR] bridge_forward hit sessionId={} toolCallId={} toolName={} displayStyle={:?} path={} deltaLen={}",
        session_id,
        call_id,
        tool_name,
        display_style,
        if live { "live_push" } else { "emitter" },
        applied.text.len()
    );
    if !live {
        // Java passes `applied.seq()` + `applied.apply().wireName()` into the
        // emitter so delta frames carry the `seq` / `apply` stream identity.
        emitter.tool_result_text_delta_with_seq(
            &call_id,
            &tool_name,
            &applied.text,
            display_style.as_deref(),
            status,
            Some(applied.seq),
            Some(applied.apply.wire_name()),
        );
    }
}

/// After streaming ends, emit any final merged `output`/`response` not already
/// pushed as deltas — mirrors Java `RemoteA2aStreamBridge.flushFinalOutput`
/// (`tracker.applySnapshot` semantics: the snapshot chunk is emitted once per
/// stream, and is blank when the same text already streamed).
pub fn flush_final_output(result: &Value, fallback_tool_name: &str) {
    flush_final_output_for_call(result, fallback_tool_name, None);
}

/// Like [`flush_final_output`] but routes to an explicit `tool_call_id` slot.
pub fn flush_final_output_for_call(
    result: &Value,
    fallback_tool_name: &str,
    tool_call_id: Option<&str>,
) {
    let output = match result.as_object() {
        Some(map) => map.get("output").or_else(|| map.get("response")),
        None => None,
    };
    let Some(output) = output.filter(|v| !v.is_null()) else {
        return;
    };
    let text = match output {
        Value::String(s) if !s.trim().is_empty() => s.clone(),
        Value::String(_) => return,
        other => {
            let s = other.to_string();
            if s.trim().is_empty() {
                return;
            }
            s
        }
    };

    let mut guard = bridges().lock().unwrap_or_else(|e| e.into_inner());
    let Some(key) = resolve_slot_key(&guard, tool_call_id, fallback_tool_name) else {
        log::info!(
            "[BARGE-ATTR] bridge_flush miss reason=no_slot preferredCallId={:?} toolName={} slotCount={}",
            tool_call_id,
            fallback_tool_name,
            guard.len()
        );
        return;
    };
    let Some(state) = guard.get_mut(&key) else {
        return;
    };
    let emitter = match state.emitter.clone() {
        Some(e) => e,
        None => {
            log::info!(
                "[BARGE-ATTR] bridge_flush miss reason=no_emitter toolCallId={} toolName={}",
                key,
                fallback_tool_name
            );
            return;
        }
    };
    let session_id = state.session_id.clone();
    let call_id = state.tool_call_id.clone();
    let mut tool_name = state.tool_name.clone();
    if tool_name.trim().is_empty() {
        tool_name = fallback_tool_name.to_string();
    }
    if tool_name.trim().is_empty() {
        return;
    }
    // Java `flushFinalOutput`: `applied = tracker.applySnapshot(callId, text)`;
    // a blank chunk (same text already streamed, or snapshot already emitted)
    // means nothing new to push.
    let applied = state.tracker.apply_snapshot(&call_id, &text);
    if applied.is_blank() {
        return;
    }
    drop(guard);
    let live = invoke_live_push(
        &session_id,
        &call_id,
        &tool_name,
        &applied.text,
        Some("result"),
    );
    log::info!(
        "[BARGE-ATTR] bridge_flush hit sessionId={} toolCallId={} toolName={} path={} textLen={}",
        session_id,
        call_id,
        tool_name,
        if live { "live_push" } else { "emitter" },
        applied.text.len()
    );
    if !live {
        // Java emits with display_style="result", status=null, plus the
        // snapshot chunk's seq + apply wire name.
        emitter.tool_result_text_delta_with_seq(
            &call_id,
            &tool_name,
            &applied.text,
            Some("result"),
            None,
            Some(applied.seq),
            Some(applied.apply.wire_name()),
        );
    }
}

fn invoke_live_push(
    session_id: &str,
    tool_call_id: &str,
    tool_name: &str,
    delta: &str,
    display_style: Option<&str>,
) -> bool {
    if session_id.trim().is_empty() || delta.trim().is_empty() {
        return false;
    }
    let handler = live_push_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Some(h) = handler else {
        return false;
    };
    h(session_id, tool_call_id, tool_name, delta, display_style)
}

fn should_forward_to_tool_column(event: &Value) -> bool {
    let metadata = collect_metadata(event);
    // Java trims via `stringOrNull` / `String.valueOf(...).trim()` at each
    // comparison point — mirror the trimmed reads.
    let result_type = metadata
        .get("result_type")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            event
                .get("result_type")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    // Mirrors Java `shouldForwardToToolColumn`: no result_type → forward.
    let Some(result_type) = result_type else {
        return true;
    };
    // delegation_progress: only working / cancelled surface in the tool column
    // (input_required / completed progress is spoken from the SA column).
    if crate::duplexagent::schema::deferred_a2a_handoff_settle::is_delegation_progress_type(Some(
        &Value::String(result_type.clone()),
    )) {
        // Java `stringOrNull(metadata.get("stage"))` trims before comparing.
        let stage = metadata
            .get("stage")
            .map(|s| s.trim())
            .unwrap_or("");
        return stage.eq_ignore_ascii_case("working") || stage.eq_ignore_ascii_case("cancelled");
    }
    // Deferred / terminal navi COMPLETE carries POI (or navistart) as answer —
    // push to the tool column. Mirrors Java `isAnswerCompleteType`, which
    // trims the result_type and includes `complete` (the singular form;
    // `isTerminal` alone would miss it).
    if is_answer_complete_type(&result_type) {
        return true;
    }
    // Deferred complete artifact marker when result_type was omitted from
    // metadata — Java `"result".equalsIgnoreCase(stringOrNull(display_style))`
    // (stringOrNull trims).
    metadata
        .get("display_style")
        .map(|s| s.trim())
        .map(|s| s.eq_ignore_ascii_case("result"))
        .unwrap_or(false)
}

/// Mirrors Java `RemoteA2aStreamBridge.isAnswerCompleteType`: `answer` /
/// `complete` / `completed` (case-insensitive).
fn is_answer_complete_type(result_type: &str) -> bool {
    result_type.eq_ignore_ascii_case("answer")
        || result_type.eq_ignore_ascii_case("complete")
        || result_type.eq_ignore_ascii_case("completed")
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
                v.as_str()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| v.to_string())
            });
        }
    }
    if let Some(arts) = event.get("artifacts").and_then(|v| v.as_array()) {
        for art in arts {
            if let Some(nested) = art.get("metadata").and_then(|v| v.as_object()) {
                for (k, v) in nested {
                    metadata.entry(k.clone()).or_insert_with(|| {
                        v.as_str()
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| v.to_string())
                    });
                }
            }
        }
    }
    metadata
}

fn extract_artifact_text(event: &Value) -> Option<String> {
    // Java checks `output` FIRST with `String.valueOf` on ANY non-null value
    // (numbers stringify too), then `response`, then artifacts.
    for key in ["output", "response"] {
        if let Some(v) = event.get(key) {
            if !v.is_null() {
                let s = match v {
                    Value::String(t) => t.clone(),
                    other => other.to_string(),
                };
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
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

/// `A2aMapUtils.extractTextFromParts` — delegates to the shared java mirror
/// (parts joined with `\n`, `text`/`TEXT`/`content` keys + nested text maps,
/// string parts) so multi-part artifact text matches the java bridge exactly.
fn extract_text_from_parts(parts: &Value) -> Option<String> {
    a2a_map_utils::extract_text_from_parts(parts)
}

fn resolve_display_style(event: &Value) -> Option<String> {
    // Java: `style != null && !String.valueOf(style).isBlank()` → return
    // `String.valueOf(style)` (untrimmed, any scalar stringified).
    if let Some(style) = event.get("metadata").and_then(|m| m.get("display_style")) {
        if let Some(s) = scalar_non_blank_string(style) {
            return Some(s);
        }
    }
    if let Some(arts) = event.get("artifacts").and_then(|v| v.as_array()) {
        for art in arts {
            if let Some(style) = art.get("metadata").and_then(|m| m.get("display_style")) {
                if let Some(s) = scalar_non_blank_string(style) {
                    return Some(s);
                }
            }
        }
    }
    None
}

/// `String.valueOf(value)` non-blank → the raw string (Java `isBlank` check,
/// value returned untrimmed).
fn scalar_non_blank_string(v: &Value) -> Option<String> {
    if v.is_null() {
        return None;
    }
    let s = match v {
        Value::String(t) => t.clone(),
        other => other.to_string(),
    };
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Mirrors Java `A2aArtifactStatus.read(collectMetadata(event))`: the merged
/// metadata's `status` (precedence: `metadata` → `_meta` → artifact metadata,
/// `putIfAbsent` order) — `Number` truncates via `intValue`, a string parses
/// via `Integer.parseInt(trim)`, anything else → `None`.
fn resolve_artifact_status(event: &Value) -> Option<i64> {
    let raw = first_status_raw(event)?;
    match raw {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn first_status_raw(event: &Value) -> Option<&Value> {
    if let Some(v) = event.get("metadata").and_then(|m| m.get("status")) {
        if !v.is_null() {
            return Some(v);
        }
    }
    if let Some(v) = event.get("_meta").and_then(|m| m.get("status")) {
        if !v.is_null() {
            return Some(v);
        }
    }
    for art in event.get("artifacts")?.as_array()? {
        if let Some(v) = art.get("metadata").and_then(|m| m.get("status")) {
            if !v.is_null() {
                return Some(v);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes the tests that mutate the process-wide [`bridges`]/`live_push_slot`
    /// maps. They run in parallel by default, and each test brackets itself with
    /// `clear_all()` at entry/exit without holding the map lock between calls —
    /// another test's `bind`/`clear_all` can land in that window, so the
    /// shared-map tests race (observed flaky `resolve_refuses_ambiguous_tool_name`
    /// on macOS). A `&'static Mutex<()>` with RAII guard keeps the ordering
    /// while leaving every object-local lock untouched.
    fn test_lock() -> &'static Mutex<()> {
        static CELL: OnceLock<Mutex<()>> = OnceLock::new();
        CELL.get_or_init(|| Mutex::new(()))
    }

    #[test]
    fn forward_without_emitter_is_noop() {
        let _lock = test_lock().lock().unwrap();
        clear_all();
        forward_host_event(&serde_json::json!({"output": "hi"}), "navi-agent");
        clear_all();
    }

    #[test]
    fn extract_output_text() {
        let t = extract_artifact_text(&serde_json::json!({"output": "陆家嘴"}));
        assert_eq!(t.as_deref(), Some("陆家嘴"));
    }

    #[test]
    fn bind_visible_across_logical_threads() {
        let _lock = test_lock().lock().unwrap();
        clear_all();
        assert!(!has_emitter());
        bind(None, "sess-1", "call-1", "navi-agent");
        assert!(!has_emitter());
        clear("call-1");
        clear_all();
    }

    #[test]
    fn overlapping_binds_do_not_overwrite() {
        let _lock = test_lock().lock().unwrap();
        clear_all();
        bind(None, "sess-1", "call-1", "navi-agent");
        bind(None, "sess-1", "call-2", "navi-agent");
        let map = bridges().lock().unwrap();
        assert!(map.contains_key("call-1"));
        assert!(map.contains_key("call-2"));
        drop(map);
        clear("call-1");
        let map = bridges().lock().unwrap();
        assert!(!map.contains_key("call-1"));
        assert!(map.contains_key("call-2"));
        drop(map);
        clear_all();
    }

    #[test]
    fn resolve_refuses_ambiguous_tool_name() {
        let _lock = test_lock().lock().unwrap();
        clear_all();
        bind(None, "sess-1", "call-1", "navi-agent");
        bind(None, "sess-1", "call-2", "navi-agent");
        let map = bridges().lock().unwrap();
        assert!(resolve_slot_key(&map, None, "navi-agent").is_none());
        assert_eq!(
            resolve_slot_key(&map, Some("call-1"), "navi-agent").as_deref(),
            Some("call-1")
        );
        drop(map);
        clear_all();
    }

    #[test]
    fn resolve_single_slot_without_call_id() {
        let _lock = test_lock().lock().unwrap();
        clear_all();
        bind(None, "sess-1", "call-1", "navi-agent");
        let map = bridges().lock().unwrap();
        assert_eq!(
            resolve_slot_key(&map, None, "other").as_deref(),
            Some("call-1")
        );
        drop(map);
        clear_all();
    }

    #[test]
    fn should_forward_matches_java_gold() {
        // No result_type → forward.
        assert!(should_forward_to_tool_column(&serde_json::json!({
            "metadata": {"display_style": "status"},
            "output": "▶ 调用 poi_search\n\n"
        })));

        // delegation_progress: only working / cancelled; other stages blocked.
        assert!(should_forward_to_tool_column(&serde_json::json!({
            "metadata": {"result_type": "delegation_progress", "stage": "working"}
        })));
        assert!(should_forward_to_tool_column(&serde_json::json!({
            "metadata": {"result_type": "delegation_progress", "stage": "cancelled"}
        })));
        assert!(!should_forward_to_tool_column(&serde_json::json!({
            "metadata": {"result_type": "delegation_progress", "stage": "completed"}
        })));
        assert!(!should_forward_to_tool_column(&serde_json::json!({
            "metadata": {"result_type": "delegation_progress"}
        })));

        // answer / complete / completed (Java isAnswerCompleteType) → forward.
        for rt in ["answer", "complete", "COMPLETED"] {
            assert!(
                should_forward_to_tool_column(&serde_json::json!({
                    "metadata": {"result_type": rt}
                })),
                "result_type={rt} must forward"
            );
        }

        // Unknown result_type with display_style=status → blocked (no early
        // display_style pass-through; Java only falls back to `result`).
        assert!(!should_forward_to_tool_column(&serde_json::json!({
            "metadata": {"display_style": "status", "result_type": "noise"},
            "output": "▶ 调用 poi_search\n\n"
        })));

        // display_style=result is the fallback when result_type is absent.
        assert!(should_forward_to_tool_column(&serde_json::json!({
            "metadata": {"display_style": "result"},
            "output": "【导航已发起】\n"
        })));
    }
}
