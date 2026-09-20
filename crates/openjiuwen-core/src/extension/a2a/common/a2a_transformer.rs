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
use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::schema::pending_remote_delegation_keys::PendingRemoteDelegationKeys;
use crate::extension::a2a::client::merge::a2a_merge_tool_gate::has_gated_metadata;
use crate::extension::a2a::common::a2a_map_utils::{
    extract_text_from_parts, first_non_blank, map_or_empty, string_or_none,
};
use crate::extension::a2a::common::a2a_task_state::{
    extract_state, is_terminal_state, to_ojw_status,
};
use crate::extension::a2a::A2aEvent;

/// Private carrier used by `A2aRemoteClient` so the message logged as
/// SA-outbound and the message rebuilt by the transport have the same id.
/// It is reserved and never enters wire metadata.
pub(crate) const PREPARED_MESSAGE_ID_KEY: &str = "__a2a_prepared_message_id";

/// Build an A2A [`SendMessageRequest`] from host-side inputs.
///
/// Reads `query` (required) and resolves `context_id` from `sessionId` /
/// `conversation_id`,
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

    // Java `A2ATransformer.toA2aRequest`: `text = firstNonNull(query,
    // message)` — when neither is present the message still goes out with an
    // EMPTY parts list (legal per protocol); it never errors on a missing
    // query. Rust keeps the pre-existing `subtask` / `question` aliases the
    // demo rails emit (native OpenAI-style tool_calls carry `subtask` only)
    // and mirrors the empty-parts fallback instead of the old ParamError.
    let text = obj
        .get("query")
        .or_else(|| obj.get("message"))
        .or_else(|| obj.get("subtask"))
        .or_else(|| obj.get("question"))
        .and_then(|v| scalar_to_string(Some(v))); // null → absent (Java map.get → null)

    let context_id = resolve_outbound_context_id(obj);

    // Message::new generates a fresh message_id (uuid) — matches Python's
    // uuid4().hex.
    let mut message = match text {
        Some(t) => Message::new(Role::User, vec![Part::text(t)]),
        None => Message::new(Role::User, Vec::new()),
    };
    if let Some(message_id) = non_blank_value(obj.get(PREPARED_MESSAGE_ID_KEY)) {
        message.message_id = message_id;
    }
    if let Some(cid) = context_id {
        message.context_id = Some(cid.to_string());
    }
    if let Some(task_id) = non_blank_value(obj.get("task_id")) {
        message.task_id = Some(task_id);
    }

    // Java flattens explicit `inputs.metadata` into the wire metadata object;
    // it does not preserve a nested `metadata.metadata` entry.
    if let Value::Object(metadata) = collect_message_metadata(inputs) {
        if !metadata.is_empty() {
            message.metadata = Some(metadata.into_iter().collect::<HashMap<String, Value>>());
        }
    }

    Ok(SendMessageRequest {
        message,
        configuration: None,
        metadata: None,
        tenant: None,
    })
}

/// Resolve the outbound A2A context id using the same delegate-child rule as
/// Java `A2ATransformer.resolveOutboundContextId`.
///
/// A delegated child session (`<parent>:delegate:<agent>`) must win over a
/// plain cloud/session id. If both ids are delegated, `sessionId` is the
/// runtime child session and therefore wins.
fn resolve_outbound_context_id(obj: &serde_json::Map<String, Value>) -> Option<String> {
    let conversation_id = non_blank_value(obj.get("conversation_id"));
    let session_id = non_blank_value(obj.get("sessionId"));
    let session_delegate = contains_delegate_infix(session_id.as_deref());
    let conversation_delegate = contains_delegate_infix(conversation_id.as_deref());

    match (session_delegate, conversation_delegate) {
        (true, true) | (true, false) => session_id,
        (false, true) => conversation_id,
        (false, false) => session_id.or(conversation_id),
    }
}

fn contains_delegate_infix(value: Option<&str>) -> bool {
    value.is_some_and(|text| text.contains(PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX))
}

/// `String.valueOf` for a wire value: strings pass through (blank kept —
/// Java's `firstNonNull` does not blank-filter), JSON null → absent, other
/// scalars stringify. Mirrors Java `String.valueOf(Object)` on the text
/// probe.
fn scalar_to_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Null) | None => None,
        Some(other) => Some(other.to_string()),
    }
}

/// Convert a JSON scalar to the string form Java's `String.valueOf` exposes
/// at this protocol boundary, while treating null/blank values as absent.
fn non_blank_value(value: Option<&Value>) -> Option<String> {
    let value = value?;
    if value.is_null() {
        return None;
    }
    let text = value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string());
    (!text.trim().is_empty()).then_some(text)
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

