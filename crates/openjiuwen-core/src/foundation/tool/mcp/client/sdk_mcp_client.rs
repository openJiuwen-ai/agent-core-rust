//! SdkMcpClient - unified MCP client facade backed by the official Rust SDK
//! (rmcp) transports where available, mirroring Java
//! `com.openjiuwen.core.foundation.tool.mcp.client.SdkMcpClient`.
//!
//! Java `SdkMcpClient` implements both the base [`McpClient`] and the Tasks
//! extension capability interface, internally chooses the official-SDK
//! transport from the config, serializes operations on one client lock, and
//! applies reconnect/retry policies by idempotency. This facade mirrors those
//! behaviors over the concrete native transports.
//!
//! # Documented adaptations
//!
//! - Java `createTransport` supports only `sse` / `streamable_http` and throws
//!   on anything else; rust is the unified factory over the whole rust
//!   transport set (`streamable_http` / `stdio` / `sse` / `openapi` /
//!   `playwright`) with a warn-and-stdio fallback for unknown types.
//! - Java `submitTaskResult` splits submit-update (no-retry) from get-task
//!   (with retry): an update that succeeded but a get that failed connection-
//!   wise is retried. Rust's [`McpTaskClient`] bundles update+get into one
//!   call, so that case returns the error after reconnect instead of retrying
//!   the get.
//! File name mirrors Java `SdkMcpClient.java` (snake_case).

use std::future::Future;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::{Mutex, RwLock};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::tool::mcp::mcp_server_config::McpServerConfig;
use crate::foundation::tool::mcp::mcp_transport_failures::is_connection_failure;
use crate::foundation::tool::mcp::task::{
    mcp_task_client::McpTaskClient, McpTaskClientCapabilities, McpTaskState,
};
use crate::foundation::tool::mcp::{McpClient, McpToolCard, McpToolResult, NO_TIMEOUT};
use crate::runner::runner::Runner;

type OnReconnect = Arc<dyn Fn(String) + Send + Sync>;

/// Unified MCP client facade mirroring Java `SdkMcpClient`.
pub struct SdkMcpClient {
    config: McpServerConfig,
    inner: Arc<dyn McpClient>,
    task_client: McpTaskClient,
    /// Mirrors Java `ReentrantLock clientLock`: serializes operations.
    lock: Mutex<()>,
    /// Mirrors Java `onReconnect` callback passed by `McpTaskClientRegistrar`.
    on_reconnect: RwLock<Option<OnReconnect>>,
}

impl SdkMcpClient {
    /// Pick the transport from `client_type` and build an `SdkMcpClient`
    /// facade around it. The type is normalized the way Java
    /// `SdkTransportSupport.normalizeClientType` does (`http` /
    /// `streamable-http` / `streamable_http` -> `streamable_http`, blank ->
    /// `sse`) and unsupported types fail with
    /// [`StatusCode::ToolMcpClientNotSupported`], matching Java
    /// `SdkMcpClient.createTransport` throwing for unsupported types.
    pub fn from_config(config: McpServerConfig) -> Result<Arc<Self>, BaseError> {
        let client_type =
            super::sdk_transport_support::normalize_client_type(Some(&config.client_type));
        let inner: Arc<dyn McpClient> = match client_type.as_str() {
            "streamable_http" => {
                log::debug!(
                    "sdk_mcp_client: streamable_http — server='{}'",
                    config.server_name
                );
                Arc::new(
                    crate::foundation::tool::mcp::streamable_http_client::StreamableHttpMcpClient::new(
                        config.clone(),
                    ),
                )
            }
            "stdio" => {
                log::debug!("sdk_mcp_client: stdio — server='{}'", config.server_name);
                Arc::new(
                    crate::foundation::tool::mcp::stdio_client::StdioMcpClient::new(config.clone()),
                )
            }
            "sse" => {
                log::debug!("sdk_mcp_client: sse — server='{}'", config.server_name);
                Arc::new(crate::foundation::tool::mcp::sse_client::SseClient::new(
                    config.clone(),
                ))
            }
            "openapi" => {
                log::debug!("sdk_mcp_client: openapi — server='{}'", config.server_name);
                Arc::new(
                    crate::foundation::tool::mcp::openapi_client::OpenApiClient::new(
                        config.clone(),
                    ),
                )
            }
            "playwright" => {
                log::debug!(
                    "sdk_mcp_client: playwright — server='{}'",
                    config.server_name
                );
                Arc::new(
                    crate::foundation::tool::mcp::playwright_client::PlaywrightClient::new(
                        config.clone(),
                    ),
                )
            }
            other => {
                return Err(build_error(
                    StatusCode::ToolMcpClientNotSupported,
                    format!("SdkMcpClient does not support client type: {}", other),
                ));
            }
        };
        let task_client = McpTaskClient::new(Arc::clone(&inner));
        let resource_mgr = Runner::resource_mgr();
        let default_on_reconnect: OnReconnect = Arc::new(move |server_id: String| {
            let mgr = Arc::clone(&resource_mgr);
            tokio::spawn(async move {
                let mut guard = mgr.write().await;
                guard.mark_mcp_tool_server_needs_refresh(&server_id);
            });
        });
        Ok(Arc::new(Self {
            config,
            inner,
            task_client,
            lock: Mutex::new(()),
            on_reconnect: RwLock::new(Some(default_on_reconnect)),
        }))
    }

