use serde::{Deserialize, Serialize};

/// Tool info — the schema sent to LLM for tool use.
///
/// This is the "function" definition that the LLM sees in its tool list.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolInfo {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

impl ToolInfo {
    pub fn new(name: &str, description: &str, parameters: serde_json::Value) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            parameters,
        }
    }

    /// Convert to OpenAI tool definition format.
    pub fn to_openai_tool(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.parameters,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_info_new() {
        let info = ToolInfo::new("search", "search the web", serde_json::json!({"type": "object"}));
        assert_eq!(info.name, "search");
        assert_eq!(info.description, "search the web");
    }

    #[test]
    fn tool_info_to_openai_tool() {
        let info = ToolInfo::new("calc", "calculate", serde_json::json!({"type": "object"}));
        let tool = info.to_openai_tool();
        assert_eq!(tool["type"], "function");
        assert_eq!(tool["function"]["name"], "calc");
        assert_eq!(tool["function"]["description"], "calculate");
    }

    #[test]
    fn tool_info_serde_roundtrip() {
        let info = ToolInfo::new("test", "desc", serde_json::json!({"type": "object"}));
        let json = serde_json::to_string(&info).unwrap();
        let back: ToolInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(info, back);
    }
}
