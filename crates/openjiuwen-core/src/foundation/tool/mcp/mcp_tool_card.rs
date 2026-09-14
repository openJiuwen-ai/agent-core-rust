//! MCP tool metadata card.
//!
//! Mirrors Java / Python `McpToolCard`.
//!
//! Like the rest of the rust card set (ToolCard / AgentCard / SysOperationCard
//! / ControllerEvent), this card uses the `base: BaseCard` composition to
//! mirror Java's inheritance chain
//! (`McpToolCard extends ToolCard extends BaseCard`) — rust has no
//! inheritance, and `BaseCard` is the shared reusable unit (identity fields +
//! `to_str` / `copy` / equality). `#[serde(flatten)]` keeps the wire shape
//! flat: id / name / description stay top-level keys, matching Java's
//! Jackson-flattened inheritance and the Python flat model.

use serde::{Deserialize, Serialize};

use crate::common::schema::BaseCard;
use crate::foundation::tool::tool_info::McpToolInfo;

/// MCP tool metadata — mirrors Java `McpToolCard extends ToolCard`
/// (name/description/input_params come from the flattened [`BaseCard`] and
/// this struct's own fields; `server_name` / `server_id` are MCP-specific).
///
/// Note: `input_params` serializes as `inputParams` (camelCase) to match the
/// Java `McpToolCard` side, where the field is inherited from `ToolCard` and
/// has no `@JsonProperty("input_params")` override (Jackson defaults to
/// camelCase). The other fields (name/server_name/description) are snake_case
/// on both sides via `@JsonProperty`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolCard {
    /// Base identity: composite tool id `serverId.serverName.toolName` (set by
    /// `ToolMgr` on registration; empty for freshly-listed cards), name,
    /// description. Mirrors Java's inherited `ToolCard.id` / `BaseCard` fields.
    #[serde(flatten)]
    pub base: BaseCard,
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
    /// JSON Schema object (parameters). Wire key is `input_params` (snake,
    /// rust field name); the Java side's SNAKE_CASE mapper turns the inherited
    /// `ToolCard.inputParams` into `input_params` too — empirically verified.
    pub input_params: serde_json::Value,
}

impl McpToolCard {
    /// Mirrors Java's inherited `BaseCard.getId()`.
    pub fn id(&self) -> &str {
        &self.base.id
    }

    /// Mirrors Java's inherited `BaseCard.getName()`.
    pub fn name(&self) -> &str {
        &self.base.name
    }

    /// Mirrors Java's inherited `BaseCard.getDescription()`.
    pub fn description(&self) -> &str {
        &self.base.description
    }

    /// Build the LLM-facing tool info for this MCP tool — mirrors Java
    /// `McpToolCard.toolInfo()` returning `McpToolInfo` (extends ToolInfo
    /// with `server_name`). Blank-fallback name -> "" (MCP cards carry no
    /// id-fallback semantics here; the card's name is the tool name).
    pub fn tool_info(&self) -> McpToolInfo {
        McpToolInfo {
            type_: "function".to_string(),
            name: self.base.name.clone(),
            description: self.base.description.clone(),
            parameters: self.input_params.clone(),
            server_name: self.server_name.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, name: &str, description: &str) -> McpToolCard {
        McpToolCard {
            base: BaseCard::with_id(id, name, description),
            server_name: "ui-agent-mcp".to_string(),
            server_id: "ui-agent-mcp".to_string(),
            input_params: serde_json::json!({"type": "object"}),
        }
    }

    #[test]
    fn mcp_tool_card_server_id_round_trip() {
        // Populated server_id serializes as snake_case "server_id" (matches
        // Java McpToolCard @JsonProperty("server_id")) and round-trips.
        let card = card("", "search", "search tool");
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
        let mut card = card("", "calc", "mock");
        card.server_id = String::new();
        let json = serde_json::to_string(&card).unwrap();
        assert!(
            !json.contains("server_id"),
            "empty server_id must be skipped: {}",
            json
        );
        let back: McpToolCard = serde_json::from_str(&json).unwrap();
        assert_eq!(back.server_id, "");
    }

    #[test]
    fn base_composition_flattens_and_skips_empty_id() {
        // The flattened BaseCard keeps wire keys top-level (id/name/
        // description) and an empty id is omitted — freshly-listed cards
        // serialize without "id", Java keeps its UUID default on the other
        // side, same as the previous flat struct.
        let card = card("", "search", "search tool");
        let json = serde_json::to_string(&card).unwrap();
        assert!(json.contains("\"name\":\"search\""), "json={}", json);
        assert!(!json.contains("\"id\""), "empty id must be skipped: {}", json);
        let back: McpToolCard = serde_json::from_str(&json).unwrap();
        assert_eq!(back.name(), "search");
        assert_eq!(back.id(), "");
    }

    #[test]
    fn accessors_mirror_java_inherited_getters() {
        let card = card("a.b.c", "search", "desc");
        assert_eq!(card.id(), "a.b.c");
        assert_eq!(card.name(), "search");
        assert_eq!(card.description(), "desc");
    }
}
