//! SDK 连接的读写生命周期。并发请求持有同一代连接，只有连接切换需要独占锁。
//! 写请求发生传输异常时保留原始错误，禁止重放可能已生效的操作。

use std::future::Future;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, OnceLock, Weak,
};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::RwLock;

use super::mcp_client_call::{McpClientCall, Replay};
use super::mcp_server_version_check::McpServerVersionCheck;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::tools::mcp::{
    mcp_client_registry::SDK_CLIENTS,
    mcp_transport_failures::is_connection_failure,
    task::{mcp_task_rpc_steps, McpTaskClient, McpTaskClientCapabilities, McpTaskState},
    McpClient, McpServerConfig, McpToolCard, McpToolResult, NO_TIMEOUT,
};

/// 成功重连后通知宿主刷新此服务器的工具目录。
pub type OnReconnect = Arc<dyn Fn(String) + Send + Sync>;

/// 在同一条连接上共享目录、工具和任务操作。只读请求至多重读一次。
pub struct SdkMcpClient {
    config: McpServerConfig,
    this: Weak<Self>,
    initial: Arc<Backend>,
    connection: RwLock<Connection>,
    on_reconnect: RwLock<Option<OnReconnect>>,
    versions: Option<Arc<McpServerVersionCheck>>,
}

struct Connection {
    backend: Arc<Backend>,
    online: bool,
    reconnect_required: AtomicBool,
}

struct Backend {
    client: Arc<dyn McpClient>,
    transport: Option<Arc<dyn McpClient>>,
    task_client: McpTaskClient,
}
impl Backend {
    fn new(client: Arc<dyn McpClient>, transport: Option<Arc<dyn McpClient>>, ttl: u64) -> Self {
        let task_client =
            McpTaskClient::with_task_ttl(transport.as_ref().unwrap_or(&client).clone(), ttl);
        Self {
            client,
            transport,
            task_client,
        }
    }
    fn rpc(&self) -> &Arc<dyn McpClient> {
        self.transport.as_ref().unwrap_or(&self.client)
    }
}

impl SdkMcpClient {
    /// 解析客户端类型并捕获任务生命周期。构造后使用 McpClient::connect 建立连接。
    ///
    /// # Errors
    /// 类型不受支持或任务生命周期不是正整数时返回配置错误。
    pub fn from_config(config: McpServerConfig) -> Result<Arc<Self>, BaseError> {
        Self::build(config, None)
    }

    /// 将客户端接入宿主的工具目录版本检查器。HTTP 建连时同步认证头，重连成功后强制探测一次。
    /// 同一检查器中的服务 ID 应唯一。探测地址不继承传输请求的查询参数。
    ///
    /// # Errors
    /// 客户端类型不受支持或任务有效期非法时返回错误，不发送网络请求。
    pub fn from_config_with_versions(
        config: McpServerConfig,
        versions: Arc<McpServerVersionCheck>,
    ) -> Result<Arc<Self>, BaseError> {
        Self::build(config, Some(versions))
    }

    fn build(
        config: McpServerConfig,
        versions: Option<Arc<McpServerVersionCheck>>,
    ) -> Result<Arc<Self>, BaseError> {
        let task_ttl_ms = Self::resolve_task_ttl_ms(&config)?;
        let client_type =
            super::sdk_transport_support::normalize_client_type(Some(&config.client_type));
        let mut versions = versions;
        let inner: Arc<dyn McpClient> = match client_type.as_str() {
            "streamable_http" | "sse" => {
                use crate::tools::mcp::streamable_http_client::StreamableHttpMcpClient;
                let http = StreamableHttpMcpClient::new(config.clone(), versions.clone());
                if let Some(probe) = &versions {
                    probe.register_from_server_path(&config.server_id, http.server_path());
                }
                Arc::new(http)
            }
            "stdio" => {
                log::debug!("sdk_mcp_client: stdio — server='{}'", config.server_name);
                Arc::new(crate::tools::mcp::stdio_client::StdioMcpClient::new(
                    config.clone(),
                ))
            }
            "openapi" => {
                log::debug!("sdk_mcp_client: openapi — server='{}'", config.server_name);
                Arc::new(crate::tools::mcp::openapi_client::OpenApiClient::new(
                    config.clone(),
                ))
            }
            "playwright" => {
                log::debug!(
                    "sdk_mcp_client: playwright — server='{}'",
                    config.server_name
                );
                Arc::new(crate::tools::mcp::playwright_client::PlaywrightClient::new(
                    config.clone(),
                ))
            }
            other => {
                return Err(build_error(
                    StatusCode::ToolMcpClientNotSupported,
                    format!("SdkMcpClient does not support client type: {}", other),
                ));
            }
        };

        if !matches!(client_type.as_str(), "streamable_http" | "sse") {
            versions = None;
        }
        let initial = Arc::new(Backend::new(inner, None, task_ttl_ms as u64));
        let client = Arc::new_cyclic(|this| Self {
            this: this.clone(),
            config,
            connection: RwLock::new(Connection {
                backend: initial.clone(),
                online: false,
                reconnect_required: AtomicBool::new(false),
            }),
            initial,
            on_reconnect: RwLock::new(None),
            versions,
        });
        SDK_CLIENTS.register(
            &client.config.server_id,
            &client.config.server_name,
            client.clone(),
        );
        Ok(client)
    }

