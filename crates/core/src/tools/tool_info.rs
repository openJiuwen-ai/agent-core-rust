use serde::{Deserialize, Serialize};

/// Tool info — the schema sent to LLM for tool use.
///
/// This is the "function" definition that the LLM sees in its tool list.
/// Mirrors Java `com.openjiuwen.core.foundation.tool.schema.ToolInfo`:
/// `type` defaults to `"function"` (serde default), `name`/`description`
/// default to empty, `parameters` defaults to an empty object.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolInfo {
    #[serde(default = "default_tool_type", rename = "type")]
    pub type_: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_empty_object")]
    pub parameters: serde_json::Value,
}

fn default_tool_type() -> String {
    "function".to_string()
}
fn default_empty_object() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

impl ToolInfo {
    pub fn new(name: &str, description: &str, parameters: serde_json::Value) -> Self {
        Self {
            type_: "function".to_string(),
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

/// MCP tool info — mirrors Java
/// `com.openjiuwen.core.foundation.tool.schema.McpToolInfo` (extends ToolInfo,
/// adds `server_name`). The LLM-facing shape for an MCP tool description:
/// `{type, name, description, parameters, server_name}`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpToolInfo {
    #[serde(default = "default_tool_type", rename = "type")]
    pub type_: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_empty_object")]
    pub parameters: serde_json::Value,
    #[serde(default, rename = "server_name")]
    pub server_name: String,
}

impl McpToolInfo {
    pub fn new(
        name: &str,
        description: &str,
        parameters: serde_json::Value,
        server_name: &str,
    ) -> Self {
        Self {
            type_: "function".to_string(),
            name: name.to_string(),
            description: description.to_string(),
            parameters,
            server_name: server_name.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_info_new() {
        let info = ToolInfo::new(
            "search",
            "search the web",
            serde_json::json!({"type": "object"}),
        );
        assert_eq!(info.name, "search");
        assert_eq!(info.description, "search the web");
        assert_eq!(info.type_, "function");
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

    #[test]
    fn tool_info_type_field_serializes_as_type() {
        // rust field is `type_` (reserved keyword) but must serialize as
        // `type` to match the java POJO / OpenAI tool format.
        let info = ToolInfo::new("t", "d", serde_json::json!({}));
        let json = serde_json::to_string(&info).unwrap();
        assert!(
            json.contains("\"type\":\"function\""),
            "type must serialize: {}",
            json
        );
        assert!(
            !json.contains("type_"),
            "rust field name must not leak: {}",
            json
        );
    }

    #[test]
    fn tool_info_defaults_via_serde() {
        // java ToolInfo defaults: type="function", name="", description="",
        // parameters={}. serde deserialize of a minimal JSON must fill these.
        let json = r#"{"name": "n"}"#;
        let info: ToolInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.type_, "function");
        assert_eq!(info.name, "n");
        assert!(info.parameters.is_object());
    }

    #[test]
    fn mcp_tool_info_new() {
        let info = McpToolInfo::new(
            "search",
            "desc",
            serde_json::json!({"type": "object"}),
            "ui-agent-mcp",
        );
        assert_eq!(info.name, "search");
        assert_eq!(info.server_name, "ui-agent-mcp");
        assert_eq!(info.type_, "function");
    }

    #[test]
    fn mcp_tool_info_server_name_serde() {
        // server_name must serialize as snake_case (mirrors java @JsonProperty).
        let info = McpToolInfo::new("n", "d", serde_json::json!({}), "ui-agent-mcp");
        let json = serde_json::to_string(&info).unwrap();
        assert!(
            json.contains("\"server_name\":\"ui-agent-mcp\""),
            "server_name snake_case: {}",
            json
        );
        assert!(
            json.contains("\"type\":\"function\""),
            "type present: {}",
            json
        );
        let back: McpToolInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(info, back);
    }

    #[test]
    fn mcp_tool_info_defaults_via_serde() {
        let json = r#"{"name": "n", "server_name": "s"}"#;
        let info: McpToolInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.type_, "function");
        assert!(info.parameters.is_object());
    }
}
