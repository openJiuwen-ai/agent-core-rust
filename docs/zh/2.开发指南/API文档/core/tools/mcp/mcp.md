# openjiuwen_core::tools — MCP

需要 `tools-mcp` feature 和 Tokio runtime。网络 transport 需要可访问的 MCP Server；stdio transport 需要对应可执行程序。

源码：`crates/core/src/tools/mcp/mod.rs; crates/core/src/tools/mcp/mcp_server_config.rs`。

## struct McpServerConfig

声明 `server_id`、`server_name`、`server_path`、`client_type`、`params`、认证头/查询参数和 TLS 配置。JSON 反序列化省略 `client_type` 时默认 `"sse"`；`verify_ssl` 默认 `true`。stdio 的 `params` 使用 `command`、`args`、`env`、`cwd`，streamable HTTP 使用 `url`。

## trait McpClient

通过 `create_client` 创建 transport 对应的客户端。以下为 trait 方法签名：

```rust
async fn connect(&self, retry_times: u32, timeout: f32) -> Result<bool, BaseError>;
async fn disconnect(&self, timeout: f32) -> Result<bool, BaseError>;
async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError>;
async fn call_tool(
    &self, tool_name: &str, arguments: &serde_json::Value, timeout: f32,
) -> Result<McpToolResult, BaseError>;
```

**参数**：`retry_times` 为连接重试次数，`tool_name` 是远端工具名，`arguments` 为 JSON 参数。`timeout` 的单位为秒；`NO_TIMEOUT` 为 `-1.0`。

**返回与错误**：连接/断连返回布尔结果；列表和调用返回工具卡片或内容。连接失败、协议错误和远端调用错误以 `BaseError` 返回。会话结束后异步断开连接。

## McpTool / McpToolCard / McpToolResult

`McpTool` 将远端工具接入通用 `Tool` 契约；`McpToolCard` 保存工具声明；`McpToolResult::into_string` 提取规范化内容。`generate_mcp_tool_id` 使用 `server_id.server_name.tool_name` 形式生成资源 id。

## MCP tasks

`McpTaskClient`、`McpTaskClientCapabilities`、`McpTaskState`、`McpTaskSupportMode` 描述任务能力和状态；`register_task_support`、`upgrade` 将协商结果应用到工具卡片。支持情况取决于服务器与客户端的协商结果。

[返回 mcp 总览](../mcp.README.md)
