//! MCP tool metadata card.
//!
//! Mirrors Java / Python `McpToolCard`.

use serde::{Deserialize, Serialize};

use crate::foundation::tool::tool_info::McpToolInfo;

/// MCP tool metadata — mirrors Python `McpToolCard` (name/server_name/
/// description/input_params). `input_params` is the JSON Schema for the tool.
///
/// Note: `input_params` serializes as `inputParams` (camelCase) to match the
/// Java `McpToolCard` side, where the field is inherited from `ToolCard` and
/// has no `@JsonProperty("input_params")` override (Jackson defaults to
/// camelCase). The other fields (name/server_name/description) are snake_case
/// on both sides via `@JsonProperty`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolCard {
    /// Composite tool id `serverId.serverName.toolName` (set by `ToolMgr` on
    /// registration; empty for freshly-listed cards). Mirrors Java `ToolCard.id`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub name: String,
    pub server_name: String,
    /// Server identifier - mirrors Java `McpToolCard.serverId`
    /// (`@JsonProperty("server_id")`). Populated from `config.server_id` by
    /// `StdioMcpClient`/`StreamableHttpMcpClient` `list_tools` so the Java host
    /// can route on server id (e.g. `CockpitMcpToolCards.upgrade` matches
    /// `"ui-agent-mcp"`, `CockpitMcpTool` matches `"media-agent-mcp"`) on the
    /// native path - matching `CockpitSdkMcpClient.listTools` which sets
    /// `card.setServerId(config.getServerId())`. Empty for freshly-listed cards
    /// when the config carries no server id; skipped from JSON when empty to
    /// match the `id` field's behavior.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub server_id: String,
    pub description: String,
    /// JSON Schema object (parameters). Wire key is `input_params` (snake,
    /// rust field name); the Java side's SNAKE_CASE mapper turns the inherited
    /// `ToolCard.inputParams` into `input_params` too — empirically verified.
    pub input_params: serde_json::Value,
}

impl McpToolCard {
    /// Build the LLM-facing tool info for this MCP tool — mirrors Java
    /// `McpToolCard.toolInfo()` returning `McpToolInfo` (extends ToolInfo
    /// with `server_name`). Blank-fallback name -> "" (MCP cards carry no
    /// id-fallback semantics here; the card's name is the tool name).
    pub fn tool_info(&self) -> McpToolInfo {
        McpToolInfo {
            type_: "function".to_string(),
            name: self.name.clone(),
            description: self.description.clone(),
            parameters: self.input_params.clone(),
            server_name: self.server_name.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_tool_card_server_id_round_trip() {
        // Populated server_id serializes as snake_case "server_id" (matches
        // Java McpToolCard @JsonProperty("server_id")) and round-trips.
        let card = McpToolCard {
            id: String::new(),
            name: "search".to_string(),
            server_name: "ui-agent-mcp".to_string(),
            server_id: "ui-agent-mcp".to_string(),
            description: "search tool".to_string(),
            input_params: serde_json::json!({"type": "object"}),
        };
        let json = serde_json::to_string(&card).unwrap();
        assert!(
            json.contains("\"server_id\":\"ui-agent-mcp\""),
            "server_id must serialize as snake_case: {}",
            json
        );
        // input_params serializes as snake_case (rust field name; the java
        // SNAKE_CASE mapper reads it back the same way).
        assert!(
            json.contains("\"input_params\""),
            "input_params must serialize as snake_case: {}",
            json
        );
        let back: McpToolCard = serde_json::from_str(&json).unwrap();
        assert_eq!(back.server_id, "ui-agent-mcp");
        assert_eq!(back.server_name, "ui-agent-mcp");
    }

    #[test]
    fn mcp_tool_card_empty_server_id_skipped() {
        // Empty server_id is skipped from JSON (matches the `id` field's
        // skip_serializing_if behavior) so a freshly-listed card with no
        // server id serializes without the key; Java deserializes to "".
        let card = McpToolCard {
            id: String::new(),
            name: "calc".to_string(),
            server_name: "mock".to_string(),
            server_id: String::new(),
            description: "mock".to_string(),
            input_params: serde_json::json!({"type": "object"}),
        };
        let json = serde_json::to_string(&card).unwrap();
        assert!(
            !json.contains("server_id"),
            "empty server_id must be skipped: {}",
            json
        );
        let back: McpToolCard = serde_json::from_str(&json).unwrap();
        assert_eq!(back.server_id, "");
    }
}
