//! Dict ↔ A2A message conversion — aligned with Python `A2ATransformer`.
//!
//! The host layer (jiuwen_sa / jiuwen_sa_java) speaks in flat dicts:
//! `{ "query": "<text>", "conversation_id": "<id>" }`. The A2A wire protocol
//! speaks in `Message { role: User, parts: [Part::text(...)], context_id }`
//! wrapped in a `SendMessageRequest`. This module bridges the two, mirroring
//! `openjiuwen.extensions.a2a.a2a_transformer.A2ATransformer`.
//!
//! ## The `_chunk` convention
//! nav/pc A2A servers stream intermediate token chunks as artifacts whose
//! `artifact_id` ends in `_chunk` (e.g. `"nav_chunk"`), and emit a terminal
//! artifact with id `"nav_result"` / `"pc_result"` / `"error"`.
//! [`collect_final_text`] filters out the `_chunk` artifacts and returns the
//! terminal text — exactly matching `A2ASSECallTool.invoke`'s `last_text`.

use std::collections::HashMap;

use a2a::{Message, Part, Role, SendMessageRequest};
use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::extension::a2a::A2aEvent;

/// Build an A2A [`SendMessageRequest`] from host-side inputs.
///
/// Reads `query` (required) and `conversation_id` (falls back to `sessionId`),
/// produces a `Message(role=User, parts=[Part::text(query)], context_id=...)`
/// wrapped in a `SendMessageRequest`. Extra keys are carried as message
/// metadata (mirrors Python `A2ATransformer.to_a2a_request`).
pub fn build_send_message_request(inputs: &Value) -> Result<SendMessageRequest, BaseError> {
    let obj = inputs.as_object().ok_or_else(|| {
        build_error(
            StatusCode::ParamError,
            "a2a request inputs must be a JSON object",
        )
    })?;

    let query = obj
        .get("query")
        .and_then(|v| v.as_str())
        .ok_or_else(|| build_error(StatusCode::ParamError, "a2a request missing 'query'"))?;

    let conversation_id = obj
        .get("conversation_id")
        .or_else(|| obj.get("sessionId"))
        .and_then(|v| v.as_str());

    // Message::new generates a fresh message_id (uuid) — matches Python's
    // uuid4().hex.
    let mut message = Message::new(Role::User, vec![Part::text(query)]);
    if let Some(cid) = conversation_id {
        message.context_id = Some(cid.to_string());
    }

    // Carry through any extra metadata keys (mirrors Python A2ATransformer).
    let mut metadata: HashMap<String, Value> = HashMap::new();
    for (k, v) in obj.iter() {
        if k == "query" || k == "sessionId" || k == "conversation_id" {
            continue;
        }
        if !v.is_null() {
            metadata.insert(k.clone(), v.clone());
        }
    }
    if !metadata.is_empty() {
        message.metadata = Some(metadata);
    }

    Ok(SendMessageRequest {
        message,
        configuration: None,
        metadata: None,
        tenant: None,
    })
}

