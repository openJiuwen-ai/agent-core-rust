//! 目录注册器为 SSE 和流式 HTTP 创建同一类 SDK 客户端。
use super::{
    super::{McpClientProvider, McpClientViews, McpServerConfig},
    mcp_server_version_check::McpServerVersionCheck,
    sdk_mcp_client::SdkMcpClient,
};
use crate::common::exception::BaseError;
use std::sync::Arc;

pub(crate) struct DuplexSdkMcpClientProvider;

impl McpClientProvider for DuplexSdkMcpClientProvider {
    fn type_name(&self) -> &str {
        "duplex_sdk"
    }

    fn create(&self, config: McpServerConfig) -> Result<McpClientViews, BaseError> {
        // 宿主已在重连回调中标记目录待刷新。每个连接独立维护版本和鉴权，避免跨租户复用。
        let versions = McpServerVersionCheck::new(|id| {
            log::debug!("MCP tool catalog version updated for server={id}");
        });
        let client = SdkMcpClient::from_config_with_versions(config, Arc::new(versions))?;
        Ok((client.clone(), Some(client)))
    }
}
