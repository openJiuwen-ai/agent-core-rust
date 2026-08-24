//! Parallel same-session streaming helpers for the duplex controller. Mirrors
//! Java `DuplexControllerParallelSupport`.
//!
//! Java guards each call with `session instanceof TaskScopedAgentSessionApi`;
//! the rust [`TaskScopedAgentSessionApi`] is the concrete task-scoped session, so
//! the downcast guard becomes a static type - these helpers take
//! `&TaskScopedAgentSessionApi` directly.

use crate::common::exception::BaseError;
use crate::controller::schema::controller_output::{
    ControllerOutputChunk, ControllerOutputPayload,
};
use crate::controller::schema::event::Event;
use crate::session::agent_session::TaskScopedAgentSessionApi;
use crate::session::stream::OutputSchema;
use serde_json::Value;

pub const STREAM_TASK_ID_METADATA_KEY: &str = "stream_task_id";
pub const TASK_ID_METADATA_KEY: &str = "task_id";

/// Resolve the `stream_task_id` stamped on an event - mirrors Java
/// `resolveStreamTaskId`.
pub fn resolve_stream_task_id(event: &Event) -> Option<String> {
    event
        .metadata
        .as_ref()
        .and_then(|m| m.as_object())
        .and_then(|o| o.get(STREAM_TASK_ID_METADATA_KEY))
        .and_then(scalar_to_string)
}

/// Bind a task-scoped stream writer - mirrors Java `bindStreamTaskWriter`.
pub fn bind_stream_task_writer(session: &TaskScopedAgentSessionApi, stream_task_id: &str) {
    session.bind_stream_task_writer(stream_task_id);
}

/// Unbind a task-scoped stream writer (no-op when `stream_task_id` is blank) -
/// mirrors Java `unbindStreamTaskWriter`.
pub fn unbind_stream_task_writer(
    session: &TaskScopedAgentSessionApi,
    stream_task_id: Option<&str>,
) {
    if let Some(id) = stream_task_id.filter(|s| !s.is_empty()) {
        session.unbind_task_writer(id);
    }
}

/// Write a stream chunk for a task (falls back to the plain output writer when
/// `task_id` is blank) - mirrors Java `writeStreamForTask`.
pub fn write_stream_for_task(
    session: &TaskScopedAgentSessionApi,
    task_id: Option<&str>,
    data: OutputSchema,
) -> Result<(), BaseError> {
    match task_id.filter(|s| !s.is_empty()) {
        Some(id) => session.write_stream_for_task_sync(Some(id), data),
        None => session.write_stream_sync(data),
    }
}

/// Set the current task for task-scoped routing - mirrors Java `setCurrentTask`.
pub fn set_current_task(session: &TaskScopedAgentSessionApi, task_id: &str) {
    session.set_current_task(Some(task_id));
}

/// Clear the current task - mirrors Java `clearCurrentTask`.
pub fn clear_current_task(session: &TaskScopedAgentSessionApi) {
    session.clear_current_task();
}

/// Stamp `task_id` onto a chunk's payload metadata - mirrors Java
/// `stampTaskId`.
pub fn stamp_task_id(chunk: &mut ControllerOutputChunk, task_id: &str) {
    let mut meta = chunk
        .controller_payload
        .metadata
        .as_ref()
        .and_then(|m| m.as_object())
        .cloned()
        .unwrap_or_default();
    meta.insert(
        TASK_ID_METADATA_KEY.to_string(),
        Value::String(task_id.to_string()),
    );
    chunk.controller_payload.metadata = Some(Value::Object(meta));
}

/// Whether a chunk should be suppressed under parallel streaming (the
/// all-tasks-processed marker is per-stream, not per-task) - mirrors Java
/// `shouldSuppressStreamChunk`.
pub fn should_suppress_stream_chunk(chunk: &ControllerOutputChunk, parallel: bool) -> bool {
    parallel && chunk.controller_payload.type_ == ControllerOutputPayload::ALL_TASKS_PROCESSED
}

/// Whether a chunk signals the end of the controller stream for `stream_task_id`
/// - mirrors Java `shouldEndControllerStream`.
pub fn should_end_controller_stream(
    chunk: &ControllerOutputChunk,
    stream_task_id: Option<&str>,
    parallel: bool,
) -> bool {
    let type_ = &chunk.controller_payload.type_;
    if type_.is_empty() {
        return false;
    }
    if !parallel {
        return type_ == ControllerOutputPayload::ALL_TASKS_PROCESSED;
    }
    let stream_task_id = match stream_task_id.filter(|s| !s.is_empty()) {
        Some(s) => s,
        None => return false,
    };
    if type_ != "task_completion" && type_ != "task_interaction" && type_ != "task_failed" {
        return false;
    }
    extract_chunk_task_id(chunk)
        .as_deref()
        .map(|id| id == stream_task_id)
        .unwrap_or(false)
}

