//! Tool-call gate lift helpers — mirrors Java `A2aMergeToolGate`.
//!
//! Collects the tool-call gate metadata on an INPUT_REQUIRED merge result —
//! raises `result_type` / `_meta`, and back-fills the gated park body when the
//! IR `status.message` is empty. Only explicit protocol fields are read; no
//! output-text sniffing.

use serde_json::{Map, Value};

use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;
use crate::extension::a2a::client::merge::merged_a2a_result::MergedA2aResult;
use crate::extension::a2a::common::a2a_artifact_status::{
    A2A_ARTIFACT_STATUS_KEY, A2A_ARTIFACT_STATUS_TOOL_CALL_GATED,
};
use crate::extension::a2a::common::a2a_map_utils::extract_text_from_parts;
use crate::extension::a2a::common::a2a_transformer::from_a2a_response;

/// Java `A2aMergeToolGate.apply(merged, events, inputRequiredStatus)`: fold
/// gate fields found on the IR message metadata and on every frame's
/// artifacts into `_meta`, raise `result_type` to `tool_call_gated`, and
/// surface a gated artifact body when the IR status message was blank.
pub(crate) fn apply(
    merged: &mut MergedA2aResult,
    events: &[Value],
    input_required_status: Option<&Value>,
) {
    let mut gate: Map<String, Value> = Map::new();
    // The gate fields hang on the IR message.metadata, or on the artifacts
    // metadata of any frame (including GetTask snapshots).
    if let Some(ir_status) = input_required_status {
        if let Some(message) = ir_status.get("message").and_then(|v| v.as_object()) {
            collect_gate_fields(&mut gate, message.get("metadata"));
        }
    }
    for event in events {
        let partial = from_a2a_response(event);
        collect_gate_from_artifacts(&mut gate, partial.get("artifacts"));
    }
    if !is_gated_meta(&gate) {
        return;
    }
    let mut meta_out = Map::new();
    if !merged.meta.is_empty() {
        meta_out.extend(merged.meta.clone());
    }
    for (key, value) in &gate {
        meta_out.insert(key.clone(), value.clone());
    }
    merged.meta = meta_out;
    merged.result_type = Some(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED.to_string());
    if merged.planned_tool_calls.is_none() {
        merged.planned_tool_calls = gate
            .get(GatedToolCallKeys::META_PLANNED_TOOL_CALLS)
            .cloned();
    }
    // Surface the gated body from artifacts when the IR status.message was
    // empty.
    let output_blank = merged
        .output
        .as_ref()
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if output_blank {
        let artifacts_value = Value::Array(
            merged
                .artifacts
                .iter()
                .cloned()
                .map(Value::Object)
                .collect(),
        );
        let mut gated_body = find_gated_artifact_text(Some(&artifacts_value));
        if gated_body.is_none() {
            for event in events {
                let partial = from_a2a_response(event);
                gated_body = find_gated_artifact_text(partial.get("artifacts"));
                if gated_body.is_some() {
                    break;
                }
            }
        }
        if let Some(text) = gated_body {
            merged.output = Some(text);
        }
    }
}

/// Whether metadata declares a tool-call gate (`result_type` or `gate_kind`).
/// Mirrors Java `A2aMergeToolGate.isGatedMeta` (the artifact-status check
/// belongs to [`is_gated_artifact`] in Java).
pub(crate) fn is_gated_meta(meta: &Map<String, Value>) -> bool {
    if meta.is_empty() {
        return false;
    }
    if let Some(result_type) = meta.get("result_type") {
        if !result_type.is_null()
            && stringified(result_type)
                .trim()
                .eq_ignore_ascii_case(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
        {
            return true;
        }
    }
    if let Some(gate_kind) = meta.get(GatedToolCallKeys::META_GATE_KIND) {
        if !gate_kind.is_null()
            && stringified(gate_kind)
                .trim()
                .eq_ignore_ascii_case(GatedToolCallKeys::GATE_KIND_TOOL_CALL)
        {
            return true;
        }
    }
    false
}

/// Whether metadata marks a tool-call gate via any accepted protocol field —
/// mirrors Java `hasGatedMetadata` used by the transformer envelope builder:
/// `result_type`, `gate_kind`, or the artifact-status code
/// (`TOOL_CALL_GATED`).
pub(crate) fn has_gated_metadata(metadata: &Map<String, Value>) -> bool {
    if is_gated_meta(metadata) {
        return true;
    }
    metadata
        .get(A2A_ARTIFACT_STATUS_KEY)
        .and_then(parse_i64)
        .is_some_and(|status| status == A2A_ARTIFACT_STATUS_TOOL_CALL_GATED)
}

/// Whether an artifact (normalized string-keyed map) is tool-call gated:
/// gated metadata, or artifact status `TOOL_CALL_GATED`. Mirrors Java
/// `A2aMergeToolGate.isGatedArtifact`.
pub(crate) fn is_gated_artifact(artifact: &Map<String, Value>) -> bool {
    let Some(metadata) = artifact.get("metadata").and_then(|v| v.as_object()) else {
        return false;
    };
    has_gated_metadata(metadata)
}

pub(crate) fn parse_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse::<i64>().ok())
}

