// Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.

//! Converts controller-level [`ControllerOutput`] / [`ControllerOutputChunk`]
//! into the standard agent invoke/stream contract used by `DuplexReActAgent`:
//! `{"output": "...", "result_type": "answer|error|interrupt"}`.
//!
//! Faithful port of java `controller/schema/ControllerOutputConverter.java`.
//!
//! # Model divergence (documented)
//! Java `ControllerOutput.getData()` is a heterogeneous `List<Object>` that may
//! hold both `ControllerOutputChunk` *and* streamed `OutputSchema` items, so the
//! java converter has branches that scan for `__interaction__` schemas, a final
//! `workflow_final`/`answer` schema, and rebuild `output` by aggregating
//! `llm_output` schemas. Rust's [`OutputData`] is typed -
//! `Chunks(Vec<ControllerOutputChunk>)` or `Map(Map)` - and the duplex
//! [`DuplexController::invoke`](crate::duplexagent::DuplexController::invoke)
//! always produces `Chunks`. The duplex `ParallelControllerStream` wraps
//! non-controller `OutputSchema` frames (`llm_output`, …) into chunks whose
//! payload keeps the schema's type and JSON payload, so the `llm_output`
//! aggregation branch *is* expressible and ported here
//! (`fill_output_from_llm_output_chunks`), and the terminal chunk branches
//! (`task_completion` / `task_failed` / `task_interaction`) are all ported.
//! The `__interaction__` / `workflow_final` raw-schema branches remain
//! java-only (the duplex invoke never produces them as bare schemas).

use serde_json::{Map, Value};

use crate::controller::schema::controller_output::{
    ControllerOutput, ControllerOutputChunk, OutputData,
};
use crate::controller::schema::data_frame::DataFrame;

/// Stateless converter (java `final class` with a private ctor + static
/// methods). Constructing it is pointless but allowed for API parity.
pub struct ControllerOutputConverter;

/// Task-completion payload type (mirrors java `EventType.TASK_COMPLETION`).
const TASK_COMPLETION: &str = "task_completion";
/// Task-failed payload type (mirrors java `EventType.TASK_FAILED`).
const TASK_FAILED: &str = "task_failed";
/// Task-interaction payload type (mirrors java `EventType.TASK_INTERACTION`).
const TASK_INTERACTION: &str = "task_interaction";

impl ControllerOutputConverter {
    /// Convert a batch controller output to the standard agent invoke result.
    /// Mirrors Java `toInvokeResult` — a `null` output throws
    /// `IllegalArgumentException("output must not be null")`.
    pub fn to_invoke_result(output: Option<&ControllerOutput>) -> Value {
        let Some(output) = output else {
            panic!("output must not be null");
        };
        match &output.data {
            OutputData::Map(map) => normalize_invoke_map(map.clone()),
            OutputData::Chunks(chunks) => {
                let candidate = extract_result_from_chunks(chunks).unwrap_or_else(empty_answer);
                fill_output_from_llm_output_chunks(chunks, candidate)
            }
        }
    }
}

/// Mirror java `fillOutputFromLlmOutputChunks`: only for `result_type=answer`
/// candidates whose `output` is missing/blank (streamed as `llm_output`
/// deltas and omitted from the completion payload) — rebuild the answer by
/// concatenating the collected `llm_output` chunk contents. Candidate
/// untouched otherwise (java returns early on a non-answer result_type).
fn fill_output_from_llm_output_chunks(chunks: &[ControllerOutputChunk], candidate: Value) -> Value {
    if candidate.get("result_type").and_then(Value::as_str) != Some("answer") {
        return candidate;
    }
    let has_output = candidate
        .get("output")
        .map(|v| !v.is_null() && !stringified(v).trim().is_empty())
        .unwrap_or(false);
    if has_output {
        return candidate;
    }
    let Some(aggregated) = aggregate_llm_output_content(chunks) else {
        return candidate;
    };
    let mut result = candidate.as_object().cloned().unwrap_or_default();
    result.insert("output".to_string(), Value::String(aggregated));
    Value::Object(result)
}

