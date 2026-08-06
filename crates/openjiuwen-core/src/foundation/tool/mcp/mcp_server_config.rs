//! MCP server configuration.
//!
//! Mirrors Java / Python `McpServerConfig`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// MCP server configuration — mirrors Python `McpServerConfig` / Java `McpServerConfig`.
///
/// `params` carries transport-specific fields:
/// - stdio: `{command, args, env, cwd}`
/// - streamable_http: `{url}`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub server_id: String,
    pub server_name: String,
    pub server_path: String,
    /// "stdio" | "streamable_http" (dispatched by [`super::build_client`]).
    #[serde(default = "default_client_type")]
    pub client_type: String,
    #[serde(default)]
    pub params: HashMap<String, serde_json::Value>,
    /// Authentication headers (mirrors Java `auth_headers: Map<String,String>`).
    #[serde(default)]
    pub auth_headers: HashMap<String, String>,
    /// Authentication query parameters (mirrors Java `auth_query_params`).
    #[serde(default)]
    pub auth_query_params: HashMap<String, String>,
}

fn default_client_type() -> String {
    "stdio".to_string()
}
