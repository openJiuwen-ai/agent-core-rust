use serde::{Deserialize, Serialize};

use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::llm::usage::UsageMetadata;

/// Base message type for LLM interactions.
///
/// This unified type carries all fields needed for OpenAI-compatible API messages:
/// - `tool_calls` (assistant messages with function calls)
/// - `tool_call_id` (tool response messages)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BaseMessage {
    pub role: String,
    #[serde(default)]
    pub content: serde_json::Value,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(default)]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(default)]
    pub reasoning_content: Option<String>,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
}

impl BaseMessage {
    pub fn content_str(&self) -> String {
        if let serde_json::Value::String(s) = &self.content {
            s.clone()
        } else {
            self.content.to_string()
        }
    }
}

/// Assistant message — response from LLM.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AssistantMessage {
    #[serde(default = "default_assistant_role")]
    pub role: String,
    #[serde(default)]
    pub content: serde_json::Value,
    #[serde(default)]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(default)]
    pub usage_metadata: Option<UsageMetadata>,
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub reasoning_content: Option<String>,
    #[serde(default)]
    pub prompt_token_ids: Option<Vec<u32>>,
    #[serde(default)]
    pub completion_token_ids: Option<Vec<u32>>,
    #[serde(default)]
    pub logprobs: Option<serde_json::Value>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
    /// Output-parser backfill slot (mirrors java
    /// `AssistantMessage.parserContent`, `@JsonProperty("parser_content")`).
    /// Rust carries it for JSON transit; the java output-parser layer
    /// populates it. Without this field the parser result is silently
    /// dropped at the serde boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parser_content: Option<serde_json::Value>,
}

fn default_assistant_role() -> String {
    "assistant".to_string()
}

impl AssistantMessage {
    pub fn new(content: &str) -> Self {
        Self {
            role: "assistant".to_string(),
            content: serde_json::Value::String(content.to_string()),
            tool_calls: None,
            usage_metadata: None,
            finish_reason: Some("stop".to_string()),
            reasoning_content: None,
            prompt_token_ids: None,
            completion_token_ids: None,
            logprobs: None,
            name: None,
            metadata: None,
            parser_content: None,
        }
    }

    pub fn with_tool_calls(content: &str, tool_calls: Vec<ToolCall>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: serde_json::Value::String(content.to_string()),
            tool_calls: Some(tool_calls),
            usage_metadata: None,
            finish_reason: None,
            reasoning_content: None,
            prompt_token_ids: None,
            completion_token_ids: None,
            logprobs: None,
            name: None,
            metadata: None,
            parser_content: None,
        }
    }

    pub fn content_str(&self) -> String {
        if let serde_json::Value::String(s) = &self.content {
            s.clone()
        } else {
            self.content.to_string()
        }
    }

    pub fn has_tool_calls(&self) -> bool {
        self.tool_calls.as_ref().map_or(false, |tc| !tc.is_empty())
    }

    /// Convert to OpenAI API format dict.
    pub fn to_api_dict(&self) -> serde_json::Value {
        let mut result = serde_json::json!({
            "role": self.role,
            "content": self.content,
        });
        if let Some(name) = &self.name {
            result["name"] = serde_json::Value::String(name.clone());
        }
        if let Some(tc) = &self.tool_calls {
            let calls: Vec<serde_json::Value> = tc
                .iter()
                .map(|c| {
                    serde_json::json!({
                        "id": c.id,
                        "type": c.type_,
                        "function": {
                            "name": c.name,
                            "arguments": c.arguments
                        }
                    })
                })
                .collect();
            result["tool_calls"] = serde_json::Value::Array(calls);
        }
        if let Some(usage) = &self.usage_metadata {
            result["usage_metadata"] = usage.to_json();
        }
        if let Some(reason) = &self.finish_reason {
            result["finish_reason"] = serde_json::Value::String(reason.clone());
        }
        if let Some(rc) = &self.reasoning_content {
            result["reasoning_content"] = serde_json::Value::String(rc.clone());
        }
        if let Some(pc) = &self.parser_content {
            result["parser_content"] = pc.clone();
        }
        result
    }
}

/// User message — input to LLM.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UserMessage {
    #[serde(default = "default_user_role")]
    pub role: String,
    #[serde(default)]
    pub content: serde_json::Value,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
}

fn default_user_role() -> String {
    "user".to_string()
}

