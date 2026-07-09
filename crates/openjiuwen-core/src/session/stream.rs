use serde::{Deserialize, Serialize};

/// Stream mode for session output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamMode {
    Output,
    Trace,
    Custom,
}

/// Output schema — standard stream chunk format.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OutputSchema {
    pub type_: String,
    pub index: u32,
    pub payload: serde_json::Value,
}

impl OutputSchema {
    pub fn new(type_: &str, index: u32, payload: serde_json::Value) -> Self {
        Self {
            type_: type_.to_string(),
            index,
            payload,
        }
    }

    pub fn llm_output(content: &str) -> Self {
        Self::new("llm_output", 0, serde_json::json!({
            "content": content,
            "result_type": "answer",
        }))
    }

    pub fn llm_reasoning(content: &str) -> Self {
        Self::new("llm_reasoning", 0, serde_json::json!({
            "content": content,
            "result_type": "answer",
        }))
    }

    pub fn tool_call(tool_name: &str, tool_args: serde_json::Value, tool_call_id: Option<&str>) -> Self {
        Self::new("tool_call", 0, serde_json::json!({
            "tool_name": tool_name,
            "tool_args": tool_args,
            "tool_call_id": tool_call_id,
        }))
    }

    pub fn tool_result(tool_name: &str, tool_result: &str, tool_args: serde_json::Value, tool_call_id: Option<&str>) -> Self {
        Self::new("tool_result", 0, serde_json::json!({
            "tool_name": tool_name,
            "tool_result": tool_result,
            "tool_args": tool_args,
            "tool_call_id": tool_call_id,
        }))
    }

    pub fn answer(output: &str) -> Self {
        Self::new("answer", 0, serde_json::json!({
            "output": output,
            "result_type": "answer",
        }))
    }

    pub fn error(message: &str) -> Self {
        Self::new("error", 0, serde_json::json!({
            "output": message,
            "result_type": "error",
        }))
    }

    pub fn llm_usage(usage: &crate::foundation::llm::usage::UsageMetadata) -> Self {
        Self::new("llm_usage", 0, usage.to_json())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::usage::UsageMetadata;

    #[test]
    fn output_schema_llm_output() {
        let schema = OutputSchema::llm_output("hello world");
        assert_eq!(schema.type_, "llm_output");
        assert_eq!(schema.payload["content"], "hello world");
        assert_eq!(schema.payload["result_type"], "answer");
    }

    #[test]
    fn output_schema_answer() {
        let schema = OutputSchema::answer("final result");
        assert_eq!(schema.type_, "answer");
        assert_eq!(schema.payload["output"], "final result");
    }

    #[test]
    fn output_schema_error() {
        let schema = OutputSchema::error("something went wrong");
        assert_eq!(schema.type_, "error");
        assert_eq!(schema.payload["result_type"], "error");
    }

    #[test]
    fn output_schema_tool_call() {
        let schema = OutputSchema::tool_call("search", serde_json::json!({"q": "rust"}), Some("call_123"));
        assert_eq!(schema.type_, "tool_call");
        assert_eq!(schema.payload["tool_name"], "search");
        assert_eq!(schema.payload["tool_call_id"], "call_123");
    }

    #[test]
    fn output_schema_tool_result() {
        let schema = OutputSchema::tool_result("search", "found 3 results", serde_json::json!({"q": "rust"}), Some("call_123"));
        assert_eq!(schema.type_, "tool_result");
        assert_eq!(schema.payload["tool_result"], "found 3 results");
        assert_eq!(schema.payload["tool_call_id"], "call_123");
    }

    #[test]
    fn output_schema_llm_usage() {
        let usage = UsageMetadata::new(100, 200);
        let schema = OutputSchema::llm_usage(&usage);
        assert_eq!(schema.type_, "llm_usage");
        assert_eq!(schema.payload["total_tokens"], 300);
    }

    #[test]
    fn output_schema_serde_roundtrip() {
        let schema = OutputSchema::answer("test");
        let json = serde_json::to_string(&schema).unwrap();
        let back: OutputSchema = serde_json::from_str(&json).unwrap();
        assert_eq!(schema, back);
    }
}
