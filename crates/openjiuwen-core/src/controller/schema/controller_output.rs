use serde::{Deserialize, Serialize};

use crate::controller::schema::data_frame::DataFrame;

/// Controller output payload — typed output chunk from a task.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ControllerOutputPayload {
    /// One of: task_completion, task_interaction, task_failed, processing, all_tasks_processed,
    /// or wrapped stream types like `llm_output` / `llm_reasoning`.
    /// Wire key is `type` (java `ControllerOutputPayload.type`).
    #[serde(rename = "type")]
    pub type_: String,
    pub data: Vec<DataFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

impl ControllerOutputPayload {
    /// Processing type constant (mirrors java `TASK_PROCESSING`).
    pub const TASK_PROCESSING: &'static str = "processing";
    /// All-tasks-processed type constant (mirrors java `ALL_TASKS_PROCESSED`).
    pub const ALL_TASKS_PROCESSED: &'static str = "all_tasks_processed";

    /// Create a payload indicating all tasks have been processed, with a
    /// descriptive `message` (mirrors java `allTasksProcessed(String)`).
    pub fn all_tasks_processed(message: &str) -> Self {
        Self {
            type_: Self::ALL_TASKS_PROCESSED.to_string(),
            data: vec![DataFrame::text(message)],
            metadata: None,
        }
    }

    pub fn task_completion(data: Vec<DataFrame>) -> Self {
        Self {
            type_: "task_completion".to_string(),
            data,
            metadata: None,
        }
    }

    pub fn task_interaction(data: Vec<DataFrame>) -> Self {
        Self {
            type_: "task_interaction".to_string(),
            data,
            metadata: None,
        }
    }

    pub fn task_failed(error: &str) -> Self {
        Self {
            type_: "task_failed".to_string(),
            data: vec![DataFrame::text(error)],
            metadata: None,
        }
    }

    pub fn processing(data: Vec<DataFrame>) -> Self {
        Self {
            type_: Self::TASK_PROCESSING.to_string(),
            data,
            metadata: None,
        }
    }

    pub fn is_completion_signal(&self) -> bool {
        self.type_ == Self::ALL_TASKS_PROCESSED
    }
}

/// Controller output chunk — streamed to the session via OutputSchema.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ControllerOutputChunk {
    pub index: u32,
    /// Wire key is `type` (java `OutputSchema.type` / `CONTROLLER_OUTPUT_TYPE`).
    #[serde(rename = "type")]
    pub type_: String,
    /// Strongly-typed payload (gold `ControllerOutputChunk.controllerPayload`;
    /// field name is snake_case of the gold field, not the inherited
    /// `OutputSchema.payload`).
    pub controller_payload: ControllerOutputPayload,
    #[serde(default)]
    pub last_chunk: bool,
}

impl ControllerOutputChunk {
    /// Wire type for controller output chunks (mirrors java
    /// `CONTROLLER_OUTPUT_TYPE`).
    pub const CONTROLLER_OUTPUT_TYPE: &'static str = "controller_output";

    pub fn new(index: u32, payload: ControllerOutputPayload) -> Self {
        Self {
            index,
            type_: Self::CONTROLLER_OUTPUT_TYPE.to_string(),
            controller_payload: payload,
            last_chunk: false,
        }
    }

    pub fn with_last_chunk(mut self) -> Self {
        self.last_chunk = true;
        self
    }

    /// Convert to OutputSchema for writing to session stream.
    pub fn to_output_schema(&self) -> crate::session::stream::OutputSchema {
        crate::session::stream::OutputSchema::new(
            Self::CONTROLLER_OUTPUT_TYPE,
            self.index,
            serde_json::to_value(self).unwrap_or(serde_json::Value::Null),
        )
    }

    /// Try to parse from an OutputSchema payload.
    pub fn from_output_schema(schema: &crate::session::stream::OutputSchema) -> Option<Self> {
        if schema.type_ != Self::CONTROLLER_OUTPUT_TYPE {
            return None;
        }
        serde_json::from_value(schema.payload.clone()).ok()
    }
}

/// Controller output — collected result from invoke().
/// Controller output `data` field. Mirrors java `ControllerOutput.data`
/// (`Object` = `List<ControllerOutputChunk>` | `Map<String, Object>`).
/// `#[serde(untagged)]` deserializes a JSON array as [`OutputData::Chunks`]
/// and a JSON object as [`OutputData::Map`]; the two shapes are disjoint so
/// untagged resolution is unambiguous.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum OutputData {
    Chunks(Vec<ControllerOutputChunk>),
    Map(serde_json::Map<String, serde_json::Value>),
}

impl OutputData {
    /// True when the data is a chunk list.
    pub fn is_chunks(&self) -> bool {
        matches!(self, OutputData::Chunks(_))
    }

    /// True when the data is a map.
    pub fn is_map(&self) -> bool {
        matches!(self, OutputData::Map(_))
    }
}

/// Controller output - collected result from invoke(). Mirrors java
/// `ControllerOutput`: `type` is a `String` (supports both `EventType`
/// values and special constants like `TASK_PROCESSING`), and `data` is
/// either a list of chunks or a map (see [`OutputData`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ControllerOutput {
    #[serde(rename = "type")]
    pub type_: String,
    pub data: OutputData,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_event_id: Option<String>,
}