    fn remember(&self) {
        if let Some(this) = self.this.upgrade() {
            SDK_CLIENTS.register_if_absent_or_current(
                &self.config.server_id,
                &self.config.server_name,
                this,
            );
        }
    }

    /// 优先按服务器 ID 定位已注册的客户端，缺失时仅接受唯一名称。
    pub fn registered(server_id: &str, server_name: &str) -> Option<Arc<dyn McpClient>> {
        SDK_CLIENTS.resolve(server_id, server_name)
    }

    /// 获取本次调用可用的客户端快照。
    pub async fn sync_client(&self) -> Arc<dyn McpClient> {
        self.connection.read().await.backend.client.clone()
    }

    /// 在先前的并发请求结束后切换客户端。省略传输时保留独立的任务传输。
    ///
    /// # Errors
    /// 不能把本实例作为自身的底层客户端或传输。
    pub async fn replace_sync_client(
        &self,
        client: Arc<dyn McpClient>,
        transport: Option<Arc<dyn McpClient>>,
    ) -> Result<(), BaseError> {
        let same = |c: &Arc<dyn McpClient>| std::ptr::addr_eq(Arc::as_ptr(c), self);
        if same(&client) || transport.as_ref().is_some_and(same) {
            return Err(build_error(
                StatusCode::ToolMcpExecutionError,
                "MCP client cannot delegate to itself",
            ));
        }
        let ttl = Self::resolve_task_ttl_ms(&self.config)? as u64;
        let mut state = self.connection.write().await;
        let transport = transport.or_else(|| state.backend.transport.clone());
        let old = std::mem::replace(
            &mut state.backend,
            Arc::new(Backend::new(client, transport, ttl)),
        );
        state.online = true;
        state.reconnect_required.store(false, Ordering::Release);
        drop(state);
        drop(old);
        self.remember();
        Ok(())
    }

    /// 返回初始客户端。运行中可能切换传输的调用方应读取 sync_client。
    pub fn inner(&self) -> &Arc<dyn McpClient> {
        &self.initial.client
    }

    /// 返回初始任务客户端。动态调用通过 McpTaskClientCapabilities 获取最新连接。
    pub fn task_client(&self) -> &McpTaskClient {
        &self.initial.task_client
    }

    /// 设置成功重连回调。传入空值可解除回调。
    pub async fn set_on_reconnect(&self, callback: Option<OnReconnect>) {
        *self.on_reconnect.write().await = callback;
    }

    /// 按服务器参数、进程覆盖值、默认 45 秒的顺序解析请求时限。
    pub fn request_timeout(&self) -> Duration {
        self.resolve_request_timeout()
    }

    /// 返回配置中的服务器地址。
    pub fn get_server_path(&self) -> &str {
        &self.config.server_path
    }

    fn param_value(&self, key: &str) -> Option<&serde_json::Value> {
        self.config.params.get(key)
    }

    fn duration_from_seconds(raw: &serde_json::Value) -> Option<Duration> {
        positive_long(raw).map(|s| Duration::from_secs(s as u64))
    }

    fn resolve_request_timeout(&self) -> Duration {
        self.param_value("request_timeout_seconds")
            .and_then(Self::duration_from_seconds)
            .or_else(|| property_timeout_seconds().map(Duration::from_secs))
            .unwrap_or(Duration::from_secs(45))
    }

    pub(crate) fn resolve_task_ttl_ms(config: &McpServerConfig) -> Result<i64, BaseError> {
        mcp_task_rpc_steps::task_ttl_ms(config.params.get("task_ttl_ms"))
    }

    fn effective_timeout(&self, requested: f32) -> f32 {
        let configured = self.request_timeout().as_secs_f32();
        if requested.is_finite() && requested > 0.0 {
            requested.min(configured)
        } else {
            configured
        }
    }

    async fn with_timeout<T>(
        &self,
        seconds: f32,
        future: impl Future<Output = Result<T, BaseError>>,
    ) -> Result<T, BaseError> {
        match tokio::time::timeout(
            Duration::try_from_secs_f32(seconds).unwrap_or(Duration::from_secs(45)),
            future,
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(build_error(
                StatusCode::ToolExecutionError,
                format!(
                    "Request timed out after {seconds}s (server={})",
                    self.config.server_name
                ),
            )),
        }
    }

