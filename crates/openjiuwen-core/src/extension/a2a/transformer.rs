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

use a2a::{
    AgentCapabilities, AgentCard, AgentInterface, AgentSkill, Message, Part, Role,
    SendMessageRequest, TRANSPORT_PROTOCOL_JSONRPC,
};
use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::schema::gated::GatedToolCallKeys;
use crate::duplexagent::schema::keys::PendingRemoteDelegationKeys;
use crate::duplexagent::schema::remote_delegation_progress::RemoteDelegationProgressPayload;
use crate::extension::a2a::stream_mapper::{
    A2A_ARTIFACT_STATUS_KEY, A2A_ARTIFACT_STATUS_TOOL_CALL_GATED,
};
use crate::extension::a2a::{A2aEvent, DEFAULT_INPUT_MODES, DEFAULT_OUTPUT_MODES};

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

    // Demo remote agents often emit native tool_calls with only `subtask`
    // (cockpit XML align mirrors it to `query`; native OpenAI-style calls do
    // not). Accept the same aliases the demo rails / host layer use.
    let query = obj
        .get("query")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            obj.get("subtask")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            obj.get("question")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .ok_or_else(|| build_error(StatusCode::ParamError, "a2a request missing 'query'"))?;

    let context_id = resolve_outbound_context_id(obj);

    // Message::new generates a fresh message_id (uuid) — matches Python's
    // uuid4().hex.
    let mut message = Message::new(Role::User, vec![Part::text(query)]);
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
        "TASK_STATE_COMPLETED"
            | "TASK_STATE_FAILED"
            | "TASK_STATE_CANCELED"
            | "TASK_STATE_REJECTED"
    )
}

const TASK_STATE_INPUT_REQUIRED: &str = "TASK_STATE_INPUT_REQUIRED";

