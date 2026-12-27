# openjiuwen_core::tools — MCP

Requires `tools-mcp` and a Tokio runtime. Network transports require a reachable MCP server; stdio requires the corresponding executable.

The client entry point is in `crates/core/src/tools/mcp/mod.rs`. The SDK, HTTP transport and task implementations are in `crates/core/src/duplex_agent/protocol/mcp/foundation/tool/mcp/`.

## Sessions and transport

Import the following types and functions from `openjiuwen_core::tools`. With `tools-mcp` enabled, `create_client_with_task_view` gives you the client and task interfaces to the same SSE or streamable HTTP session. You can also create a shared client with `SdkMcpClient::from_config`. Wait for `McpClient::connect` to succeed before issuing concurrent requests and call `disconnect` when done.

- `sse` opens an event stream with GET and posts messages to the same-origin endpoint announced by the server. A server that explicitly rejects GET can use the POST-only fallback. The aliases `http`, `streamable-http` and `streamable_http` select streamable HTTP.
- After a transport failure, safe reads may retry once. The client never automatically replays `tools/call` or task writes with an unknown outcome. Keep the task ID and query its state first.
- `register_mcp_transport` sets a process-wide factory. Returning `None` selects the built-in transport. Use `McpTransportRegistration::clear_if_current` to remove only your own registration, or `clear_mcp_transport` to clear the current factory. The environment variable `openjiuwen.mcp.http.provider=default` forces the built-in provider. Set `openjiuwen.mcp.http.stream-read-timeout-seconds` to override the default idle timeout of 120 seconds.
- The factory can inject a host implementation of `McpHttpWire` through `WireBackedMcpClientTransport::with_wire`. Its `execute` method receives a `reqwest::Request`. Return the status, headers and asynchronous byte stream as a `McpHttpResponse`, including non-2xx statuses. Stop reading when the stream is dropped. Do not retry writes or forward credentials across origins. The built-in implementation is `JdkMcpHttpWire`.
- `McpDynamicAuthHeaders::register` installs a header provider. Headers are resolved on connection and reconnection. Remove the provider with `McpDynamicAuthHeaders::clear`. Scope discovery metadata to an async operation with `with_list_tools_meta`.
- `SdkMcpClient::from_config_with_versions` accepts a shared `McpServerVersionCheck` and probes the catalog on reconnect. The probe appends `/tools/version` to the server path and drops the original query and fragment. Use `register_probe_headers` and `register_probe_query_params` for explicit credentials. The first `check_servers` call seeds the version. Use `check_one` to force a probe and `unregister` to release the server state. For direct requests, `fetch_version` reports the cause of a timeout, unexpected HTTP status or missing `tools_version`.

See [McpCallAdapter](../../duplexagent/duplexagent.md) for session integration.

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
