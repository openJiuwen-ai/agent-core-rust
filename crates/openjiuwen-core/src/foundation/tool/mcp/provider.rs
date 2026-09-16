//! Built-in `McpClientProvider` implementations + example config builders —
//! mirrors Java `com.openjiuwen.core.foundation.tool.mcp.provider.*` and
//! `McpExampleSupport`.
//!
//! Java ships five built-in providers (Stdio / StreamableHttp / Sse / OpenApi /
//! Playwright), one per concrete `McpClient`. The rust port mirrors them as
//! five trivial structs implementing [`McpClientProvider`]. They are seeded
//! into the registry by `provider_map`'s lazy init — rust's equivalent of
//! Java's `ServiceLoader` static block in `McpClientFactory` — so
//! [`create_client`] needs only one registry path (no built-in dispatch
//! fallback).
//!
//! The composition mirrors the Java *live* wiring, not the raw ServiceLoader
//! entries: Java's `McpTaskClientRegistrar` replaces `sse` / `streamable_http`
//! with the `SdkMcpClient` facade (task_client / lock / on_reconnect), while
//! `stdio` / `openapi` / `playwright` stay raw core providers. The rust sse
//! and streamable_http providers therefore create the facade and hand out
//! *both* views of it via `create_with_task_view` — Java's one object is both
//! interfaces (`instanceof`), rust has no cross-trait downcast, so the task
//! view must be produced here, before the `Arc<dyn McpClient>` erase. The
//! carried view lets the duplex mcp.task chain use the facade's own
//! `McpTaskClientCapabilities` impl (lock / timeout / reconnect + read
//! retry). Host overrides via [`register_provider`] replace these entries
//! (Java `McpClientFactory.register`); providers without a task view keep
//! the duplex fallback (`McpTaskClient::new` over the erased client).

use std::sync::Arc;

use crate::foundation::tool::mcp::client::sdk_mcp_client::SdkMcpClient;
use crate::foundation::tool::mcp::openapi_client::OpenApiClient;
use crate::foundation::tool::mcp::playwright_client::PlaywrightClient;
use crate::foundation::tool::mcp::stdio_client::StdioMcpClient;
use crate::foundation::tool::mcp::task::McpTaskClientCapabilities;
use crate::foundation::tool::mcp::{McpClient, McpClientProvider, McpServerConfig};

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

/// Built-in provider for streamable HTTP transport. Mirrors Java's *live*
/// wiring for `streamable_http`: `McpTaskClientRegistrar` registers
/// `SdkMcpClient` (facade with task_client / lock / on_reconnect) over the
/// raw `StreamableHttpMcpClientProvider` entry.
pub struct StreamableHttpMcpClientProvider;

impl McpClientProvider for StreamableHttpMcpClientProvider {
    fn type_name(&self) -> &str {
        "streamable_http"
    }
    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient> {
        // from_config cannot fail here: the registry key already matched a
        // built-in type, and from_config re-normalizes the config's
        // client_type the same way.
        SdkMcpClient::from_config(config)
            .expect("builtin streamable_http provider: from_config must not fail for registry-matched type")
    }
    fn create_with_task_view(
        &self,
        config: McpServerConfig,
    ) -> Option<(Arc<dyn McpClient>, Arc<dyn McpTaskClientCapabilities>)> {
        // Same construction as `create`, but both trait views are produced
        // from the concrete `Arc<SdkMcpClient>` before the type is erased —
        // the duplex task chain then uses the facade's own task impl (lock /
        // timeout / reconnect + read retry) instead of a re-wrapped
        // `McpTaskClient`.
        let sdk = SdkMcpClient::from_config(config).expect(
            "builtin streamable_http provider: from_config must not fail for registry-matched type",
        );
        Some((
            Arc::clone(&sdk) as Arc<dyn McpClient>,
            sdk as Arc<dyn McpTaskClientCapabilities>,
        ))
    }
}

