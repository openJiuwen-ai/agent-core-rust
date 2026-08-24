//! SSE-style MCP client — mirrors Java
//! `com.openjiuwen.core.foundation.tool.mcp.client.SseClient`.
//!
//! Java `SseClient` is an empty subclass of `AbstractHttpMcpClient` — the
//! HTTP JSON-RPC base is sufficient for MCP servers exposing SSE-compatible
//! RPC endpoints. In Rust the same relationship holds: `SseClient` wraps an
//! `AbstractHttpMcpClient` and re-exports its `McpClient` impl.

use crate::foundation::tool::mcp::abstract_http_client::AbstractHttpMcpClient;
use crate::foundation::tool::mcp::{McpClient, McpServerConfig};

/// SSE MCP client — a thin named wrapper over [`AbstractHttpMcpClient`].
///
/// Mirrors Java `SseClient extends AbstractHttpMcpClient`. The whole HTTP
/// JSON-RPC behavior comes from the base; this type exists so callers and
/// the provider registry can name the "sse" transport distinctly.
pub struct SseClient {
    pub(crate) inner: AbstractHttpMcpClient,
}

impl SseClient {
    /// Construct an SSE client from a server config. Mirrors Java
    /// `SseClient(McpServerConfig) { super(config); }`.
    pub fn new(config: McpServerConfig) -> Self {
        Self {
            inner: AbstractHttpMcpClient::new(config),
        }
    }
}

// rust has no inheritance; delegate every `McpClient` method to the inner
// `AbstractHttpMcpClient`. The base impl already mirrors Java's contract.
use async_trait::async_trait;

#[async_trait]
impl McpClient for SseClient {
    async fn connect(
        &self,
        retry_times: u32,
        timeout: f32,
    ) -> Result<bool, crate::common::exception::BaseError> {
        self.inner.connect(retry_times, timeout).await
    }
    async fn disconnect(&self, timeout: f32) -> Result<bool, crate::common::exception::BaseError> {
        self.inner.disconnect(timeout).await
    }
    async fn list_tools(
        &self,
        timeout: f32,
    ) -> Result<Vec<crate::foundation::tool::mcp::McpToolCard>, crate::common::exception::BaseError>
    {
        self.inner.list_tools(timeout).await
    }
    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        timeout: f32,
    ) -> Result<crate::foundation::tool::mcp::McpToolResult, crate::common::exception::BaseError>
    {
        self.inner.call_tool(tool_name, arguments, timeout).await
    }
    async fn list_resources(
        &self,
        timeout: f32,
    ) -> Result<Vec<serde_json::Value>, crate::common::exception::BaseError> {
        self.inner.list_resources(timeout).await
    }
    async fn read_resource(
        &self,
        uri: &str,
        timeout: f32,
    ) -> Result<Vec<serde_json::Value>, crate::common::exception::BaseError> {
        self.inner.read_resource(uri, timeout).await
    }
    fn server_path(&self) -> &str {
        self.inner.server_path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_cfg(path: &str) -> McpServerConfig {
        McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: path.into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    #[test]
    fn sse_client_constructs_and_reports_server_path() {
        let c = SseClient::new(sample_cfg("http://x/mcp"));
        assert_eq!(c.server_path(), "http://x/mcp");
    }

    #[tokio::test]
    async fn sse_client_disconnect_without_connect_returns_true() {
        // Base disconnect just flips the connected flag — must succeed even
        // without a prior connect (mirrors java's lenient disconnect).
        let c = SseClient::new(sample_cfg("http://x/mcp"));
        let r = c.disconnect(-1.0).await;
        assert!(r.is_ok());
        assert!(r.unwrap());
    }
}