    /// Access to the underlying concrete transport.
    pub fn inner(&self) -> &Arc<dyn McpClient> {
        &self.inner
    }

    /// Task capabilities adapter over the same transport.
    pub fn task_client(&self) -> &McpTaskClient {
        &self.task_client
    }

    /// Replace the reconnect callback (Java passes a Runnable at creation).
    pub async fn set_on_reconnect(&self, callback: Option<OnReconnect>) {
        *self.on_reconnect.write().await = callback;
    }

    /// Resolve the SDK request timeout the way Java `SdkMcpClient` does:
    /// config param `request_timeout_seconds` wins, then the
    /// `openjiuwen.mcp.request-timeout-seconds` property (JNI-injected
    /// override, then env), then 45s.
    pub fn request_timeout(&self) -> Duration {
        if let Some(seconds) = param_seconds(&self.config) {
            return Duration::from_secs(seconds);
        }
        if let Some(seconds) = property_timeout_seconds() {
            return Duration::from_secs(seconds);
        }
        Duration::from_secs(45)
    }

    fn request_timeout_secs(&self) -> f32 {
        self.request_timeout().as_secs() as f32
    }

    /// Java only applies its SDK request timeout when the operation does not
    /// carry an explicit positive timeout.
    fn effective_timeout(&self, requested: f32) -> f32 {
        if requested <= 0.0 || requested == NO_TIMEOUT {
            self.request_timeout_secs()
        } else {
            requested
        }
    }

    async fn with_timeout<T>(
        &self,
        seconds: f32,
        future: impl Future<Output = Result<T, BaseError>>,
    ) -> Result<T, BaseError> {
        match tokio::time::timeout(Duration::from_secs_f32(seconds), future).await {
            Ok(result) => result,
            Err(_) => Err(build_error(
                StatusCode::ToolExecutionError,
                format!(
                    "MCP request timed out after {seconds}s (server={})",
                    self.config.server_name
                ),
            )),
        }
    }

