use serde::{Deserialize, Serialize};

/// Tool call from LLM response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: Option<String>,
    // JSON key is "type" (OpenAI convention; matches Java ToolCall.type and the
    // existing rename pattern in agent_session.rs / jni_chunk_merge.rs). Without
    // this rename, serde serializes/deserializes "type_", so a Java ToolCall
    // (which emits "type":"function") fails to deserialize into Vec<BaseMessage>
    // -> addMessages returns "invalid messages json" (120303) whenever a matcher
    // produces tool_calls (e.g. car_control).
    #[serde(rename = "type", default = "default_function_type")]
    pub type_: String,
    // `default` for the same reason as `type_` above: a missing key must not
    // fail the whole Vec<BaseMessage> batch. Java tags ToolCall
    // @JsonInclude(NON_NULL), so a null name/arguments arrives as an absent key
    // rather than a null; without `default` that is a missing-field error and
    // addMessages rejects every message in the batch, not just this call.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub arguments: String,
    #[serde(default)]
    pub index: Option<u32>,
}

fn default_function_type() -> String {
    "function".to_string()
}

impl ToolCall {
    pub fn new(id: &str, name: &str, arguments: &str) -> Self {
        Self {
            id: Some(id.to_string()),
            type_: "function".to_string(),
            name: name.to_string(),
            arguments: arguments.to_string(),
            index: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_call_new() {
        let tc = ToolCall::new("call_1", "search", "{\"q\": \"test\"}");
        assert_eq!(tc.id, Some("call_1".to_string()));
        assert_eq!(tc.type_, "function");
        assert_eq!(tc.name, "search");
        assert_eq!(tc.arguments, "{\"q\": \"test\"}");
        assert!(tc.index.is_none());
    }

    #[test]
    fn tool_call_serde_roundtrip() {
        let tc = ToolCall::new("id1", "tool", "{}");
        let json = serde_json::to_string(&tc).unwrap();
        let back: ToolCall = serde_json::from_str(&json).unwrap();
        assert_eq!(tc, back);
    }
}
