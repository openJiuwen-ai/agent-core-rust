//! 内建 MCP HTTP 客户端。丢弃请求或响应流时，底层读取会随之取消。
use super::mcp_http_wire::{McpHttpResponse, McpHttpWire};
use super::{super::McpServerConfig, mcp_transport_http_client_support::build_client_builder};
use crate::common::exception::BaseError;
use futures::StreamExt;
/// 对应 Java 内建 HTTP 收发实现，可复用同一连接池。
#[derive(Clone)]
pub struct JdkMcpHttpWire(pub reqwest::Client);
impl JdkMcpHttpWire {
    /// 根据 MCP 服务配置建立连接池，禁用隐式重试和重定向。
    ///
    /// # Errors
    /// TLS 或证书配置非法、HTTP 客户端初始化失败时返回错误。
    pub fn new(config: &McpServerConfig) -> Result<Self, BaseError> {
        // SSE 的 GET 贯穿整个会话。请求超时限制握手和每次 RPC，不应定期断开健康的接收通道。
        let mut streaming;
        let config =
            if super::sdk_transport_support::normalize_client_type(Some(&config.client_type))
                == "sse"
            {
                streaming = config.clone();
                streaming.params.remove("request_timeout_seconds");
                &streaming
            } else {
                config
            };
        let builder = build_client_builder(config)?
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never());
        builder.build().map(Self).map_err(|_| {
            crate::common::exception::build_error(
                crate::common::exception::StatusCode::ConfigError,
                "MCP HTTP client initialization failed",
            )
        })
    }
}

#[async_trait::async_trait]
impl McpHttpWire for JdkMcpHttpWire {
    async fn execute(&self, request: reqwest::Request) -> Result<McpHttpResponse, String> {
        let response = self
            .0
            .execute(request)
            .await
            .map_err(|e| e.without_url().to_string())?;
        Ok(McpHttpResponse {
            status: response.status(),
            headers: response.headers().clone(),
            body: response
                .bytes_stream()
                .map(|chunk| {
                    chunk
                        .map(|bytes| bytes.to_vec())
                        .map_err(|error| error.without_url().to_string())
                })
                .boxed(),
        })
    }
}
