//! Streamable HTTP 以握手后的会话为单位并发。每个 POST 独立收取回复，
//! 共享会话标识和 HTTP 连接池。失败后由 SDK 门面决定是否允许重读。

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use super::{
    client::{
        mcp_client_transports, mcp_list_tools_meta::snapshot_for,
        mcp_server_version_check::McpServerVersionCheck,
        wire_backed_mcp_client_transport::WireBackedMcpClientTransport as Transport,
    },
    stdio_client::extract_result_content,
    task::{mcp_task_metadata::task_support_from_tool_map, register_task_support},
    McpClient, McpServerConfig, McpToolCard, McpToolResult,
};
use crate::common::{
    exception::{build_error, BaseError, StatusCode},
    schema::BaseCard,
};
use async_trait::async_trait;
use serde_json::{json, Value};

pub struct StreamableHttpMcpClient {
    config: McpServerConfig,
    session: Mutex<Option<Transport>>,
    versions: Option<Arc<McpServerVersionCheck>>,
}

fn duration(seconds: f32) -> Option<Duration> {
    Duration::try_from_secs_f32(seconds)
        .ok()
        .filter(|t| !t.is_zero())
}

fn failure(reason: &str) -> BaseError {
    build_error(StatusCode::ToolMcpExecutionError, reason)
}

impl StreamableHttpMcpClient {
    /// 保存可重建连接的配置。每次握手重新获取动态请求头。
    pub(crate) fn new(
        mut config: McpServerConfig,
        versions: Option<Arc<McpServerVersionCheck>>,
    ) -> Self {
        if let Some(url) = config.params.get("url").and_then(Value::as_str) {
            config.server_path = url.to_string();
        }
        Self {
            config,
            session: Mutex::new(None),
            versions,
        }
    }

    fn snapshot(&self) -> Result<Transport, BaseError> {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| failure("MCP client is not connected"))
    }

    fn card(&self, tool: &Value) -> Result<McpToolCard, BaseError> {
        let name = tool["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| failure("MCP tool name missing"))?;
        let id =
            super::generate_mcp_tool_id(&self.config.server_id, &self.config.server_name, name);
        let mode = task_support_from_tool_map(tool);
        register_task_support(&id, mode.as_str());
        Ok(McpToolCard {
            base: BaseCard::with_id("", name, tool["description"].as_str().unwrap_or_default()),
            server_name: self.config.server_name.clone(),
            server_id: self.config.server_id.clone(),
            input_params: tool
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({})),
        })
    }
}

#[async_trait]
impl McpClient for StreamableHttpMcpClient {
    async fn connect(&self, _retry_times: u32, timeout: f32) -> Result<bool, BaseError> {
        let mut session =
            mcp_client_transports::configured(&self.config, self.versions.as_deref())?;
        session.initialize(duration(timeout)).await?;
        let old = self
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(session);
        if let Some(mut old) = old {
            old.close_gracefully().await;
        }
        Ok(true)
    }

    async fn disconnect(&self, _: f32) -> Result<bool, BaseError> {
        let taken = self
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(mut transport) = taken {
            transport.close_gracefully().await;
        }
        Ok(true)
    }

    async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
        let mut session = self.snapshot()?;
        let mut params = json!({});
        if let Some(meta) = snapshot_for(&self.config.server_id) {
            params["_meta"] = Value::Object(meta);
        }
        let mut cursors = HashSet::new();
        let mut cards = Vec::new();
        loop {
            let page = session
                .send_custom_request("tools/list", params.clone(), duration(timeout))
                .await?;
            let tools = page["tools"]
                .as_array()
                .ok_or_else(|| failure("MCP tools/list response missing tools"))?;
            for item in tools {
                cards.push(self.card(item)?);
            }
            let Some(cursor) = page["nextCursor"].as_str().filter(|s| !s.is_empty()) else {
                return Ok(cards);
            };
            if !cursors.insert(cursor.to_string()) {
                return Err(failure("repeated tools cursor"));
            }
            params["cursor"] = json!(cursor);
        }
    }

    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &Value,
        timeout: f32,
    ) -> Result<McpToolResult, BaseError> {
        let args = match arguments {
            Value::Object(_) => arguments.clone(),
            Value::Null => json!({}),
            _ => json!({"value":arguments}),
        };
        let params = json!({"name":tool_name,"arguments":args});
        let response = self
            .send_custom_request("tools/call", &params, timeout)
            .await?;
        let result = serde_json::from_value(response)
            .map_err(|_| failure("invalid MCP tools/call response"))?;
        Ok(extract_result_content(result))
    }
    async fn list_resources(&self, timeout: f32) -> Result<Vec<Value>, BaseError> {
        let page = self
            .send_custom_request("resources/list", &json!({}), timeout)
            .await?;
        Ok(page["resources"].as_array().cloned().unwrap_or_default())
    }

    async fn read_resource(&self, uri: &str, timeout: f32) -> Result<Vec<Value>, BaseError> {
        let result = self
            .send_custom_request("resources/read", &json!({"uri":uri}), timeout)
            .await?;
        Ok(result["contents"].as_array().cloned().unwrap_or_default())
    }

    fn server_path(&self) -> &str {
        &self.config.server_path
    }
    async fn send_custom_request(
        &self,
        method: &str,
        params: &Value,
        timeout: f32,
    ) -> Result<Value, BaseError> {
        self.snapshot()?
            .send_custom_request(method, params.clone(), duration(timeout))
            .await
    }
}
