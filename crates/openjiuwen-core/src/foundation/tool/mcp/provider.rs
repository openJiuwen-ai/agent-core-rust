//! Built-in `McpClientProvider` implementations + example config builders —
//! mirrors Java `com.openjiuwen.core.foundation.tool.mcp.provider.*` and
//! `McpExampleSupport`.
//!
//! Java ships five built-in providers (Stdio / StreamableHttp / Sse / OpenApi /
//! Playwright), one per concrete `McpClient`. The rust port mirrors them as
//! five trivial structs implementing [`McpClientProvider`]. They are *not*
//! auto-discovered (rust has no `ServiceLoader`): the JNI host (or a test)
//! calls [`register_builtin_providers`] once at startup to populate the
//! override map. When not registered, [`build_client`] still dispatches the
//! built-in transports directly, so these providers are strictly additive —
//! they let a caller request e.g. `"sse"` / `"openapi"` / `"playwright"` via
//! the registry path, matching the Java SPI semantics.

use std::sync::Arc;

use crate::foundation::tool::mcp::openapi_client::OpenApiClient;
use crate::foundation::tool::mcp::playwright_client::PlaywrightClient;
use crate::foundation::tool::mcp::sse_client::SseClient;
use crate::foundation::tool::mcp::stdio_client::StdioMcpClient;
use crate::foundation::tool::mcp::streamable_http_client::StreamableHttpMcpClient;
use crate::foundation::tool::mcp::{
    register_provider, McpClient, McpClientProvider, McpServerConfig,
};

/// Built-in provider for stdio transport. Mirrors Java
/// `StdioMcpClientProvider` (type "stdio" → `StdioMcpClient`).
pub struct StdioMcpClientProvider;

impl McpClientProvider for StdioMcpClientProvider {
    fn type_name(&self) -> &str {
        "stdio"
    }
    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient> {
        Arc::new(StdioMcpClient::new(config))
    }
}

/// Built-in provider for streamable HTTP transport. Mirrors Java
/// `StreamableHttpMcpClientProvider` (type "streamable_http" →
/// `StreamableHttpMcpClient`).
pub struct StreamableHttpMcpClientProvider;

impl McpClientProvider for StreamableHttpMcpClientProvider {
    fn type_name(&self) -> &str {
        "streamable_http"
    }
    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient> {
        Arc::new(StreamableHttpMcpClient::new(config))
    }
}

/// Built-in provider for SSE transport. Mirrors Java `SseMcpClientProvider`
/// (type "sse" → `SseClient`, which extends `AbstractHttpMcpClient`).
pub struct SseMcpClientProvider;

impl McpClientProvider for SseMcpClientProvider {
    fn type_name(&self) -> &str {
        "sse"
    }
    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient> {
        Arc::new(SseClient::new(config))
    }
}

/// Built-in provider for OpenAPI transport. Mirrors Java
/// `OpenApiMcpClientProvider` (type "openapi" → `OpenApiClient`).
pub struct OpenApiMcpClientProvider;

impl McpClientProvider for OpenApiMcpClientProvider {
    fn type_name(&self) -> &str {
        "openapi"
    }
    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient> {
        Arc::new(OpenApiClient::new(config))
    }
}

/// Built-in provider for Playwright transport. Mirrors Java
/// `PlaywrightMcpClientProvider` (type "playwright" → `PlaywrightClient`).
pub struct PlaywrightMcpClientProvider;

impl McpClientProvider for PlaywrightMcpClientProvider {
    fn type_name(&self) -> &str {
        "playwright"
    }
    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient> {
        Arc::new(PlaywrightClient::new(config))
    }
}

/// Register all five built-in providers into the override map. Mirrors Java
/// `ServiceLoader` auto-discovery of `META-INF/services/...McpClientProvider`.
///
/// Idempotent: re-registering a type overwrites the prior entry. Safe to call
/// multiple times. The JNI host should call this once at startup so that
/// `client_type="sse"|"openapi"|"playwright"` resolve through the registry.
pub fn register_builtin_providers() {
    register_provider(Arc::new(StdioMcpClientProvider));
    register_provider(Arc::new(StreamableHttpMcpClientProvider));
    register_provider(Arc::new(SseMcpClientProvider));
    register_provider(Arc::new(OpenApiMcpClientProvider));
    register_provider(Arc::new(PlaywrightMcpClientProvider));
}

// ---------------------------------------------------------------------------
// McpExampleSupport — shared example config builders (mirrors Java
// com.openjiuwen.core.foundation.tool.mcp.McpExampleSupport).
// ---------------------------------------------------------------------------

/// Shared MCP example config builders — mirrors Java `McpExampleSupport`.
///
/// Five static builders (streamable_http / sse / stdio / openapi / playwright)
/// plus a `describe` helper. Used by the Java example set; rust ports the
/// builders verbatim so the JNI host / tests can reuse them.
pub struct McpExampleSupport;