/// Mirror java `aggregateLlmOutputContent`: concatenate the `content` of every
/// `llm_output` chunk in stream order, skipping blank entries. `None` when
/// nothing was aggregated (java returns `null` for an empty builder).
fn aggregate_llm_output_content(chunks: &[ControllerOutputChunk]) -> Option<String> {
    let mut out = String::new();
    for chunk in chunks {
        if chunk.controller_payload.type_ != "llm_output" {
            continue;
        }
        for frame in &chunk.controller_payload.data {
            if let DataFrame::Json { data } = frame {
                if let Some(content) = data.get("content") {
                    if content.is_null() {
                        continue;
                    }
                    // Java `builder.append(content)` stringifies any value.
                    let text = stringified(content);
                    if !text.trim().is_empty() {
                        out.push_str(&text);
                    }
                }
            }
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Scan chunks for the first terminal payload — mirrors java
/// `extractResultFromChunks` -> `extractResultFromChunk`:
/// - `task_completion` -> answer extraction (may miss -> keep scanning);
/// - `task_failed` -> failure result (`result_type=error`);
/// - `task_interaction` -> interaction result (`result_type=interrupt`).
fn extract_result_from_chunks(chunks: &[ControllerOutputChunk]) -> Option<Value> {
    for chunk in chunks {
        let payload = &chunk.controller_payload;
        if payload.type_ == TASK_COMPLETION {
            if let Some(answer) = extract_answer_from_payload(payload) {
                return Some(answer);
            }
        } else if payload.type_ == TASK_FAILED {
            return Some(extract_failure_result(payload));
        } else if payload.type_ == TASK_INTERACTION {
            return Some(interaction_result(payload));
        }
    }
    None
}

/// Extract the answer map from a task-completion payload's data frames
/// (mirrors java `extractAnswerFromPayload`):
/// - `JsonDataFrame` whose object has `output` or `result_type` -> normalized;
/// - `TextDataFrame` (non-blank) -> `{"output": text, "result_type": "answer"}`.
fn extract_answer_from_payload(
    payload: &crate::controller::schema::controller_output::ControllerOutputPayload,
) -> Option<Value> {
    for frame in &payload.data {
        match frame {
            DataFrame::Json { data } => {
                if let Some(obj) = data.as_object() {
                    if obj.contains_key("output") || obj.contains_key("result_type") {
                        return Some(normalize_invoke_map(obj.clone()));
                    }
                }
            }
            DataFrame::Text { text } => {
                if !text.trim().is_empty() {
                    return Some(serde_json::json!({
                        "output": text,
                        "result_type": "answer",
                    }));
                }
            }
            DataFrame::File { .. } => {}
        }
    }
    None
}

/// Mirrors java `extractFailureResult`: first `JsonDataFrame`'s data (or the
/// first non-blank `TextDataFrame` as `output`), then `output` defaulted to
/// `""` and `result_type` forced to `"error"`.
fn extract_failure_result(
    payload: &crate::controller::schema::controller_output::ControllerOutputPayload,
) -> Value {
    let mut result = Map::new();
    for frame in &payload.data {
        match frame {
            DataFrame::Json { data } => {
                if let Some(obj) = data.as_object() {
                    result.extend(obj.clone());
                    break;
                }
            }
            DataFrame::Text { text } => {
                if !text.trim().is_empty() {
                    result.insert("output".to_string(), Value::String(text.clone()));
                    break;
                }
            }
            DataFrame::File { .. } => {}
        }
    }
    result
        .entry("output")
        .or_insert_with(|| Value::String(String::new()));
    result.insert(
        "result_type".to_string(),
        Value::String("error".to_string()),
    );
    Value::Object(result)
}

/// Mirrors java `interactionResult`:
/// `{"result_type": "interrupt", "interactions": frames}`.
fn interaction_result(
    payload: &crate::controller::schema::controller_output::ControllerOutputPayload,
) -> Value {
    serde_json::json!({
        "result_type": "interrupt",
        "interactions": payload.data,
    })
}

/// Java `String.valueOf(value)` for blank / equality checks.
fn stringified(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Coerce a map into the invoke-result shape, defaulting `result_type` to
/// `"answer"` when absent (mirrors java `normalizeInvokeMap` +
/// `putIfAbsent("result_type", "answer")`). Java stringifies keys via
/// `String.valueOf`; rust keys are already `String`.
fn normalize_invoke_map(mut map: Map<String, Value>) -> Value {
    map.entry("result_type")
        .or_insert_with(|| Value::String("answer".to_string()));
    Value::Object(map)
}

/// `{"output": "", "result_type": "answer"}` (mirrors java `emptyAnswer`).
fn empty_answer() -> Value {
    serde_json::json!({
        "output": "",
        "result_type": "answer",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::controller_output::{
        ControllerOutput, ControllerOutputChunk, ControllerOutputPayload, OutputData,
    };
    use crate::controller::schema::data_frame::DataFrame;
    use serde_json::json;

    fn completion_chunk(frames: Vec<DataFrame>) -> ControllerOutputChunk {
        ControllerOutputChunk::new(0, ControllerOutputPayload::task_completion(frames))
    }

    #[test]
    #[should_panic(expected = "output must not be null")]
    fn null_output_panics_like_java_throws() {
        // Java `toInvokeResult` throws IllegalArgumentException on null input.
        let _ = ControllerOutputConverter::to_invoke_result(None);
    }

    #[test]
    fn map_output_is_normalized_with_default_result_type() {
        let mut map = Map::new();
        map.insert("output".to_string(), Value::String("hi".to_string()));
        let output = ControllerOutput {
            type_: "task_completion".to_string(),
            data: OutputData::Map(map),
            input_event_id: None,
        };
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(v, json!({"output": "hi", "result_type": "answer"}));
    }

    #[test]
    fn map_output_preserves_explicit_result_type() {
        let mut map = Map::new();
        map.insert("output".to_string(), Value::String("boom".to_string()));
        map.insert(
            "result_type".to_string(),
            Value::String("error".to_string()),
        );
        let output = ControllerOutput {
            type_: "task_completion".to_string(),
            data: OutputData::Map(map),
            input_event_id: None,
        };
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(v, json!({"output": "boom", "result_type": "error"}));
    }

    #[test]
    fn chunk_text_answer_is_extracted() {
        let chunk = completion_chunk(vec![DataFrame::text("echo-result")]);
        let output = ControllerOutput::new("task_completion", vec![chunk.with_last_chunk()]);
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(v, json!({"output": "echo-result", "result_type": "answer"}));
    }

    #[test]
    fn chunk_json_answer_is_extracted() {
        let chunk = completion_chunk(vec![DataFrame::json(json!({
            "output": "computed",
            "result_type": "answer",
        }))]);
        let output = ControllerOutput::new("task_completion", vec![chunk.with_last_chunk()]);
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(v["output"], json!("computed"));
        assert_eq!(v["result_type"], json!("answer"));
    }

    #[test]
    fn chunk_without_completion_payload_yields_empty_answer() {
        // A processing-only chunk carries no answer.
        let chunk = ControllerOutputChunk::new(
            0,
            ControllerOutputPayload::processing(vec![DataFrame::text("working")]),
        );
        let output = ControllerOutput::new("task_completion", vec![chunk]);
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(v, json!({"output": "", "result_type": "answer"}));
    }

    #[test]
    fn blank_text_frame_is_skipped() {
        let chunk = completion_chunk(vec![DataFrame::text("   ")]);
        let output = ControllerOutput::new("task_completion", vec![chunk]);
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(v, json!({"output": "", "result_type": "answer"}));
    }

    fn llm_output_chunk(content: &str) -> ControllerOutputChunk {
        // The duplex ParallelControllerStream wraps a raw `llm_output`
        // OutputSchema into a chunk that keeps the schema type + JSON payload.
        ControllerOutputChunk::new(
            0,
            ControllerOutputPayload {
                type_: "llm_output".to_string(),
                data: vec![DataFrame::json(json!({
                    "content": content,
                    "result_type": "answer",
                }))],
                metadata: None,
            },
        )
    }

    #[test]
    fn streamed_answer_is_rebuilt_from_llm_output_chunks() {
        // Completion omits `output` (already streamed) -> aggregate deltas.
        let chunks = vec![
            llm_output_chunk("为你找到"),
            llm_output_chunk("多个地点"),
            llm_output_chunk("，选择第几个呢？"),
            completion_chunk(vec![DataFrame::json(json!({"result_type": "answer"}))]),
        ];
        let output = ControllerOutput::new("task_completion", chunks);
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(
            v,
            json!({"output": "为你找到多个地点，选择第几个呢？", "result_type": "answer"})
        );
    }

    #[test]
    fn fill_keeps_explicit_output_over_streamed_deltas() {
        let chunks = vec![
            llm_output_chunk("streamed"),
            completion_chunk(vec![DataFrame::json(json!({
                "output": "explicit",
                "result_type": "answer",
            }))]),
        ];
        let output = ControllerOutput::new("task_completion", chunks);
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(v["output"], json!("explicit"));
    }

    #[test]
    fn fill_noop_without_llm_output_chunks() {
        let chunks = vec![completion_chunk(vec![DataFrame::json(
            json!({"result_type": "answer"}),
        )])];
        let output = ControllerOutput::new("task_completion", chunks);
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(v, json!({"result_type": "answer"}));
    }

    #[test]
    fn fill_skips_blank_delta_contents() {
        let chunks = vec![
            llm_output_chunk("  "),
            llm_output_chunk("实内容"),
            completion_chunk(vec![DataFrame::json(json!({"result_type": "answer"}))]),
        ];
        let output = ControllerOutput::new("task_completion", chunks);
        let v = ControllerOutputConverter::to_invoke_result(Some(&output));
        assert_eq!(v["output"], json!("实内容"));
    }
}