impl ControllerOutput {
    /// Build a chunk-list output (mirrors java ctor
    /// `ControllerOutput(EventType, List<ControllerOutputChunk>)`).
    pub fn new(type_: &str, data: Vec<ControllerOutputChunk>) -> Self {
        Self {
            type_: type_.to_string(),
            data: OutputData::Chunks(data),
            input_event_id: None,
        }
    }

    /// Build a map output (mirrors java ctor
    /// `ControllerOutput(String, Object)` with a map).
    pub fn new_with_map(type_: &str, data: serde_json::Map<String, serde_json::Value>) -> Self {
        Self {
            type_: type_.to_string(),
            data: OutputData::Map(data),
            input_event_id: None,
        }
    }

    /// Mirrors java `getDataAsChunks()` - returns the chunk list, or `None`
    /// if data is not a list.
    pub fn data_as_chunks(&self) -> Option<&Vec<ControllerOutputChunk>> {
        match &self.data {
            OutputData::Chunks(c) => Some(c),
            _ => None,
        }
    }

    /// Mirrors java `getDataAsMap()` - returns the map, or `None` if data is
    /// not a map.
    pub fn data_as_map(&self) -> Option<&serde_json::Map<String, serde_json::Value>> {
        match &self.data {
            OutputData::Map(m) => Some(m),
            _ => None,
        }
    }

    pub fn with_input_event_id(mut self, id: &str) -> Self {
        self.input_event_id = Some(id.to_string());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_all_tasks_processed() {
        let p = ControllerOutputPayload::all_tasks_processed("done");
        assert!(p.is_completion_signal());
        assert_eq!(p.type_, "all_tasks_processed");
        assert_eq!(p.data[0].as_text(), Some("done"));
    }

    #[test]
    fn payload_consts() {
        assert_eq!(ControllerOutputPayload::TASK_PROCESSING, "processing");
        assert_eq!(
            ControllerOutputPayload::ALL_TASKS_PROCESSED,
            "all_tasks_processed"
        );
        assert_eq!(
            ControllerOutputChunk::CONTROLLER_OUTPUT_TYPE,
            "controller_output"
        );
    }

    #[test]
    fn payload_task_completion() {
        let p = ControllerOutputPayload::task_completion(vec![DataFrame::text("result")]);
        assert!(!p.is_completion_signal());
        assert_eq!(p.type_, "task_completion");
    }

    #[test]
    fn chunk_to_output_schema() {
        let chunk = ControllerOutputChunk::new(0, ControllerOutputPayload::task_completion(vec![]));
        let schema = chunk.to_output_schema();
        assert_eq!(schema.type_, "controller_output");
    }

    /// Wire JSON must use `type` (java field name), not the rust `type_` ident —
    /// otherwise the frontend SSE path sees opaque Maps and emits nothing
    /// ("System Agent 未生成可展示内容").
    #[test]
    fn controller_chunk_serde_uses_type_not_type_underscore() {
        let chunk = ControllerOutputChunk::new(
            1,
            ControllerOutputPayload {
                type_: "llm_output".to_string(),
                data: vec![DataFrame::json(serde_json::json!({"content": "你好"}))],
                metadata: None,
            },
        );
        let v = serde_json::to_value(&chunk).unwrap();
        assert!(
            v.get("type").is_some(),
            "top-level key must be `type`, got {v}"
        );
        assert!(
            v.get("type_").is_none(),
            "must not emit rust field name type_"
        );
        assert_eq!(v["type"], "controller_output");
        assert_eq!(v["controller_payload"]["type"], "llm_output");
        assert!(v["controller_payload"].get("type_").is_none());
    }

    #[test]
    fn chunk_from_output_schema() {
        let chunk =
            ControllerOutputChunk::new(0, ControllerOutputPayload::all_tasks_processed("done"));
        let schema = chunk.to_output_schema();
        let back = ControllerOutputChunk::from_output_schema(&schema).unwrap();
        assert_eq!(chunk, back);
    }

    #[test]
    fn chunk_from_non_controller_schema() {
        let schema = crate::session::stream::OutputSchema::answer("test");
        assert!(ControllerOutputChunk::from_output_schema(&schema).is_none());
    }

    #[test]
    fn controller_output_chunks_variant() {
        let chunk = ControllerOutputChunk::new(0, ControllerOutputPayload::task_completion(vec![]));
        let out = ControllerOutput::new("task_completion", vec![chunk]);
        assert!(out.data.is_chunks());
        assert!(out.data_as_chunks().is_some());
        assert!(out.data_as_map().is_none());
        assert_eq!(out.data_as_chunks().unwrap().len(), 1);

        // round-trip: chunks variant serializes as a JSON array
        let json = serde_json::to_string(&out).unwrap();
        let back: ControllerOutput = serde_json::from_str(&json).unwrap();
        assert_eq!(out, back);
    }

    #[test]
    fn controller_output_map_variant() {
        let mut map = serde_json::Map::new();
        map.insert("k".to_string(), serde_json::json!(42));
        let out = ControllerOutput::new_with_map("summary", map).with_input_event_id("evt-1");
        assert!(out.data.is_map());
        assert!(out.data_as_map().is_some());
        assert_eq!(out.input_event_id.as_deref(), Some("evt-1"));
        assert_eq!(
            out.data_as_map().unwrap().get("k").and_then(|v| v.as_i64()),
            Some(42)
        );

        // round-trip: map variant serializes as a JSON object
        let json = serde_json::to_string(&out).unwrap();
        let back: ControllerOutput = serde_json::from_str(&json).unwrap();
        assert_eq!(out, back);
    }
}
