# openjiuwen_core::tools — MCP

Requires `tools-mcp` and a Tokio runtime. Network transports require a reachable MCP server; stdio requires the corresponding executable.

Source: `crates/core/src/tools/mcp/mod.rs; crates/core/src/tools/mcp/mcp_server_config.rs`.

## struct McpServerConfig

Declares `server_id`, `server_name`, `server_path`, `client_type`, `params`, authentication headers/query parameters, and TLS settings. JSON deserialization defaults `client_type` to `"sse"` and `verify_ssl` to `true`. Stdio `params` carries `command`, `args`, `env`, and `cwd`; streamable HTTP uses `url`.

## trait McpClient

Use `create_client` to construct a client for the selected transport. Trait method signatures:

```rust
async fn connect(&self, retry_times: u32, timeout: f32) -> Result<bool, BaseError>;
async fn disconnect(&self, timeout: f32) -> Result<bool, BaseError>;
async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError>;
async fn call_tool(
    &self, tool_name: &str, arguments: &serde_json::Value, timeout: f32,
) -> Result<McpToolResult, BaseError>;
```

**Parameters**: `retry_times` controls connection retries; `tool_name` names the remote tool; `arguments` is JSON input. `timeout` is measured in seconds; `NO_TIMEOUT` is `-1.0`.

**Returns and errors**: Connect/disconnect return booleans; listing and invocation return cards or content. Connection, protocol, and remote invocation failures return `BaseError`. Disconnect asynchronously when the session ends.

## McpTool / McpToolCard / McpToolResult

`McpTool` adapts a remote tool to the common `Tool` contract. `McpToolCard` holds its declaration. `McpToolResult::into_string` extracts normalized content. `generate_mcp_tool_id` produces a registry id in `server_id.server_name.tool_name` form.

## MCP tasks

`McpTaskClient`, `McpTaskClientCapabilities`, `McpTaskState`, and `McpTaskSupportMode` describe task capabilities and state. `register_task_support` and `upgrade` apply negotiated support to Tool cards. Availability depends on server/client negotiation.

[Back to mcp overview](../mcp.README.md)
