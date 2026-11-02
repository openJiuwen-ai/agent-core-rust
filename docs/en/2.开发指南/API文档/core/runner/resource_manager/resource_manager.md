# openjiuwen_core::runner::ResourceMgr

Manages Agent, Tool, Model, Prompt, and system-operation resources. Access the shared process instance through [Runner](../runner.md).

Source: `crates/core/src/runner/resource.rs`.

## struct ResourceMgr

### new / add_tool / get_tool

```rust
pub fn new() -> Self;
pub fn add_tool(&mut self, tool: Arc<dyn Tool>, _refresh: bool);
pub fn add_tool_with_tag(&mut self, tool: Arc<dyn Tool>, tag: &str);
pub fn add_tool_with_id(&mut self, id: &str, tool: Arc<dyn Tool>, tag: &str);
pub fn get_tool(&self, name: &str) -> Option<Arc<dyn Tool>>;
```

**Parameters**: `tool` is a shared Tool. `add_tool` uses its card name as the key; `_refresh` is currently unused. `add_tool_with_id` uses an explicit registry id. `tag` participates in subsequent tag matching.

**Returns**: `new` creates a standalone manager. `get_tool` returns the shared Tool, or `None` when absent.

### Other resource interfaces

| Resource | Register | Query |
| --- | --- | --- |
| Agent | `add_agent` | `get_agent` / `get_agent_by_id` |
| Model | `add_model` | `get_model` / `get_model_with_tag` |
| Prompt | `add_prompt` | `get_prompt` / `get_prompt_with_tag` |
| System operation | `add_sys_operation` | `get_sys_operation` |
| MCP Server | `add_mcp_server` | `get_mcp_tools` / `list_mcp_servers` |

MCP methods require `tools-mcp`. An Agent factory constructs an execution instance for each request. Import tag matching from `openjiuwen_core::common::TagMatchStrategy`. Registering an existing id updates its value and accumulates tags.

### release

Clears Tool, system operation, Agent, Team (when enabled), Model, and Prompt registries. The MCP Server registry and its connections remain intact. Use `release_mcp_servers().await` separately to disconnect and clear MCP resources.

**Example (snippet)**:

```rust
use openjiuwen_core::runner::Runner;

async fn list_tools() -> Vec<String> {
    let resources = Runner::global();
    let guard = resources.read().await;
    guard.list_tools().into_iter().map(str::to_owned).collect()
}
```

[Back to runner overview](../../runner.README.md)