/// Collect the final answer text from a batch of streamed events, filtering
/// out intermediate `*_chunk` artifacts. Mirrors `A2ASSECallTool.invoke`:
/// iterate all events, keep the last non-`_chunk` artifact text as `last_text`,
/// stop at a terminal Task state (COMPLETED/FAILED/CANCELED).
///
/// On terminal, re-scan artifacts for a final text (the Python code does this
/// to catch the terminal artifact that arrives alongside the final status).
pub fn collect_final_text(events: &[A2aEvent]) -> String {
    let mut last_text = String::new();

    for ev in events {
        match ev {
            A2aEvent::ArtifactUpdate { event } => {
                if let Some(artifact) = event.get("artifact") {
                    let aid = artifact
                        .get("artifactId")
                        .or_else(|| artifact.get("artifact_id"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    // Skip intermediate token chunks.
                    if aid.ends_with("_chunk") {
                        continue;
                    }
                    if let Some(text) = first_text_part(artifact) {
                        last_text = text;
                    }
                }
            }
            A2aEvent::Task { task } => {
                // Terminal task: re-scan its artifacts for a final non-chunk text.
                if let Some(state) = task
                    .get("status")
                    .and_then(|s| s.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_terminal_state(state) {
                        if let Some(arts) = task.get("artifacts").and_then(|v| v.as_array()) {
                            for a in arts {
                                let aid = a
                                    .get("artifactId")
                                    .or_else(|| a.get("artifact_id"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("");
                                if aid.ends_with("_chunk") {
                                    continue;
                                }
                                if let Some(text) = first_text_part(a) {
                                    last_text = text;
                                }
                            }
                        }
                    }
                }
            }
            A2aEvent::Message { message } => {
                // A standalone message (non-task response) — take its text.
                if let Some(text) = first_text_part(message) {
                    last_text = text;
                }
            }
            A2aEvent::StatusUpdate { .. } => {}
        }
    }

    last_text
}

/// Extract the first `text` part's text from a message/artifact object.
fn first_text_part(obj: &Value) -> Option<String> {
    let parts = obj.get("parts").and_then(|v| v.as_array())?;
    for p in parts {
        // v1 spec: {"kind": "text", "text": "..."}; legacy: {"text": "..."}.
        if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
            return Some(t.to_string());
        }
    }
    None
}

/// Is this A2A TaskState a terminal state? Aligned with LF SDK
/// `TaskState::is_terminal()` = Completed|Failed|Canceled|Rejected.
///
/// LF SDK serializes `TaskState` as SCREAMING_SNAKE_CASE
/// (`"TASK_STATE_COMPLETED"`), so we match that form. `InputRequired` /
/// `AuthRequired` are NOT terminal (task stays active, awaiting input) -
/// matches LF SDK `is_terminal()`, and means `collect_final_text` won't
/// re-scan artifacts for a still-active input-required task.
fn is_terminal_state(state: &str) -> bool {
    matches!(
        state,
        "TASK_STATE_COMPLETED" | "TASK_STATE_FAILED" | "TASK_STATE_CANCELED"
            | "TASK_STATE_REJECTED"
    )
}

// ---------------------------------------------------------------------------
// D4 (task 1.5): client-mapping capabilities sunk from Java helpers
// (A2aClientSpecMapper / A2aClientTaskSupport). Java consumes the normalized
// maps these produce, so the Java helpers can be deleted (task 2.5).
// ---------------------------------------------------------------------------

/// JSON-RPC path mounted by the Rust a2a server (server.rs) -- the nav/pc
/// convention the client's endpoint URL points at.
const JSON_RPC_PATH: &str = "/a2a/jsonrpc";
/// well-known agent card path served by the Rust a2a server.
const WELL_KNOWN_AGENT_CARD_PATH: &str = "/.well-known/agent-card.json";

/// Normalize a URL to end with the JSON-RPC path. Mirrors Java
/// `A2aUrlUtils.normalizeJsonRpcUrl`:
/// 1. strip a single trailing `/`;
/// 2. if already ends with `/a2a/jsonrpc` -> return;
/// 3. if ends with `/.well-known/agent-card.json` -> strip it;
/// 4. append `/a2a/jsonrpc` if not already present.
pub fn normalize_json_rpc_url(url: &str) -> String {
    let normalized = url.strip_suffix('/').unwrap_or(url);
    if normalized.ends_with(JSON_RPC_PATH) {
        return normalized.to_string();
    }
    let normalized = normalized
        .strip_suffix(WELL_KNOWN_AGENT_CARD_PATH)
        .unwrap_or(normalized);
    if normalized.ends_with(JSON_RPC_PATH) {
        normalized.to_string()
    } else {
        format!("{normalized}{JSON_RPC_PATH}")
    }
}

/// Strip the `/a2a/jsonrpc` suffix, returning scheme+host+port. Mirrors Java
/// `A2aClientSpecMapper.stripJsonRpcPath`.
pub fn strip_json_rpc_path(json_rpc_url: &str) -> String {
    let normalized = json_rpc_url.strip_suffix('/').unwrap_or(json_rpc_url);
    normalized
        .strip_suffix(JSON_RPC_PATH)
        .unwrap_or(normalized)
        .to_string()
}

/// Resolve the service base URL (scheme+host+port) from a local AgentCard map.
/// Mirrors Java `A2aClientSpecMapper.resolveServiceBaseUrl` =
/// `stripJsonRpcPath(resolveUrl)`. The local AgentCard (D3) has no legacy
/// `url` field, so the endpoint comes from `supportedInterfaces[].url`.
pub fn resolve_service_base_url(card: &Value) -> Result<String, BaseError> {
    let url = resolve_card_url(card)?;
    Ok(strip_json_rpc_path(&url))
}

fn resolve_card_url(card: &Value) -> Result<String, BaseError> {
    if let Some(interfaces) = card.get("supportedInterfaces").and_then(|v| v.as_array()) {
        for iface in interfaces {
            if let Some(url) = iface.get("url").and_then(|v| v.as_str()) {
                if !url.trim().is_empty() {
                    return Ok(normalize_json_rpc_url(url));
                }
            }
        }
    }
    Err(build_error(
        StatusCode::ParamError,
        "A2A agent card must contain a service url",
    ))
}

/// Is this Task map (LF SDK `Task` serialized) in a terminal state? Mirrors
/// Java `A2aClientTaskSupport.isTerminalTask` (sdk `state.isFinal()`), aligned
/// with LF SDK `TaskState::is_terminal()` via [`is_terminal_state`].
pub fn is_terminal_task(task: &Value) -> bool {
    task.get("status")
        .and_then(|s| s.get("state"))
        .and_then(|v| v.as_str())
        .map(is_terminal_state)
        .unwrap_or(false)
}

/// Is this A2A client event terminal? Mirrors Java
/// `A2aClientTaskSupport.isTerminalClientEvent`. LF SDK has no `isFinal`, so
/// `StatusUpdate` is synthesized from `status.state` and `ArtifactUpdate` from
/// `lastChunk`. `Message` is never terminal.
pub fn is_terminal_client_event(event: &A2aEvent) -> bool {
    match event {
        A2aEvent::Task { task } => is_terminal_task(task),
        A2aEvent::StatusUpdate { event: ev } => ev
            .get("status")
            .and_then(|s| s.get("state"))
            .and_then(|v| v.as_str())
            .map(is_terminal_state)
            .unwrap_or(false),
        A2aEvent::ArtifactUpdate { event: ev } => {
            ev.get("lastChunk").and_then(|v| v.as_bool()).unwrap_or(false)
        }
        A2aEvent::Message { .. } => false,
    }
}

/// Extract the task id from an A2A client event. Mirrors Java
/// `A2aClientTaskSupport.extractTaskId(ClientEvent)` (reads `task.id`; the Map
/// version [`extract_task_id_from_map`] has the full multi-path fallback).
pub fn extract_task_id(event: &A2aEvent) -> Option<String> {
    match event {
        A2aEvent::Task { task } => task
            .get("id")
            .or_else(|| task.get("task_id"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        A2aEvent::StatusUpdate { event: ev } => ev
            .get("taskId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        A2aEvent::ArtifactUpdate { event: ev } => ev
            .get("taskId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        A2aEvent::Message { .. } => None,
    }
}

/// Extract the task id from a normalized event map (output of
/// [`client_event_to_map`]). Multi-path fallback, mirrors Java
/// `A2aClientTaskSupport.extractTaskId(Map)`:
/// `task.id` -> `task.task_id` -> `status_update.task_id` ->
/// `artifact_update.task_id`.
pub fn extract_task_id_from_map(mapped: &Value) -> Option<String> {
    let pick = |v: &Value, key: &str| -> Option<String> {
        v.get(key)
            .and_then(|x| x.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
    };
    if let Some(task) = mapped.get("task") {
        if let Some(id) = pick(task, "id").or_else(|| pick(task, "task_id")) {
            return Some(id);
        }
    }
    if let Some(su) = mapped.get("status_update") {
        if let Some(id) = pick(su, "task_id") {
            return Some(id);
        }
    }
    if let Some(au) = mapped.get("artifact_update") {
        if let Some(id) = pick(au, "task_id") {
            return Some(id);
        }
    }
    None
}

/// Describe the kind of an A2A client event (for timing logs).
pub fn describe_event_kind(event: &A2aEvent) -> &'static str {
    match event {
        A2aEvent::Task { .. } => "task",
        A2aEvent::StatusUpdate { .. } => "status_update",
        A2aEvent::ArtifactUpdate { .. } => "artifact_update",
        A2aEvent::Message { .. } => "message",
    }
}

/// Describe the kind of a normalized event map. Mirrors Java
/// `A2aClientTaskSupport.describeMappedEventKind(Map)`.
pub fn describe_mapped_event_kind(mapped: &Value) -> String {
    if !mapped.is_object() || mapped.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        return "empty".to_string();
    }
    if mapped.get("task").is_some() {
        return "task".to_string();
    }
    if mapped.get("status_update").is_some() {
        return "status_update".to_string();
    }
    if mapped.get("artifact_update").is_some() {
        return "artifact_update".to_string();
    }
    if mapped.get("artifact").is_some() {
        return "artifact".to_string();
    }
    if mapped.get("message").is_some() {
        return "message".to_string();
    }
    mapped
        .as_object()
        .and_then(|o| o.keys().next())
        .cloned()
        .unwrap_or_else(|| "empty".to_string())
}

// --- task 1.5 batch B: AgentCard <-> Map / event -> Map / Map -> Message ---

/// Deserialize a JSON map into an LF SDK `AgentCard`. Mirrors Java
/// `A2aClientSpecMapper.toAgentCard` (LF SDK serde defaults handle the
/// nullable-list defaulting the Java side did manually).
pub fn to_agent_card(card: &Value) -> Result<a2a::AgentCard, BaseError> {
    serde_json::from_value::<a2a::AgentCard>(card.clone()).map_err(|e| {
        build_error(StatusCode::ParamError, format!("invalid a2a agent card: {e}"))
    })
}

/// Serialize an `AgentCard` to a JSON map. Mirrors Java
/// `A2aClientSpecMapper.fromAgentCard`.
pub fn from_agent_card(card: &a2a::AgentCard) -> Value {
    serde_json::to_value(card).unwrap_or(Value::Null)
}

/// Build an LF SDK [`Message`] from a host-side message map. Mirrors Java
/// `A2aClientSpecMapper.buildMessage` + `parseRole` + `parseParts`:
/// - `role`: `agent` / `role_agent` -> `Role::Agent`, else `Role::User`;
/// - `parts`: only text parts (`{"text": "..."}`) are kept (non-text dropped,
///   matching Java `parseParts`);
/// - `message_id` / `context_id` / `task_id` / `metadata` carried through.
pub fn to_message(message_map: &Value) -> Result<Message, BaseError> {
    let obj = message_map.as_object().ok_or_else(|| {
        build_error(StatusCode::ParamError, "a2a message must be a JSON object")
    })?;
    let role = obj
        .get("role")
        .and_then(|v| v.as_str())
        .map(|r| match r.to_uppercase().as_str() {
            "ROLE_AGENT" | "AGENT" => Role::Agent,
            _ => Role::User,
        })
        .unwrap_or(Role::User);
    let parts: Vec<Part> = obj
        .get("parts")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|p| p.get("text").and_then(|v| v.as_str()).map(Part::text))
                .collect()
        })
        .unwrap_or_default();
    let mut message = Message::new(role, parts);
    if let Some(mid) = obj.get("message_id").and_then(|v| v.as_str()) {
        message.message_id = mid.to_string();
    }
    if let Some(cid) = obj.get("context_id").and_then(|v| v.as_str()) {
        message.context_id = Some(cid.to_string());
    }
    if let Some(tid) = obj.get("task_id").and_then(|v| v.as_str()) {
        message.task_id = Some(tid.to_string());
    }
    if let Some(meta) = obj.get("metadata").and_then(|v| v.as_object()) {
        if !meta.is_empty() {
            let metadata: HashMap<String, Value> =
                meta.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            message.metadata = Some(metadata);
        }
    }
    Ok(message)
}

/// Normalize an [`A2aEvent`] into the wire map Java consumes. Mirrors Java
/// `A2aClientSpecMapper.clientEventToMap`, adapted to the Rust `A2aEvent`
/// shape (which already splits `StatusUpdate` / `ArtifactUpdate` into separate
/// variants, vs Java `TaskUpdateEvent` that branches on `updateEvent`).
///
/// Output shapes:
/// - `Task` -> `{"task": <task>}`
/// - `Message` -> `{"message": <message>}`
/// - `StatusUpdate` -> `{"status_update": {task_id?, context_id?, status, final, metadata?}}`
/// - `ArtifactUpdate` -> `{"artifact_update": {task_id?, context_id?, artifact?, final, metadata?}}`
///
/// Note: Java also emits a dual `task` payload alongside `status_update` when
/// `isFinal()` (A2aClientSpecMapper.java:147-149, preserves INPUT_REQUIRED
/// text). The Rust `A2aEvent::StatusUpdate` carries only the status update (no
/// full Task), so the dual payload is dropped here -- the merger reads
/// INPUT_REQUIRED prompt text from `status_update.status.message` instead
/// (see [`merge_events`]).
pub fn client_event_to_map(event: &A2aEvent) -> Value {
    match event {
        A2aEvent::Task { task } => serde_json::json!({ "task": task }),
        A2aEvent::Message { message } => serde_json::json!({ "message": message }),
        A2aEvent::StatusUpdate { event: ev } => {
            let mut su = serde_json::Map::new();
            insert_non_blank(&mut su, "task_id", ev.get("taskId"));
            insert_non_blank(&mut su, "context_id", ev.get("contextId"));
            if let Some(status) = ev.get("status") {
                su.insert("status".to_string(), status.clone());
            }
            let final_state = ev
                .get("status")
                .and_then(|s| s.get("state"))
                .and_then(|v| v.as_str())
                .map(is_terminal_state)
                .unwrap_or(false);
            su.insert("final".to_string(), Value::Bool(final_state));
            insert_non_empty_meta(&mut su, ev.get("metadata"));
            serde_json::json!({ "status_update": Value::Object(su) })
        }
        A2aEvent::ArtifactUpdate { event: ev } => {
            let mut au = serde_json::Map::new();
            insert_non_blank(&mut au, "task_id", ev.get("taskId"));
            insert_non_blank(&mut au, "context_id", ev.get("contextId"));
            if let Some(artifact) = ev.get("artifact") {
                if !artifact.is_null() {
                    au.insert("artifact".to_string(), artifact.clone());
                }
            }
            let last_chunk = ev.get("lastChunk").and_then(|v| v.as_bool()).unwrap_or(false);
            au.insert("final".to_string(), Value::Bool(last_chunk));
            insert_non_empty_meta(&mut au, ev.get("metadata"));
            serde_json::json!({ "artifact_update": Value::Object(au) })
        }
    }
}

/// Insert `value` (a string) under `key` only if it's a non-blank string.
fn insert_non_blank(map: &mut serde_json::Map<String, Value>, key: &str, value: Option<&Value>) {
    if let Some(v) = value {
        if let Some(s) = v.as_str() {
            if !s.trim().is_empty() {
                map.insert(key.to_string(), Value::String(s.to_string()));
            }
        }
    }
}

/// Insert `metadata` under `"metadata"` only if it's a non-empty JSON object.
fn insert_non_empty_meta(map: &mut serde_json::Map<String, Value>, metadata: Option<&Value>) {
    if let Some(meta) = metadata {
        if !meta.is_null() && meta.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
            map.insert("metadata".to_string(), meta.clone());
        }
    }
}

// --- task 1.5 batch C: structured event merge (A2aEventResultMerger equivalent) ---

/// Merge a batch of streamed [`A2aEvent`]s into a structured result map.
/// Mirrors Java `A2aEventResultMerger.merge` (508 lines), simplified to the
/// fields the host consumes:
/// `{task_id?, status, result_type?, output?, metadata?, event_kind?}`.
///
/// Dispatch (Java 4-way, adapted to a single ordered pass):
/// 1. artifact-aware: terminal/final `ArtifactUpdate` text is accumulated into
///    `output` with NO separator (matches Java `appendArtifactText`);
/// 2. input-required: a final `INPUT_REQUIRED` status keeps the prompt text
///    from `status.message` as `output` (status = `input_required`);
/// 3. generic text: a terminal `Task` re-scans its artifacts for a final
///    non-`_chunk` text; a standalone `Message` supplies the text;
/// 4. display-status noise: `▶ 调用 ...` progress markers with no body are
///    dropped (Java `isDisplayStatusNoise`).
///
/// `status` is lowercased from the LF SDK SCREAMING_SNAKE state
/// (`TASK_STATE_COMPLETED` -> `completed`); `result_type` is the terminal
/// artifact id (`nav_result` / `pc_result` / `error` / ...).
pub fn merge_events(events: &[A2aEvent]) -> Value {
    let mut task_id: Option<String> = None;
    let mut final_state: Option<String> = None;
    let mut output = String::new();
    let mut result_type: Option<String> = None;
    let mut event_kind: Option<String> = None;
    let mut metadata: Option<Value> = None;

    for ev in events {
        match ev {
            A2aEvent::Task { task } => {
                if let Some(id) = non_blank_str(task.get("id")) {
                    task_id = Some(id);
                }
                if let Some(state) = task.get("status").and_then(|s| s.get("state")).and_then(|v| v.as_str()) {
                    final_state = Some(state.to_string());
                    if is_terminal_state(state) {
                        if let Some(arts) = task.get("artifacts").and_then(|v| v.as_array()) {
                            for a in arts {
                                if let Some((aid, text)) = extract_artifact_text(a) {
                                    if !aid.ends_with("_chunk") && !is_display_status_noise(&text) {
                                        output = text;
                                        result_type = Some(aid);
                                    }
                                }
                            }
                        }
                    }
                }
                event_kind = Some("task".to_string());
            }
            A2aEvent::StatusUpdate { event: ev } => {
                if let Some(id) = non_blank_str(ev.get("taskId")) {
                    task_id = Some(id);
                }
                if let Some(state) = ev.get("status").and_then(|s| s.get("state")).and_then(|v| v.as_str()) {
                    final_state = Some(state.to_string());
                    if state == "TASK_STATE_INPUT_REQUIRED" {
                        if let Some(msg) = ev.get("status").and_then(|s| s.get("message")) {
                            if let Some(text) = extract_all_text(msg) {
                                if !text.trim().is_empty() {
                                    output = text;
                                }
                            }
                        }
                    }
                }
                if let Some(meta) = ev.get("metadata") {
                    if !meta.is_null() && meta.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
                        metadata = Some(meta.clone());
                    }
                }
                event_kind = Some("status_update".to_string());
            }
            A2aEvent::ArtifactUpdate { event: ev } => {
                if let Some(id) = non_blank_str(ev.get("taskId")) {
                    task_id = Some(id);
                }
                if let Some(artifact) = ev.get("artifact") {
                    if let Some((aid, text)) = extract_artifact_text(artifact) {
                        if !aid.ends_with("_chunk") && !is_display_status_noise(&text) {
                            // appendArtifactText: NO separator between chunks.
                            output.push_str(&text);
                            result_type = Some(aid);
                        }
                    }
                }
                if let Some(meta) = ev.get("metadata") {
                    if !meta.is_null() && meta.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
                        metadata = Some(meta.clone());
                    }
                }
                event_kind = Some("artifact_update".to_string());
            }
            A2aEvent::Message { message } => {
                if let Some(text) = extract_all_text(message) {
                    if !text.trim().is_empty() {
                        output = text;
                    }
                }
                event_kind = Some("message".to_string());
            }
        }
    }

    let status = final_state
        .as_deref()
        .map(state_to_status)
        .unwrap_or_else(|| if output.is_empty() { "unknown" } else { "completed" });

    let mut result = serde_json::Map::new();
    if let Some(id) = task_id {
        result.insert("task_id".to_string(), Value::String(id));
    }
    result.insert("status".to_string(), Value::String(status.to_string()));
    if let Some(rt) = result_type {
        result.insert("result_type".to_string(), Value::String(rt));
    }
    if !output.is_empty() {
        result.insert("output".to_string(), Value::String(output));
    }
    if let Some(meta) = metadata {
        result.insert("metadata".to_string(), meta);
    }
    if let Some(kind) = event_kind {
        result.insert("event_kind".to_string(), Value::String(kind));
    }
    Value::Object(result)
}

