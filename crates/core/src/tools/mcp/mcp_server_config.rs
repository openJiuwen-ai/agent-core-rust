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
    /// "sse" | "stdio" | "streamable_http" | "openapi" | "playwright"
    /// (dispatched by [`super::create_client`], which mirrors Java
    /// `McpClientFactory.create`). Default "sse" matches Java
    /// `McpServerConfig.clientType` (Java factory maps a null type to "sse").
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
    /// Whether to verify the TLS certificate when connecting to the MCP server
    /// (mirrors Java `McpServerConfig.verifySsl`, `@JsonProperty("verify_ssl")`,
    /// default true). Java serializes `verify_ssl`; without this field the key
    /// would be silently dropped on the bridge.
    ///
    /// Applied to HTTPS transports by
    /// [`super::client::mcp_transport_http_client_support`]: streamable_http
    /// (rmcp reqwest client) and the hand-rolled HTTP client behind
    /// `SseClient` / `PlaywrightClient`. This mirrors Java `SdkMcpClient` —
    /// the only Java transport that reads these fields; `OpenApiClient` does
    /// not, in Java or here.
    #[serde(default = "default_verify_ssl")]
    pub verify_ssl: bool,
    /// Optional CA certificate path (PEM) for custom trust when `verify_ssl` is
    /// true (mirrors Java `McpServerConfig.sslCert`, `@JsonProperty("ssl_cert")`).
    /// Loaded through the `SAFE_CERT_DIR` sandbox checks in
    /// [`crate::common::security`].
    #[serde(default)]
    pub ssl_cert: Option<String>,
}

fn default_client_type() -> String {
    "sse".to_string()
}

fn default_verify_ssl() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_client_type_defaults_to_sse() {
        let config: McpServerConfig = serde_json::from_str(
            r#"{
                "server_id": "srv",
                "server_name": "srv",
                "server_path": "http://127.0.0.1:8099/mcp/general"
            }"#,
        )
        .expect("config should deserialize");
        assert_eq!(config.client_type, "sse");
    }
}
