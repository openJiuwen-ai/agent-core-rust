//! Migrated from Java `agent-core-contract/.../controller/ControllerSchemaContractTest.java`.
//!
//! Rust differences:
//! - `Task::new` only trims required strings; blank-field rejection happens in
//!   `Task::validate()` (returns `Result`, not `IllegalArgumentException`).
//! - `Task` defaults its status to `SUBMITTED` (Java defaults to `UNKNOWN`) and
//!   `outputs` is `Vec<OutputSchema>`.
//! - Map round-trip is serde JSON (`to_value` / `from_value`) rather than
//!   `toMap` / `fromMap`.
//! - `InputEvent::from_user_input` rejects non-string/non-object JSON values and
//!   has no "already an InputEvent" short-circuit.
//! - `ControllerOutputChunk` fields are public and immutable-by-replacement
//!   instead of setters that keep two payload mirrors in sync.

use openjiuwen_core::controller::{
    ControllerOutputChunk, ControllerOutputPayload, DataFrame, EventType, InputEvent, Task,
    TaskStatus,
};
use openjiuwen_core::session::OutputSchema;
use serde_json::json;

fn assert_validate_err(task: &Task) {
    assert!(task.validate().is_err(), "expected validation error: {task:?}");
}

#[test]
fn task_constructor_trims_fields_and_uses_defaults() {
    let task = Task::new("  session-1 ", " task-1 ", " deep_agent_task ");
    assert_eq!(task.session_id, "session-1");
    assert_eq!(task.task_id, "task-1");
    assert_eq!(task.task_type, "deep_agent_task");
    assert_eq!(task.priority, 1);
    assert!(task.outputs.is_empty());
    assert_eq!(task.status, TaskStatus::Submitted);
    assert!(task.validate().is_ok());
}

#[test]
fn task_validate_rejects_invalid_fields() {
    assert_validate_err(&Task::new(" ", "task-1", "type"));
    assert_validate_err(&Task::new("session-1", "", "type"));
    assert_validate_err(&Task::new("session-1", "task-1", " "));

    let mut task = Task::new("session-1", "task-1", "type");
    task.priority = -1;
    assert_validate_err(&task);

    task.priority = 1;
    task.parent_task_id = Some("task-1".to_string());
    assert_validate_err(&task);
    task.set_parent_task_id(Some(" "));
    assert!(task.parent_task_id.is_none());
    assert!(task.validate().is_ok());
    task.set_parent_task_id(Some("parent-1"));
    assert!(task.validate().is_ok());

    task.status = TaskStatus::Failed;
    assert_validate_err(&task);
    task.error_message = Some("failed".to_string());
    assert!(task.validate().is_ok());

    task.status = TaskStatus::InputRequired;
    assert_validate_err(&task);
    task.input_required_fields = Some(json!({"field": "name"}));
    assert!(task.validate().is_ok());
}

#[test]
fn task_clone_is_deep_and_json_round_trip_preserves_fields() {
    let mut task = Task::new("session-1", "task-1", "type");
    task.description = Some("desc".to_string());
    task.priority = 3;
    task.context_id = Some("ctx".to_string());
    task.metadata = Some(json!({"k": "v"}));
    task.extensions = Some(json!({"ext": 1}));
    task.outputs = vec![OutputSchema::new("answer", 0, json!({"output": "done"}))];

    let mut copy = task.clone();
    copy.outputs
        .push(OutputSchema::new("answer", 1, json!({"output": "more"})));
    if let Some(serde_json::Value::Object(map)) = copy.metadata.as_mut() {
        map.insert("k2".to_string(), json!("v2"));
    }
    copy.description = Some("changed".to_string());

    assert_eq!(task.outputs.len(), 1);
    assert_eq!(task.metadata, Some(json!({"k": "v"})));
    assert_eq!(task.description.as_deref(), Some("desc"));
    assert_eq!(copy.outputs.len(), 2);
    assert_eq!(copy.metadata.as_ref().unwrap()["k2"], "v2");

    let map = serde_json::to_value(&task).unwrap();
    let restored: Task = serde_json::from_value(map).unwrap();
    assert_eq!(restored.session_id, "session-1");
    assert_eq!(restored.task_id, "task-1");
    assert_eq!(restored.task_type, "type");
    assert_eq!(restored.priority, 3);
    assert_eq!(restored.status, TaskStatus::Submitted);
    assert_eq!(restored.context_id.as_deref(), Some("ctx"));
    assert_eq!(restored.metadata.as_ref().unwrap()["k"], "v");
}

