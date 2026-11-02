# openjiuwen_core::runner::ResourceMgr

管理 Agent、Tool、Model、Prompt 和系统操作资源。通过 [Runner](../runner.md) 访问进程级共享实例。

源码：`crates/core/src/runner/resource.rs`。

## struct ResourceMgr

### new / add_tool / get_tool

```rust
pub fn new() -> Self;
pub fn add_tool(&mut self, tool: Arc<dyn Tool>, _refresh: bool);
pub fn add_tool_with_tag(&mut self, tool: Arc<dyn Tool>, tag: &str);
pub fn add_tool_with_id(&mut self, id: &str, tool: Arc<dyn Tool>, tag: &str);
pub fn get_tool(&self, name: &str) -> Option<Arc<dyn Tool>>;
```

**参数**：`tool` 为共享 Tool；`add_tool` 使用卡片的名称作为键，`_refresh` 当前不参与实现。`add_tool_with_id` 使用显式资源 id。`tag` 用于后续标签匹配。

**返回**：`new` 创建独立管理器；`get_tool` 返回共享 Tool，未找到时为 `None`。

### 其他资源接口

| 资源 | 注册 | 查询 |
| --- | --- | --- |
| Agent | `add_agent` | `get_agent` / `get_agent_by_id` |
| Model | `add_model` | `get_model` / `get_model_with_tag` |
| Prompt | `add_prompt` | `get_prompt` / `get_prompt_with_tag` |
| 系统操作 | `add_sys_operation` | `get_sys_operation` |
| MCP Server | `add_mcp_server` | `get_mcp_tools` / `list_mcp_servers` |

MCP 方法需要 `tools-mcp`。Agent 工厂每次构造执行实例；标签匹配策略从 `openjiuwen_core::common::TagMatchStrategy` 导入。注册同一资源 id 会更新其值并累计标签。

### release

清空 Tool、系统操作、Agent、Team（启用时）、Model 和 Prompt 注册表；保留 MCP Server 注册表与连接。MCP 资源需另行通过异步 `release_mcp_servers().await` 断连并清理。

**样例（片段）**：

```rust
use openjiuwen_core::runner::Runner;

async fn list_tools() -> Vec<String> {
    let resources = Runner::global();
    let guard = resources.read().await;
    guard.list_tools().into_iter().map(str::to_owned).collect()
}
```

[返回 runner 总览](../../runner.README.md)