/// Extract the `task_id` stamped on a chunk - mirrors Java `extractChunkTaskId`.
pub fn extract_chunk_task_id(chunk: &ControllerOutputChunk) -> Option<String> {
    chunk
        .controller_payload
        .metadata
        .as_ref()
        .and_then(|m| m.as_object())
        .and_then(|o| o.get(TASK_ID_METADATA_KEY))
        .and_then(scalar_to_string)
}

/// Java `Object.toString()` on a metadata scalar: null → absent, and numeric /
/// boolean ids are stringified rather than dropped. Arrays and objects have no
/// Java toString() useful for an id, so they are treated as absent.
fn scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::controller_output::ControllerOutputPayload;
    use crate::controller::schema::event::{Event, EventType};

    #[test]
    fn resolve_stream_task_id_reads_metadata() {
        let mut e = Event::new(EventType::Input);
        assert!(resolve_stream_task_id(&e).is_none());
        let mut meta = serde_json::Map::new();
        meta.insert(
            STREAM_TASK_ID_METADATA_KEY.to_string(),
            serde_json::json!("t-1"),
        );
        e.metadata = Some(serde_json::Value::Object(meta));
        assert_eq!(resolve_stream_task_id(&e).as_deref(), Some("t-1"));
    }

    #[test]
    fn resolve_stream_task_id_stringifies_scalars() {
        let mut e = Event::new(EventType::Input);
        let mut meta = serde_json::Map::new();
        meta.insert(
            STREAM_TASK_ID_METADATA_KEY.to_string(),
            serde_json::json!(42),
        );
        e.metadata = Some(serde_json::Value::Object(meta));
        assert_eq!(resolve_stream_task_id(&e).as_deref(), Some("42"));
    }

    #[test]
    fn stamp_and_extract_chunk_task_id() {
        let mut chunk =
            ControllerOutputChunk::new(0, ControllerOutputPayload::task_completion(vec![]));
        assert!(extract_chunk_task_id(&chunk).is_none());
        stamp_task_id(&mut chunk, "t-9");
        assert_eq!(extract_chunk_task_id(&chunk).as_deref(), Some("t-9"));
    }

    #[test]
    fn extract_chunk_task_id_stringifies_scalars() {
        let mut chunk =
            ControllerOutputChunk::new(0, ControllerOutputPayload::task_completion(vec![]));
        let mut meta = serde_json::Map::new();
        meta.insert(TASK_ID_METADATA_KEY.to_string(), serde_json::json!(7));
        chunk.controller_payload.metadata = Some(serde_json::Value::Object(meta));
        assert_eq!(extract_chunk_task_id(&chunk).as_deref(), Some("7"));

        let mut meta = serde_json::Map::new();
        meta.insert(TASK_ID_METADATA_KEY.to_string(), serde_json::json!(true));
        chunk.controller_payload.metadata = Some(serde_json::Value::Object(meta));
        assert_eq!(extract_chunk_task_id(&chunk).as_deref(), Some("true"));
    }

    #[test]
    fn should_end_non_parallel_on_all_tasks_processed() {
        let chunk =
            ControllerOutputChunk::new(0, ControllerOutputPayload::all_tasks_processed("done"));
        assert!(should_end_controller_stream(&chunk, None, false));
        let chunk2 =
            ControllerOutputChunk::new(0, ControllerOutputPayload::task_completion(vec![]));
        assert!(!should_end_controller_stream(&chunk2, None, false));
    }

    #[test]
    fn should_end_parallel_matches_stream_task_id() {
        let mut chunk =
            ControllerOutputChunk::new(0, ControllerOutputPayload::task_completion(vec![]));
        stamp_task_id(&mut chunk, "t-1");
        assert!(should_end_controller_stream(&chunk, Some("t-1"), true));
        assert!(!should_end_controller_stream(&chunk, Some("t-2"), true));
        assert!(!should_end_controller_stream(&chunk, None, true));
    }

    #[test]
    fn should_suppress_parallel_all_tasks() {
        let chunk =
            ControllerOutputChunk::new(0, ControllerOutputPayload::all_tasks_processed("done"));
        assert!(should_suppress_stream_chunk(&chunk, true));
        assert!(!should_suppress_stream_chunk(&chunk, false));
    }
}