// ===========================================================================
// Chunk H-2: input-direction sink of Java `A2ATransformer.toA2aRequest` +
// `fromA2aMessage`. These produce/consume wire-map JSON (`{"message":...}`
// / `{query, sessionId, conversation_id, task_id, metadata, ...}`), so they
// operate on `&Value` directly. Reached via `a2a_native_build_send_message_
// request` / `a2a_native_from_a2a_message`.
// ===========================================================================

/// Reserved openjiuwen input keys that must NOT be copied into A2A message
/// metadata. Mirrors Java `isReservedInputKey`.
fn is_reserved_input_key(key: &str) -> bool {
    matches!(
        key,
        "query"
            | "question"
            | "sessionId"
            | "conversation_id"
            | "task_id"
            | "metadata"
            | PREPARED_MESSAGE_ID_KEY
    )
}

/// Prepare the exact SDK message used for SA-outbound logging and stamp its
/// generated id back into the transport input. `LfA2aClient` subsequently
/// rebuilds the request from that input and therefore sends the same message
/// id instead of generating a second one.
pub(crate) fn prepare_outbound_message(inputs: &mut Value) -> Result<Value, BaseError> {
    let obj = inputs.as_object_mut().ok_or_else(|| {
        build_error(
            StatusCode::ParamError,
            "a2a request inputs must be a JSON object",
        )
    })?;
    obj.entry(PREPARED_MESSAGE_ID_KEY.to_string())
        .or_insert_with(|| Value::String(uuid::Uuid::new_v4().simple().to_string()));
    let request = build_send_message_request(inputs)?;
    serde_json::to_value(request.message).map_err(|error| {
        build_error(
            StatusCode::ParamError,
            &format!("serialize outbound A2A message failed: {error}"),
        )
    })
}

