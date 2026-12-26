//! HTTP-based MCP client transport — mirrors Java
//! `com.openjiuwen.core.foundation.tool.mcp.client.AbstractHttpMcpClient`.
//!
//! Uses `reqwest` (rustls backend) instead of JDK `HttpClient`. The transport
//! is hand-rolled JSON-RPC 2.0 over HTTP POST (not the rmcp client session
//! used by stdio / streamable_http): the request body is
//! `{"jsonrpc":"2.0","id":<n>,"method":<m>,"params":<p>}` and the response is
//! parsed for `result` / `error`. Auth query params and auth headers from
//! `McpServerConfig` are applied per request.
//!
//! Concrete subclasses (SseClient, and the HTTP branch of PlaywrightClient)
//! share this base. The base implements the full `McpClient` trait, so a
//! concrete subclass only needs to construct `Self` with a config and (rarely)
//! override a method.

use std::sync::atomic::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::Duration;

use async_trait::async_trait;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::schema::BaseCard;
use crate::tools::mcp::{McpClient, McpServerConfig, McpToolCard, NO_TIMEOUT};
use super::client::sdk_transport_support::with_auth_query;
use super::client::mcp_transport_http_client_support::build_http_client;
use super::client::mcp_dynamic_auth_request_customizer::McpDynamicAuthRequestCustomizer;

/// HTTP-based MCP client base — mirrors Java `AbstractHttpMcpClient`.
///
/// Carries a shared `reqwest::Client`, a monotonic JSON-RPC request id
/// counter, and a `connected` flag. Concrete transports (`SseClient`, the
/// HTTP branch of `PlaywrightClient`) construct this with a config and get
/// the full `McpClient` impl for free.
pub struct AbstractHttpMcpClient {
    pub(crate) config: McpServerConfig,
    pub(crate) http_client: reqwest::Client,
    request_counter: AtomicU64,
    connected: AtomicBool,
}

impl AbstractHttpMcpClient {
    /// Construct an HTTP MCP client base from a server config. Mirrors Java
    /// `AbstractHttpMcpClient(McpServerConfig)` (which builds a default
    /// `HttpClient.newBuilder().build()`).
    pub fn new(config: McpServerConfig) -> Self {
        // Mirror Java's fail-fast configureHttpClientSsl behavior: invalid TLS
        // config (e.g. bad CA path / missing SAFE_CERT_DIR) must not silently
        // fall back to trusting system CAs.
        let http_client = build_http_client(&config)
            .expect("failed to build MCP HTTP client from server config");
        Self {
            config,
            http_client,
            request_counter: AtomicU64::new(0),
            connected: AtomicBool::new(false),
        }
    }

    /// Send a JSON-RPC 2.0 request to the configured server path and return
    /// the `result` field as a JSON value. Mirrors Java `callRpc`.
    pub(crate) async fn call_rpc(
        &self,
        method: &str,
        params: &serde_json::Value,
        timeout: f32,
    ) -> Result<serde_json::Value, BaseError> {
        self.ensure_connected()?;
        let timeout = super::client::mcp_transport_http_client_support::configured_timeout(&self.config)
            .map(|configured| if timeout > 0.0 { timeout.min(configured.as_secs_f32()) } else { configured.as_secs_f32() })
            .unwrap_or(timeout);
        let id = self.request_counter.fetch_add(1, Ordering::SeqCst);
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": if params.is_null() { serde_json::json!({}) } else { params.clone() },
        });
        let url = with_auth_query(&self.config.server_path, &self.config.auth_query_params);
        let mut req = self
            .http_client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&body);
        if timeout != NO_TIMEOUT && timeout > 0.0 {
            req = req.timeout(Duration::from_millis((timeout * 1000.0) as u64));
        }
        req = McpDynamicAuthRequestCustomizer::new(&self.config).customize(req)?;
        let resp = req.send().await.map_err(|e| {
            build_error(
                StatusCode::ToolMcpExecutionError,
                format!("call_rpc {} send failed: {}", method, e.without_url()),
            )
        })?;
        let payload: serde_json::Value = resp.json().await.map_err(|e| {
            build_error(
                StatusCode::ToolMcpExecutionError,
                format!("call_rpc {} decode failed: {}", method, e.without_url()),
            )
        })?;
        if let Some(err) = payload.get("error") {
            return Err(build_error(
                StatusCode::ToolMcpExecutionError,
                format!("call_rpc {} server error: {}", method, err),
            ));
        }
        let result = payload
            .get("result")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        Ok(result)
    }

    fn ensure_connected(&self) -> Result<(), BaseError> {
        if !self.connected.load(Ordering::SeqCst) {
            return Err(build_error(
                StatusCode::ToolMcpExecutionError,
                format!("MCP client is not connected: {}", self.config.server_id),
            ));
        }
        Ok(())
    }

    /// Convert a raw tool entry (JSON object from `tools/list`) into an
    /// `McpToolCard`. Mirrors Java `toToolCard`: accepts OpenAPI-style
    /// `inputSchema` or the nested `function.parameters` fallback.
    pub(crate) fn to_tool_card(&self, item: &serde_json::Value) -> McpToolCard {
        let input_schema = item
            .get("inputSchema")
            .cloned()
            .or_else(|| {
                item.get("function")
                    .and_then(|f| f.get("parameters"))
                    .cloned()
            })
            .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let description = item
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        McpToolCard {
            base: BaseCard::with_id("", &name, &description),
            server_name: self.config.server_name.clone(),
            server_id: self.config.server_id.clone(),
            input_params: input_schema,
        }
    }
}

