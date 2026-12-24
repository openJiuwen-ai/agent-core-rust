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

In [parallel mode](../agents/agent.md#reactconfig), tools allow concurrent execution by default. Set `properties["parallel_safe"]` to `false` to run a tool exclusively. For tools that allow concurrency, set a nonblank `properties["resource_key"]` to serialize calls that use the same resource.

```rust
use openjiuwen_core::tools::ToolCard;
use serde_json::json;

let mut exclusive = ToolCard::new("move", "move", "Move the arm");
exclusive.properties["parallel_safe"] = json!(false);

let mut capture = ToolCard::new("capture", "capture", "Take a photo");
capture.properties["resource_key"] = json!("camera");
```

[Python ToolCard](../../py/tool/tool_card.md) still accepts the top-level `parallel_safe` argument. The binding maps an explicit boolean to the matching property and preserves other properties such as `resource_key`. If the raw card omits the argument or supplies `null`, the binding leaves the existing properties intact.

With parallel execution enabled, ReAct asks the active dispatcher for `AbilityManager::tool_policy(&ToolCall)`. The return type is `Result<(bool, Option<String>), BaseError>`. The pair specifies whether concurrent execution is allowed and an optional resource key. The default is `Ok((true, None))`. Built-in managers read the tool card. The supervisor’s P2P manager checks its local tool registry. The Python binding derives a key from the file path when the card has no static key. ReAct checks again after a hook rewrites the tool or arguments. A resolution error stops pending dispatches.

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
