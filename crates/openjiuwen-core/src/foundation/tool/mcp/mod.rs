//! MCP (Model Context Protocol) client — Rust implementation.
//!
//! Mirrors Python `openjiuwen.core.foundation.tool.mcp`:
//! - [`McpClient`] trait: `connect / disconnect / list_tools / call_tool` (async).
//! - [`StdioMcpClient`]: stdio transport via the `rmcp` crate (TokioChildProcess
//!   + ClientSession), aligning with Python's `StdioClient` (which uses the
//!   `mcp` Python SDK's `stdio_client`).
//! - [`StreamableHttpMcpClient`]: streamable HTTP transport via rmcp 1.7+
//!   (`StreamableHttpClientTransport::from_uri`), aligning with Python's
//!   `StreamableHttpClient`. Used for modelscope-hosted MCP servers.
//! - [`build_client`]: factory that picks the concrete client by
//!   `McpServerConfig.client_type` ("stdio" | "streamable_http").
//! - [`extract_result_content`]: compact a `CallToolResult` to a single value,
//!   mirroring Python's `extract_mcp_tool_result_content`.
//!
//! Storage of the client itself is host-specific: a binding (JNI/napi/PyO3)
//! constructs a client via [`build_client`] from a `McpServerConfig`, holds it,
//! and exposes `list_tools` / `call_tool` to the host language. The Rust ReAct
//! loop does not directly reference MCP — tools surfaced from MCP are wrapped
//! into the ability manager by the host (see jiuwen_sa_java's McpToolRegistrar).

pub mod stdio_client;
pub mod streamable_http_client;

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::BaseError;

/// Default no-timeout sentinel (mirrors Python `NO_TIMEOUT`).
pub const NO_TIMEOUT: f32 = -1.0;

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
    /// "stdio" | "streamable_http" (dispatched by [`build_client`]).
    #[serde(default = "default_client_type")]
    pub client_type: String,
    #[serde(default)]
    pub params: HashMap<String, serde_json::Value>,
}

fn default_client_type() -> String {
    "stdio".to_string()
}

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
    pub name: String,
    pub server_name: String,
    pub description: String,
    /// JSON Schema object (parameters). Serializes as `inputParams` to match
    /// Java's `ToolCard.inputParams` field (camelCase, no @JsonProperty override).
    #[serde(rename = "inputParams")]
    pub input_params: serde_json::Value,
}

/// Compact representation of a tool result — mirrors Python
/// `extract_mcp_tool_result_content`: the last content item's text, or data,
/// or a best-effort string.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum McpToolResult {
    /// Plain text result (most common).
    Text(String),
    /// Non-text result (image placeholder, raw data, etc.) — already stringified.
    Other(String),
}

impl McpToolResult {
    pub fn into_string(self) -> String {
        match self {
            McpToolResult::Text(s) | McpToolResult::Other(s) => s,
        }
    }
}

/// MCP client trait — mirrors Python `McpClient` ABC.
///
/// All methods are async and take a timeout in seconds (`NO_TIMEOUT` = no
/// timeout). Implementations bridge to the rmcp crate (Rust) or to a host
/// SDK (Java/Python) via the binding layer.
#[async_trait]
pub trait McpClient: Send + Sync {
    /// Connect to the MCP server. Returns true on success.
    async fn connect(&self, retry_times: u32, timeout: f32) -> Result<bool, BaseError>;

    /// Disconnect from the server.
    async fn disconnect(&self, timeout: f32) -> Result<bool, BaseError>;

    /// List all tools exposed by the server.
    async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError>;

    /// Call a tool by name with the given arguments. Returns the compact
    /// result content.
    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        timeout: f32,
    ) -> Result<McpToolResult, BaseError>;

    /// Get info for a specific tool (default: scan list_tools).
    async fn get_tool_info(&self, tool_name: &str, timeout: f32) -> Result<Option<McpToolCard>, BaseError> {
        let tools = self.list_tools(timeout).await?;
        Ok(tools.into_iter().find(|t| t.name == tool_name))
    }

    /// Server path / identifier (for logging).
    fn server_path(&self) -> &str;
}

/// Construct a concrete [`McpClient`] from a server config, dispatching on
/// `client_type`:
/// - `"stdio"` → [`stdio_client::StdioMcpClient`] (rmcp `TokioChildProcess`).
/// - `"streamable_http"` →
///   [`streamable_http_client::StreamableHttpMcpClient`] (rmcp
///   `StreamableHttpClientTransport::from_uri`, reads `params["url"]`).
///
/// Unknown client types fall back to stdio (the historical default) with a
/// warning, so a misconfigured SSE/Legacy entry degrades to a stdio attempt
/// rather than crashing the agent — the connect will then fail loudly per
/// server, which `McpToolRegistrar` skips fault-tolerantly.
///
/// Used by the JNI binding (`JniMcpClient.nativeCreate`) so one Java factory
/// (`OfficialMcpClientFactory`) can serve both stdio and streamable_http
/// servers through the same `McpClient` handle.
pub fn build_client(config: McpServerConfig) -> Arc<dyn McpClient> {
    let ct = config.client_type.as_str();
    match ct {
        "streamable_http" => {
            log::debug!(
                "build_client: streamable_http — server='{}'",
                config.server_name
            );
            Arc::new(streamable_http_client::StreamableHttpMcpClient::new(config))
        }
        "stdio" | "" => {
            log::debug!("build_client: stdio — server='{}'", config.server_name);
            Arc::new(stdio_client::StdioMcpClient::new(config))
        }
        other => {
            log::warn!(
                "build_client: client_type='{}' on server '{}' not supported on rust backend \
                 (supported: stdio, streamable_http) — falling back to stdio",
                other,
                config.server_name
            );
            Arc::new(stdio_client::StdioMcpClient::new(config))
        }
    }
}