    async fn establish(
        &self,
        state: &mut Connection,
        attempts: u32,
        timeout: f32,
    ) -> Result<(), BaseError> {
        let mut attempt = 0u32;
        loop {
            let result = self
                .with_timeout(timeout, state.backend.client.connect(0, timeout))
                .await;
            match result {
                Ok(true) => {
                    state.online = true;
                    state.reconnect_required.store(false, Ordering::Release);
                    self.remember();
                    return Ok(());
                }
                failure => {
                    let _ = state.backend.client.disconnect(timeout).await;
                    attempt += 1;
                    if attempt >= attempts.max(1) {
                        return Err(failure.err().unwrap_or_else(|| {
                            build_error(
                                StatusCode::ToolMcpExecutionError,
                                "MCP connection rejected",
                            )
                        }));
                    }
                    let delay = (200u64 << (attempt - 1).min(5)).min(5000);
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
            }
        }
    }

    async fn recover_locked(&self, state: &mut Connection) -> Result<(), BaseError> {
        if !state.reconnect_required.load(Ordering::Acquire) {
            return Ok(());
        }
        state.online = false;
        let timeout = self.effective_timeout(NO_TIMEOUT);
        let _ = state.backend.client.disconnect(timeout).await;
        self.establish(state, 3, timeout).await?;
        let callback = self.on_reconnect.read().await.clone();
        if let Some(callback) = callback {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                callback(self.config.server_id.clone())
            }))
            .is_err()
            {
                log::warn!(
                    "[MCP-RECONNECT] callback failed for server={}",
                    self.config.server_id
                );
            }
        }
        if let Some(probe) = &self.versions {
            probe.check_one(&self.config.server_id).await;
        }
        Ok(())
    }

    async fn recover(&self) -> Result<(), BaseError> {
        let mut state = self.connection.write().await;
        self.recover_locked(&mut state).await
    }

    async fn execute<T, F>(
        &self,
        replay: Replay,
        timeout: f32,
        action: impl McpClientCall<Arc<Backend>, F> + Sync,
    ) -> Result<T, BaseError>
    where
        F: Future<Output = Result<T, BaseError>> + Send,
        T: Send,
    {
        let mut retried = false;
        loop {
            let state = self.connection.read().await;
            if state.reconnect_required.load(Ordering::Acquire) {
                drop(state);
                self.recover().await?;
                continue;
            }
            if !state.online {
                return Err(build_error(
                    StatusCode::ToolMcpExecutionError,
                    "MCP client is not connected",
                ));
            }
            let result = self
                .with_timeout(timeout, action.apply(state.backend.clone()))
                .await;
            let failed = result
                .as_ref()
                .err()
                .is_some_and(|e| is_connection_failure(Some(e)));
            if failed {
                state.reconnect_required.store(true, Ordering::Release);
            }
            let pending = state.reconnect_required.load(Ordering::Acquire);
            drop(state);
            if !pending || retried {
                return result;
            }
            // 有并发请求时，写操作不能等待同一业务组的另一个工具结束。最后的读者或下一请求负责重建。
            if !failed || replay == Replay::Never {
                if let Ok(mut state) = self.connection.try_write() {
                    let _ = self.recover_locked(&mut state).await;
                }
                return result;
            }
            if self.recover().await.is_err() {
                return result;
            }
            retried = true;
        }
    }
}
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

fn positive_long(raw: &serde_json::Value) -> Option<i64> {
    match raw {
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|n| *n > 0)
}

fn parse_seconds(raw: &str) -> Option<u64> {
    raw.trim()
        .parse::<i64>()
        .ok()
        .filter(|s| *s > 0)
        .map(|s| s as u64)
}

#[async_trait]
impl McpClient for SdkMcpClient {
    async fn set_reconnect_hook(&self, cb: Option<OnReconnect>) {
        self.set_on_reconnect(cb).await;
    }

    async fn connect(&self, retry_times: u32, timeout: f32) -> Result<bool, BaseError> {
        let mut state = self.connection.write().await;
        if state.reconnect_required.load(Ordering::Acquire) {
            self.recover_locked(&mut state).await?;
        }
        if !state.online {
            self.establish(&mut state, retry_times, self.effective_timeout(timeout))
                .await?;
        }
        Ok(true)
    }

    async fn disconnect(&self, timeout: f32) -> Result<bool, BaseError> {
        let mut state = self.connection.write().await;
        state.reconnect_required.store(false, Ordering::Release);
        if let Some(this) = self.this.upgrade() {
            let expected: Arc<dyn McpClient> = this;
            SDK_CLIENTS.unregister(&self.config.server_id, Some(&expected));
        }
        if !state.online {
            return Ok(true);
        }
        state.online = false;
        state.backend.client.disconnect(timeout).await
    }