/// Is this task state waiting for host input?
///
/// The LF SDK serializes `TaskState::InputRequired` as the exact
/// `TASK_STATE_INPUT_REQUIRED` token. Keep this check explicit so client
/// lifecycle decisions do not release on unrelated states containing the
/// word "input".
fn is_input_required_state(state: &str) -> bool {
    state == TASK_STATE_INPUT_REQUIRED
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

/// Append the `/a2a/jsonrpc` path if missing. Mirrors Java
/// `A2aUrlUtils.appendJsonRpcPath`.
pub fn append_json_rpc_path(base_url: &str) -> String {
    if base_url.ends_with(JSON_RPC_PATH) {
        base_url.to_string()
    } else {
        format!("{base_url}{JSON_RPC_PATH}")
    }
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
    // Direct top-level url wins (mirrors Java resolveUrl).
    if let Some(url) = card.get("url").and_then(|v| v.as_str()) {
        if !url.trim().is_empty() {
            return Ok(normalize_json_rpc_url(url));
        }
    }
    // supportedInterfaces (SDK camelCase) or supported_interfaces (snake) —
    // first non-blank interface url.
    let interfaces = card
        .get("supportedInterfaces")
        .or_else(|| card.get("supported_interfaces"))
        .and_then(|v| v.as_array());
    if let Some(interfaces) = interfaces {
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

/// Is this task in a state that releases the client wait?
///
/// `input_required` is intentionally releasable for the host even though it
/// is not an A2A terminal state: the remote task remains resumable in its
/// TaskStore while the caller prompts the user.
pub fn is_releasable_task(task: &Value) -> bool {
    task_state(task).is_some_and(|state| is_terminal_state(state) || is_input_required_state(state))
}

/// Is this event an explicit `TASK_STATE_INPUT_REQUIRED` client event?
pub fn is_input_required_client_event(event: &A2aEvent) -> bool {
    match event {
        A2aEvent::Task { task } => is_input_required_task(task),
        A2aEvent::StatusUpdate { event } => is_input_required_status(event),
        A2aEvent::ArtifactUpdate { .. } | A2aEvent::Message { .. } => false,
    }
}

/// Is this event terminal or input-required from the caller's perspective?
pub fn is_releasable_client_event(event: &A2aEvent) -> bool {
    is_terminal_client_event(event) || is_input_required_client_event(event)
}

fn task_state(task: &Value) -> Option<&str> {
    task.get("status")?.get("state")?.as_str()
}

fn is_input_required_task(task: &Value) -> bool {
    task_state(task).is_some_and(is_input_required_state)
}

fn is_input_required_status(status_update: &Value) -> bool {
    status_update
        .get("status")
        .and_then(|status| status.get("state"))
        .and_then(Value::as_str)
        .is_some_and(is_input_required_state)
}

/// Is this A2A client event terminal? Mirrors Java
/// `A2aClientTaskSupport.isTerminalClientEvent`. LF SDK has no `isFinal`, so
/// `StatusUpdate` is synthesized from `status.state`. An artifact's
/// `lastChunk` only closes that artifact; it does not settle the task, so
/// `ArtifactUpdate` and `Message` are never terminal.
pub fn is_terminal_client_event(event: &A2aEvent) -> bool {
    match event {
        A2aEvent::Task { task } => is_terminal_task(task),
        A2aEvent::StatusUpdate { event: ev } => ev
            .get("status")
            .and_then(|s| s.get("state"))
            .and_then(|v| v.as_str())
            .map(is_terminal_state)
            .unwrap_or(false),
        A2aEvent::ArtifactUpdate { .. } | A2aEvent::Message { .. } => false,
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
    if mapped.get("status_update").is_some() {
        return "status_update".to_string();
    }
    if mapped.get("artifact_update").is_some() {
        return "artifact_update".to_string();
    }
    if mapped.get("artifact").is_some() {
        return "artifact".to_string();
    }
    if mapped.get("task").is_some() {
        return "task".to_string();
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
        build_error(
            StatusCode::ParamError,
            format!("invalid a2a agent card: {e}"),
        )
    })
}

/// Serialize an `AgentCard` to a JSON map. Mirrors Java
/// `A2aClientSpecMapper.fromAgentCard`.
pub fn from_agent_card(card: &a2a::AgentCard) -> Value {
    serde_json::to_value(card).unwrap_or(Value::Null)
}

/// Build a client `a2a::AgentCard` from an openjiuwen `AgentCard` JSON map.
///
/// Mirrors Java `A2AAgentCardAdapter.toA2aAgentCard` + `buildDescription` +
/// `serializeParamPayload`: the local agent's name/description/input_params/
/// output_params fold into the advertised A2A card, and a JSON-RPC interface
/// pointing at `endpoint` is added. Without this the client would advertise a
/// hard-coded placeholder card ("openjiuwen-a2a-client") and drop the actual
/// description / input-output param schema the remote agent expects.
///
/// `card` is the openjiuwen `AgentCard` JSON (`{id,name,description,
/// input_params,output_params,...}` from `config.kwargs.card`). Returns `None`
/// when the card is absent — the caller falls back to the placeholder.
pub fn openjiuwen_agent_card_to_a2a(card: &Value, endpoint: &str) -> Option<a2a::AgentCard> {
    if card.is_null() {
        return None;
    }
    let obj = card.as_object()?;
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let base_desc = obj
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let description = build_description(
        &base_desc,
        obj.get("input_params"),
        obj.get("output_params"),
    );
    let interface_url = if endpoint.trim().is_empty() {
        None
    } else {
        Some(endpoint.to_string())
    };
    let supported_interfaces = interface_url
        .as_ref()
        .map(|url| vec![AgentInterface::new(url.clone(), TRANSPORT_PROTOCOL_JSONRPC)])
        .unwrap_or_default();

    Some(a2a::AgentCard {
        name,
        description,
        version: a2a::VERSION.to_string(),
        supported_interfaces,
        capabilities: AgentCapabilities {
            streaming: Some(true),
            push_notifications: Some(false),
            extensions: None,
            extended_agent_card: None,
        },
        default_input_modes: DEFAULT_INPUT_MODES.iter().map(|s| s.to_string()).collect(),
        default_output_modes: DEFAULT_OUTPUT_MODES.iter().map(|s| s.to_string()).collect(),
        skills: vec![],
        provider: None,
        documentation_url: None,
        icon_url: None,
        security_schemes: None,
        security_requirements: None,
        signatures: None,
    })
}

/// Java `A2AAgentCardAdapter.buildDescription`: `base` + `[input_params] <json>`
/// + `[output_params] <json>` joined by newlines (blank sections omitted).
fn build_description(
    base: &str,
    input_params: Option<&Value>,
    output_params: Option<&Value>,
) -> String {
    let mut sections: Vec<String> = Vec::new();
    if !base.is_empty() {
        sections.push(base.to_string());
    }
    let input_text = serialize_param_payload(input_params);
    let output_text = serialize_param_payload(output_params);
    if !input_text.is_empty() {
        sections.push(format!("[input_params] {input_text}"));
    }
    if !output_text.is_empty() {
        sections.push(format!("[output_params] {output_text}"));
    }
    sections.join("\n").trim().to_string()
}

/// Java `A2AAgentCardAdapter.serializeParamPayload`: null → ""; a Map → pretty
/// JSON; any other non-null scalar → `{"value": <str>}` pretty JSON.
fn serialize_param_payload(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if value.is_null() {
        return String::new();
    }
    let payload = if value.is_object() {
        value.clone()
    } else {
        serde_json::json!({ "value": value })
    };
    serde_json::to_string_pretty(&payload)
        .map(|s| s.replace("\r\n", "\n"))
        .unwrap_or_default()
}

/// Build an LF SDK [`Message`] from a host-side message map. Mirrors Java
/// `A2aClientSpecMapper.buildMessage` + `parseRole` + `parseParts`:
/// - `role`: `agent` / `role_agent` -> `Role::Agent`, else `Role::User`;
/// - `parts`: only text parts (`{"text": "..."}`) are kept (non-text dropped,
///   matching Java `parseParts`);
/// - `message_id` / `context_id` / `task_id` / `metadata` carried through.
pub fn to_message(message_map: &Value) -> Result<Message, BaseError> {
    let obj = message_map
        .as_object()
        .ok_or_else(|| build_error(StatusCode::ParamError, "a2a message must be a JSON object"))?;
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
            let last_chunk = ev
                .get("lastChunk")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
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
    let raw_events: Vec<Value> = events.iter().map(client_event_to_map).collect();
    let mut merged = merge_events_inner(events);
    apply_gated_tool_call_metadata(&mut merged, &raw_events);
    merged
}

fn merge_events_inner(events: &[A2aEvent]) -> Value {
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
                if let Some(state) = task
                    .get("status")
                    .and_then(|s| s.get("state"))
                    .and_then(|v| v.as_str())
                {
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
                if let Some(state) = ev
                    .get("status")
                    .and_then(|s| s.get("state"))
                    .and_then(|v| v.as_str())
                {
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
        .unwrap_or_else(|| {
            if output.is_empty() {
                "unknown"
            } else {
                "completed"
            }
        });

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
/// no real body. Mirrors Java `A2aEventResultMerger.isDisplayStatusNoise`
/// (regex `^▶\s*调用[^\n]*` strips every line starting with `▶ 调用` /
/// `▶调用`, then the result must be blank for the event to count as noise).
fn is_display_status_noise(text: &str) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    let without_status: String = text
        .lines()
        .filter(|line| {
            let l = line.trim();
            !(l.starts_with("▶ 调用") || l.starts_with("▶调用"))
        })
        .collect::<Vec<_>>()
        .join("\n");
    without_status.trim().is_empty()
}

// ===========================================================================
// Chunk H: raw wire-map sink of Java A2ATransformer + A2aEventResultMerger +
// A2aMapUtils. The host (A2ARemoteClient) holds events as raw wire-map JSON
// (`{"task":..}` / `{"message":..}` / `{"status_update":..}` /
// `{"artifact_update":..}`), so these operate on `&Value` / `&[Value]` directly
// (not the typed `A2aEvent` enum — that variant lives above). Java is thinned
// to call `a2a_native_merge_events` / `a2a_native_from_a2a_response`.
// ===========================================================================

/// `A2aMapUtils.stringOrNull`: `value` → its string form, `None` if null.
/// For JSON strings the raw value is returned (mirrors Java returning the
/// `String` itself); numbers/bools fall back to their `ToString` form.
fn string_or_none(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        _ => Some(value.to_string()),
    }
}

/// `A2aMapUtils.firstNonBlank`: first non-blank string in `values`.
fn first_non_blank(values: &[Option<String>]) -> Option<String> {
    for v in values {
        if let Some(s) = v {
            if !s.trim().is_empty() {
                return Some(s.clone());
            }
        }
    }
    None
}

/// Extract text from a single part node the way Java `A2aMapUtils` does.
///
/// Outer keys (`text`/`TEXT`/`content`) resolve to a string directly — Java
/// `stringOrNull(text/TEXT/content)` — except when a `text` value is itself a
/// `Map` (the `{text:{text:"..."}}` shape from an SDK TextPart after a JSON
/// round-trip): Java `:96` unwraps exactly one level, then `firstNonBlank`
/// over the nested `text`/`content`/`value` (each via `stringOrNull`, no
/// further recursion).
fn text_of(node: &Option<&Value>) -> Option<String> {
    let value = (*node)?;
    if let Some(s) = value.as_str() {
        return if s.trim().is_empty() {
            None
        } else {
            Some(s.to_string())
        };
    }
    // Java only unwraps a nested map for the `text` key. The outer caller probes
    // `text`/`TEXT`/`content`; a `{text:{...}}` nests under `text`, so handling
    // the nested object here (for any key that reaches it) mirrors that while
    // staying exact: one level, then direct scalars only.
    if let Some(obj) = value.as_object() {
        return first_non_blank(&[
            scalar_text(obj.get("text")),
            scalar_text(obj.get("content")),
            scalar_text(obj.get("value")),
        ]);
    }
    None
}

/// Java `stringOrNull`: scalar → `String.valueOf`, blank → `None`. A string
/// value keeps its literal text (no JSON quotes); a non-string scalar becomes
/// its JSON rendering; a map/array is a non-scalar and yields `None` (Java
/// `String.valueOf` on a map would print `{...}`, but the nested layer only
/// ever receives scalars after the `text` unwrap).
fn scalar_text(node: Option<&Value>) -> Option<String> {
    let v = node?;
    if v.is_object() || v.is_array() {
        return None;
    }
    let s = if let Some(s) = v.as_str() {
        s.to_string()
    } else {
        v.to_string()
    };
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

/// `A2aMapUtils.mapOrEmpty`: object value → cloned, else empty object.
fn map_or_empty(value: &Value) -> Value {
    match value {
        Value::Object(_) => value.clone(),
        _ => Value::Object(serde_json::Map::new()),
    }
}

/// Public alias for [`extract_text_from_parts`] exposed to JNI (Chunk H-2):
/// the host serializes a parts value to JSON and asks Rust to extract text.
pub fn extract_text_from_parts_pub(raw_parts: &Value) -> Option<String> {
    extract_text_from_parts(raw_parts)
}

/// `A2aMapUtils.extractTextFromParts`: extract text from a parts value.
/// Mirrors Java: a bare string → itself; an array → concat each part's text
/// (string part, or `{"text":..}` / `{"content":..}` map part) joined by `\n`.
fn extract_text_from_parts(raw_parts: &Value) -> Option<String> {
    if let Some(s) = raw_parts.as_str() {
        return if s.trim().is_empty() {
            None
        } else {
            Some(s.to_string())
        };
    }
    let parts = match raw_parts.as_array() {
        Some(arr) => arr,
        None => return None,
    };
    let mut buf = String::new();
    for part in parts {
        if let Some(text) = part.as_str() {
            if text.trim().is_empty() {
                continue;
            }
            if !buf.is_empty() {
                buf.push('\n');
            }
            buf.push_str(text);
            continue;
        }
        if let Some(obj) = part.as_object() {
            // firstNonBlank(text, TEXT, content)
            let candidate = first_non_blank(&[
                text_of(&obj.get("text")),
                text_of(&obj.get("TEXT")),
                text_of(&obj.get("content")),
            ]);
            if let Some(t) = candidate {
                if !buf.is_empty() {
                    buf.push('\n');
                }
                buf.push_str(&t);
            }
        }
    }
    if buf.trim().is_empty() {
        None
    } else {
        Some(buf)
    }
}

/// `A2aMapUtils.hasTextParts`.
fn has_text_parts(raw_parts: &Value) -> bool {
    extract_text_from_parts(raw_parts)
        .map(|t| !t.trim().is_empty())
        .unwrap_or(false)
}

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

/// Extract the state string from a status value (map → `.state`, else the value
/// itself as a string). Mirrors Java `extractState`. String leaves keep their
/// raw text (no JSON quotes); other scalars fall back to `to_string`.
fn extract_state(status: &Value) -> Option<String> {
    match status {
        Value::Object(map) => map.get("state").map(string_or_none).flatten(),
        Value::Null => None,
        _ => string_or_none(status),
    }
}

/// Map an A2A task state to the openjiuwen status string. Mirrors Java
/// `toOjwStatus`.
fn to_ojw_status(state: &str) -> &'static str {
    let s = state.trim();
    if s.is_empty() {
        return "unknown";
    }
    match s {
        "TASK_STATE_SUBMITTED" | "submitted" => "submitted",
        "TASK_STATE_WORKING" | "working" => "working",
        "TASK_STATE_COMPLETED" | "completed" => "completed",
        "TASK_STATE_FAILED" | "TASK_STATE_REJECTED" | "failed" => "failed",
        "TASK_STATE_CANCELED" | "canceled" => "canceled",
        "TASK_STATE_INPUT_REQUIRED" | "TASK_STATE_AUTH_REQUIRED" | "input-required" => {
            "input-required"
        }
        _ => "unknown",
    }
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

/// Whether metadata explicitly marks a tool-call gate. Do not infer a gate
/// from output text; Java only accepts these protocol fields (or status code 5).
fn has_gated_metadata(metadata: &serde_json::Map<String, Value>) -> bool {
    let result_type = metadata.get("result_type").and_then(Value::as_str);
    if result_type.is_some_and(|value| {
        value
            .trim()
            .eq_ignore_ascii_case(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
    }) {
        return true;
    }
    let gate_kind = metadata
        .get(GatedToolCallKeys::META_GATE_KIND)
        .and_then(Value::as_str);
    if gate_kind.is_some_and(|value| {
        value
            .trim()
            .eq_ignore_ascii_case(GatedToolCallKeys::GATE_KIND_TOOL_CALL)
    }) {
        return true;
    }
    metadata
        .get(A2A_ARTIFACT_STATUS_KEY)
        .and_then(parse_i64)
        .is_some_and(|status| status == A2A_ARTIFACT_STATUS_TOOL_CALL_GATED)
}

fn parse_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse::<i64>().ok())
}

/// `messageToResult`: turn an A2A message map into an openjiuwen result map.
/// Mirrors Java.
fn message_to_result(message: &Value) -> Value {
    let empty = serde_json::Map::new();
    let obj = message.as_object().unwrap_or(&empty);
    let task_id = string_or_none(obj.get("task_id").unwrap_or(&Value::Null));
    let context_id = string_or_none(obj.get("context_id").unwrap_or(&Value::Null));
    let parts = match obj.get("parts") {
        Some(p) => normalize_parts(p),
        None => Value::Array(Vec::new()),
    };
    let artifact = serde_json::json!({
        "artifactId": "message",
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
        .unwrap_or(&Value::Null);
    let task_id = string_or_none(id_val);
    let context_id = string_or_none(obj.get("context_id").unwrap_or(&Value::Null));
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
                "completed",
                Value::Array(Vec::new()),
                Value::Object(serde_json::Map::new()),
            )
        }
        _ => build_agent_result(
            None,
            None,
            "completed",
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
                "completed",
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
                    "event_kind".to_string(),
                    Value::String("artifact_delta".to_string()),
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
        "completed",
        Value::Array(Vec::new()),
        Value::Object(serde_json::Map::new()),
    )
}

/// Is `state` a completed state? Mirrors Java `isCompletedStatus`.
fn is_completed_state(state: &str) -> bool {
    let normalized = state.to_lowercase().replace('_', "-");
    normalized.contains("completed") || normalized == "complete"
}

/// Extract the status map from a `status_update` event value. Mirrors Java
/// `extractStatusFromUpdate` (returns the inner `status` object).
fn extract_status_from_update(status_update: &Value) -> Option<&Value> {
    status_update
        .as_object()?
        .get("status")
        .filter(|v| v.is_object())
}

/// Extract the status map from a `task` event value. Mirrors Java
/// `extractTaskStatus`.
fn extract_task_status(task: &Value) -> Option<&Value> {
    task.as_object()?.get("status").filter(|v| v.is_object())
}

/// Extract the message text from a status map's `message` field. Mirrors Java
/// `extractStatusMessageText`.
fn extract_status_message_text(status: &Value) -> Option<String> {
    let status_obj = status.as_object()?;
    match status_obj.get("message") {
        Some(Value::String(s)) => {
            if s.trim().is_empty() {
                None
            } else {
                Some(s.trim().to_string())
            }
        }
        Some(Value::Object(msg_map)) => {
            let parts = msg_map.get("parts").unwrap_or(&Value::Null);
            if let Some(t) = extract_text_from_parts(parts) {
                if !t.trim().is_empty() {
                    return Some(t);
                }
            }
            first_non_blank(&[
                string_or_none(msg_map.get("text").unwrap_or(&Value::Null)),
                string_or_none(msg_map.get("content").unwrap_or(&Value::Null)),
            ])
        }
        _ => None,
    }
}

/// Is `event` (an artifact_update map) a working delegation_progress artifact?
/// Mirrors Java `isWorkingDelegationArtifactUpdate`.
fn is_working_delegation_artifact_update(event: &Value) -> bool {
    use crate::duplexagent::schema::deferred_a2a_handoff_settle::is_delegation_progress_type;
    let update = match event.get("artifact_update").and_then(|v| v.as_object()) {
        Some(o) => o,
        None => return false,
    };
    let artifact = match update.get("artifact").and_then(|v| v.as_object()) {
        Some(a) => a,
        None => return false,
    };
    let metadata = match artifact.get("metadata").and_then(|v| v.as_object()) {
        Some(m) => m,
        None => return false,
    };
    let stage = metadata.get("stage").and_then(|v| v.as_str()).unwrap_or("");
    let result_type = metadata.get("result_type");
    is_delegation_progress_type(result_type)
        && !stage.is_empty()
        && stage.eq_ignore_ascii_case("working")
}

/// `preferLongerText`: keep the longer of two strings (current/candidate).
fn prefer_longer_text(current: Option<String>, candidate: Option<String>) -> Option<String> {
    match (current, candidate) {
        (None, c) => c,
        (c, None) => c,
        (Some(cur), Some(cand)) => {
            if cand.len() > cur.len() {
                Some(cand)
            } else {
                Some(cur)
            }
        }
    }
}

/// `preferCompletedSettleBody`: prefer a real settle body over mid-flight
/// display-status artifacts. Mirrors Java.
fn prefer_completed_settle_body(mid_flight: &str, settle: Option<String>) -> Option<String> {
    if let Some(s) = &settle {
        if !s.trim().is_empty() && !is_display_status_noise(s) {
            return Some(s.trim().to_string());
        }
    }
    prefer_longer_text(
        if mid_flight.trim().is_empty() {
            None
        } else {
            Some(mid_flight.to_string())
        },
        settle,
    )
}

/// `preferInputRequiredOutput`: prefer the suspend prompt over artifact text.
fn prefer_input_required_output(
    prompt: Option<String>,
    artifact: Option<String>,
) -> Option<String> {
    if let Some(p) = &prompt {
        if !p.trim().is_empty() {
            return prefer_longer_text(prompt, artifact);
        }
    }
    artifact
}

/// Extract text from an artifact_update event's artifact parts. Mirrors Java
/// `appendArtifactText`.
fn artifact_text_from_event(event: &Value) -> Option<String> {
    let update = event.get("artifact_update").and_then(|v| v.as_object())?;
    let artifact = update.get("artifact").and_then(|v| v.as_object())?;
    let parts = artifact.get("parts").unwrap_or(&Value::Null);
    extract_text_from_parts(parts)
}

/// `resolveInputRequiredPrompt`: scan events for the richest input-required
/// prompt (status.message text preferred). Mirrors Java.
fn resolve_input_required_prompt(events: &[Value]) -> Option<String> {
    let mut best: Option<String> = None;
    for event in events {
        if let Some(su) = event.get("status_update") {
            if let Some(status) = extract_status_from_update(su) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        best =
                            prefer_longer_text(best.clone(), extract_status_message_text(status));
                    }
                }
            }
            if best.as_ref().map(|s| s.trim().is_empty()).unwrap_or(true) {
                let transformed = from_a2a_response(event);
                best = prefer_longer_text(best.clone(), extract_envelope_text(&transformed));
            }
        }
        if let Some(task) = event.get("task") {
            if let Some(status) = extract_task_status(task) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        best =
                            prefer_longer_text(best.clone(), extract_status_message_text(status));
                    }
                }
            }
        }
    }
    best
}