// --- collect ---

/// Java `collectGateFields(gate, raw)`: collect the explicit gate keys from a
/// single metadata block. Only known keys; nothing is sniffed from text.
fn collect_gate_fields(gate: &mut Map<String, Value>, raw: Option<&Value>) {
    let Some(metadata) = raw.and_then(|v| v.as_object()) else {
        return;
    };
    if metadata.is_empty() {
        return;
    }
    if let Some(gate_kind) = metadata.get(GatedToolCallKeys::META_GATE_KIND) {
        if !gate_kind.is_null() {
            gate.insert(GatedToolCallKeys::META_GATE_KIND.to_string(), gate_kind.clone());
        }
    }
    if let Some(planned) = metadata.get(GatedToolCallKeys::META_PLANNED_TOOL_CALLS) {
        if !planned.is_null() {
            gate.insert(
                GatedToolCallKeys::META_PLANNED_TOOL_CALLS.to_string(),
                planned.clone(),
            );
        }
    }
    if let Some(result_type) = metadata.get("result_type") {
        if !result_type.is_null()
            && stringified(result_type)
                .trim()
                .eq_ignore_ascii_case(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
        {
            gate.insert("result_type".to_string(), result_type.clone());
        }
    }
    let artifact_status = metadata
        .get(A2A_ARTIFACT_STATUS_KEY)
        .and_then(parse_i64);
    if artifact_status == Some(A2A_ARTIFACT_STATUS_TOOL_CALL_GATED) {
        gate.entry(GatedToolCallKeys::META_GATE_KIND.to_string())
            .or_insert_with(|| {
                Value::String(GatedToolCallKeys::GATE_KIND_TOOL_CALL.to_string())
            });
        gate.entry("result_type".to_string()).or_insert_with(|| {
            Value::String(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED.to_string())
        });
    }
}

/// Java `collectGateFromArtifacts(gate, artifacts)`.
fn collect_gate_from_artifacts(gate: &mut Map<String, Value>, artifacts: Option<&Value>) {
    let Some(artifact_list) = artifacts.and_then(|v| v.as_array()) else {
        return;
    };
    for artifact in artifact_list {
        let Some(artifact_map) = artifact.as_object() else {
            continue;
        };
        collect_gate_fields(gate, artifact_map.get("metadata"));
    }
}

/// Java `findGatedArtifactText(artifacts)`: last gated artifact's parts text.
fn find_gated_artifact_text(artifacts: Option<&Value>) -> Option<String> {
    let Some(artifact_list) = artifacts.and_then(|v| v.as_array()) else {
        return None;
    };
    let mut last = None;
    for artifact in artifact_list {
        let Some(artifact_map) = artifact.as_object() else {
            continue;
        };
        if !is_gated_artifact(artifact_map) {
            continue;
        }
        let text = extract_text_from_parts(
            artifact_map
                .get("parts")
                .unwrap_or(&Value::Null),
        );
        if text.as_ref().is_some_and(|t| !t.trim().is_empty()) {
            last = text;
        }
    }
    last
}

/// Java `String.valueOf(value)` for the non-blank / equality checks.
fn stringified(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn merge_with_ir(meta: serde_json::Value) -> (MergedA2aResult, Vec<Value>) {
        let ir_status = json!({ "message": { "metadata": meta } });
        let events = vec![json!({
            "task": {
                "id": "t1",
                "status": { "state": "input-required", "message": { "metadata": meta } },
                "artifacts": [
                    {
                        "artifactId": "park",
                        "metadata": { "gate_kind": "tool_call_gated" },
                        "parts": [{ "type": "text", "text": "请选择：1 或 2" }]
                    }
                ]
            }
        })];
        let mut merged = MergedA2aResult {
            task_id: Some("t1".to_string()),
            status: Some("input-required".to_string()),
            ..Default::default()
        };
        apply(&mut merged, &events, Some(&ir_status));
        (merged, events)
    }

    #[test]
    fn gated_metadata_raises_result_type_and_meta() {
        let (merged, _) = merge_with_ir(json!({
            "gate_kind": "tool_call_gated",
            "planned_tool_calls": ["nav_poi"]
        }));
        assert_eq!(
            merged.result_type.as_deref(),
            Some(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
        );
        assert_eq!(
            merged.meta.get(GatedToolCallKeys::META_GATE_KIND),
            Some(&json!(GatedToolCallKeys::GATE_KIND_TOOL_CALL))
        );
        assert_eq!(
            merged.meta.get(GatedToolCallKeys::META_PLANNED_TOOL_CALLS),
            Some(&json!(["nav_poi"]))
        );
        assert_eq!(
            merged.planned_tool_calls,
            Some(json!(["nav_poi"]))
        );
    }

    #[test]
    fn gated_body_backfilled_when_output_blank() {
        let (merged, _) = merge_with_ir(json!({
            "gate_kind": "tool_call_gated",
            "planned_tool_calls": ["nav_poi"]
        }));
        // IR status.message was blank -> gated park body lands on output.
        assert_eq!(merged.output.as_deref(), Some("请选择：1 或 2"));
    }

    #[test]
    fn artifact_status_code_counts_as_gated() {
        let (merged, _) = merge_with_ir(json!({
            A2A_ARTIFACT_STATUS_KEY: A2A_ARTIFACT_STATUS_TOOL_CALL_GATED
        }));
        assert_eq!(
            merged.result_type.as_deref(),
            Some(GatedToolCallKeys::RESULT_TYPE_TOOL_CALL_GATED)
        );
        // Kind + result_type filled via putIfAbsent.
        assert_eq!(
            merged.meta.get(GatedToolCallKeys::META_GATE_KIND),
            Some(&json!(GatedToolCallKeys::GATE_KIND_TOOL_CALL))
        );
    }

    #[test]
    fn non_gated_metadata_is_ignored() {
        let mut merged = MergedA2aResult {
            task_id: Some("t1".to_string()),
            status: Some("input-required".to_string()),
            output: Some("already here".to_string()),
            ..Default::default()
        };
        let ir_status = json!({ "message": { "metadata": { "result_type": "answer" } } });
        apply(&mut merged, &[], Some(&ir_status));
        assert_eq!(merged.result_type, None);
        assert!(merged.meta.is_empty());
        assert_eq!(merged.output.as_deref(), Some("already here"));
        assert!(merged.planned_tool_calls.is_none());
    }

    #[test]
    fn gated_metadata_detection() {
        let gated_by_kind = json!({ "gate_kind": "tool_call_gated" });
        let m = gated_by_kind.as_object().unwrap();
        assert!(has_gated_metadata(m));
        assert!(is_gated_meta(m));
        let gated_by_type = json!({ "result_type": "TOOL_CALL_GATED" });
        let m = gated_by_type.as_object().unwrap();
        assert!(has_gated_metadata(m));
        let gated_by_status = json!({ A2A_ARTIFACT_STATUS_KEY: 5 });
        let m = gated_by_status.as_object().unwrap();
        assert!(has_gated_metadata(m));
        assert!(!is_gated_meta(m)); // status code is artifact-level only (java)
        let plain = json!({ "result_type": "answer" });
        let m = plain.as_object().unwrap();
        assert!(!has_gated_metadata(m));
        let empty = json!({});
        assert!(!has_gated_metadata(empty.as_object().unwrap()));
    }

    #[test]
    fn is_gated_artifact_checks_artifact_metadata() {
        let artifact = json!({
            "metadata": { "display_style": "status", "gate_kind": "tool_call_gated" }
        });
        let m = artifact.as_object().unwrap();
        assert!(is_gated_artifact(m));
        let plain_artifact = json!({ "metadata": { "display_style": "status" } });
        assert!(!is_gated_artifact(plain_artifact.as_object().unwrap()));
    }
}