    async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
        let timeout = self.effective_timeout(timeout);
        super::mcp_list_tools_meta::with_snapshot(
            &self.config.server_id,
            self.execute(Replay::Read, timeout, |b: Arc<Backend>| async move {
                b.client.list_tools(timeout).await
            }),
        )
        .await
    }

    async fn call_tool(
        &self,
        name: &str,
        arguments: &Value,
        timeout: f32,
    ) -> Result<McpToolResult, BaseError> {
        let timeout = self.effective_timeout(timeout);
        self.execute(Replay::Never, timeout, |b: Arc<Backend>| async move {
            b.client.call_tool(name, arguments, timeout).await
        })
        .await
    }

    async fn list_resources(&self, timeout: f32) -> Result<Vec<Value>, BaseError> {
        let timeout = self.effective_timeout(timeout);
        self.execute(Replay::Read, timeout, |b: Arc<Backend>| async move {
            b.client.list_resources(timeout).await
        })
        .await
    }

    async fn read_resource(&self, uri: &str, timeout: f32) -> Result<Vec<Value>, BaseError> {
        let timeout = self.effective_timeout(timeout);
        self.execute(Replay::Read, timeout, |b: Arc<Backend>| async move {
            b.client.read_resource(uri, timeout).await
        })
        .await
    }

    fn server_path(&self) -> &str {
        self.get_server_path()
    }

    async fn send_custom_request(
        &self,
        method: &str,
        params: &Value,
        timeout: f32,
    ) -> Result<Value, BaseError> {
        let timeout = self.effective_timeout(timeout);
        let replay = match method {
            "tasks/get" | "tasks/result" | "tools/list" | "resources/read" | "resources/list" => {
                Replay::Read
            }
            _ => Replay::Never,
        };
        self.execute(replay, timeout, |b: Arc<Backend>| async move {
            crate::tools::mcp::task::mcp_custom_request_client::send_custom_request(
                b.rpc().as_ref(),
                method,
                params,
                Some(timeout),
            )
            .await
        })
        .await
    }
}

#[async_trait]
impl McpTaskClientCapabilities for SdkMcpClient {
    async fn call_tool_with_meta(
        &self,
        name: &str,
        args: &Value,
        meta: Option<&Value>,
        timeout: f32,
    ) -> Result<Value, BaseError> {
        let timeout = self.effective_timeout(timeout);
        self.execute(Replay::Never, timeout, |b: Arc<Backend>| async move {
            b.task_client
                .call_tool_with_meta(name, args, meta, timeout)
                .await
        })
        .await
    }

    async fn create_task(
        &self,
        name: &str,
        args: &Value,
        meta: Option<&Value>,
        timeout: f32,
    ) -> Result<McpTaskState, BaseError> {
        let timeout = self.effective_timeout(timeout);
        self.execute(Replay::Never, timeout, |b: Arc<Backend>| async move {
            b.task_client.create_task(name, args, meta, timeout).await
        })
        .await
    }

    async fn get_task(&self, task_id: &str) -> Result<McpTaskState, BaseError> {
        self.execute(
            Replay::Read,
            self.effective_timeout(NO_TIMEOUT),
            |b: Arc<Backend>| async move { b.task_client.get_task(task_id).await },
        )
        .await
    }

    async fn submit_task_result(
        &self,
        task_id: &str,
        response: &Value,
    ) -> Result<McpTaskState, BaseError> {
        // 更新和随后的读取分别处理。网络抖动只允许重新查询状态。
        self.execute(
            Replay::Never,
            self.effective_timeout(NO_TIMEOUT),
            |b: Arc<Backend>| async move {
                mcp_task_rpc_steps::submit_task_update(b.rpc().as_ref(), task_id, response).await
            },
        )
        .await?;
        self.get_task(task_id).await
    }

    async fn fetch_final_result(&self, task_id: &str) -> Result<Value, BaseError> {
        self.execute(
            Replay::Read,
            self.effective_timeout(NO_TIMEOUT),
            |b: Arc<Backend>| async move { b.task_client.fetch_final_result(task_id).await },
        )
        .await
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

    #[test]
    fn sdk_task_ttl_is_a_positive_java_long() {
        let mut config = cfg("stdio");
        assert_eq!(SdkMcpClient::resolve_task_ttl_ms(&config).unwrap(), 90000);
        config
            .params
            .insert("task_ttl_ms".into(), serde_json::json!("  1234 "));
        assert_eq!(SdkMcpClient::resolve_task_ttl_ms(&config).unwrap(), 1234);
        for invalid in ["0", "-2", "1.5", "9223372036854775808"] {
            config
                .params
                .insert("task_ttl_ms".into(), serde_json::json!(invalid));
            assert!(SdkMcpClient::from_config(config.clone()).is_err());
        }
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