#[async_trait]
impl McpClient for AbstractHttpMcpClient {
    async fn connect(&self, _retry_times: u32, timeout: f32) -> Result<bool, BaseError> {
        self.connected.store(true, Ordering::SeqCst);
        // Try initialize; some servers allow direct calls without it (java
        // swallows the exception here too).
        let init_params = serde_json::json!({
            "protocolVersion": "2024-11-05",
            "clientInfo": {"name": "agent-core-rust", "version": "0.1.12"},
            "capabilities": {}
        });
        let _ = self.call_rpc("initialize", &init_params, timeout).await;
        Ok(true)
    }

    async fn disconnect(&self, _timeout: f32) -> Result<bool, BaseError> {
        self.connected.store(false, Ordering::SeqCst);
        Ok(true)
    }

    async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
        let result = self
            .call_rpc("tools/list", &serde_json::Value::Null, timeout)
            .await?;
        let tools = result
            .get("tools")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![]));
        let arr = tools.as_array().cloned().unwrap_or_default();
        Ok(arr.iter().map(|item| self.to_tool_card(item)).collect())
    }

    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        timeout: f32,
    ) -> Result<crate::tools::mcp::McpToolResult, BaseError> {
        let params = serde_json::json!({
            "name": tool_name,
            "arguments": if arguments.is_null() || !arguments.is_object() {
                serde_json::json!({})
            } else {
                arguments.clone()
            }
        });
        let result = self.call_rpc("tools/call", &params, timeout).await?;
        // Extract last content item's text (mirrors java callTool unwrap).
        if let Some(arr) = result.get("content").and_then(|c| c.as_array()) {
            if let Some(last) = arr.last() {
                if let Some(text) = last.get("text").and_then(|t| t.as_str()) {
                    return Ok(crate::tools::mcp::McpToolResult::Text(
                        text.to_string(),
                    ));
                }
            }
        }
        Ok(crate::tools::mcp::McpToolResult::Other(
            result.to_string(),
        ))
    }

    async fn list_resources(&self, timeout: f32) -> Result<Vec<serde_json::Value>, BaseError> {
        let result = self
            .call_rpc("resources/list", &serde_json::Value::Null, timeout)
            .await?;
        let resources = result
            .get("resources")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![]));
        Ok(resources.as_array().cloned().unwrap_or_default())
    }

    async fn read_resource(
        &self,
        uri: &str,
        timeout: f32,
    ) -> Result<Vec<serde_json::Value>, BaseError> {
        let params = serde_json::json!({ "uri": uri });
        let result = self.call_rpc("resources/read", &params, timeout).await?;
        let contents = result
            .get("contents")
            .cloned()
            .unwrap_or(serde_json::Value::Array(vec![]));
        Ok(contents.as_array().cloned().unwrap_or_default())
    }

    fn server_path(&self) -> &str {
        &self.config.server_path
    }

    /// Send an arbitrary MCP JSON-RPC request over the hand-rolled HTTP
    /// transport — the transport already speaks plain JSON-RPC 2.0, so this
    /// is just [`Self::call_rpc`] with a caller-chosen method.
    ///
    /// Mirrors Java's *live* `sse` wiring: the registrar routes `sse` to the
    /// SDK-backed `SdkMcpClient`, whose `McpSdkRpcSupport.sendRequest` can
    /// send arbitrary methods (`tasks/*` RPC). Java's legacy
    /// `AbstractHttpMcpClient` cannot, but it never runs in the live path;
    /// rust's hand-rolled HTTP transport stands in for that SDK transport, so
    /// it opts in here to keep task RPC working over `sse` (the facade above
    /// forwards `send_custom_request` to this impl).
    async fn send_custom_request(
        &self,
        method: &str,
        params: &serde_json::Value,
        timeout: f32,
    ) -> Result<serde_json::Value, BaseError> {
        self.call_rpc(method, params, timeout).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_auth_query_empty_when_no_params() {
        let cfg = McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://x/mcp".into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        };
        assert_eq!(
            with_auth_query("http://x/mcp", &cfg.auth_query_params),
            "http://x/mcp"
        );
    }

    #[test]
    fn with_auth_query_appends_params() {
        let mut cfg = McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://x/mcp".into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        };
        cfg.auth_query_params.insert("token".into(), "a b".into());
        cfg.auth_query_params.insert("k".into(), "v".into());
        let url = with_auth_query("http://x/mcp", &cfg.auth_query_params);
        assert!(url.contains("?"), "must append ?: {}", url);
        assert!(url.contains("token="), "token present: {}", url);
        assert!(url.contains("k=v"), "k=v present: {}", url);
    }

    #[test]
    fn with_auth_query_uses_ampersand_when_existing_query() {
        let cfg = McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://x/mcp?existing=1".into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: {
                let mut m = std::collections::HashMap::new();
                m.insert("k".into(), "v".into());
                m
            },
            verify_ssl: true,
            ssl_cert: None,
        };
        let url = with_auth_query("http://x/mcp?existing=1", &cfg.auth_query_params);
        assert!(
            url.contains("&k=v"),
            "must use & for existing query: {}",
            url
        );
    }

    #[test]
    fn ensure_connected_errors_when_not_connected() {
        let cfg = McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://x/mcp".into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        };
        let c = AbstractHttpMcpClient::new(cfg);
        let r = c.ensure_connected();
        assert!(r.is_err());
    }

    #[test]
    fn to_tool_card_from_input_schema() {
        let cfg = McpServerConfig {
            server_id: "s1".into(),
            server_name: "n1".into(),
            server_path: "http://x/mcp".into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        };
        let c = AbstractHttpMcpClient::new(cfg);
        let item = serde_json::json!({
            "name": "search", "description": "search tool",
            "inputSchema": {"type": "object"}
        });
        let card = c.to_tool_card(&item);
        assert_eq!(card.name(), "search");
        assert_eq!(card.description(), "search tool");
        assert_eq!(card.server_name, "n1");
        assert_eq!(card.server_id, "s1");
        assert_eq!(card.input_params, serde_json::json!({"type": "object"}));
    }

    #[test]
    fn to_tool_card_falls_back_to_function_parameters() {
        let cfg = McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://x/mcp".into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        };
        let c = AbstractHttpMcpClient::new(cfg);
        // No inputSchema, but nested function.parameters — must fall back.
        let item = serde_json::json!({
            "name": "calc",
            "function": {"parameters": {"type": "object"}}
        });
        let card = c.to_tool_card(&item);
        assert_eq!(card.input_params, serde_json::json!({"type": "object"}));
    }

    #[test]
    fn to_tool_card_empty_when_no_schema() {
        let cfg = McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://x/mcp".into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        };
        let c = AbstractHttpMcpClient::new(cfg);
        let item = serde_json::json!({"name": "bare"});
        let card = c.to_tool_card(&item);
        assert!(card.input_params.is_object());
        assert!(card.input_params.as_object().unwrap().is_empty());
    }
}
