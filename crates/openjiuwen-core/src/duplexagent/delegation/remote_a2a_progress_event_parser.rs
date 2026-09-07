//! A2A progress-event parser — mirrors Java `RemoteA2aProgressEventParser`.
//!
//! Pure-function cluster: parse a `delegation_progress` A2A stream event into a
//! [`RemoteDelegationProgressPayload`] (working / cancelled only; completed /
//! failed answer via tool return). Consumed by
//! [`remote_a2a_progress_speak_bridge`].

use serde_json::{Map, Value};

use crate::duplexagent::schema::remote_delegation_progress_payload::RemoteDelegationProgressPayload;

/// Whether an A2A event should be handled as in-flight progress — mirrors
/// Java `RemoteA2aProgressEventParser.shouldHandleInFlightProgress`
/// (working / cancelled only; completed/failed answer via tool return).
pub(crate) fn should_handle_in_flight_progress(stage: &str) -> bool {
    RemoteDelegationProgressPayload::STAGE_WORKING.eq_ignore_ascii_case(stage)
        || RemoteDelegationProgressPayload::STAGE_CANCELLED.eq_ignore_ascii_case(stage)
}

/// Collect progress metadata from event `metadata` / `_meta` / artifacts —
/// mirrors Java `RemoteA2aProgressEventParser.collectProgressMetadata`.
pub(crate) fn collect_progress_metadata(event: &Value) -> Map<String, Value> {
    let mut metadata = Map::new();
    if let Some(m) = event.get("metadata").and_then(|v| v.as_object()) {
        for (k, v) in m {
            metadata.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    if let Some(meta) = event.get("_meta").and_then(|v| v.as_object()) {
        for (k, v) in meta {
            metadata.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    if let Some(artifacts) = event.get("artifacts").and_then(|v| v.as_array()) {
        for artifact in artifacts {
            if let Some(meta) = artifact
                .get("metadata")
                .and_then(|v| v.as_object())
            {
                for (k, v) in meta {
                    metadata.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
    }
    metadata
}

/// Extract concatenated artifact text — mirrors Java
/// `RemoteA2aProgressEventParser.extractArtifactText`.
pub(crate) fn extract_artifact_text(event: &Value) -> Option<String> {
    let artifacts = event.get("artifacts").and_then(|v| v.as_array())?;
    if artifacts.is_empty() {
        return None;
    }
    let mut text = String::new();
    for artifact in artifacts {
        let parts = artifact.get("parts").and_then(|v| v.as_array());
        if let Some(parts) = parts {
            for part in parts {
                if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                    if !t.trim().is_empty() {
                        text.push_str(t);
                    }
                }
            }
        }
    }
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

pub(crate) fn string_or_none(v: Option<&Value>) -> Option<String> {
    v.and_then(|v| match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        other => other.as_str().map(|s| s.to_string()),
    })
    .filter(|s| !s.trim().is_empty())
}

/// Whether the event is a delegation-progress event — mirrors Java
/// `RemoteA2aProgressEventParser.isDelegationProgress` (result_type in
/// metadata or event == `delegation_progress`).
pub(crate) fn is_delegation_progress(metadata: &Map<String, Value>, event: &Value) -> bool {
    let result_type = metadata
        .get("result_type")
        .or_else(|| event.get("result_type"));
    result_type
        .and_then(|v| v.as_str())
        .map(|s| s.eq_ignore_ascii_case("delegation_progress"))
        .unwrap_or(false)
}

/// Parse a progress payload from an A2A event — mirrors Java
/// `RemoteA2aProgressEventParser.parseProgressPayload`.
pub(crate) fn parse_progress_payload(
    event: &Value,
    tool_name: &str,
    sa_session_id: Option<&str>,
) -> Option<RemoteDelegationProgressPayload> {
    let metadata = collect_progress_metadata(event);
    if !is_delegation_progress(&metadata, event) {
        return None;
    }
    let stage = string_or_none(metadata.get("stage"))?;
    let mcp_task_id = string_or_none(metadata.get("mcp_task_id"));
    let a2a_task_id = string_or_none(metadata.get("a2a_task_id"));
    // Progress body: event output, then artifact parts, then metadata.message.
    let message = string_or_none(event.get("output"))
        .or_else(|| extract_artifact_text(event))
        .or_else(|| string_or_none(metadata.get("message")))
        .unwrap_or_else(|| "（无正文）".to_string());
    Some(RemoteDelegationProgressPayload {
        sa_session_id: sa_session_id.unwrap_or("").to_string(),
        stage,
        message: Some(message),
        tool_name: Some(tool_name.to_string()),
        mcp_task_id,
        correlation_id: string_or_none(metadata.get("correlation_id")),
        a2a_task_id,
        call_id: string_or_none(metadata.get("call_id")),
    })
}
