//! McpDynamicAuthRequestCustomizer - applies `McpServerConfig.auth_headers`
//! on every MCP HTTP request so auth can change at runtime.
//!
//! Mirrors Java
//! `com.openjiuwen.core.foundation.tool.mcp.client.McpDynamicAuthRequestCustomizer`
//! (an `McpSyncHttpClientRequestCustomizer`). Rust has no SDK request
//! customizer interface, so the struct exposes an equivalent `customize` over
//! `reqwest::RequestBuilder`.
//! File name mirrors Java `McpDynamicAuthRequestCustomizer.java` (snake_case).

use crate::foundation::tool::mcp::McpServerConfig;

/// Applies auth headers from an MCP server config to every outgoing request.
pub struct McpDynamicAuthRequestCustomizer<'a> {
    config: &'a McpServerConfig,
}

impl<'a> McpDynamicAuthRequestCustomizer<'a> {
    pub fn new(config: &'a McpServerConfig) -> Self {
        Self { config }
    }

    /// Apply the configured auth headers to a request builder.
    ///
    /// Mirrors Java `customize(HttpRequest.Builder, ...)`: each non-null
    /// header key/value is appended via `header(...)`. Rust strings have no
    /// null, so every present entry is applied.
    pub fn customize(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let mut request = request;
        for (key, value) in self.auth_header_entries() {
            request = request.header(key, value);
        }
        request
    }

    /// Header entries from the config (used by tests and the transport).
    pub fn auth_header_entries(&self) -> Vec<(&'a str, &'a str)> {
        self.config
            .auth_headers
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> McpServerConfig {
        McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://x/mcp".into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    #[test]
    fn customizer_exposes_config_auth_headers() {
        let mut config = cfg();
        config
            .auth_headers
            .insert("Authorization".to_string(), "Bearer token".to_string());
        let customizer = McpDynamicAuthRequestCustomizer::new(&config);
        let entries = customizer.auth_header_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0], ("Authorization", "Bearer token"));
    }

    #[test]
    fn empty_auth_headers_produce_no_entries() {
        let config = cfg();
        let customizer = McpDynamicAuthRequestCustomizer::new(&config);
        assert!(customizer.auth_header_entries().is_empty());
    }
}
