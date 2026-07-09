use serde::{Deserialize, Serialize};

use crate::controller::schema::dataframe::DataFrame;

/// Controller output payload — typed output chunk from a task.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ControllerOutputPayload {
    /// One of: task_completion, task_interaction, task_failed, processing, all_tasks_processed
    pub type_: String,
    pub data: Vec<DataFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

impl ControllerOutputPayload {
    pub fn all_tasks_processed() -> Self {
        Self {
            type_: "all_tasks_processed".to_string(),
            data: vec![DataFrame::text("All tasks have been successfully processed")],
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
            type_: "processing".to_string(),
            data,
            metadata: None,
        }
    }

    pub fn is_completion_signal(&self) -> bool {
        self.type_ == "all_tasks_processed"
    }
}

/// Controller output chunk — streamed to the session via OutputSchema.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ControllerOutputChunk {
    pub index: u32,
    pub type_: String,
    pub payload: ControllerOutputPayload,
    #[serde(default)]
    pub last_chunk: bool,
}

impl ControllerOutputChunk {
    pub fn new(index: u32, payload: ControllerOutputPayload) -> Self {
        Self {
            index,
            type_: "controller_output".to_string(),
            payload,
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
            "controller_output",
            self.index,
            serde_json::to_value(self).unwrap_or(serde_json::Value::Null),
        )
    }

    /// Try to parse from an OutputSchema payload.
    pub fn from_output_schema(schema: &crate::session::stream::OutputSchema) -> Option<Self> {
        if schema.type_ != "controller_output" {
            return None;
        }
        serde_json::from_value(schema.payload.clone()).ok()
    }
}

/// Controller output — collected result from invoke().
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ControllerOutput {
    pub type_: String,
    pub data: Vec<ControllerOutputChunk>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_event_id: Option<String>,
}

impl ControllerOutput {
    pub fn new(type_: &str, data: Vec<ControllerOutputChunk>) -> Self {
        Self {
            type_: type_.to_string(),
            data,
            input_event_id: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_all_tasks_processed() {
        let p = ControllerOutputPayload::all_tasks_processed();
        assert!(p.is_completion_signal());
        assert_eq!(p.type_, "all_tasks_processed");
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

    #[test]
    fn chunk_from_output_schema() {
        let chunk = ControllerOutputChunk::new(0, ControllerOutputPayload::all_tasks_processed());
        let schema = chunk.to_output_schema();
        let back = ControllerOutputChunk::from_output_schema(&schema).unwrap();
        assert_eq!(chunk, back);
    }

    #[test]
    fn chunk_from_non_controller_schema() {
        let schema = crate::session::stream::OutputSchema::answer("test");
        assert!(ControllerOutputChunk::from_output_schema(&schema).is_none());
    }
}
