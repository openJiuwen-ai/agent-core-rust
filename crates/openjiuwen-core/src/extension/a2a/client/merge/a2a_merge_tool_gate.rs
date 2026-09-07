//! Tool-call gate lift helpers — mirrors Java `A2aMergeToolGate`.

use serde_json::{Map, Value};

use crate::duplexagent::schema::gated_tool_call_keys::GatedToolCallKeys;
use crate::extension::a2a::common::a2a_artifact_status::{
    A2A_ARTIFACT_STATUS_KEY, A2A_ARTIFACT_STATUS_TOOL_CALL_GATED,
};
use crate::extension::a2a::common::a2a_map_utils::extract_text_from_parts;

/// Whether metadata explicitly marks a tool-call gate. Do not infer a gate
/// from output text; Java only accepts these protocol fields (or status code 5).
pub(crate) fn has_gated_metadata(metadata: &serde_json::Map<String, Value>) -> bool {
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

pub(crate) fn parse_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse::<i64>().ok())
}

/// Lift explicit tool-call gate metadata from status messages/artifacts into
/// the merged result. This is the Rust equivalent of Java's
/// `A2aMergeToolGate.apply`; it intentionally does not inspect output text.
pub(crate) fn apply_gated_tool_call_metadata(merged: &mut Value, events: &[Value]) {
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
