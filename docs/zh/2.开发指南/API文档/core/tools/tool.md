# openjiuwen_core::tools

[模块总览](../tools.README.md)

源码门面：`crates/core/src/tools.rs`。原 `foundation::tool` 已合并到此处，公开 API 按 Tool 核心面、本地函数和 MCP 面拆分。

## 核心面

| API | 用途 |
| --- | --- |
| `Tool` | Tool Card、普通调用、流式调用和上下文调用契约 |
| `ToolCard`、`ToolSessionChannel`、`DEFAULT_TOOL_TIMEOUT` | Tool 元数据、会话通道和默认超时 |
| `ToolInfo`、`McpToolInfo` | 提供给模型或 MCP 的工具描述 |
| `ToolExecutionContext` | Tool 调用的 Session、身份、取消和工作区上下文 |
| `Cancellation`、`EventSink`、`ExecutionBackend` | 取消、事件输出和执行后端接口 |
| `RunIdentity`、`RuntimeEvent`、`WorkspaceBinding` | 运行标识、结构化事件和工作区绑定 |

## struct ToolCard

```rust
pub fn new(id: &str, name: &str, description: &str) -> Self;
pub fn with_params(self, params: serde_json::Value) -> Self;
pub fn with_timeout_ms(self, timeout_ms: u64) -> Self;
pub fn tool_info(&self) -> ToolInfo;
```

`with_parallel_safe(false)` 让 [ReAct](../agents/agent.md#reactconfig) 单独执行该工具。`is_parallel_safe()` 先读 `parallel_safe`，再读 `properties["parallel_safe"]`，缺省为 `true`。`resource_key()` 返回 `properties["resource_key"]` 中的非空字符串，同资源调用按顺序执行。旧 JSON 可省略 `parallel_safe`，Rust 结构体字面量需补 `parallel_safe: None`。另见 [Python ToolCard](../../py/tool/tool_card.md)。

启用并行执行且工具卡没有静态键时，ReAct 会调用 `AbilityManager::tool_resource_key(&ToolCall)`。默认返回 `Ok(None)`。宿主可按参数返回 `Ok(Some(key))`，解析失败时返回 `BaseError` 停止派发。回调改写工具名或参数后，调度器会按最终调用重新解析资源。Python 绑定使用此接口对文件工具的路径做归一化。

## trait Tool

```rust
fn card(&self) -> &ToolCard;
async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError>;
async fn invoke(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError>;
async fn invoke_as_stream(&self, inputs: serde_json::Value)
    -> Vec<Result<serde_json::Value, BaseError>>;
```

**参数**：卡片使用 `id` 标识资源，`name` 作为工具调用名，`description` 描述能力，`params` 是输入 JSON Schema。调用输入和输出均为 JSON。

**实现与返回**：`Tool: Send + Sync`；实现方提供 `card` 和 `invoke_inner`，调用方使用 `invoke` 以应用统一超时。`invoke_as_stream` 等待完成后返回结果列表，调用方逐项处理 `Ok` / `Err`。

**默认行为与错误**：`timeout_ms` 为 `None` 时使用 `DEFAULT_TOOL_TIMEOUT`（600 秒），`Some(0)` 禁用超时。Tokio runtime 中超时返回 `ToolExecutionTimeout`；没有 Tokio runtime 时直接等待。默认 `invoke_with_context` / `invoke_with_channel` 转发至 `invoke`，默认 `cancel_with_context` 返回 `AgentTaskNotSupport`。

## 本地函数与 MCP

- `LocalFunction` 需要 `tools-local`，用于将 Rust handler 包装为 `Tool`。
- `McpClient`、`McpServerConfig`、`McpTool`、`McpToolCard`、`McpToolResult`、`create_client` 和 `StdioMcpClient` 需要 `tools-mcp`。
- MCP 任务能力包括 `McpTaskClient`、`McpTaskClientCapabilities`、`McpTaskState`、`McpTaskSupportMode`、`register_task_support` 和 `upgrade`。
- `tools-rest` 的 `service_api` 实现目前不是公开门面，不要从 `tools::service_api` 导入。

```rust
use openjiuwen_core::tools::{Tool, ToolCard, ToolExecutionContext};

fn tool_contract<T: Tool + ?Sized>(tool: &T, card: ToolCard, _ctx: &ToolExecutionContext) {
    let _ = (tool, card);
}
```

Tool 的输入输出是 JSON 边界；handler 应验证必填字段并返回 `BaseError`。`invoke_as_stream` 的每个列表元素独立表示成功或失败。MCP client 的连接、超时、认证头和 server 生命周期由调用方负责。

## 相关接口

- [function](function.README.md)：本地函数工具
- [mcp](mcp.README.md)：MCP 客户端、工具与任务
