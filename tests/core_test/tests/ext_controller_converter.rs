//! Migrated from Java
//! `extension-contract/.../integration/ControllerOutputConverterFunctionalTest.java`.
//!
//! Rust differences:
//! - `ControllerOutput.data` is typed as `OutputData::{Chunks, Map}`; bare
//!   `OutputSchema` frames (`workflow_final`) are Java-only and are wrapped as
//!   chunks in Rust. The Java `workflowFinalOutputSchemaShouldBePreferred...`
//!   case is therefore not directly expressible and is covered by core unit
//!   tests instead.
//! - `to_invoke_result` panics on `None` (Java throws IllegalArgumentException).

use openjiuwen_core::controller::{
    ControllerOutput, ControllerOutputChunk, ControllerOutputConverter, ControllerOutputPayload,
    DataFrame, EventType,
};
use serde_json::{json, Map, Value};

fn completion_chunk(index: u32, payload_type: &str, frames: Vec<DataFrame>) -> ControllerOutputChunk {
    ControllerOutputChunk::new(
        index,
        ControllerOutputPayload {
            type_: payload_type.to_string(),
            data: frames,
            metadata: None,
        },
    )
    .with_last_chunk()
}

#[test]
#[should_panic(expected = "output must not be null")]
fn null_output_should_be_rejected() {
    let _ = ControllerOutputConverter::to_invoke_result(None);
}

#[test]
fn direct_map_should_default_result_type_and_normalize_keys() {
    let mut map = Map::new();
    map.insert("output".to_string(), json!("hello"));
    let output = ControllerOutput::new_with_map("custom", map);
    let result = ControllerOutputConverter::to_invoke_result(Some(&output));
    assert_eq!(result["output"], "hello");
    assert_eq!(result["result_type"], "answer");
}

#[test]
fn task_completion_should_extract_json_and_text_frames() {
    let json_output = ControllerOutput::new(
        EventType::TaskCompletion.as_str(),
        vec![completion_chunk(
            0,
            EventType::TaskCompletion.as_str(),
            vec![DataFrame::json(json!({
                "output": "Q3 budget is 1.2M",
                "result_type": "answer"
            }))],
        )],
    );
    let json_result = ControllerOutputConverter::to_invoke_result(Some(&json_output));
    assert_eq!(json_result["output"], "Q3 budget is 1.2M");
    assert_eq!(json_result["result_type"], "answer");

    let text_output = ControllerOutput::new(
        EventType::TaskCompletion.as_str(),
        vec![completion_chunk(
            0,
            EventType::TaskCompletion.as_str(),
            vec![DataFrame::text("plain answer")],
        )],
    );
    let text_result = ControllerOutputConverter::to_invoke_result(Some(&text_output));
    assert_eq!(text_result["output"], "plain answer");
    assert_eq!(text_result["result_type"], "answer");
}

#[test]
fn task_failure_should_merge_json_fields_and_force_error_type() {
    let output = ControllerOutput::new(
        EventType::TaskCompletion.as_str(),
        vec![completion_chunk(
            0,
            EventType::TaskFailed.as_str(),
            vec![DataFrame::json(json!({
                "output": "task failed",
                "code": "E42"
            }))],
        )],
    );
    let result = ControllerOutputConverter::to_invoke_result(Some(&output));
    assert_eq!(result["output"], "task failed");
    assert_eq!(result["code"], "E42");
    assert_eq!(result["result_type"], "error");

    let empty_failure = ControllerOutput::new(
        EventType::TaskCompletion.as_str(),
        vec![completion_chunk(
            0,
            EventType::TaskFailed.as_str(),
            vec![DataFrame::text("")],
        )],
    );
    let empty_result = ControllerOutputConverter::to_invoke_result(Some(&empty_failure));
    assert_eq!(empty_result["output"], "");
    assert_eq!(empty_result["result_type"], "error");
}

#[test]
fn task_interaction_should_convert_to_interrupt_result_with_interactions() {
    let interactions = vec![DataFrame::text("Please confirm")];
    let output = ControllerOutput::new(
        EventType::TaskCompletion.as_str(),
        vec![completion_chunk(
            0,
            EventType::TaskInteraction.as_str(),
            interactions.clone(),
        )],
    );
    let result = ControllerOutputConverter::to_invoke_result(Some(&output));
    assert_eq!(result["result_type"], "interrupt");
    assert_eq!(
        result["interactions"],
        serde_json::to_value(&interactions).unwrap()
    );
    assert!(result.get("output").is_none());
}

#[test]
fn llm_output_chunks_should_fill_stripped_completion_output_and_empty_input_falls_back() {
    let llm_chunk = |index: u32, content: &str| {
        ControllerOutputChunk::new(
            index,
            ControllerOutputPayload {
                type_: "llm_output".to_string(),
                data: vec![DataFrame::json(json!({
                    "content": content,
                    "result_type": "answer"
                }))],
                metadata: None,
            },
        )
    };
    let output = ControllerOutput::new(
        EventType::TaskCompletion.as_str(),
        vec![
            llm_chunk(0, "Hello "),
            llm_chunk(1, "World"),
            llm_chunk(2, "   "),
            completion_chunk(
                3,
                EventType::TaskCompletion.as_str(),
                vec![DataFrame::json(json!({"result_type": "answer"}))],
            ),
        ],
    );
    let result = ControllerOutputConverter::to_invoke_result(Some(&output));
    assert_eq!(result["output"], "Hello World");
    assert_eq!(result["result_type"], "answer");

    let empty = ControllerOutput::new(EventType::TaskCompletion.as_str(), vec![]);
    let empty_result = ControllerOutputConverter::to_invoke_result(Some(&empty));
    assert_eq!(
        empty_result,
        Value::Object(
            [
                ("output".to_string(), json!("")),
                ("result_type".to_string(), json!("answer")),
            ]
            .into_iter()
            .collect()
        )
    );
}