impl UserMessage {
    pub fn new(content: &str) -> Self {
        Self {
            role: "user".to_string(),
            content: serde_json::Value::String(content.to_string()),
            name: None,
            metadata: None,
        }
    }

    /// Create a multimodal user message with mixed text/image content.
    pub fn multimodal(parts: Vec<serde_json::Value>) -> Self {
        Self {
            role: "user".to_string(),
            content: serde_json::Value::Array(parts),
            name: None,
            metadata: None,
        }
    }
}

/// System message — prompt instructions for LLM.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SystemMessage {
    #[serde(default = "default_system_role")]
    pub role: String,
    #[serde(default)]
    pub content: serde_json::Value,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
}

fn default_system_role() -> String {
    "system".to_string()
}

impl SystemMessage {
    pub fn new(content: &str) -> Self {
        Self {
            role: "system".to_string(),
            content: serde_json::Value::String(content.to_string()),
            name: None,
            metadata: None,
        }
    }
}

/// Tool message — result from tool execution returned to LLM.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolMessage {
    #[serde(default = "default_tool_role")]
    pub role: String,
    #[serde(default)]
    pub content: serde_json::Value,
    pub tool_call_id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
}

fn default_tool_role() -> String {
    "tool".to_string()
}

impl ToolMessage {
    pub fn new(tool_call_id: &str, content: &str) -> Self {
        Self {
            role: "tool".to_string(),
            content: serde_json::Value::String(content.to_string()),
            tool_call_id: tool_call_id.to_string(),
            name: None,
            metadata: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::tool_call::ToolCall;
    use crate::foundation::llm::usage::UsageMetadata;

    #[test]
    fn base_message_content_str() {
        let msg = BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("hello".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        assert_eq!(msg.content_str(), "hello");
    }

    #[test]
    fn base_message_content_str_non_string() {
        let msg = BaseMessage {
            role: "user".into(),
            content: serde_json::json!({"key": "val"}),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        assert!(!msg.content_str().is_empty());
    }

    #[test]
    fn assistant_message_new() {
        let msg = AssistantMessage::new("I am an AI");
        assert_eq!(msg.role, "assistant");
        assert_eq!(msg.content_str(), "I am an AI");
        assert!(!msg.has_tool_calls());
        assert_eq!(msg.finish_reason, Some("stop".to_string()));
    }

    #[test]
    fn assistant_message_with_tool_calls() {
        let tc = ToolCall::new("tc1", "search", "{\"q\": \"rust\"}");
        let msg = AssistantMessage::with_tool_calls("", vec![tc]);
        assert!(msg.has_tool_calls());
        assert_eq!(msg.tool_calls.unwrap().len(), 1);
    }

    #[test]
    fn assistant_message_to_api_dict() {
        let msg = AssistantMessage::new("hello");
        let dict = msg.to_api_dict();
        assert_eq!(dict["role"], "assistant");
        assert_eq!(dict["content"], "hello");
    }

    #[test]
    fn assistant_message_to_api_dict_with_tool_calls() {
        let tc = ToolCall::new("tc1", "calc", "{}");
        let msg = AssistantMessage::with_tool_calls("", vec![tc]);
        let dict = msg.to_api_dict();
        assert!(dict["tool_calls"].is_array());
    }

    #[test]
    fn user_message_new() {
        let msg = UserMessage::new("What is Rust?");
        assert_eq!(msg.role, "user");
        assert_eq!(
            msg.content,
            serde_json::Value::String("What is Rust?".into())
        );
    }

    #[test]
    fn user_message_multimodal() {
        let parts = vec![
            serde_json::json!({"type": "text", "text": "Describe this"}),
            serde_json::json!({"type": "image_url", "url": "http://img.png"}),
        ];
        let msg = UserMessage::multimodal(parts.clone());
        assert_eq!(msg.content, serde_json::Value::Array(parts));
    }

    #[test]
    fn system_message_new() {
        let msg = SystemMessage::new("You are a helpful assistant");
        assert_eq!(msg.role, "system");
    }

    #[test]
    fn tool_message_new() {
        let msg = ToolMessage::new("tc1", "result data");
        assert_eq!(msg.role, "tool");
        assert_eq!(msg.tool_call_id, "tc1");
    }

    #[test]
    fn messages_serde_roundtrip() {
        let msg = AssistantMessage::new("test");
        let json = serde_json::to_string(&msg).unwrap();
        let back: AssistantMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }
}