/// Built-in provider for SSE transport. Mirrors Java's *live* wiring for
/// `sse`: `McpTaskClientRegistrar` registers `SdkMcpClient` (facade with
/// task_client / lock / on_reconnect) over the raw `SseMcpClientProvider`
/// entry.
pub struct SseMcpClientProvider;

impl McpClientProvider for SseMcpClientProvider {
    fn type_name(&self) -> &str {
        "sse"
    }
    fn create(&self, config: McpServerConfig) -> Arc<dyn McpClient> {
        // from_config cannot fail here: the registry key already matched a
        // built-in type, and from_config re-normalizes the config's
        // client_type the same way.
        SdkMcpClient::from_config(config)
            .expect("builtin sse provider: from_config must not fail for registry-matched type")
    }
    fn create_with_task_view(
        &self,
        config: McpServerConfig,
    ) -> Option<(Arc<dyn McpClient>, Arc<dyn McpTaskClientCapabilities>)> {
        // Same construction as `create`, but both trait views are produced
        // from the concrete `Arc<SdkMcpClient>` before the type is erased —
        // the duplex task chain then uses the facade's own task impl (lock /
        // timeout / reconnect + read retry) instead of a re-wrapped
        // `McpTaskClient`.
        let sdk = SdkMcpClient::from_config(config)
            .expect("builtin sse provider: from_config must not fail for registry-matched type");
        Some((
            Arc::clone(&sdk) as Arc<dyn McpClient>,
            sdk as Arc<dyn McpTaskClientCapabilities>,
        ))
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
    use crate::foundation::tool::mcp::{create_client, has_provider};

    #[test]
    fn builtin_providers_are_seeded_into_the_registry() {
        // provider_map()'s lazy init seeds the five built-in providers
        // (mirrors Java's ServiceLoader static block) — no explicit
        // registration call is needed.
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
    fn create_client_routes_all_builtins_through_the_registry() {
        // Single registry path: seeded built-ins resolve sse / streamable_http
        // to the SdkMcpClient facade (Java McpTaskClientRegistrar composition)
        // and stdio / openapi / playwright to raw transports — none may fail.
        let cfg = |t: &str| McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://h/mcp".into(),
            client_type: t.into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        };
        for t in ["sse", "streamable_http", "stdio", "openapi", "playwright"] {
            let client = create_client(cfg(t))
                .unwrap_or_else(|e| panic!("create_client({t}) failed: {e}"));
            assert_eq!(client.server_path(), "http://h/mcp");
        }
    }

    #[test]
    fn create_client_with_task_view_carries_facade_task_view_only() {
        // The facade providers hand out both views of the *one* SdkMcpClient
        // (Java: the object is both interfaces via instanceof); the raw
        // transports carry no task view and rely on the duplex adapter's
        // McpTaskClient fallback.
        let cfg = |t: &str| McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://h/mcp".into(),
            client_type: t.into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        };
        for t in ["sse", "streamable_http"] {
            let (client, task) =
                crate::foundation::tool::mcp::create_client_with_task_view(cfg(t))
                    .unwrap_or_else(|e| panic!("create_client_with_task_view({t}) failed: {e}"));
            let task = task.expect("facade provider must carry a task view");
            // Same object behind both views (compare the data pointers across
            // the two different trait objects).
            assert!(
                std::sync::Arc::as_ptr(&client) as *const ()
                    == std::sync::Arc::as_ptr(&task) as *const (),
                "{t}: client and task view must share one SdkMcpClient"
            );
        }
        for t in ["stdio", "openapi", "playwright"] {
            let (client, task) =
                crate::foundation::tool::mcp::create_client_with_task_view(cfg(t))
                    .unwrap_or_else(|e| panic!("create_client_with_task_view({t}) failed: {e}"));
            assert!(task.is_none(), "{t} must carry no task view");
            assert_eq!(client.server_path(), "http://h/mcp");
        }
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
