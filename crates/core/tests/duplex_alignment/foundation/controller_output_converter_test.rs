use openjiuwen_core::controller::{
    ControllerOutput, ControllerOutputChunk, ControllerOutputConverter, ControllerOutputPayload,
    DataFrame,
};
use serde_json::{json, Value};
fn chunk(i: u32, kind: &str, value: Value) -> ControllerOutputChunk {
    ControllerOutputChunk::new(
        i,
        ControllerOutputPayload {
            type_: kind.into(),
            data: vec![DataFrame::json(value)],
            metadata: None,
        },
    )
}
fn convert(chunks: Vec<ControllerOutputChunk>) -> Value {
    ControllerOutputConverter::to_invoke_result(Some(&ControllerOutput::new(
        "task_completion",
        chunks,
    )))
}
#[test]
fn schemas_override_terminal_chunks_and_preserve_interaction_order() {
    let mut data = vec![
        chunk(0, "task_completion", json!({"output":"older"})),
        chunk(1, "workflow_final", json!({"output":"draft"})),
        chunk(2, "answer", json!({"output":"final","result_type":null})),
    ];
    assert_eq!(
        convert(data.clone()),
        json!({"output":"final","result_type":"answer"})
    );
    data.push(chunk(7, "__interaction__", json!({"question":"ok?"})));
    data.push(chunk(9, "__interaction__", json!({"question":"go?"})));
    let answer = convert(data);
    assert_eq!(answer["result_type"], "interrupt");
    assert_eq!(answer["interactions"][0]["index"], 7);
    assert_eq!(answer["interactions"][1]["payload"]["question"], "go?");
}
#[test]
fn failure_and_interaction_never_borrow_streamed_answer() {
    let text = chunk(0, "llm_output", json!({"content":"partial"}));
    let failure = convert(vec![
        text.clone(),
        chunk(1, "task_failed", json!({"output":null,"reason":"fail"})),
    ]);
    assert_eq!(
        failure,
        json!({"output":"","reason":"fail","result_type":"error"})
    );
    let waiting = convert(vec![
        text.clone(),
        chunk(1, "task_interaction", json!({"id":"i"})),
    ]);
    assert_eq!(waiting["result_type"], "interrupt");
    assert!(waiting.get("output").is_none());
    let result = convert(vec![
        text,
        chunk(1, "task_completion", json!({"result_type":"answer"})),
    ]);
    assert_eq!(result["output"], "partial");
}