/// `resolveCompletedStatusPrompt`: scan for terminal status message text.
fn resolve_completed_status_prompt(events: &[Value]) -> Option<String> {
    let mut best: Option<String> = None;
    for event in events {
        if let Some(su) = event.get("status_update").and_then(|v| v.as_object()) {
            if let Some(status) = extract_status_from_update(&Value::Object(su.clone())) {
                let terminal = su.get("final").and_then(|v| v.as_bool()).unwrap_or(false)
                    || status
                        .as_object()
                        .and_then(|o| o.get("state"))
                        .and_then(|v| v.as_str())
                        .map(is_completed_state)
                        .unwrap_or(false);
                if terminal {
                    best = prefer_longer_text(best.clone(), extract_status_message_text(status));
                }
            }
        }
        if let Some(task) = event.get("task") {
            if let Some(status) = extract_task_status(task) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_completed_state(state) {
                        best =
                            prefer_longer_text(best.clone(), extract_status_message_text(status));
                    }
                }
            }
        }
    }
    best
}

/// Extract the envelope-level text (output / response / artifacts text).
/// Mirrors Java `extractEnvelopeText`.
fn extract_envelope_text(envelope: &Value) -> Option<String> {
    let obj = match envelope.as_object() {
        Some(o) if !o.is_empty() => o,
        _ => return None,
    };
    if let Some(output) = obj.get("output") {
        if let Some(s) = output.as_str() {
            if !s.trim().is_empty() {
                return Some(s.trim().to_string());
            }
        }
    }
    if let Some(response) = obj.get("response") {
        if let Some(s) = response.as_str() {
            if !s.trim().is_empty() {
                return Some(s.trim().to_string());
            }
        }
    }
    // fall back to artifact text
    let parts = obj.get("artifacts").unwrap_or(&Value::Null);
    let arr = match parts.as_array() {
        Some(a) => a,
        None => return None,
    };
    let mut buf = String::new();
    for art in arr {
        if let Some(t) = extract_text_from_parts(art.get("parts").unwrap_or(&Value::Null)) {
            buf.push_str(&t);
        }
    }
    if buf.trim().is_empty() {
        None
    } else {
        Some(buf)
    }
}

