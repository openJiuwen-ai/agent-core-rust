# openjiuwen_core::tools — MCP

需要 `tools-mcp` feature 和 Tokio runtime。网络 transport 需要可访问的 MCP Server；stdio transport 需要对应可执行程序。

客户端入口在 `crates/core/src/tools/mcp/mod.rs`，SDK、HTTP 传输和任务实现在 `crates/core/src/duplex_agent/protocol/mcp/foundation/tool/mcp/`。

## 会话与传输

从 `openjiuwen_core::tools` 导入下列类型和函数。启用 `tools-mcp` 后，`create_client_with_task_view` 为 SSE 和流式 HTTP 返回同一客户端的普通接口和任务接口。`SdkMcpClient::from_config` 可直接创建共享客户端。调用 `McpClient::connect` 成功后再并发发起请求，使用完毕后调用 `disconnect`。

- `sse` 使用 GET 获取事件流，将消息 POST 到服务端声明的同源地址。服务端明确不支持 GET 时兼容仅支持 POST 的入口。`http`、`streamable-http` 和 `streamable_http` 使用流式 HTTP。
- 传输中断后，安全的读取最多重试一次。已发出且结果未知的 `tools/call` 和任务写操作不会自动重放。业务层应保留原任务标识，先查询执行结果。
- `register_mcp_transport` 设置进程内的传输工厂。工厂返回 `None` 时使用内建传输。`McpTransportRegistration::clear_if_current` 只注销本次注册。`clear_mcp_transport` 清除当前工厂。环境变量 `openjiuwen.mcp.http.provider=default` 强制使用内建传输。`openjiuwen.mcp.http.stream-read-timeout-seconds` 指定流读取空闲秒数，默认 120 秒。
- 工厂可以用 `WireBackedMcpClientTransport::with_wire` 注入宿主的 `McpHttpWire`。`execute` 接收 `reqwest::Request`，返回 `McpHttpResponse`，包含 HTTP 状态码、响应头和异步字节流。即使状态非 2xx 也要保留状态码。宿主应在流释放时停止读取，避免自动重试写操作或跨域转发认证头。内建实现为 `JdkMcpHttpWire`。
- `McpDynamicAuthHeaders::register` 注册认证头提供方，建连和重连时解析请求头。`McpDynamicAuthHeaders::clear` 清除提供方。`with_list_tools_meta` 将目录请求的元数据限制在指定异步操作内。
- `SdkMcpClient::from_config_with_versions` 接收共享的 `McpServerVersionCheck`，在重连成功后检查工具版本。探测地址从服务路径追加 `/tools/version`，丢弃原查询参数和片段。可通过 `register_probe_headers` 和 `register_probe_query_params` 显式配置探测凭据。`check_servers` 首次读取仅记录版本，`check_one` 强制探测。服务注销时调用 `unregister` 释放探测状态。如需直接读取版本，`fetch_version` 会在超时、服务返回异常状态或缺少 `tools_version` 时给出错误原因。

将工具接入双工会话时，参见 [McpCallAdapter](../../duplexagent/duplexagent.md)。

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