    fn is_connection_failure(error: &BaseError) -> bool {
        is_connection_failure(Some(error as &(dyn std::error::Error + 'static)))
    }

    async fn reconnect_inner(&self) -> Result<(), BaseError> {
        log::warn!(
            "[MCP-RECONNECT] serverId={}, path={}",
            self.config.server_id,
            self.config.server_path
        );
        let _ = self.inner.disconnect(NO_TIMEOUT).await;
        self.inner.connect(3, NO_TIMEOUT).await?;
        if let Some(callback) = self.on_reconnect.read().await.as_ref() {
            callback(self.config.server_id.clone());
        }
        Ok(())
    }
}

/// Runtime override injected by the JNI shell from the Java system property
/// `openjiuwen.mcp.request-timeout-seconds` (per-client config param still
/// wins inside [`SdkMcpClient::request_timeout`]). Core has no JVM property
/// access, so the JNI bridge is the property channel; env stays for non-JVM
/// deployments.
static REQUEST_TIMEOUT_OVERRIDE_SECONDS: OnceLock<u64> = OnceLock::new();

/// Inject the SDK request-timeout override (seconds) from the JNI shell.
/// First call wins.
pub fn set_request_timeout_override_seconds(seconds: u64) {
    let _ = REQUEST_TIMEOUT_OVERRIDE_SECONDS.set(seconds);
}

/// The property-channel timeout (JNI override → env), or `None` to fall back
/// to the 45s default.
fn property_timeout_seconds() -> Option<u64> {
    if let Some(seconds) = REQUEST_TIMEOUT_OVERRIDE_SECONDS.get() {
        return (*seconds > 0).then_some(*seconds);
    }
    std::env::var("openjiuwen.mcp.request-timeout-seconds")
        .ok()
        .and_then(|v| parse_seconds(&v))
}

fn param_seconds(config: &McpServerConfig) -> Option<u64> {
    config
        .params
        .get("request_timeout_seconds")
        .and_then(|v| match v {
            serde_json::Value::Number(n) => n.as_u64(),
            serde_json::Value::String(s) => s.trim().parse().ok(),
            _ => None,
        })
        .filter(|s| *s > 0)
}

fn parse_seconds(raw: &str) -> Option<u64> {
    raw.trim().parse::<u64>().ok().filter(|s| *s > 0)
}

#[async_trait]
impl McpClient for SdkMcpClient {
    async fn connect(&self, retry_times: u32, timeout: f32) -> Result<bool, BaseError> {
        let _guard = self.lock.lock().await;
        self.inner.connect(retry_times, timeout).await
    }

    async fn disconnect(&self, timeout: f32) -> Result<bool, BaseError> {
        let _guard = self.lock.lock().await;
        self.inner.disconnect(timeout).await
    }

    async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.effective_timeout(timeout);
        match self
            .with_timeout(timeout, self.inner.list_tools(timeout))
            .await
        {
            Err(error) if Self::is_connection_failure(&error) => {
                self.reconnect_inner().await?;
                self.with_timeout(timeout, self.inner.list_tools(timeout))
                    .await
            }
            other => other,
        }
    }

    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        timeout: f32,
    ) -> Result<McpToolResult, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.effective_timeout(timeout);
        let first = self
            .with_timeout(timeout, self.inner.call_tool(tool_name, arguments, timeout))
            .await;
        match first {
            Err(error) if Self::is_connection_failure(&error) => {
                // Non-idempotent: reconnect, but do NOT replay the request.
                self.reconnect_inner().await?;
                Err(error)
            }
            other => other,
        }
    }

    async fn get_tool_info(
        &self,
        tool_name: &str,
        timeout: f32,
    ) -> Result<Option<McpToolCard>, BaseError> {
        let tools = self.list_tools(timeout).await?;
        Ok(tools.into_iter().find(|card| card.name() == tool_name))
    }

    async fn list_resources(&self, timeout: f32) -> Result<Vec<serde_json::Value>, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.effective_timeout(timeout);
        match self
            .with_timeout(timeout, self.inner.list_resources(timeout))
            .await
        {
            Err(error) if Self::is_connection_failure(&error) => {
                self.reconnect_inner().await?;
                self.with_timeout(timeout, self.inner.list_resources(timeout))
                    .await
            }
            other => other,
        }
    }

    async fn read_resource(
        &self,
        uri: &str,
        timeout: f32,
    ) -> Result<Vec<serde_json::Value>, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.effective_timeout(timeout);
        match self
            .with_timeout(timeout, self.inner.read_resource(uri, timeout))
            .await
        {
            Err(error) if Self::is_connection_failure(&error) => {
                self.reconnect_inner().await?;
                self.with_timeout(timeout, self.inner.read_resource(uri, timeout))
                    .await
            }
            other => other,
        }
    }

    fn server_path(&self) -> &str {
        &self.config.server_path
    }

    async fn send_custom_request(
        &self,
        method: &str,
        params: &serde_json::Value,
        timeout: f32,
    ) -> Result<serde_json::Value, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.effective_timeout(timeout);
        let first = self
            .with_timeout(
                timeout,
                self.inner.send_custom_request(method, params, timeout),
            )
            .await;
        match first {
            Err(error) if Self::is_connection_failure(&error) => {
                self.reconnect_inner().await?;
                Err(error)
            }
            other => other,
        }
    }
}