/// Resolve a task id from events (envelope → status → event scan).
/// Mirrors Java `resolveTaskId`.
fn resolve_task_id(events: &[Value], latest_envelope: Option<&Value>) -> Option<String> {
    if let Some(env) = latest_envelope {
        if let Some(id) = env.get("task_id").and_then(|v| v.as_str()) {
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    // event-level task_id extraction (A2aClientTaskSupport.extractTaskId)
    for event in events {
        if let Some(id) = event
            .get("task_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            return Some(id.to_string());
        }
        if let Some(t) = event.get("task").and_then(|v| v.as_object()) {
            if let Some(id) = t
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(id.to_string());
            }
            if let Some(id) = t
                .get("task_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(id.to_string());
            }
        }
        if let Some(au) = event.get("artifact_update").and_then(|v| v.as_object()) {
            if let Some(id) = au
                .get("task_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(id.to_string());
            }
        }
        if let Some(su) = event.get("status_update").and_then(|v| v.as_object()) {
            if let Some(id) = su
                .get("task_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                return Some(id.to_string());
            }
        }
    }
    None
}

/// `selectResponseEvent`: pick the richest event when no merge applies.
/// Mirrors Java.
fn select_response_event(events: &[Value]) -> Option<Value> {
    let mut message_with_text: Option<&Value> = None;
    let mut task_with_content: Option<&Value> = None;
    let mut artifact_update: Option<&Value> = None;
    let mut latest_task: Option<&Value> = None;
    for event in events {
        if let Some(msg) = event.get("message") {
            if has_text_parts(msg.get("parts").unwrap_or(&Value::Null)) {
                message_with_text = Some(event);
            }
        }
        if let Some(task) = event.get("task") {
            latest_task = Some(event);
            if task_has_content(task) {
                task_with_content = Some(event);
            }
        }
        if event.get("artifact_update").is_some() {
            artifact_update = Some(event);
        }
    }
    if let Some(m) = message_with_text {
        return Some(m.clone());
    }
    if let Some(t) = task_with_content {
        return Some(t.clone());
    }
    if let Some(a) = artifact_update {
        return Some(a.clone());
    }
    if let Some(t) = latest_task {
        return Some(t.clone());
    }
    events.last().cloned()
}

/// `taskHasContent`: a task has artifacts or a status message with text.
fn task_has_content(task: &Value) -> bool {
    let obj = match task.as_object() {
        Some(o) => o,
        None => return false,
    };
    if let Some(arts) = obj.get("artifacts").and_then(|v| v.as_array()) {
        if !arts.is_empty() {
            return true;
        }
    }
    if let Some(status) = obj.get("status") {
        if let Some(msg) = status.as_object().and_then(|o| o.get("message")) {
            return has_text_parts(msg.get("parts").unwrap_or(&Value::Null));
        }
    }
    false
}

/// `messageHasText`.
#[allow(dead_code)]
fn message_has_text(message: &Value) -> bool {
    has_text_parts(message.get("parts").unwrap_or(&Value::Null))
}

/// `mergeInputRequiredOnly`: pure input-required merge (no artifact updates).
/// Mirrors Java.
fn merge_input_required_only(events: &[Value]) -> Option<Value> {
    let mut latest_envelope: Option<Value> = None;
    let mut input_required_status: Option<Value> = None;
    for event in events {
        if let Some(su) = event.get("status_update") {
            if let Some(status) = extract_status_from_update(su) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        input_required_status =
                            prefer_richer_status(input_required_status, status.clone());
                    }
                }
            }
        }
        if let Some(task) = event.get("task") {
            latest_envelope = Some(from_a2a_response(event));
            if let Some(status) = extract_task_status(task) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        input_required_status =
                            prefer_richer_status(input_required_status, status.clone());
                    }
                }
            }
        }
    }
    let _ = input_required_status?;
    let mut merged = match &latest_envelope {
        Some(env) => env.clone(),
        None => serde_json::Map::new().into(),
    };
    if let Some(m) = merged.as_object_mut() {
        m.insert(
            "status".to_string(),
            Value::String("input-required".to_string()),
        );
        m.insert(
            "result_type".to_string(),
            Value::String("input_required".to_string()),
        );
        let prompt = resolve_input_required_prompt(events);
        let output = prefer_input_required_output(prompt, None);
        if let Some(o) = output {
            if !o.trim().is_empty() {
                m.insert("output".to_string(), Value::String(o));
            }
        }
        let task_id = resolve_task_id(events, latest_envelope.as_ref());
        if let Some(id) = task_id {
            if !id.is_empty() {
                m.insert("task_id".to_string(), Value::String(id));
            }
        }
    }
    Some(merged)
}