/// Return the value as an owned non-blank `String`, or `None`.
fn non_blank_str(v: Option<&Value>) -> Option<String> {
    v.and_then(|x| x.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
}

/// Map an LF SDK SCREAMING_SNAKE `TaskState` to a lowercase status string.
fn state_to_status(state: &str) -> &'static str {
    match state {
        "TASK_STATE_COMPLETED" => "completed",
        "TASK_STATE_FAILED" => "failed",
        "TASK_STATE_CANCELED" => "canceled",
        "TASK_STATE_REJECTED" => "rejected",
        "TASK_STATE_INPUT_REQUIRED" => "input_required",
        "TASK_STATE_AUTH_REQUIRED" => "auth_required",
        "TASK_STATE_WORKING" => "working",
        "TASK_STATE_SUBMITTED" => "submitted",
        _ => "unknown",
    }
}

/// Extract `(artifact_id, concatenated_text)` from an artifact object.
/// Concatenates ALL text parts (mirrors Java `extractTextFromParts`, vs the
/// old Rust [`first_text_part`] which only took the first).
fn extract_artifact_text(artifact: &Value) -> Option<(String, String)> {
    let aid = artifact
        .get("artifactId")
        .or_else(|| artifact.get("artifact_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let text = extract_all_text(artifact)?;
    Some((aid, text))
}

/// Extract and concatenate ALL text parts from an object with a `parts` array.
/// Mirrors Java `extractTextFromParts` (every part, not just the first).
fn extract_all_text(obj: &Value) -> Option<String> {
    let parts = obj.get("parts").and_then(|v| v.as_array())?;
    let mut buf = String::new();
    for p in parts {
        if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
            buf.push_str(t);
        }
    }
    if buf.is_empty() {
        None
    } else {
        Some(buf)
    }
}

/// Display-status noise filter: drop `▶ 调用 ...` progress markers that carry
/// no real body. Mirrors Java `A2aEventResultMerger.isDisplayStatusNoise`.
fn is_display_status_noise(text: &str) -> bool {
    let trimmed = text.trim();
    let after = trimmed
        .strip_prefix("▶ 调用")
        .or_else(|| trimmed.strip_prefix("▶调用"));
    match after {
        Some(rest) => rest.trim().is_empty(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn build_request_user_text_message() {
        let inputs = json!({ "query": "hello", "conversation_id": "ctx-1" });
        let req = build_send_message_request(&inputs).unwrap();
        assert_eq!(req.message.role, Role::User);
        assert_eq!(req.message.context_id.as_deref(), Some("ctx-1"));
        assert_eq!(req.message.parts.len(), 1);
        assert_eq!(req.message.parts[0].as_text(), Some("hello"));
        assert!(!req.message.message_id.is_empty());
    }

    #[test]
    fn build_request_falls_back_to_sessionid() {
        let inputs = json!({ "query": "hi", "sessionId": "s-1" });
        let req = build_send_message_request(&inputs).unwrap();
        assert_eq!(req.message.context_id.as_deref(), Some("s-1"));
    }

    #[test]
    fn build_request_missing_query_errors() {
        let inputs = json!({ "conversation_id": "ctx-1" });
        assert!(build_send_message_request(&inputs).is_err());
    }

    #[test]
    fn collect_final_text_filters_chunks_and_keeps_result() {
        let events = vec![
            artifact_update("nav_chunk", "partial "),
            artifact_update("nav_chunk", "token"),
            artifact_update("nav_result", "final answer"),
        ];
        assert_eq!(collect_final_text(&events), "final answer");
    }

    #[test]
    fn collect_final_text_terminal_task_rescans_artifacts() {
        let events = vec![
            artifact_update("nav_chunk", "partial"),
            A2aEvent::Task {
                task: json!({
                    "status": { "state": "TASK_STATE_COMPLETED" },
                    "artifacts": [
                        { "artifactId": "nav_chunk", "parts": [{"text": "x"}] },
                        { "artifactId": "nav_result", "parts": [{"text": "the answer"}] }
                    ]
                }),
            },
        ];
        assert_eq!(collect_final_text(&events), "the answer");
    }

    #[test]
    fn collect_final_text_message_response() {
        let events = vec![A2aEvent::Message {
            message: json!({ "parts": [ { "kind": "text", "text": "direct reply" } ] }),
        }];
        assert_eq!(collect_final_text(&events), "direct reply");
    }

    /// SPIKE (D4): confirm LF SDK serialization shapes vs Java's expected
    /// normalized map, and confirm the `is_terminal_state` lowercase-match bug.
    /// Prints actual JSON with --nocapture so field alignment is visible.
    #[test]
    fn spike_lf_sdk_field_alignment() {
        use a2a::{
            Artifact, StreamResponse, Task, TaskArtifactUpdateEvent, TaskState, TaskStatus,
            TaskStatusUpdateEvent,
        };

        // 1. TaskState serializes to SCREAMING_SNAKE_CASE (types.rs:108-122).
        let completed = serde_json::to_value(TaskState::Completed).unwrap();
        assert_eq!(completed, json!("TASK_STATE_COMPLETED"));
        // LF SDK is_terminal() = Completed|Failed|Canceled|Rejected (NOT InputRequired).
        assert!(TaskState::Completed.is_terminal());
        assert!(!TaskState::InputRequired.is_terminal());

        // 2. is_terminal_state now matches LF SDK's SCREAMING_SNAKE serialization
        //    (fixed in 1.6: was lowercase-match, never fired for real LF Tasks).
        //    Verify all 4 terminal states serialize to the matched form, and
        //    non-terminal states (Working/InputRequired) don't match.
        assert_eq!(
            serde_json::to_value(TaskState::Canceled).unwrap(),
            json!("TASK_STATE_CANCELED")
        );
        assert!(is_terminal_state("TASK_STATE_COMPLETED"));
        assert!(is_terminal_state("TASK_STATE_FAILED"));
        assert!(is_terminal_state("TASK_STATE_CANCELED"));
        assert!(is_terminal_state("TASK_STATE_REJECTED"));
        assert!(!is_terminal_state("TASK_STATE_WORKING"));
        assert!(!is_terminal_state("TASK_STATE_INPUT_REQUIRED"));
        assert!(!is_terminal_state("completed")); // legacy lowercase no longer matches

        // 3. StreamResponse::StatusUpdate -> {"statusUpdate": {taskId, contextId, status}}
        let su = StreamResponse::StatusUpdate(TaskStatusUpdateEvent {
            task_id: "t1".into(),
            context_id: "c1".into(),
            status: TaskStatus {
                state: TaskState::Working,
                message: None,
                timestamp: None,
            },
            metadata: None,
        });
        let suv = serde_json::to_value(&su).unwrap();
        eprintln!("[spike] StreamResponse::StatusUpdate = {suv}");
        assert_eq!(suv["statusUpdate"]["taskId"], "t1");
        assert_eq!(suv["statusUpdate"]["contextId"], "c1");
        assert_eq!(suv["statusUpdate"]["status"]["state"], "TASK_STATE_WORKING");
        // Java A2aClientSpecMapper.clientEventToMap expects
        //   {status_update:{task_id,context_id,status,final}}
        // -> MISMATCH: statusUpdate vs status_update, taskId vs task_id, no `final`.

        // 4. A2aEvent::StatusUpdate (openjiuwen wrapper, tag="kind", field="event")
        let ev = A2aEvent::StatusUpdate {
            event: serde_json::to_value(&TaskStatusUpdateEvent {
                task_id: "t1".into(),
                context_id: "c1".into(),
                status: TaskStatus {
                    state: TaskState::Completed,
                    message: None,
                    timestamp: None,
                },
                metadata: None,
            })
            .unwrap(),
        };
        let evj = serde_json::to_value(&ev).unwrap();
        eprintln!("[spike] A2aEvent::StatusUpdate = {evj}");
        assert_eq!(evj["kind"], "StatusUpdate");
        assert_eq!(evj["event"]["taskId"], "t1");
        assert_eq!(evj["event"]["status"]["state"], "TASK_STATE_COMPLETED");

        // 5. Task serialization (print to confirm field names: id? taskId? contextId?)
        let task = Task {
            id: "t1".into(),
            context_id: "c1".into(),
            status: TaskStatus {
                state: TaskState::Completed,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        let tv = serde_json::to_value(&task).unwrap();
        eprintln!("[spike] Task = {tv}");
        // Java A2aClientTaskSupport.extractTaskId reads task.id / task.task_id.

        // 6. ArtifactUpdate -> {"artifactUpdate": {taskId, contextId, artifact, lastChunk?}}
        let au = StreamResponse::ArtifactUpdate(TaskArtifactUpdateEvent {
            task_id: "t1".into(),
            context_id: "c1".into(),
            artifact: Artifact {
                artifact_id: "nav_result".into(),
                name: None,
                description: None,
                parts: vec![Part::text("final answer")],
                metadata: None,
                extensions: None,
            },
            append: None,
            last_chunk: Some(true),
            metadata: None,
        });
        let auv = serde_json::to_value(&au).unwrap();
        eprintln!("[spike] StreamResponse::ArtifactUpdate = {auv}");
        assert_eq!(auv["artifactUpdate"]["taskId"], "t1");
        assert_eq!(auv["artifactUpdate"]["lastChunk"], true);
        assert_eq!(auv["artifactUpdate"]["artifact"]["artifactId"], "nav_result");
    }

    // ---- task 1.5 batch A: URL normalization / terminal / task id / kind ----

    fn task_event(state: &str) -> A2aEvent {
        A2aEvent::Task {
            task: json!({
                "id": "t1",
                "contextId": "c1",
                "status": {"state": state}
            }),
        }
    }

    fn status_update_event(state: &str) -> A2aEvent {
        A2aEvent::StatusUpdate {
            event: json!({
                "taskId": "t1",
                "contextId": "c1",
                "status": {"state": state}
            }),
        }
    }

    fn artifact_update_event(task_id: &str, last_chunk: bool) -> A2aEvent {
        A2aEvent::ArtifactUpdate {
            event: json!({
                "taskId": task_id,
                "contextId": "c1",
                "artifact": {"artifactId": "a1", "parts": [{"type": "text", "text": "x"}]},
                "lastChunk": last_chunk
            }),
        }
    }

    #[test]
    fn normalize_json_rpc_url_appends_path() {
        assert_eq!(normalize_json_rpc_url("http://h:8080"), "http://h:8080/a2a/jsonrpc");
        assert_eq!(normalize_json_rpc_url("http://h:8080/"), "http://h:8080/a2a/jsonrpc");
        assert_eq!(
            normalize_json_rpc_url("http://h:8080/a2a/jsonrpc"),
            "http://h:8080/a2a/jsonrpc"
        );
        assert_eq!(
            normalize_json_rpc_url("http://h:8080/.well-known/agent-card.json"),
            "http://h:8080/a2a/jsonrpc"
        );
        assert_eq!(
            normalize_json_rpc_url("http://h:8080/a2a/jsonrpc/"),
            "http://h:8080/a2a/jsonrpc"
        );
    }

    #[test]
    fn strip_json_rpc_path_returns_base() {
        assert_eq!(strip_json_rpc_path("http://h:8080/a2a/jsonrpc"), "http://h:8080");
        assert_eq!(strip_json_rpc_path("http://h:8080/a2a/jsonrpc/"), "http://h:8080");
        assert_eq!(strip_json_rpc_path("http://h:8080"), "http://h:8080");
    }

    #[test]
    fn resolve_service_base_url_from_interfaces() {
        let card = json!({
            "supportedInterfaces": [{"url": "http://h:8080/a2a/jsonrpc"}]
        });
        assert_eq!(resolve_service_base_url(&card).unwrap(), "http://h:8080");
        let card2 = json!({"supportedInterfaces": [{"url": "  "}]});
        assert!(resolve_service_base_url(&card2).is_err());
        let card3 = json!({});
        assert!(resolve_service_base_url(&card3).is_err());
    }

    #[test]
    fn is_terminal_task_matches_lf_sdk_screaming_snake() {
        assert!(is_terminal_task(&json!({"status": {"state": "TASK_STATE_COMPLETED"}})));
        assert!(is_terminal_task(&json!({"status": {"state": "TASK_STATE_FAILED"}})));
        assert!(is_terminal_task(&json!({"status": {"state": "TASK_STATE_CANCELED"}})));
        assert!(is_terminal_task(&json!({"status": {"state": "TASK_STATE_REJECTED"}})));
        assert!(!is_terminal_task(&json!({"status": {"state": "TASK_STATE_WORKING"}})));
        assert!(!is_terminal_task(&json!({"status": {"state": "TASK_STATE_INPUT_REQUIRED"}})));
        assert!(!is_terminal_task(&json!({"status": {"state": "completed"}})));
        assert!(!is_terminal_task(&json!({})));
    }

    #[test]
    fn is_terminal_client_event_per_variant() {
        assert!(is_terminal_client_event(&task_event("TASK_STATE_COMPLETED")));
        assert!(!is_terminal_client_event(&task_event("TASK_STATE_WORKING")));
        assert!(is_terminal_client_event(&status_update_event("TASK_STATE_FAILED")));
        assert!(!is_terminal_client_event(&status_update_event("TASK_STATE_INPUT_REQUIRED")));
        assert!(is_terminal_client_event(&artifact_update_event("t1", true)));
        assert!(!is_terminal_client_event(&artifact_update_event("t1", false)));
        assert!(!is_terminal_client_event(&A2aEvent::Message { message: json!({}) }));
    }

    #[test]
    fn extract_task_id_per_variant() {
        assert_eq!(extract_task_id(&task_event("TASK_STATE_WORKING")).as_deref(), Some("t1"));
        assert_eq!(
            extract_task_id(&status_update_event("TASK_STATE_WORKING")).as_deref(),
            Some("t1")
        );
        assert_eq!(
            extract_task_id(&artifact_update_event("t9", true)).as_deref(),
            Some("t9")
        );
        assert_eq!(extract_task_id(&A2aEvent::Message { message: json!({}) }), None);
    }

    #[test]
    fn extract_task_id_from_map_multi_path() {
        assert_eq!(
            extract_task_id_from_map(&json!({"task": {"id": "t1"}})).as_deref(),
            Some("t1")
        );
        assert_eq!(
            extract_task_id_from_map(&json!({"task": {"task_id": "t2"}})).as_deref(),
            Some("t2")
        );
        assert_eq!(
            extract_task_id_from_map(&json!({"status_update": {"task_id": "t3"}})).as_deref(),
            Some("t3")
        );
        assert_eq!(
            extract_task_id_from_map(&json!({"artifact_update": {"task_id": "t4"}})).as_deref(),
            Some("t4")
        );
        assert_eq!(extract_task_id_from_map(&json!({"task": {"id": "  "}})), None);
        assert_eq!(extract_task_id_from_map(&json!({})), None);
    }

    #[test]
    fn describe_event_and_mapped_kind() {
        assert_eq!(describe_event_kind(&task_event("TASK_STATE_WORKING")), "task");
        assert_eq!(
            describe_event_kind(&status_update_event("TASK_STATE_WORKING")),
            "status_update"
        );
        assert_eq!(
            describe_event_kind(&artifact_update_event("t1", false)),
            "artifact_update"
        );
        assert_eq!(
            describe_event_kind(&A2aEvent::Message { message: json!({}) }),
            "message"
        );
        assert_eq!(describe_mapped_event_kind(&json!({"task": {}})), "task");
        assert_eq!(describe_mapped_event_kind(&json!({"status_update": {}})), "status_update");
        assert_eq!(
            describe_mapped_event_kind(&json!({"artifact_update": {}})),
            "artifact_update"
        );
        assert_eq!(describe_mapped_event_kind(&json!({"message": {}})), "message");
        assert_eq!(describe_mapped_event_kind(&json!({})), "empty");
        assert_eq!(describe_mapped_event_kind(&json!({"weird": {}})), "weird");
    }

    // ---- task 1.5 batch B: AgentCard / event->Map / Map->Message ----

    #[test]
    fn client_event_to_map_task_and_message() {
        let task_ev = A2aEvent::Task {
            task: json!({"id": "t1", "status": {"state": "TASK_STATE_COMPLETED"}}),
        };
        assert_eq!(
            client_event_to_map(&task_ev),
            json!({"task": {"id": "t1", "status": {"state": "TASK_STATE_COMPLETED"}}})
        );
        let msg_ev = A2aEvent::Message {
            message: json!({"role": "agent", "parts": [{"type": "text", "text": "hi"}]}),
        };
        assert_eq!(
            client_event_to_map(&msg_ev),
            json!({"message": {"role": "agent", "parts": [{"type": "text", "text": "hi"}]}})
        );
    }

    #[test]
    fn client_event_to_map_status_update_input_required_not_final() {
        let ev = A2aEvent::StatusUpdate {
            event: json!({
                "taskId": "t1",
                "contextId": "c1",
                "status": {"state": "TASK_STATE_INPUT_REQUIRED", "message": {"parts": [{"type": "text", "text": "need input"}]}},
                "metadata": {"k": "v"}
            }),
        };
        let m = client_event_to_map(&ev);
        assert_eq!(m["status_update"]["task_id"].as_str(), Some("t1"));
        assert_eq!(m["status_update"]["context_id"].as_str(), Some("c1"));
        assert_eq!(
            m["status_update"]["status"]["state"].as_str(),
            Some("TASK_STATE_INPUT_REQUIRED")
        );
        // INPUT_REQUIRED is NOT terminal -> final=false
        assert_eq!(m["status_update"]["final"].as_bool(), Some(false));
        assert_eq!(m["status_update"]["metadata"]["k"].as_str(), Some("v"));
        // no dual task payload (Rust carries no full Task on StatusUpdate)
        assert!(m.get("task").is_none());
    }

    #[test]
    fn client_event_to_map_status_update_completed_is_final() {
        let ev = A2aEvent::StatusUpdate {
            event: json!({"taskId": "t1", "status": {"state": "TASK_STATE_COMPLETED"}}),
        };
        let m = client_event_to_map(&ev);
        assert_eq!(m["status_update"]["final"].as_bool(), Some(true));
        assert!(m["status_update"].get("metadata").is_none());
    }

    #[test]
    fn client_event_to_map_artifact_update() {
        let ev = A2aEvent::ArtifactUpdate {
            event: json!({
                "taskId": "t1",
                "contextId": "c1",
                "artifact": {"artifactId": "nav_result", "parts": [{"type": "text", "text": "final"}]},
                "lastChunk": true
            }),
        };
        let m = client_event_to_map(&ev);
        assert_eq!(m["artifact_update"]["task_id"].as_str(), Some("t1"));
        assert_eq!(
            m["artifact_update"]["artifact"]["artifactId"].as_str(),
            Some("nav_result")
        );
        assert_eq!(m["artifact_update"]["final"].as_bool(), Some(true));
        let ev2 = A2aEvent::ArtifactUpdate {
            event: json!({"taskId": "t2", "artifact": {"artifactId": "x"}}),
        };
        assert_eq!(
            client_event_to_map(&ev2)["artifact_update"]["final"].as_bool(),
            Some(false)
        );
    }

    #[test]
    fn to_message_parses_role_parts_and_ids() {
        let m = to_message(&json!({
            "role": "agent",
            "parts": [{"text": "hello"}, {"kind": "data", "data": "x"}, {"text": "world"}],
            "message_id": "m1",
            "context_id": "c1",
            "task_id": "t1",
            "metadata": {"src": "test"}
        }))
        .unwrap();
        assert!(matches!(m.role, Role::Agent));
        assert_eq!(m.message_id.as_str(), "m1");
        assert_eq!(m.context_id.as_deref(), Some("c1"));
        assert_eq!(m.task_id.as_deref(), Some("t1"));
        assert_eq!(m.parts.len(), 2);
        assert_eq!(
            m.metadata.as_ref().and_then(|md| md.get("src")).and_then(|v| v.as_str()),
            Some("test")
        );
    }

    #[test]
    fn to_message_defaults_user_role_and_drops_empty_meta() {
        let m = to_message(&json!({"parts": [{"text": "x"}]})).unwrap();
        assert!(matches!(m.role, Role::User));
        assert!(m.metadata.is_none());
    }

    #[test]
    fn agent_card_roundtrip_through_map() {
        let card_json = json!({
            "name": "nav",
            "description": "nav agent",
            "version": "1.0",
            "supportedInterfaces": [{"url": "http://h:8080/a2a/jsonrpc", "protocolBinding": "HTTP+JSON", "protocolVersion": "1.0"}],
            "capabilities": {"streaming": true},
            "defaultInputModes": ["text"],
            "defaultOutputModes": ["text"],
            "skills": [{"id": "s1", "name": "nav skill", "description": "nav skill desc", "tags": []}]
        });
        let card = to_agent_card(&card_json).unwrap();
        let round = from_agent_card(&card);
        assert_eq!(round["name"].as_str(), Some("nav"));
        assert_eq!(
            round["supportedInterfaces"][0]["url"].as_str(),
            Some("http://h:8080/a2a/jsonrpc")
        );
        let card2 = to_agent_card(&round).unwrap();
        assert_eq!(card2.name.as_str(), "nav");
    }

    // ---- task 1.5 batch C: structured merge ----

    fn artifact_update_with(task_id: &str, aid: &str, text: &str, last_chunk: bool) -> A2aEvent {
        A2aEvent::ArtifactUpdate {
            event: json!({
                "taskId": task_id,
                "artifact": {"artifactId": aid, "parts": [{"type": "text", "text": text}]},
                "lastChunk": last_chunk
            }),
        }
    }

    #[test]
    fn merge_completed_task_with_artifact() {
        let events = vec![
            artifact_update_with("t1", "nav_chunk", "partial", false),
            artifact_update_with("t1", "nav_result", "final answer", true),
            A2aEvent::Task {
                task: json!({
                    "id": "t1",
                    "status": {"state": "TASK_STATE_COMPLETED"},
                    "artifacts": [{"artifactId": "nav_result", "parts": [{"type": "text", "text": "final answer"}]}]
                }),
            },
        ];
        let m = merge_events(&events);
        assert_eq!(m["task_id"].as_str(), Some("t1"));
        assert_eq!(m["status"].as_str(), Some("completed"));
        assert_eq!(m["result_type"].as_str(), Some("nav_result"));
        assert_eq!(m["output"].as_str(), Some("final answer"));
        assert_eq!(m["event_kind"].as_str(), Some("task"));
    }

    #[test]
    fn merge_input_required_keeps_prompt_text() {
        let events = vec![A2aEvent::StatusUpdate {
            event: json!({
                "taskId": "t2",
                "status": {
                    "state": "TASK_STATE_INPUT_REQUIRED",
                    "message": {"parts": [{"type": "text", "text": "please provide credentials"}]}
                }
            }),
        }];
        let m = merge_events(&events);
        assert_eq!(m["status"].as_str(), Some("input_required"));
        assert_eq!(m["output"].as_str(), Some("please provide credentials"));
        assert_eq!(m["task_id"].as_str(), Some("t2"));
    }

    #[test]
    fn merge_artifact_accumulation_no_separator() {
        let events = vec![
            artifact_update_with("t3", "nav_result", "hello ", false),
            artifact_update_with("t3", "nav_result", "world", true),
        ];
        let m = merge_events(&events);
        assert_eq!(m["output"].as_str(), Some("hello world"));
        assert_eq!(m["result_type"].as_str(), Some("nav_result"));
    }

    #[test]
    fn merge_display_status_noise_filtered() {
        // "▶ 调用" with no body -> noise, filtered out (no output, no result_type)
        let events = vec![artifact_update_with("t4", "nav_result", "▶ 调用", true)];
        let m = merge_events(&events);
        assert!(m.get("output").is_none());
        // "▶ 调用 nav tool" has a body -> NOT noise, kept
        let events2 = vec![artifact_update_with("t4", "nav_result", "▶ 调用 nav tool", true)];
        let m2 = merge_events(&events2);
        assert_eq!(m2["output"].as_str(), Some("▶ 调用 nav tool"));
    }

    #[test]
    fn merge_chunk_artifacts_filtered() {
        let events = vec![
            artifact_update_with("t5", "nav_chunk", "token", false),
            artifact_update_with("t5", "nav_chunk", "more", false),
        ];
        let m = merge_events(&events);
        assert!(m.get("output").is_none());
        assert!(m.get("result_type").is_none());
    }

    #[test]
    fn merge_message_fallback() {
        let events = vec![A2aEvent::Message {
            message: json!({"role": "agent", "parts": [{"type": "text", "text": "standalone reply"}]}),
        }];
        let m = merge_events(&events);
        assert_eq!(m["output"].as_str(), Some("standalone reply"));
        assert_eq!(m["status"].as_str(), Some("completed"));
        assert_eq!(m["event_kind"].as_str(), Some("message"));
    }

    fn artifact_update(id: &str, text: &str) -> A2aEvent {
        A2aEvent::ArtifactUpdate {
            event: json!({
                "artifact": {
                    "artifactId": id,
                    "parts": [ { "kind": "text", "text": text } ]
                }
            }),
        }
    }
}