#[test]
fn task_status_and_event_type_value_mapping() {
    for status in [
        TaskStatus::Submitted,
        TaskStatus::Working,
        TaskStatus::Paused,
        TaskStatus::InputRequired,
        TaskStatus::Completed,
        TaskStatus::Canceled,
        TaskStatus::Failed,
        TaskStatus::Waiting,
        TaskStatus::Unknown,
    ] {
        assert_eq!(TaskStatus::from_str(status.as_str()), Some(status));
        assert_eq!(serde_json::to_value(status).unwrap(), json!(status.as_str()));
    }
    assert!(TaskStatus::from_str("missing").is_none());

    for event_type in [
        EventType::Input,
        EventType::TaskInteraction,
        EventType::TaskCompletion,
        EventType::TaskFailed,
    ] {
        assert_eq!(EventType::from_str(event_type.as_str()), Some(event_type));
        assert_eq!(
            serde_json::to_value(event_type).unwrap(),
            json!(event_type.as_str())
        );
    }
    assert!(EventType::from_str("missing").is_none());
}

#[test]
fn input_event_from_user_input_handles_supported_types() {
    let from_string = InputEvent::from_user_input(json!("hello")).unwrap();
    assert_eq!(from_string.base.event_type, EventType::Input);
    assert_eq!(from_string.input_data.len(), 1);
    assert_eq!(from_string.input_data[0], DataFrame::text("hello"));

    let from_json = InputEvent::from_user_input(json!({"a": 1})).unwrap();
    assert_eq!(from_json.input_data.len(), 1);
    assert_eq!(from_json.input_data[0].type_name(), "json");
    assert_eq!(from_json.input_data[0], DataFrame::json(json!({"a": 1})));

    assert!(InputEvent::from_user_input(json!(42)).is_err());

    let mut cleared = from_string;
    cleared.input_data.clear();
    assert!(cleared.input_data.is_empty());
}

#[test]
fn controller_output_chunk_and_payload_stay_in_sync() {
    let mut payload = ControllerOutputPayload::task_completion(vec![DataFrame::text("done")]);
    payload.metadata = Some(json!({"source": "contract"}));
    let chunk = ControllerOutputChunk::new(2, payload).with_last_chunk();

    assert_eq!(chunk.type_, ControllerOutputChunk::CONTROLLER_OUTPUT_TYPE);
    assert_eq!(chunk.index, 2);
    assert!(chunk.last_chunk);
    assert_eq!(chunk.controller_payload.type_, "task_completion");
    assert_eq!(
        chunk.controller_payload.metadata.as_ref().unwrap()["source"],
        "contract"
    );

    let schema = chunk.to_output_schema();
    let round_tripped = ControllerOutputChunk::from_output_schema(&schema).unwrap();
    assert_eq!(round_tripped, chunk);

    let mut replacement = ControllerOutputPayload::all_tasks_processed("all done");
    assert_eq!(
        replacement.type_,
        ControllerOutputPayload::ALL_TASKS_PROCESSED
    );
    assert_eq!(replacement.data.len(), 1);
    assert_eq!(replacement.data[0], DataFrame::text("all done"));
    replacement.data.clear();
    assert!(replacement.data.is_empty());
}