/// Prefer the richer of two status maps (longer message text wins).
fn prefer_richer_status(current: Option<Value>, candidate: Value) -> Option<Value> {
    match current {
        None => Some(candidate),
        Some(cur) => {
            let cur_text = extract_status_message_text(&cur);
            let cand_text = extract_status_message_text(&candidate);
            if let Some(c) = &cand_text {
                if !c.trim().is_empty()
                    && (cur_text.is_none()
                        || c.len() > cur_text.as_ref().map(|s| s.len()).unwrap_or(0))
                {
                    return Some(candidate);
                }
            }
            Some(cur)
        }
    }
}

/// `mergeStreamingArtifactEvents`: the artifact-aware merge path.
/// Mirrors Java.
fn merge_streaming_artifact_events(events: &[Value]) -> Value {
    let mut text_builder = String::new();
    let mut latest_envelope: Option<Value> = None;
    let mut input_required_status: Option<Value> = None;
    for event in events {
        if event.get("artifact_update").is_some() {
            let partial = from_a2a_response(event);
            latest_envelope = Some(partial.clone());
            if !is_working_delegation_artifact_update(event) {
                if let Some(t) = artifact_text_from_event(event) {
                    text_builder.push_str(&t);
                }
            }
            continue;
        }
        if let Some(su) = event.get("status_update") {
            if let Some(status) = extract_status_from_update(su) {
                if let Some(state) = status
                    .as_object()
                    .and_then(|o| o.get("state"))
                    .and_then(|v| v.as_str())
                {
                    if is_input_required_state(state) {
                        input_required_status =
                            prefer_richer_status(input_required_status, status.clone());
                    }
                    // COMPLETE settle body lives on status.message; keep it as the
                    // envelope so mid-flight "▶ 调用 …" artifacts cannot win when the
                    // SDK task map is empty.
                    if is_completed_state(state) {
                        latest_envelope = Some(from_a2a_response(event));
                    }
                }
            }
        }
        if event.get("task").is_some() {
            let from_task = from_a2a_response(event);
            // Prefer the status_update COMPLETE envelope when the task map has no
            // settle text of its own.
            if latest_envelope.is_none() || extract_envelope_text(&from_task).is_some() {
                latest_envelope = Some(from_task);
            }
            if let Some(task) = event.get("task") {
                if let Some(status) = extract_task_status(task) {
                    if let Some(state) = status
                        .as_object()
                        .and_then(|o| o.get("state"))
                        .and_then(|v| v.as_str())
                    {
                        if is_input_required_state(state) {
                            input_required_status =
                                prefer_richer_status(input_required_status, status.clone());
                        }
                    }
                }
            }
        }
    }
    let merged_text = text_builder.trim().to_string();
    let mut merged = match &latest_envelope {
        Some(env) => env.clone(),
        None => serde_json::Map::new().into(),
    };
    if let Some(m) = merged.as_object_mut() {
        if let Some(ref _status) = input_required_status {
            m.insert(
                "status".to_string(),
                Value::String("input-required".to_string()),
            );
            m.insert(
                "result_type".to_string(),
                Value::String("input_required".to_string()),
            );
            let prompt = resolve_input_required_prompt(events);
            let output = prefer_input_required_output(prompt, Some(merged_text.clone()));
            if let Some(o) = output {
                if !o.trim().is_empty() {
                    m.insert("output".to_string(), Value::String(o));
                }
            }
            let task_id = resolve_task_id(events, latest_envelope.as_ref());
            if let Some(id) = task_id {
                if !id.is_empty() {
                    m.insert("task_id".to_string(), Value::String(id));
                }
            }
            return merged;
        }
        m.insert("status".to_string(), Value::String("completed".to_string()));
        m.insert(
            "result_type".to_string(),
            Value::String("answer".to_string()),
        );
        let completed_prompt = resolve_completed_status_prompt(events);
        let from_envelope = extract_envelope_text(latest_envelope.as_ref().unwrap_or(&Value::Null));
        let settle_body = prefer_longer_text(completed_prompt, from_envelope);
        let output = prefer_completed_settle_body(&merged_text, settle_body);
        if let Some(o) = output {
            if !o.trim().is_empty() {
                m.insert("output".to_string(), Value::String(o));
            }
        }
    }
    apply_terminal_failure_semantics(&mut merged, events);
    merged
}

/// Propagate terminal artifact metadata (`stage=failed/cancelled`, `error=true`)
/// onto the merged tool result so SA rails can route failed vs superseded MCP
/// cancel vs success. Mirrors Java
/// `A2aEventResultMerger.applyTerminalFailureSemantics`.
///
/// Scans events newest-first and stops at the first non-`display_style=status`
/// artifact metadata that is terminal — mid-flight "▶ 调用 …" status artifacts
/// are skipped so they cannot mask a later success or an earlier real failure.
fn apply_terminal_failure_semantics(merged: &mut Value, events: &[Value]) {
    for event in events.iter().rev() {
        let Some(metadata) = read_result_artifact_metadata(event) else {
            continue;
        };
        if metadata
            .get("display_style")
            .and_then(|v| v.as_str())
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("status"))
        {
            continue;
        }
        let stage = metadata
            .get("stage")
            .and_then(|v| v.as_str())
            .map(str::trim);
        let failed = metadata.get("error").and_then(|v| v.as_bool()) == Some(true)
            || stage.is_some_and(|s| {
                s.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_FAILED)
            });
        let cancelled = stage.is_some_and(|s| {
            s.eq_ignore_ascii_case(RemoteDelegationProgressPayload::STAGE_CANCELLED)
        });
        if !failed && !cancelled {
            continue;
        }
        let default_stage = if failed {
            RemoteDelegationProgressPayload::STAGE_FAILED
        } else {
            stage.unwrap_or(RemoteDelegationProgressPayload::STAGE_CANCELLED)
        };
        let meta = merge_terminal_meta(merged.get("_meta"), &metadata, default_stage);
        if let Some(m) = merged.as_object_mut() {
            if failed {
                m.insert("error".to_string(), Value::Bool(true));
            }
            m.insert("_meta".to_string(), meta);
        }
        return;
    }
}

