// Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.

//! Converts controller-level [`ControllerOutput`] / [`ControllerOutputChunk`]
//! into the standard agent invoke/stream contract used by `ReActControllerAgent`:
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
//! always produces `Chunks`. Streamed `OutputSchema` (`llm_output`, …) are
//! delivered to the stream consumer directly and never land in
//! `ControllerOutput.data`, so those `OutputSchema`-list branches have no rust
//! equivalent (they would be dead code). Only the expressible paths are ported:
//! the `Map` branch and the `Chunks` -> `task_completion` payload extraction.

use serde_json::{Map, Value};

use crate::controller::schema::controller_output::{ControllerOutput, ControllerOutputChunk, OutputData};
use crate::controller::schema::dataframe::DataFrame;

/// Stateless converter (java `final class` with a private ctor + static
/// methods). Constructing it is pointless but allowed for API parity.
pub struct ControllerOutputConverter;

/// Task-completion payload type (mirrors java `EventType.TASK_COMPLETION`).
const TASK_COMPLETION: &str = "task_completion";

impl ControllerOutputConverter {
    /// Convert a batch controller output to the standard agent invoke result.
    /// `None` (java `null` output) -> `{"output":"","result_type":"answer"}`.
    pub fn to_invoke_result(output: Option<&ControllerOutput>) -> Value {
        let Some(output) = output else {
            return empty_answer();
        };
        match &output.data {
            OutputData::Map(map) => normalize_invoke_map(map.clone()),
            OutputData::Chunks(chunks) => extract_answer_from_chunks(chunks).unwrap_or_else(empty_answer),
        }
    }
}

/// Scan chunks for the first `task_completion` payload carrying an answer
/// (mirrors java `extractAnswerFromChunks` -> `extractAnswerFromChunk`).
fn extract_answer_from_chunks(chunks: &[ControllerOutputChunk]) -> Option<Value> {
    for chunk in chunks {
        if chunk.payload.type_ != TASK_COMPLETION {
            continue;
        }
        if let Some(answer) = extract_answer_from_payload(&chunk.payload) {
            return Some(answer);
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
    use crate::controller::schema::dataframe::DataFrame;
    use serde_json::json;

    fn completion_chunk(frames: Vec<DataFrame>) -> ControllerOutputChunk {
        ControllerOutputChunk::new(0, ControllerOutputPayload::task_completion(frames))
    }

    #[test]
    fn null_output_yields_empty_answer() {
        let v = ControllerOutputConverter::to_invoke_result(None);
        assert_eq!(v, json!({"output": "", "result_type": "answer"}));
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
        map.insert("result_type".to_string(), Value::String("error".to_string()));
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
}