#[async_trait]
impl McpTaskClientCapabilities for SdkMcpClient {
    async fn call_tool_with_meta(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        meta: Option<&serde_json::Value>,
        timeout: f32,
    ) -> Result<serde_json::Value, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.effective_timeout(timeout);
        let first = self
            .with_timeout(
                timeout,
                self.task_client
                    .call_tool_with_meta(tool_name, arguments, meta, timeout),
            )
            .await;
        match first {
            Err(error) if Self::is_connection_failure(&error) => {
                self.reconnect_inner().await?;
                Err(error)
            }
            other => other,
        }
    }

    async fn create_task(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        meta: Option<&serde_json::Value>,
        timeout: f32,
    ) -> Result<McpTaskState, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.effective_timeout(timeout);
        let first = self
            .with_timeout(
                timeout,
                self.task_client
                    .create_task(tool_name, arguments, meta, timeout),
            )
            .await;
        match first {
            Err(error) if Self::is_connection_failure(&error) => {
                self.reconnect_inner().await?;
                Err(error)
            }
            other => other,
        }
    }

    async fn get_task(&self, task_id: &str) -> Result<McpTaskState, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.request_timeout_secs();
        match self
            .with_timeout(timeout, self.task_client.get_task(task_id))
            .await
        {
            Err(error) if Self::is_connection_failure(&error) => {
                self.reconnect_inner().await?;
                self.with_timeout(timeout, self.task_client.get_task(task_id))
                    .await
            }
            other => other,
        }
    }

    async fn submit_task_result(
        &self,
        task_id: &str,
        response_payload: &serde_json::Value,
    ) -> Result<McpTaskState, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.request_timeout_secs();
        let first = self
            .with_timeout(
                timeout,
                self.task_client
                    .submit_task_result(task_id, response_payload),
            )
            .await;
        match first {
            Err(error) if Self::is_connection_failure(&error) => {
                self.reconnect_inner().await?;
                Err(error)
            }
            other => other,
        }
    }

    async fn fetch_final_result(&self, task_id: &str) -> Result<serde_json::Value, BaseError> {
        let _guard = self.lock.lock().await;
        let timeout = self.request_timeout_secs();
        match self
            .with_timeout(timeout, self.task_client.fetch_final_result(task_id))
            .await
        {
            Err(error) if Self::is_connection_failure(&error) => {
                self.reconnect_inner().await?;
                self.with_timeout(timeout, self.task_client.fetch_final_result(task_id))
                    .await
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(client_type: &str) -> McpServerConfig {
        McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: "http://host/mcp".into(),
            client_type: client_type.into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    #[tokio::test]
    async fn builds_a_facade_for_supported_types() {
        for client_type in ["stdio", "streamable_http", "sse", "openapi", "playwright"] {
            let client = SdkMcpClient::from_config(cfg(client_type)).unwrap();
            client.set_on_reconnect(None).await;
            assert_eq!(client.server_path(), "http://host/mcp");
        }
    }

    #[tokio::test]
    async fn normalizes_aliases_like_java_sdk_transport_support() {
        // "http" / "streamable-http" resolve to streamable_http; blank
        // resolves to sse (Java SdkTransportSupport.normalizeClientType).
        for client_type in ["http", "streamable-http", "HTTP", ""] {
            let client = SdkMcpClient::from_config(cfg(client_type)).unwrap();
            assert_eq!(client.inner().server_path(), "http://host/mcp");
        }
    }

    #[tokio::test]
    async fn unsupported_type_errors_instead_of_stdio_fallback() {
        let err = match SdkMcpClient::from_config(cfg("custom_http")) {
            Err(e) => e,
            Ok(_) => panic!("expected unsupported client_type to error"),
        };
        assert_eq!(err.code(), StatusCode::ToolMcpClientNotSupported.code());
    }

    #[tokio::test]
    async fn request_timeout_defaults_to_45_seconds() {
        let client = SdkMcpClient::from_config(cfg("stdio")).unwrap();
        assert_eq!(client.request_timeout(), Duration::from_secs(45));
    }

    #[tokio::test]
    async fn request_timeout_reads_config_param() {
        let mut config = cfg("stdio");
        config
            .params
            .insert("request_timeout_seconds".into(), serde_json::json!(120));
        let client = SdkMcpClient::from_config(config).unwrap();
        assert_eq!(client.request_timeout(), Duration::from_secs(120));
    }
}