/// Collect wire metadata for the outbound A2A `message.metadata` field.
/// Mirrors Java `collectMessageMetadata`. Explicit `inputs.metadata` is merged
/// first; remaining non-reserved, non-null input keys are copied so callers
/// can pass ad-hoc fields.
fn collect_message_metadata(inputs: &Value) -> Value {
    let mut metadata = serde_json::Map::new();
    if let Some(explicit) = inputs.get("metadata").and_then(|v| v.as_object()) {
        for (k, v) in explicit {
            if !v.is_null() {
                metadata.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(obj) = inputs.as_object() {
        for (key, value) in obj {
            if is_reserved_input_key(key) || value.is_null() {
                continue;
            }
            metadata.insert(key.clone(), value.clone());
        }
    }
    Value::Object(metadata)
}

/// Build the A2A `message/send` request wire-map from openjiuwen inputs.
/// Mirrors Java `A2ATransformer.toA2aRequest`. Produces
/// `{"message": {message_id, role:"ROLE_USER", context_id?, task_id?,
/// parts:[{text}], metadata?}}`.
pub fn build_send_message_request_map(inputs: &Value) -> Result<Value, BaseError> {
    let req = build_send_message_request(inputs)?;
    // Serialize the typed SendMessageRequest to a wire-map JSON Value (matches
    // the LF SDK serialize shape, which is the form Java's toA2aRequest emits).
    let value = serde_json::to_value(&req).map_err(|e| {
        build_error(
            StatusCode::ParamError,
            &format!("serialize send request failed: {e}"),
        )
    })?;
    Ok(value)
}

/// Convert an inbound A2A message wire-map to openjiuwen agent inputs.
/// Mirrors Java `A2ATransformer.fromA2aMessage`. Produces
/// `{query?, sessionId?, conversation_id?, task_id?, ...metadata}`.
pub fn from_a2a_message(message_map: &Value) -> Result<Value, BaseError> {
    let obj = match message_map.as_object() {
        Some(o) => o,
        None => {
            return Err(build_error(
                StatusCode::ParamError,
                "A2A message must be a map",
            ))
        }
    };
    let mut inputs = serde_json::Map::new();

    // query: parts text first, then metadata.query/question, then top-level.
    let mut query: Option<String> =
        extract_text_from_parts(obj.get("parts").unwrap_or(&Value::Null));
    if query.is_none() {
        if let Some(meta) = obj.get("metadata").and_then(|v| v.as_object()) {
            query = first_non_blank(&[
                string_or_none(meta.get("query").unwrap_or(&Value::Null)),
                string_or_none(meta.get("question").unwrap_or(&Value::Null)),
            ]);
        }
    }
    if query.is_none() {
        query = first_non_blank(&[
            string_or_none(obj.get("query").unwrap_or(&Value::Null)),
            string_or_none(obj.get("question").unwrap_or(&Value::Null)),
        ]);
    }
    if let Some(q) = query {
        inputs.insert("query".to_string(), Value::String(q));
    }

    // Java `if (contextId != null)` — only null skips; an empty-string context
    // id is still written into both keys (`String.valueOf` raw).
    if let Some(cid) = obj.get("context_id").filter(|v| !v.is_null()) {
        let text = match cid {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        inputs.insert("sessionId".to_string(), Value::String(text.clone()));
        inputs.insert("conversation_id".to_string(), Value::String(text));
    }
    if let Some(tid) = obj.get("task_id").filter(|v| !v.is_null()) {
        let text = match tid {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        inputs.insert("task_id".to_string(), Value::String(text));
    }
    // copy metadata entries (mirrors Java: every metadata key → inputs).
    if let Some(meta) = obj.get("metadata").and_then(|v| v.as_object()) {
        for (k, v) in meta {
            inputs.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::Object(inputs))
}

// ===========================================================================
// fromA2aResponse + normalize — mirrors Java `A2ATransformer` response path.
// ===========================================================================

/// Normalize a single artifact map to the openjiuwen result-artifact shape.
/// Mirrors Java `A2ATransformer.normalizeArtifact`.
fn normalize_artifact(artifact: &Value) -> Value {
    let empty = serde_json::Map::new();
    let obj = artifact.as_object().unwrap_or(&empty);
    let artifact_id = string_or_none(
        obj.get("artifact_id")
            .or_else(|| obj.get("artifactId"))
            .unwrap_or(&Value::Null),
    );
    let name = string_or_none(obj.get("name").unwrap_or(&Value::Null));
    let description = string_or_none(obj.get("description").unwrap_or(&Value::Null));
    let parts = match obj.get("parts") {
        Some(p) => normalize_parts(p),
        None => Value::Array(Vec::new()),
    };
    let metadata = map_or_empty(obj.get("metadata").unwrap_or(&Value::Null));
    serde_json::json!({
        "artifactId": artifact_id,
        "name": name,
        "description": description,
        "parts": parts,
        "metadata": metadata,
    })
}

/// Normalize a parts value: array of stringified-key objects.
/// Mirrors Java `A2ATransformer.normalizeParts`.
fn normalize_parts(raw_parts: &Value) -> Value {
    let parts = match raw_parts.as_array() {
        Some(arr) => arr,
        None => return Value::Array(Vec::new()),
    };
    let mut out = Vec::new();
    for part in parts {
        if part.is_object() {
            out.push(part.clone());
        }
    }
    Value::Array(out)
}

/// Normalize a list of artifacts. Mirrors Java `normalizeArtifacts`.
fn normalize_artifacts(raw_artifacts: &Value) -> Value {
    let arr = match raw_artifacts.as_array() {
        Some(a) => a,
        None => return Value::Array(Vec::new()),
    };
    let mut out = Vec::new();
    for artifact in arr {
        if artifact.is_object() {
            out.push(normalize_artifact(artifact));
        }
    }
    Value::Array(out)
}

/// Build an openjiuwen agent result map. Mirrors Java `buildAgentResult`.
fn build_agent_result(
    task_id: Option<String>,
    session_id: Option<String>,
    status: &str,
    artifacts: Value,
    metadata: Value,
) -> Value {
    let arts = match artifacts {
        Value::Array(_) => artifacts,
        _ => Value::Array(Vec::new()),
    };
    let meta = match metadata {
        Value::Object(_) => metadata,
        _ => Value::Object(serde_json::Map::new()),
    };
    serde_json::json!({
        "task_id": task_id,
        "sessionId": session_id,
        "status": status,
        "artifacts": arts,
        "metadata": meta,
    })
}

/// `resultFromStatusMessage`: if a status map carries a `message` with text
/// parts, build a message-result from it. Mirrors Java.
fn result_from_status_message(status: &Value) -> Option<Value> {
    let status_map = status.as_object()?;
    let message = status_map.get("message")?;
    let msg_map = message.as_object()?;
    let text = extract_text_from_parts(msg_map.get("parts").unwrap_or(&Value::Null));
    let has_gate_metadata = msg_map
        .get("metadata")
        .and_then(Value::as_object)
        .is_some_and(has_gated_metadata);
    // A gated message may intentionally have no display text: its metadata is
    // the park signal and must survive the merge for the host rail to arm.
    if text.as_deref().is_none_or(|value| value.trim().is_empty()) && !has_gate_metadata {
        return None;
    }
    Some(message_to_result(message))
}

/// `messageToResult`: turn an A2A message map into an openjiuwen result map.
/// Mirrors Java.
fn message_to_result(message: &Value) -> Value {
    let empty = serde_json::Map::new();
    let obj = message.as_object().unwrap_or(&empty);
    let task_id = string_or_none(
        obj.get("task_id")
            .or_else(|| obj.get("taskId"))
            .unwrap_or(&Value::Null),
    );
    let context_id = string_or_none(
        obj.get("context_id")
            .or_else(|| obj.get("contextId"))
            .unwrap_or(&Value::Null),
    );
    let parts = match obj.get("parts") {
        Some(p) => normalize_parts(p),
        None => Value::Array(Vec::new()),
    };
    let artifact = serde_json::json!({
        "artifactId": crate::extension::a2a::common::a2a_constants::MESSAGE_ARTIFACT_ID,
        "parts": parts,
        "metadata": Value::Object(serde_json::Map::new()),
    });
    let metadata = map_or_empty(obj.get("metadata").unwrap_or(&Value::Null));
    build_agent_result(
        task_id,
        context_id,
        "completed",
        Value::Array(vec![artifact]),
        metadata,
    )
}

/// `taskToResult`: turn an A2A task map into an openjiuwen result map.
/// Mirrors Java.
fn task_to_result(task: &Value) -> Value {
    let empty = serde_json::Map::new();
    let obj = task.as_object().unwrap_or(&empty);
    let id_val = obj
        .get("id")
        .or_else(|| obj.get("task_id"))
        .or_else(|| obj.get("taskId"))
        .unwrap_or(&Value::Null);
    let task_id = string_or_none(id_val);
    let context_id = string_or_none(
        obj.get("context_id")
            .or_else(|| obj.get("contextId"))
            .unwrap_or(&Value::Null),
    );
    let status_val = obj.get("status").unwrap_or(&Value::Null);
    let state = extract_state(status_val)
        .map(|s| s.to_string())
        .unwrap_or_default();
    let ojw_status = to_ojw_status(&state);
    let artifacts = normalize_artifacts(obj.get("artifacts").unwrap_or(&Value::Null));
    if let Some(arr) = artifacts.as_array() {
        if !arr.is_empty() {
            let metadata = map_or_empty(obj.get("metadata").unwrap_or(&Value::Null));
            return build_agent_result(task_id, context_id, ojw_status, artifacts, metadata);
        }
    }
    if let Some(from_status) = result_from_status_message(status_val) {
        // merge task_id / sessionId / status into the status-message result
        let mut merged = from_status;
        if let Some(m) = merged.as_object_mut() {
            if m.get("task_id").is_none_or(Value::is_null) {
                m.insert(
                    "task_id".to_string(),
                    task_id.clone().map_or(Value::Null, Value::String),
                );
            }
            if m.get("sessionId").is_none_or(Value::is_null) {
                m.insert(
                    "sessionId".to_string(),
                    context_id.clone().map_or(Value::Null, Value::String),
                );
            }
            m.insert("status".to_string(), Value::String(ojw_status.to_string()));
        }
        return merged;
    }
    let metadata = map_or_empty(obj.get("metadata").unwrap_or(&Value::Null));
    build_agent_result(task_id, context_id, ojw_status, artifacts, metadata)
}

/// `A2ATransformer.fromA2aResponse(Map)`: convert a raw A2A response wire-map
/// into the openjiuwen result format. Mirrors Java `fromA2aResponse`.
pub fn from_a2a_response(response: &Value) -> Value {
    match response {
        Value::Object(_) => from_a2a_response_obj(response),
        Value::Array(arr) if !arr.is_empty() => {
            // Java: streamResponse = list[0], fallbackPayload = list[1]?
            let stream_response = &arr[0];
            if stream_response.is_object() {
                if stream_response.get("message").is_some() || stream_response.get("task").is_some()
                {
                    return from_a2a_response_obj(stream_response);
                }
            }
            if arr.len() > 1 {
                let fallback = &arr[1];
                if fallback.is_object() {
                    return from_a2a_response_obj(fallback);
                }
            }
            build_agent_result(
                None,
                None,
                "unknown",
                Value::Array(Vec::new()),
                Value::Object(serde_json::Map::new()),
            )
        }
        _ => build_agent_result(
            None,
            None,
            "unknown",
            Value::Array(Vec::new()),
            Value::Object(serde_json::Map::new()),
        ),
    }
}

fn from_a2a_response_obj(response: &Value) -> Value {
    let obj = match response.as_object() {
        Some(o) => o,
        None => {
            return build_agent_result(
                None,
                None,
                "unknown",
                Value::Array(Vec::new()),
                Value::Object(serde_json::Map::new()),
            )
        }
    };

    // artifact_update branch
    if let Some(au) = obj.get("artifact_update") {
        if let Some(au_obj) = au.as_object() {
            let artifact = au_obj.get("artifact").unwrap_or(&Value::Null);
            let arts = if artifact.is_object() {
                Value::Array(vec![normalize_artifact(artifact)])
            } else {
                Value::Array(Vec::new())
            };
            let task_id = string_or_none(au_obj.get("task_id").unwrap_or(&Value::Null));
            let context_id = string_or_none(au_obj.get("context_id").unwrap_or(&Value::Null));
            let metadata = map_or_empty(au_obj.get("metadata").unwrap_or(&Value::Null));
            let mut result = build_agent_result(task_id, context_id, "working", arts, metadata);
            if let Some(m) = result.as_object_mut() {
                m.insert(
                    crate::extension::a2a::common::a2a_constants::AGENT_EVENT_KIND.to_string(),
                    Value::String(
                        crate::extension::a2a::common::a2a_constants::AGENT_EVENT_ARTIFACT_DELTA
                            .to_string(),
                    ),
                );
            }
            return result;
        }
    }

    // status_update branch
    if let Some(su) = obj.get("status_update") {
        if let Some(su_obj) = su.as_object() {
            if let Some(from_status) =
                result_from_status_message(su_obj.get("status").unwrap_or(&Value::Null))
            {
                let mut merged = from_status;
                if let Some(m) = merged.as_object_mut() {
                    if m.get("task_id").is_none_or(Value::is_null) {
                        m.insert(
                            "task_id".to_string(),
                            string_or_none(su_obj.get("task_id").unwrap_or(&Value::Null))
                                .map_or(Value::Null, Value::String),
                        );
                    }
                    if m.get("sessionId").is_none_or(Value::is_null) {
                        m.insert(
                            "sessionId".to_string(),
                            string_or_none(su_obj.get("context_id").unwrap_or(&Value::Null))
                                .map_or(Value::Null, Value::String),
                        );
                    }
                }
                return merged;
            }
            let task_id = string_or_none(su_obj.get("task_id").unwrap_or(&Value::Null));
            let context_id = string_or_none(su_obj.get("context_id").unwrap_or(&Value::Null));
            let state = extract_state(su_obj.get("status").unwrap_or(&Value::Null))
                .map(|s| s.to_string())
                .unwrap_or_default();
            let ojw_status = to_ojw_status(&state);
            let metadata = map_or_empty(su_obj.get("metadata").unwrap_or(&Value::Null));
            return build_agent_result(
                task_id,
                context_id,
                ojw_status,
                Value::Array(Vec::new()),
                metadata,
            );
        }
    }

    // task branch
    if obj.get("task").map(|v| v.is_object()).unwrap_or(false) {
        return task_to_result(obj.get("task").unwrap());
    }

    // message branch
    if obj.get("message").map(|v| v.is_object()).unwrap_or(false) {
        return message_to_result(obj.get("message").unwrap());
    }

    // bare task / message shapes
    if obj.contains_key("artifacts") || obj.contains_key("status") {
        return task_to_result(response);
    }
    if obj.contains_key("parts") || obj.contains_key("task_id") {
        return message_to_result(response);
    }
    build_agent_result(
        None,
        None,
        "unknown",
        Value::Array(Vec::new()),
        Value::Object(serde_json::Map::new()),
    )
}

#[cfg(test)]
mod raw_merge_tests {
    use super::*;
    use crate::extension::a2a::event_merger::*;
    use serde_json::json;

    #[test]
    fn from_a2a_response_task_completed() {
        let resp = json!({
            "task": {
                "id": "t1",
                "context_id": "c1",
                "status": { "state": "TASK_STATE_COMPLETED" },
                "artifacts": [],
                "history": []
            }
        });
        let r = from_a2a_response(&resp);
        assert_eq!(r["task_id"].as_str(), Some("t1"));
        assert_eq!(r["sessionId"].as_str(), Some("c1"));
        assert_eq!(r["status"].as_str(), Some("completed"));
    }

    #[test]
    fn from_a2a_response_accepts_sdk_camel_case_ids() {
        let resp = json!({
            "task": {
                "taskId": "t-camel",
                "contextId": "c-camel",
                "status": { "state": "TASK_STATE_COMPLETED" },
                "artifacts": []
            }
        });
        let r = from_a2a_response(&resp);
        assert_eq!(r["task_id"], json!("t-camel"));
        assert_eq!(r["sessionId"], json!("c-camel"));
    }

    #[test]
    fn from_a2a_response_artifact_update_marks_delta() {
        let resp = json!({
            "artifact_update": {
                "task_id": "t2",
                "context_id": "c2",
                "artifact": {
                    "artifact_id": "nav_result",
                    "parts": [ { "text": "final answer" } ]
                }
            }
        });
        let r = from_a2a_response(&resp);
        assert_eq!(r["task_id"].as_str(), Some("t2"));
        assert_eq!(r["status"].as_str(), Some("working"));
        assert_eq!(r["event_kind"].as_str(), Some("artifact_delta"));
        let arts = r["artifacts"].as_array().unwrap();
        assert_eq!(arts.len(), 1);
        assert_eq!(arts[0]["artifactId"].as_str(), Some("nav_result"));
    }

    #[test]
    fn from_a2a_response_status_update_input_required() {
        // `from_a2a_response` on a single status_update emits the message as an
        // artifact (messageToResult); the text lives in artifacts[0].parts.
        // `output` only appears once the merge layer routes the event.
        let resp = json!({
            "status_update": {
                "task_id": "t3",
                "context_id": "c3",
                "status": {
                    "state": "TASK_STATE_INPUT_REQUIRED",
                    "message": { "parts": [ { "text": "which city?" } ] }
                }
            }
        });
        let r = from_a2a_response(&resp);
        let arts = r["artifacts"].as_array().expect("artifacts present");
        assert_eq!(arts.len(), 1);
        assert_eq!(arts[0]["artifactId"].as_str(), Some("message"));
        assert!(arts[0]["parts"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("which city"));
        // through the merger, output surfaces and status is overridden
        let m = merge_raw_events(&[resp]);
        assert_eq!(m["status"].as_str(), Some("input-required"));
        assert!(m["output"].as_str().unwrap_or("").contains("which city"));
    }

    /// Token-chunk artifacts accumulate into the answer. The terminal `task`
    /// snapshot carries no settle text, so gold keeps the last artifact partial as
    /// the envelope — `extractEnvelopeText` then yields that final chunk, and
    /// `preferCompletedSettleBody` takes it over the accumulator.
    #[test]
    fn merge_raw_events_artifact_aware_completed() {
        let events = vec![
            json!({
                "artifact_update": {
                    "task_id": "t1",
                    "artifact": {
                        "artifact_id": "nav_result",
                        "parts": [ { "text": "hello " } ]
                    }
                }
            }),
            json!({
                "artifact_update": {
                    "task_id": "t1",
                    "artifact": {
                        "artifact_id": "nav_result",
                        "parts": [ { "text": "world" } ]
                    }
                }
            }),
            json!({
                "task": {
                    "id": "t1",
                    "context_id": "c1",
                    "status": { "state": "TASK_STATE_COMPLETED" }
                }
            }),
        ];
        let m = merge_raw_events(&events);
        assert_eq!(m["status"].as_str(), Some("completed"));
        assert_eq!(m["result_type"].as_str(), Some("answer"));
        assert_eq!(m["output"].as_str(), Some("world"));
    }

    /// Gold `mergeStreamingArtifactEvents`: the COMPLETE settle body lives on
    /// `status.message`, and an empty terminal `task` snapshot must not evict it.
    #[test]
    fn merge_raw_events_completed_status_envelope_survives_empty_task() {
        let events = vec![
            json!({
                "artifact_update": {
                    "task_id": "t1",
                    "artifact": {
                        "artifact_id": "nav_chunk",
                        "parts": [ { "text": "▶ 调用 poi_search" } ],
                        "metadata": { "display_style": "status" }
                    }
                }
            }),
            json!({
                "status_update": {
                    "task_id": "t1",
                    "final": true,
                    "status": {
                        "state": "TASK_STATE_COMPLETED",
                        "message": { "parts": [ { "text": "已为您导航至北京大学。" } ] }
                    }
                }
            }),
            json!({ "task": { "id": "t1", "context_id": "c1", "status": { "state": "TASK_STATE_COMPLETED" } } }),
        ];
        let m = merge_raw_events(&events);
        assert_eq!(m["status"].as_str(), Some("completed"));
        assert_eq!(m["output"].as_str(), Some("已为您导航至北京大学。"));
    }

    /// Gold `applyTerminalFailureSemantics`: a terminal `stage=failed` artifact
    /// surfaces `error=true` + `_meta.stage`, and mid-flight `display_style=status`
    /// artifacts newer than it are skipped rather than masking it.
    #[test]
    fn merge_raw_events_propagates_terminal_failure_metadata() {
        let events = vec![
            json!({
                "artifact_update": {
                    "task_id": "t1",
                    "artifact": {
                        "artifact_id": "nav_result",
                        "parts": [ { "text": "远程委派失败" } ],
                        "metadata": { "stage": "failed", "error": true, "call_id": "call_1" }
                    }
                }
            }),
            json!({
                "artifact_update": {
                    "task_id": "t1",
                    "artifact": {
                        "artifact_id": "nav_chunk",
                        "parts": [ { "text": "▶ 调用 poi_search" } ],
                        "metadata": { "display_style": "status" }
                    }
                }
            }),
            json!({ "task": { "id": "t1", "context_id": "c1", "status": { "state": "TASK_STATE_COMPLETED" } } }),
        ];
        let m = merge_raw_events(&events);
        assert_eq!(m["error"].as_bool(), Some(true));
        assert_eq!(m["_meta"]["stage"].as_str(), Some("failed"));
        assert_eq!(m["_meta"]["call_id"].as_str(), Some("call_1"));
    }

    /// A `stage=cancelled` terminal artifact carries `_meta.stage` but no `error`
    /// flag — SA rails route superseded MCP cancel differently from a failure.
    /// The cancelled metadata is only lifted on a terminal route (java
    /// `applyFailure` runs from `buildCompleted`/`buildUnsuccessful`), so the
    /// fixture ends with the completed task snapshot like a deferred settle.
    #[test]
    fn merge_raw_events_cancelled_stage_does_not_set_error() {
        let events = vec![
            json!({
                "artifact_update": {
                    "task_id": "t1",
                    "artifact": {
                        "artifact_id": "nav_result",
                        "parts": [ { "text": "已取消" } ],
                        "metadata": { "stage": "cancelled" }
                    }
                }
            }),
            json!({
                "task": { "id": "t1", "status": { "state": "TASK_STATE_COMPLETED" } }
            }),
        ];
        let m = merge_raw_events(&events);
        assert_eq!(m["status"].as_str(), Some("completed"));
        assert!(m.get("error").is_none(), "cancelled is not a failure");
        assert_eq!(m["_meta"]["stage"].as_str(), Some("cancelled"));
        assert_eq!(m["output"].as_str(), Some("已取消"));
    }

    #[test]
    fn merge_raw_events_input_required_only() {
        let events = vec![json!({
            "status_update": {
                "task_id": "t1",
                "status": {
                    "state": "TASK_STATE_INPUT_REQUIRED",
                    "message": { "parts": [ { "text": "pick a city" } ] }
                }
            }
        })];
        let m = merge_raw_events(&events);
        assert_eq!(m["status"].as_str(), Some("input-required"));
        assert_eq!(m["result_type"].as_str(), Some("input_required"));
        assert!(m["output"].as_str().unwrap_or("").contains("pick a city"));
    }

    /// Message-only frames are non-routing: java's merger never reads
    /// `message` frames (body lives on status.message / artifact parts), so
    /// they merge onto the in-progress route without output text.
    #[test]
    fn merge_raw_events_message_only_emits_answer_without_text() {
        let events = vec![
            json!({ "message": { "parts": [ { "text": "line one" } ] } }),
            json!({ "message": { "parts": [ { "text": "line two" } ] } }),
        ];
        let m = merge_raw_events(&events);
        assert_eq!(m["result_type"].as_str(), Some("answer"));
        assert!(m.get("output").is_none(), "message frames carry no merger text");
    }

    /// Java merge(null/empty) returns an empty map — the entry guard sits
    /// before any build (no completed shell).
    #[test]
    fn merge_raw_events_empty_returns_empty_map() {
        let m = merge_raw_events(&[]);
        assert!(m.as_object().is_some_and(|o| o.is_empty()));
    }

    #[test]
    fn working_delegation_artifact_update_detected() {
        let event = json!({
            "artifact_update": {
                "artifact": {
                    "metadata": { "result_type": "delegation_progress", "stage": "working" }
                }
            }
        });
        assert!(is_working_delegation_artifact_update(&event));
        let event2 = json!({
            "artifact_update": {
                "artifact": {
                    "metadata": { "result_type": "delegation_progress", "stage": "completed" }
                }
            }
        });
        assert!(!is_working_delegation_artifact_update(&event2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extension::a2a::event_merger::*;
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
    fn prepared_outbound_message_reuses_id_without_metadata_leak() {
        let mut inputs = json!({ "query": "hello", "conversation_id": "ctx-1" });
        let logged = prepare_outbound_message(&mut inputs).expect("prepare message");
        let sent = build_send_message_request(&inputs).expect("rebuild transport request");
        assert_eq!(logged["messageId"], json!(sent.message.message_id));
        assert_eq!(logged["contextId"], json!("ctx-1"));
        assert_eq!(logged["role"], json!("ROLE_USER"));
        assert!(sent
            .message
            .metadata
            .as_ref()
            .is_none_or(|metadata| !metadata.contains_key(PREPARED_MESSAGE_ID_KEY)));
    }

    #[test]
    fn build_request_falls_back_to_sessionid() {
        let inputs = json!({ "query": "hi", "sessionId": "s-1" });
        let req = build_send_message_request(&inputs).unwrap();
        assert_eq!(req.message.context_id.as_deref(), Some("s-1"));
    }

    #[test]
    fn build_request_matches_java_context_and_metadata_rules() {
        let inputs = json!({
            "query": "hi",
            "sessionId": "cloud-session",
            "conversation_id": "parent:delegate:agent",
            "task_id": "a2a-task",
            "metadata": {"trace": "t", "nullable": null},
            "tenant": "demo"
        });
        let req = build_send_message_request(&inputs).unwrap();
        assert_eq!(
            req.message.context_id.as_deref(),
            Some("parent:delegate:agent")
        );
        assert_eq!(req.message.task_id.as_deref(), Some("a2a-task"));
        let metadata = req.message.metadata.as_ref().unwrap();
        assert_eq!(metadata.get("trace"), Some(&json!("t")));
        assert_eq!(metadata.get("tenant"), Some(&json!("demo")));
        assert!(!metadata.contains_key("metadata"));
        assert!(!metadata.contains_key("task_id"));
    }

    #[test]
    fn delegated_session_wins_when_both_ids_are_delegated() {
        let inputs = json!({
            "query": "hi",
            "sessionId": "runtime:delegate:agent",
            "conversation_id": "parent:delegate:agent"
        });
        let req = build_send_message_request(&inputs).unwrap();
        assert_eq!(
            req.message.context_id.as_deref(),
            Some("runtime:delegate:agent")
        );
    }

    #[test]
    fn build_request_missing_query_sends_empty_parts() {
        // Mirrors Java A2ATransformer: no query/message -> message still sent
        // with an empty parts list (never a ParamError).
        let inputs = json!({ "conversation_id": "ctx-1" });
        let req = build_send_message_request(&inputs).unwrap();
        assert!(req.message.parts.is_empty());
        assert_eq!(req.message.context_id.as_deref(), Some("ctx-1"));
    }

    #[test]
    fn build_request_json_null_query_is_treated_as_absent() {
        let inputs = json!({ "query": Value::Null });
        let req = build_send_message_request(&inputs).unwrap();
        assert!(req.message.parts.is_empty());
    }

    #[test]
    fn build_request_falls_back_to_subtask() {
        let inputs = json!({ "subtask": "第一个", "conversation_id": "ctx-1" });
        let req = build_send_message_request(&inputs).unwrap();
        assert_eq!(req.message.parts[0].as_text(), Some("第一个"));
        assert_eq!(req.message.context_id.as_deref(), Some("ctx-1"));
    }

    #[test]
    fn gated_status_message_without_text_is_preserved() {
        let response = json!({
            "status_update": {
                "task_id": "t1",
                "status": {
                    "state": "TASK_STATE_INPUT_REQUIRED",
                    "message": {
                        "parts": [],
                        "metadata": {
                            "gate_kind": "tool_call_gated",
                            "planned_tool_calls": [{"name": "search"}]
                        }
                    }
                }
            }
        });
        let result = from_a2a_response(&response);
        assert_eq!(result["task_id"], json!("t1"));
        assert_eq!(result["metadata"]["gate_kind"], json!("tool_call_gated"));
    }

    #[test]
    fn merge_raw_events_lifts_gate_metadata_and_body() {
        // java lifts the gate only on the INPUT_REQUIRED route
        // (A2aMergeToolGate.apply is called from buildInputRequired), so the
        // batch needs the IR status frame alongside the gated park artifact.
        let events = vec![
            json!({
                "artifact_update": {
                    "task_id": "t1",
                    "artifact": {
                        "artifact_id": "park",
                        "parts": [{"text": "等待批准"}],
                        "metadata": {
                            "status": 5,
                            "planned_tool_calls": [{"name": "search"}]
                        }
                    }
                }
            }),
            json!({
                "status_update": {
                    "task_id": "t1",
                    "status": { "state": "TASK_STATE_INPUT_REQUIRED" }
                }
            }),
        ];
        let result = merge_raw_events(&events);
        assert_eq!(result["status"], json!("input-required"));
        assert_eq!(result["result_type"], json!("tool_call_gated"));
        assert_eq!(result["_meta"]["gate_kind"], json!("tool_call_gated"));
        assert_eq!(result["planned_tool_calls"][0]["name"], json!("search"));
        assert_eq!(result["output"], json!("等待批准"));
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
        assert_eq!(
            auv["artifactUpdate"]["artifact"]["artifactId"],
            "nav_result"
        );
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
}

// Re-export split modules for path compatibility (JNI/NAPI use `transformer::` paths).
pub use crate::extension::a2a::client::a2a_client_spec_mapper::{
    describe_event_kind, describe_mapped_event_kind, extract_task_id, extract_task_id_from_map,
    is_input_required_client_event, is_releasable_client_event, is_releasable_task,
    is_terminal_client_event, is_terminal_task, to_message,
};
pub use crate::extension::a2a::common::a2a_agent_card_adapter::{
    from_agent_card, openjiuwen_agent_card_to_a2a, to_agent_card,
};
pub use crate::extension::a2a::common::a2a_constants::{JSON_RPC_PATH, WELL_KNOWN_AGENT_CARD_PATH};
pub use crate::extension::a2a::common::a2a_map_utils::extract_text_from_parts_pub;
pub use crate::extension::a2a::common::a2a_url_utils::{
    append_json_rpc_path, normalize_json_rpc_url, resolve_service_base_url, strip_json_rpc_path,
};
