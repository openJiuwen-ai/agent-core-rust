# mcp

MCP 客户端、工具和任务协议文档分组；需要 `tools-mcp` feature，统一从 `openjiuwen_core::tools` 导入。

源码：`crates/core/src/tools.rs`。

| 类型 / 函数 | 说明 |
| --- | --- |
| [McpServerConfig](mcp/mcp.md#struct-mcpserverconfig) | Server、transport 和认证配置 |
| [McpClient / create_client](mcp/mcp.md#trait-mcpclient) | 连接、列举和调用 |
| [McpTool / McpToolCard / McpToolResult](mcp/mcp.md#mcptool--mcptoolcard--mcptoolresult) | Tool 包装和结果 |
| [McpTaskClient / McpTaskState](mcp/mcp.md#mcp-tasks) | 任务能力协商与状态 |

[返回 tools 总览](../tools.README.md)
