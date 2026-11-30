# openjiuwen_core::tools::LocalFunction

将 Rust 闭包封装为 `Tool`；需要 `tools-local` feature。工具卡片与通用调用约定见 [Tool](../tool.md)。

源码：`crates/core/src/tools/function.rs`。

## struct LocalFunction

### new

```rust
pub fn new(
    card: ToolCard,
    handler: impl Fn(serde_json::Value) -> Result<serde_json::Value, BaseError>
        + Send + Sync + 'static,
) -> Self;
```

**参数**：`card` 声明名称和输入 Schema；`handler` 接收格式化后的 JSON 输入，返回 JSON 或 `BaseError`。

**返回**：实现 `Tool` 的本地函数。有 Tokio runtime 时，同步 handler 在 `spawn_blocking` 线程池中执行；没有 runtime 时就地执行。超时结束等待时，已经开始的阻塞 handler 仍可能继续运行。

### new_with_context

接受两个 JSON 参数的 handler：`inputs` 和调用扩展参数 `kwargs`。当前实现传给 `kwargs` 的值为 `serde_json::Value::Null`，不会自动传入 `ToolExecutionContext`。

### 调用与错误

通过 `Tool::invoke` 调用以保留通用超时包装。输入按 `ToolCard.input_params` 格式化与校验。流式调用要求 handler 返回 JSON 数组，每个数组元素对应一个结果项；其他结果类型产生 `ToolStreamNotSupported`。

**样例（片段，需要 Tokio runtime）**：

```rust
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::tools::{LocalFunction, Tool, ToolCard};

async fn echo() -> Result<serde_json::Value, BaseError> {
    let tool = LocalFunction::new(ToolCard::new("echo", "echo", "Echo JSON"), Ok);
    tool.invoke(serde_json::json!({"message": "hello"})).await
}
```

[返回 function 总览](../function.README.md)