/// Overlay `artifact_metadata` onto any existing `_meta` without clobbering
/// keys already present, then guarantee a `stage`. Mirrors Java
/// `mergeTerminalMeta` (`putIfAbsent` semantics, blank values skipped).
fn merge_terminal_meta(
    existing_meta: Option<&Value>,
    artifact_metadata: &serde_json::Map<String, Value>,
    default_stage: &str,
) -> Value {
    let mut meta = existing_meta
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    for (key, value) in artifact_metadata {
        if value.is_null() {
            continue;
        }
        let blank = value.as_str().is_some_and(|s| s.trim().is_empty());
        if blank || meta.contains_key(key) {
            continue;
        }
        meta.insert(key.clone(), value.clone());
    }
    let stage_missing = meta
        .get("stage")
        .and_then(|v| v.as_str())
        .is_none_or(|s| s.trim().is_empty());
    if stage_missing {
        meta.insert(
            "stage".to_string(),
            Value::String(default_stage.to_string()),
        );
    }
    Value::Object(meta)
}

/// Read `artifact_update.artifact.metadata` as an object, or `None` when the
/// event is not an artifact update or carries no metadata. Mirrors Java
/// `readResultArtifactMetadata`.
fn read_result_artifact_metadata(event: &Value) -> Option<serde_json::Map<String, Value>> {
    let metadata = event
        .get("artifact_update")?
        .get("artifact")?
        .get("metadata")?
        .as_object()?;
    if metadata.is_empty() {
        None
    } else {
        Some(metadata.clone())
    }
}

/// Merge a batch of raw A2A wire-map events into a single openjiuwen agent
/// result map. Rust port of Java `A2aEventResultMerger.merge`.
///
/// `events` is a JSON array of wire-maps: `{"task":..}` / `{"message":..}` /
/// `{"status_update":..}` / `{"artifact_update":..}` (the shape
/// `JniA2aClient.pollEvent` / Rust `client_event_to_map` produces).
///
/// Dispatch mirrors Java:
/// 1. artifact-aware: if any event has `artifact_update`, use
///    [`merge_streaming_artifact_events`];
/// 2. input-required-only: if no artifacts and an input-required status exists,
///    use [`merge_input_required_only`];
/// 3. generic: concat each event's transformed text; if non-blank, emit
///    `{output, result_type:"answer", ...latest}`;
/// 4. fallback: [`select_response_event`] → [`from_a2a_response`].
pub fn merge_raw_events(events: &[Value]) -> Value {
    let mut merged = merge_raw_events_inner(events);
    apply_gated_tool_call_metadata(&mut merged, events);
    merged
}

