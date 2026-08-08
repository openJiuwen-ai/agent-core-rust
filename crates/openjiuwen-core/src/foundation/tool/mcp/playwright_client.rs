//! Playwright MCP client — mirrors Java
//! `com.openjiuwen.core.foundation.tool.mcp.client.PlaywrightClient`.
//!
//! Java `PlaywrightClient` is a pure delegate: it inspects `serverPath` and
//! forwards every `McpClient` call to either an `SseClient` (path starts with
//! "http") or a `StdioClient` (otherwise). The rust port stores the chosen
//! delegate in a `Box<dyn McpClient>` and forwards verbatim.

use async_trait::async_trait;

use crate::common::exception::BaseError;
use crate::foundation::tool::mcp::sse_client::SseClient;
use crate::foundation::tool::mcp::stdio_client::StdioMcpClient;
use crate::foundation::tool::mcp::{
    McpClient, McpServerConfig, McpToolCard, McpToolResult,
};

/// Playwright MCP client — delegates to SSE (HTTP path) or stdio (otherwise).
///
/// Mirrors Java `PlaywrightClient implements McpClient`: picks the concrete
/// transport from `serverPath.startsWith("http")` and forwards every call.
pub struct PlaywrightClient {
    delegate: Box<dyn McpClient>,
}

impl PlaywrightClient {
    /// Construct a Playwright client. Mirrors Java
    /// `PlaywrightClient(McpServerConfig)`: http(s) path → [`SseClient`],
    /// otherwise → [`StdioMcpClient`].
    pub fn new(config: McpServerConfig) -> Self {
        let delegate: Box<dyn McpClient> =
            if config.server_path.starts_with("http") {
                Box::new(SseClient::new(config))
            } else {
                Box::new(StdioMcpClient::new(config))
            };
        Self { delegate }
    }
}

#[async_trait]
impl McpClient for PlaywrightClient {
    async fn connect(&self, retry_times: u32, timeout: f32) -> Result<bool, BaseError> {
        self.delegate.connect(retry_times, timeout).await
    }
    async fn disconnect(&self, timeout: f32) -> Result<bool, BaseError> {
        self.delegate.disconnect(timeout).await
    }
    async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
        self.delegate.list_tools(timeout).await
    }
    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        timeout: f32,
    ) -> Result<McpToolResult, BaseError> {
        self.delegate.call_tool(tool_name, arguments, timeout).await
    }
    async fn list_resources(&self, timeout: f32) -> Result<Vec<serde_json::Value>, BaseError> {
        self.delegate.list_resources(timeout).await
    }
    async fn read_resource(&self, uri: &str, timeout: f32) -> Result<Vec<serde_json::Value>, BaseError> {
        self.delegate.read_resource(uri, timeout).await
    }
    fn server_path(&self) -> &str {
        self.delegate.server_path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http_cfg() -> McpServerConfig {
        McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://x/mcp".into(),
            client_type: "playwright".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    fn stdio_cfg() -> McpServerConfig {
        McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "/usr/bin/playwright".into(),
            client_type: "playwright".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    #[test]
    fn http_path_delegates_to_sse_transport() {
        // HTTP path → SseClient base, which exposes the server path verbatim.
        let c = PlaywrightClient::new(http_cfg());
        assert_eq!(c.server_path(), "http://x/mcp");
    }

    #[test]
    fn non_http_path_delegates_to_stdio_transport() {
        // Non-http path → StdioMcpClient; server_path returns the command.
        let c = PlaywrightClient::new(stdio_cfg());
        assert_eq!(c.server_path(), "/usr/bin/playwright");
    }

    #[tokio::test]
    async fn http_branch_disconnect_is_lenient() {
        // SseClient disconnect flips the flag and returns true without connect.
        let c = PlaywrightClient::new(http_cfg());
        let r = c.disconnect(-1.0).await;
        assert!(r.is_ok());
        assert!(r.unwrap());
    }
}
