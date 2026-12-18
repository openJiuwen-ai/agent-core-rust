# openjiuwen_core::tools

[Module overview](../tools.README.md)

Facade: `crates/core/src/tools.rs`. The former `foundation::tool` surface was merged here. Public APIs are split into the Tool core, local functions, and MCP.

## Core API

| API | Purpose |
| --- | --- |
| `Tool` | Tool Card, normal invocation, streaming, and context invocation contract |
| `ToolCard`, `ToolSessionChannel`, `DEFAULT_TOOL_TIMEOUT` | Tool metadata, session channel, and default timeout |
| `ToolInfo`, `McpToolInfo` | Tool descriptions for models or MCP |
| `ToolExecutionContext` | Session, identity, cancellation, and workspace context for a Tool call |
| `Cancellation`, `EventSink`, `ExecutionBackend` | Cancellation, event output, and execution backend interfaces |
| `RunIdentity`, `RuntimeEvent`, `WorkspaceBinding` | Run identity, structured events, and workspace binding |

## struct ToolCard

```rust
pub fn new(id: &str, name: &str, description: &str) -> Self;
pub fn with_params(self, params: serde_json::Value) -> Self;
pub fn with_timeout_ms(self, timeout_ms: u64) -> Self;
pub fn tool_info(&self) -> ToolInfo;
```

`with_parallel_safe(false)` makes [ReAct](../agents/agent.md#reactconfig) run this tool exclusively. `is_parallel_safe()` checks `parallel_safe`, then `properties["parallel_safe"]`, defaulting to `true`. `resource_key()` reads a nonblank `properties["resource_key"]`. Calls sharing that resource run in sequence. Older JSON may omit `parallel_safe`. Add `parallel_safe: None` to existing Rust struct literals. See [Python ToolCard](../../py/tool/tool_card.md).

With parallel execution enabled and no static key on the card, ReAct calls `AbilityManager::tool_resource_key(&ToolCall)`. The default returns `Ok(None)`. Hosts can return `Ok(Some(key))` based on the arguments or a `BaseError` to stop dispatch on resolution failure. After a hook rewrites the name or arguments, the scheduler resolves the final call again. The Python binding uses this method to normalize file tool paths.

## trait Tool

```rust
fn card(&self) -> &ToolCard;
async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError>;
async fn invoke(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError>;
async fn invoke_as_stream(&self, inputs: serde_json::Value)
    -> Vec<Result<serde_json::Value, BaseError>>;
```

**Parameters**: `id` identifies the resource, `name` is the tool-call name, `description` describes the capability, and `params` is the input JSON Schema. Invocation inputs and outputs are JSON values.

**Implementation and returns**: `Tool: Send + Sync`. Implement `card` and `invoke_inner`; callers use `invoke` to apply the timeout wrapper. `invoke_as_stream` waits for completion and returns a list of results; handle each `Ok` / `Err`.

**Defaults and errors**: An absent `timeout_ms` uses `DEFAULT_TOOL_TIMEOUT` (600 seconds); `Some(0)` disables it. Within a Tokio runtime an elapsed timeout returns `ToolExecutionTimeout`; without one the call is awaited directly. Default `invoke_with_context` / `invoke_with_channel` forwards to `invoke`. Default `cancel_with_context` returns `AgentTaskNotSupport`.

## Local functions and MCP

- `LocalFunction` requires `tools-local`; it wraps a Rust handler as a `Tool`.
- `McpClient`, `McpServerConfig`, `McpTool`, `McpToolCard`, `McpToolResult`, `create_client`, and `StdioMcpClient` require `tools-mcp`.
- MCP task APIs include `McpTaskClient`, `McpTaskClientCapabilities`, `McpTaskState`, `McpTaskSupportMode`, `register_task_support`, and `upgrade`.
- The `tools-rest` `service_api` implementation is not part of the public facade. Do not import `tools::service_api`.

```rust
use openjiuwen_core::tools::{Tool, ToolCard, ToolExecutionContext};

fn tool_contract<T: Tool + ?Sized>(tool: &T, card: ToolCard, _ctx: &ToolExecutionContext) {
    let _ = (tool, card);
}
```

Tool input and output cross a JSON boundary. Handlers should validate required fields and return `BaseError`. Each list item returned by `invoke_as_stream` independently represents success or failure. The caller owns MCP client connection, timeout, authentication headers, and server lifecycles.

## Related references

- [function](function.README.md): Local function tools
- [mcp](mcp.README.md): MCP clients, tools, and tasks