impl McpExampleSupport {
    /// Build a streamable_http config from host/port/path. Mirrors Java
    /// `streamableHttpConfig(serverName, host, port, path)`.
    pub fn streamable_http_config(
        server_name: &str,
        host: &str,
        port: u16,
        path: &str,
    ) -> McpServerConfig {
        McpServerConfig {
            server_id: String::new(),
            server_name: server_name.to_string(),
            server_path: format!("http://{}:{}/{}", host, port, path),
            client_type: "streamable_http".to_string(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    /// Build an SSE config from a URL. Mirrors Java `sseConfig(name, url)`.
    pub fn sse_config(server_name: &str, url: &str) -> McpServerConfig {
        McpServerConfig {
            server_id: String::new(),
            server_name: server_name.to_string(),
            server_path: url.to_string(),
            client_type: "sse".to_string(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    /// Build a stdio config from cwd + args. Mirrors Java
    /// `stdioConfig(serverName, cwd, args)`.
    pub fn stdio_config(server_name: &str, cwd: &str, args: &[String]) -> McpServerConfig {
        let mut params = std::collections::HashMap::new();
        params.insert(
            "cwd".to_string(),
            serde_json::Value::String(cwd.to_string()),
        );
        params.insert(
            "args".to_string(),
            serde_json::Value::Array(
                args.iter()
                    .map(|a| serde_json::Value::String(a.clone()))
                    .collect(),
            ),
        );
        McpServerConfig {
            server_id: String::new(),
            server_name: server_name.to_string(),
            server_path: format!("stdio://{}", server_name),
            client_type: "stdio".to_string(),
            params,
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    /// Build an OpenAPI config from a spec URL. Mirrors Java
    /// `openApiConfig(serverName, url)`.
    pub fn open_api_config(server_name: &str, url: &str) -> McpServerConfig {
        McpServerConfig {
            server_id: String::new(),
            server_name: server_name.to_string(),
            server_path: url.to_string(),
            client_type: "openapi".to_string(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    /// Build a Playwright config from a URL. Mirrors Java
    /// `playwrightConfig(serverName, url)`.
    pub fn playwright_config(server_name: &str, url: &str) -> McpServerConfig {
        McpServerConfig {
            server_id: String::new(),
            server_name: server_name.to_string(),
            server_path: url.to_string(),
            client_type: "playwright".to_string(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    /// Human-readable description of a config. Mirrors Java `describe(config)`.
    pub fn describe(config: &McpServerConfig) -> String {
        format!(
            "server={}, clientType={}, path={}",
            config.server_name, config.client_type, config.server_path
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::tool::mcp::has_provider;

    #[test]
    fn register_builtin_providers_populates_all_five() {
        register_builtin_providers();
        assert!(has_provider("stdio"));
        assert!(has_provider("streamable_http"));
        assert!(has_provider("sse"));
        assert!(has_provider("openapi"));
        assert!(has_provider("playwright"));
        // Case-insensitive lookup.
        assert!(has_provider("SSE"));
        assert!(has_provider("OpenAPI"));
    }

    #[test]
    fn streamable_http_config_builds_expected_url() {
        let cfg = McpExampleSupport::streamable_http_config("m", "h", 8080, "rpc");
        assert_eq!(cfg.server_name, "m");
        assert_eq!(cfg.server_path, "http://h:8080/rpc");
        assert_eq!(cfg.client_type, "streamable_http");
    }

    #[test]
    fn sse_config_uses_url_and_type() {
        let cfg = McpExampleSupport::sse_config("m", "https://x/mcp");
        assert_eq!(cfg.server_path, "https://x/mcp");
        assert_eq!(cfg.client_type, "sse");
    }

    #[test]
    fn stdio_config_carries_cwd_and_args() {
        let args = vec!["a".to_string(), "b".to_string()];
        let cfg = McpExampleSupport::stdio_config("m", "/tmp", &args);
        assert_eq!(cfg.server_path, "stdio://m");
        assert_eq!(cfg.client_type, "stdio");
        assert_eq!(cfg.params.get("cwd").and_then(|v| v.as_str()), Some("/tmp"));
        let got: Vec<String> = cfg
            .params
            .get("args")
            .and_then(|v| v.as_array())
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert_eq!(got, args);
    }

    #[test]
    fn open_api_config_uses_url_and_type() {
        let cfg = McpExampleSupport::open_api_config("m", "/path/spec.json");
        assert_eq!(cfg.server_path, "/path/spec.json");
        assert_eq!(cfg.client_type, "openapi");
    }

    #[test]
    fn playwright_config_uses_url_and_type() {
        let cfg = McpExampleSupport::playwright_config("m", "http://x/mcp");
        assert_eq!(cfg.server_path, "http://x/mcp");
        assert_eq!(cfg.client_type, "playwright");
    }

    #[test]
    fn describe_formats_all_fields() {
        let cfg = McpExampleSupport::sse_config("n", "https://x/mcp");
        let d = McpExampleSupport::describe(&cfg);
        assert!(d.contains("server=n"));
        assert!(d.contains("clientType=sse"));
        assert!(d.contains("path=https://x/mcp"));
    }

    #[test]
    fn providers_report_correct_type_names() {
        assert_eq!(StdioMcpClientProvider.type_name(), "stdio");
        assert_eq!(
            StreamableHttpMcpClientProvider.type_name(),
            "streamable_http"
        );
        assert_eq!(SseMcpClientProvider.type_name(), "sse");
        assert_eq!(OpenApiMcpClientProvider.type_name(), "openapi");
        assert_eq!(PlaywrightMcpClientProvider.type_name(), "playwright");
    }
}