fn merge_raw_events_inner(events: &[Value]) -> Value {
    if events.is_empty() {
        return from_a2a_response(&Value::Null);
    }
    let has_artifact_updates = events.iter().any(|e| e.get("artifact_update").is_some());
    if has_artifact_updates {
        return merge_streaming_artifact_events(events);
    }
    if let Some(input_required) = merge_input_required_only(events) {
        return input_required;
    }
    // generic text accumulation
    let mut text_builder = String::new();
    let mut latest: Option<Value> = None;
    for event in events {
        let partial = from_a2a_response(event);
        latest = Some(partial.clone());
        // appendExtractedText
        let env_obj = partial.as_object();
        let added = if let Some(o) = env_obj {
            if let Some(output) = o.get("output").and_then(|v| v.as_str()) {
                if !output.trim().is_empty() {
                    Some(output.to_string())
                } else {
                    None
                }
            } else if let Some(response) = o.get("response").and_then(|v| v.as_str()) {
                if !response.trim().is_empty() {
                    Some(response.to_string())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        if let Some(t) = added {
            if !text_builder.is_empty() {
                text_builder.push('\n');
            }
            text_builder.push_str(&t);
        } else if let Some(o) = env_obj {
            // appendArtifactText
            if let Some(arr) = o.get("artifacts").and_then(|v| v.as_array()) {
                for art in arr {
                    if let Some(t) =
                        extract_text_from_parts(art.get("parts").unwrap_or(&Value::Null))
                    {
                        text_builder.push_str(&t);
                    }
                }
            }
        }
    }
    let merged_text = text_builder.trim().to_string();
    if !merged_text.is_empty() {
        let mut merged = match &latest {
            Some(env) => env.clone(),
            None => serde_json::Map::new().into(),
        };
        if let Some(m) = merged.as_object_mut() {
            m.insert("output".to_string(), Value::String(merged_text));
            m.insert(
                "result_type".to_string(),
                Value::String("answer".to_string()),
            );
        }
        return merged;
    }
    match select_response_event(events) {
        Some(ev) => from_a2a_response(&ev),
        None => from_a2a_response(&Value::Null),
    }
}

/// Lift explicit tool-call gate metadata from status messages/artifacts into
/// the merged result. This is the Rust equivalent of Java's
/// `A2aMergeToolGate.apply`; it intentionally does not inspect output text.
fn apply_gated_tool_call_metadata(merged: &mut Value, events: &[Value]) {
    let mut gate = Map::new();
    for event in events {
        collect_gate_from_status_message(&mut gate, event);
        collect_gate_from_artifact(
            &mut gate,
            event.get("artifact_update").and_then(|v| v.get("artifact")),
        );
        if let Some(task) = event.get("task") {
            if let Some(status) = task.get("status") {
                collect_gate_from_message(&mut gate, status.get("message"));
            }
            if let Some(artifacts) = task.get("artifacts").and_then(Value::as_array) {
                for artifact in artifacts {
                    collect_gate_from_metadata(&mut gate, artifact.get("metadata"));
                }
            }
        }
    }
    if gate.is_empty() {
        return;
    }

    let output_is_blank = merged
        .get("output")
        .and_then(Value::as_str)
        .is_none_or(|text| text.trim().is_empty());
    let gated_output = output_is_blank
        .then(|| find_gated_artifact_text(merged, events))
        .flatten();

    let Some(result) = merged.as_object_mut() else {
        return;
    };
    let mut meta = result
        .get("_meta")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (key, value) in &gate {
        meta.insert(key.clone(), value.clone());
    }
    result.insert("_meta".to_string(), Value::Object(meta));
    result.insert(
        "result_type".to_string(),
        Value::String(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED.to_string()),
    );
    if let Some(planned) = gate.get(GatedToolCallKeys::META_PLANNED_TOOL_CALLS) {
        result.insert(
            GatedToolCallKeys::META_PLANNED_TOOL_CALLS.to_string(),
            planned.clone(),
        );
    }
    if let Some(text) = gated_output {
        result.insert("output".to_string(), Value::String(text));
    }
}

fn collect_gate_from_status_message(gate: &mut Map<String, Value>, event: &Value) {
    let Some(update) = event.get("status_update") else {
        return;
    };
    collect_gate_from_message(gate, update.get("status").and_then(|s| s.get("message")));
}

fn collect_gate_from_message(gate: &mut Map<String, Value>, message: Option<&Value>) {
    if let Some(metadata) = message.and_then(|m| m.get("metadata")) {
        collect_gate_from_metadata(gate, Some(metadata));
    }
}

fn collect_gate_from_artifact(gate: &mut Map<String, Value>, artifact: Option<&Value>) {
    collect_gate_from_metadata(gate, artifact.and_then(|a| a.get("metadata")));
}

fn collect_gate_from_metadata(gate: &mut Map<String, Value>, metadata: Option<&Value>) {
    let Some(metadata) = metadata.and_then(Value::as_object) else {
        return;
    };
    if !has_gated_metadata(metadata) {
        return;
    }
    for key in [
        GatedToolCallKeys::META_GATE_KIND,
        GatedToolCallKeys::META_PLANNED_TOOL_CALLS,
    ] {
        if let Some(value) = metadata.get(key).filter(|value| !value.is_null()) {
            gate.insert(key.to_string(), value.clone());
        }
    }
    if metadata
        .get("result_type")
        .and_then(Value::as_str)
        .is_some_and(|value| {
            value
                .trim()
                .eq_ignore_ascii_case(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
        })
    {
        gate.insert(
            "result_type".to_string(),
            Value::String(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED.to_string()),
        );
    }
    if metadata
        .get(A2A_ARTIFACT_STATUS_KEY)
        .and_then(parse_i64)
        .is_some_and(|status| status == A2A_ARTIFACT_STATUS_TOOL_CALL_GATED)
    {
        gate.entry(GatedToolCallKeys::META_GATE_KIND.to_string())
            .or_insert_with(|| Value::String(GatedToolCallKeys::GATE_KIND_TOOL_CALL.to_string()));
        gate.entry("result_type".to_string()).or_insert_with(|| {
            Value::String(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED.to_string())
        });
    }
}

fn find_gated_artifact_text(merged: &Value, events: &[Value]) -> Option<String> {
    let mut last = None;
    if let Some(artifacts) = merged.get("artifacts").and_then(Value::as_array) {
        for artifact in artifacts {
            if is_gated_artifact(artifact) {
                last = extract_text_from_parts(artifact.get("parts").unwrap_or(&Value::Null));
            }
        }
    }
    if last.is_some() {
        return last;
    }
    for event in events {
        if let Some(artifact) = event.get("artifact_update").and_then(|v| v.get("artifact")) {
            if is_gated_artifact(artifact) {
                last = extract_text_from_parts(artifact.get("parts").unwrap_or(&Value::Null));
            }
        }
        if let Some(artifacts) = event
            .get("task")
            .and_then(|task| task.get("artifacts"))
            .and_then(Value::as_array)
        {
            for artifact in artifacts {
                if is_gated_artifact(artifact) {
                    last = extract_text_from_parts(artifact.get("parts").unwrap_or(&Value::Null));
                }
            }
        }
    }
    last.filter(|text| !text.trim().is_empty())
}

fn is_gated_artifact(artifact: &Value) -> bool {
    artifact
        .get("metadata")
        .and_then(Value::as_object)
        .is_some_and(has_gated_metadata)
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
        "query" | "question" | "sessionId" | "conversation_id" | "task_id" | "metadata"
    )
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

    if let Some(cid) = obj.get("context_id").and_then(|v| v.as_str()) {
        if !cid.is_empty() {
            inputs.insert("sessionId".to_string(), Value::String(cid.to_string()));
            inputs.insert(
                "conversation_id".to_string(),
                Value::String(cid.to_string()),
            );
        }
    }
    if let Some(tid) = obj.get("task_id").and_then(|v| v.as_str()) {
        if !tid.is_empty() {
            inputs.insert("task_id".to_string(), Value::String(tid.to_string()));
        }
    }
    // copy metadata entries (mirrors Java: every metadata key → inputs).
    if let Some(meta) = obj.get("metadata").and_then(|v| v.as_object()) {
        for (k, v) in meta {
            inputs.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::Object(inputs))
}

#[cfg(test)]
mod raw_merge_tests {
    use super::*;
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
    #[test]
    fn merge_raw_events_cancelled_stage_does_not_set_error() {
        let events = vec![json!({
            "artifact_update": {
                "task_id": "t1",
                "artifact": {
                    "artifact_id": "nav_result",
                    "parts": [ { "text": "已取消" } ],
                    "metadata": { "stage": "cancelled" }
                }
            }
        })];
        let m = merge_raw_events(&events);
        assert!(m.get("error").is_none(), "cancelled is not a failure");
        assert_eq!(m["_meta"]["stage"].as_str(), Some("cancelled"));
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

    #[test]
    fn merge_raw_events_generic_text_emits_answer() {
        let events = vec![
            json!({ "message": { "parts": [ { "text": "line one" } ] } }),
            json!({ "message": { "parts": [ { "text": "line two" } ] } }),
        ];
        let m = merge_raw_events(&events);
        assert_eq!(m["result_type"].as_str(), Some("answer"));
        let out = m["output"].as_str().unwrap();
        assert!(out.contains("line one"));
        assert!(out.contains("line two"));
    }

    #[test]
    fn merge_raw_events_empty_returns_completed_shell() {
        let m = merge_raw_events(&[]);
        assert_eq!(m["status"].as_str(), Some("completed"));
    }

    #[test]
    fn display_status_noise_detected() {
        assert!(is_display_status_noise("▶ 调用 search_poi\n"));
        assert!(is_display_status_noise("▶ 调用 search_poi"));
        assert!(!is_display_status_noise(
            "▶ 调用 search_poi\nPOI result body"
        ));
        assert!(is_display_status_noise(""));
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
    fn build_request_missing_query_errors() {
        let inputs = json!({ "conversation_id": "ctx-1" });
        assert!(build_send_message_request(&inputs).is_err());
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
        let events = vec![json!({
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
        })];
        let result = merge_raw_events(&events);
        assert_eq!(result["result_type"], json!("tool_call_gated"));
        assert_eq!(result["_meta"]["gate_kind"], json!("tool_call_gated"));
        assert_eq!(result["planned_tool_calls"][0]["name"], json!("search"));
        assert_eq!(result["output"], json!("等待批准"));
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
        assert_eq!(
            normalize_json_rpc_url("http://h:8080"),
            "http://h:8080/a2a/jsonrpc"
        );
        assert_eq!(
            normalize_json_rpc_url("http://h:8080/"),
            "http://h:8080/a2a/jsonrpc"
        );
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
        assert_eq!(
            strip_json_rpc_path("http://h:8080/a2a/jsonrpc"),
            "http://h:8080"
        );
        assert_eq!(
            strip_json_rpc_path("http://h:8080/a2a/jsonrpc/"),
            "http://h:8080"
        );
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
        assert!(is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_COMPLETED"}})
        ));
        assert!(is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_FAILED"}})
        ));
        assert!(is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_CANCELED"}})
        ));
        assert!(is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_REJECTED"}})
        ));
        assert!(!is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_WORKING"}})
        ));
        assert!(!is_terminal_task(
            &json!({"status": {"state": "TASK_STATE_INPUT_REQUIRED"}})
        ));
        assert!(!is_terminal_task(
            &json!({"status": {"state": "completed"}})
        ));
        assert!(!is_terminal_task(&json!({})));
    }

    #[test]
    fn is_terminal_client_event_per_variant() {
        assert!(is_terminal_client_event(&task_event(
            "TASK_STATE_COMPLETED"
        )));
        assert!(!is_terminal_client_event(&task_event("TASK_STATE_WORKING")));
        assert!(is_terminal_client_event(&status_update_event(
            "TASK_STATE_FAILED"
        )));
        assert!(!is_terminal_client_event(&status_update_event(
            "TASK_STATE_INPUT_REQUIRED"
        )));
        assert!(!is_terminal_client_event(&artifact_update_event(
            "t1", true
        )));
        assert!(!is_terminal_client_event(&artifact_update_event(
            "t1", false
        )));
        assert!(!is_terminal_client_event(&A2aEvent::Message {
            message: json!({})
        }));
    }

    #[test]
    fn input_required_and_releasable_checks_are_exact() {
        assert!(is_releasable_task(
            &json!({"status": {"state": "TASK_STATE_COMPLETED"}})
        ));
        assert!(is_releasable_task(
            &json!({"status": {"state": "TASK_STATE_INPUT_REQUIRED"}})
        ));
        assert!(!is_releasable_task(
            &json!({"status": {"state": "TASK_STATE_INPUT_PROCESSING"}})
        ));

        assert!(is_input_required_client_event(&status_update_event(
            "TASK_STATE_INPUT_REQUIRED"
        )));
        assert!(!is_input_required_client_event(&status_update_event(
            "TASK_STATE_INPUT_PROCESSING"
        )));
        assert!(!is_releasable_client_event(&artifact_update_event(
            "t1", true
        )));
    }

    #[test]
    fn extract_task_id_per_variant() {
        assert_eq!(
            extract_task_id(&task_event("TASK_STATE_WORKING")).as_deref(),
            Some("t1")
        );
        assert_eq!(
            extract_task_id(&status_update_event("TASK_STATE_WORKING")).as_deref(),
            Some("t1")
        );
        assert_eq!(
            extract_task_id(&artifact_update_event("t9", true)).as_deref(),
            Some("t9")
        );
        assert_eq!(
            extract_task_id(&A2aEvent::Message { message: json!({}) }),
            None
        );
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
        assert_eq!(
            extract_task_id_from_map(&json!({"task": {"id": "  "}})),
            None
        );
        assert_eq!(extract_task_id_from_map(&json!({})), None);
    }

    #[test]
    fn describe_event_and_mapped_kind() {
        assert_eq!(
            describe_event_kind(&task_event("TASK_STATE_WORKING")),
            "task"
        );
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
        assert_eq!(
            describe_mapped_event_kind(&json!({"task": {}, "status_update": {}})),
            "status_update"
        );
        assert_eq!(
            describe_mapped_event_kind(&json!({"status_update": {}})),
            "status_update"
        );
        assert_eq!(
            describe_mapped_event_kind(&json!({"artifact_update": {}})),
            "artifact_update"
        );
        assert_eq!(
            describe_mapped_event_kind(&json!({"message": {}})),
            "message"
        );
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
            m.metadata
                .as_ref()
                .and_then(|md| md.get("src"))
                .and_then(|v| v.as_str()),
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
        // A pure `▶ 调用 …` status line carries no real body -> noise, filtered
        // out (Java `isDisplayStatusNoise` regex `(?m)^▶\s*调用[^\n]*\n?` strips
        // every such line, leaving the body blank).
        let events = vec![artifact_update_with("t4", "nav_result", "▶ 调用", true)];
        let m = merge_events(&events);
        assert!(m.get("output").is_none());
        // A status line with the tool name is still noise: the whole line is
        // stripped, so nothing survives.
        let events2 = vec![artifact_update_with(
            "t4",
            "nav_result",
            "▶ 调用 nav tool",
            true,
        )];
        let m2 = merge_events(&events2);
        assert!(m2.get("output").is_none());
        // A status line followed by a real body survives (not pure noise), but
        // the typed merger keeps the full text including the marker line — it
        // uses `is_display_status_noise` only as a skip-gate, not a stripper.
        let events3 = vec![artifact_update_with(
            "t4",
            "nav_result",
            "▶ 调用 nav tool\nreal answer",
            true,
        )];
        let m3 = merge_events(&events3);
        assert!(m3["output"].as_str().unwrap_or("").contains("real answer"));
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

    #[test]
    fn extract_text_flat_text_part() {
        // `{"text": "hi"}` — the common flat case must keep working.
        let parts = json!([{ "text": "hi" }]);
        assert_eq!(extract_text_from_parts(&parts).as_deref(), Some("hi"));
        assert!(has_text_parts(&parts));
    }

    #[test]
    fn extract_text_nested_text_part_is_unwrapped() {
        // Java `A2aMapUtils:96-101`: a `{value: {text: {text: "..."}}}` — the
        // SDK TextPart after a JSON round-trip — nests a map under `text`.
        // Rust must unwrap one level and pick the inner `text`/`content`/`value`.
        let parts = json!([{ "text": { "text": "hello" } }]);
        assert_eq!(extract_text_from_parts(&parts).as_deref(), Some("hello"));
    }

    #[test]
    fn extract_text_nested_content_used_when_no_text() {
        let parts = json!([{ "text": { "content": "from-content" } }]);
        assert_eq!(
            extract_text_from_parts(&parts).as_deref(),
            Some("from-content")
        );
    }

    #[test]
    fn extract_text_blank_nested_gives_none() {
        // Blank nested value → nothing, matching Java `firstNonBlank`.
        let parts = json!([{ "text": { "text": "", "content": "  " } }]);
        assert_eq!(extract_text_from_parts(&parts), None);
    }

    #[test]
    fn extract_text_joins_parts_with_newline() {
        let parts = json!([{ "text": "a" }, { "text": "b" }]);
        assert_eq!(extract_text_from_parts(&parts).as_deref(), Some("a\nb"));
    }

    #[test]
    fn openjiuwen_agent_card_to_a2a_builds_real_card() {
        let card = json!({
            "id": "navi",
            "name": "Navi",
            "description": "点餐助手",
            "input_params": {"type": "object"},
            "output_params": {"type": "string"}
        });
        let a2a = openjiuwen_agent_card_to_a2a(&card, "http://h:1/a2a/jsonrpc/").expect("card");
        assert_eq!(a2a.name, "Navi");
        // description folds base + [input_params] + [output_params] (java buildDescription).
        assert!(a2a.description.contains("点餐助手"));
        assert!(a2a.description.contains("[input_params]"));
        assert!(a2a.description.contains("[output_params]"));
        // interface points at the endpoint, JSONRPC binding.
        assert_eq!(a2a.supported_interfaces.len(), 1);
        assert_eq!(a2a.supported_interfaces[0].url, "http://h:1/a2a/jsonrpc/");
        assert_eq!(a2a.supported_interfaces[0].protocol_binding, "JSONRPC");
        // modes default to the shared Java-aligned constants.
        assert_eq!(
            a2a.default_input_modes,
            vec!["text/plain", "application/json"]
        );
    }

    #[test]
    fn openjiuwen_agent_card_to_a2a_description_omits_blank_sections() {
        // No input/output params → description stays just the base (strip'd).
        let card = json!({"id": "x", "name": "X", "description": "  hi  "});
        let a2a = openjiuwen_agent_card_to_a2a(&card, "http://h:1/").expect("card");
        assert_eq!(a2a.description, "hi");
        assert!(!a2a.description.contains("[input_params]"));
        assert!(!a2a.description.contains("[output_params]"));
    }

    #[test]
    fn openjiuwen_agent_card_to_a2a_null_returns_none() {
        assert!(openjiuwen_agent_card_to_a2a(&Value::Null, "http://h:1/").is_none());
        // A non-object (e.g. string) also yields None → caller falls back to placeholder.
        assert!(openjiuwen_agent_card_to_a2a(&Value::String("x".into()), "http://h:1/").is_none());
    }

    #[test]
    fn serialize_param_payload_wraps_scalar_in_value() {
        // java serializeParamPayload: a non-Map scalar → {"value": <scalar>} pretty JSON.
        let raw = json!({"description": "d"});
        let text = super::serialize_param_payload(raw.get("description"));
        assert!(text.contains("\"value\""), "scalar must wrap: {text}");
        // null → empty.
        assert_eq!(super::serialize_param_payload(None), "");
        assert_eq!(super::serialize_param_payload(Some(&Value::Null)), "");
    }
}
