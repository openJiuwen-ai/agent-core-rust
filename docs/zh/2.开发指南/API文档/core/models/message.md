# openjiuwen_core::models — messages

模型输入、完整输出和流式分块。所有类型通过 `openjiuwen_core::models` 根门面导入。

源码：`crates/core/src/models/message.rs; crates/core/src/models/chunk.rs`。

## struct BaseMessage

公共消息结构包含 `role`、JSON `content`，以及可选的 `name`、`tool_call_id`、`tool_calls`、`reasoning_content`、`metadata`。`content_str()` 在内容为字符串时返回文本，否则返回 JSON 字符串。

## UserMessage / AssistantMessage / ToolMessage

```rust
// UserMessage
pub fn new(content: &str) -> Self;
pub fn multimodal(parts: Vec<serde_json::Value>) -> Self;

// AssistantMessage
pub fn new(content: &str) -> Self;
pub fn with_tool_calls(content: &str, tool_calls: Vec<ToolCall>) -> Self;
pub fn has_tool_calls(&self) -> bool;

// ToolMessage
pub fn new(tool_call_id: &str, content: &str) -> Self;
```

**参数**：文本内容为 UTF-8；多模态 `parts` 的结构取决于 Provider；Tool 结果的 `tool_call_id` 应关联模型生成的 `ToolCall`。

**返回**：各自的具体消息类型。构造本身不发起网络请求。当前没有到 `BaseMessage` 的 `From`/`Into` 实现，需要按字段显式构造。

## struct AssistantMessageChunk

`Model::stream` 按 `Result<AssistantMessageChunk, BaseError>` 交付增量。调用方应保留 Tool call 的索引与 id，并处理流中途失败；单个分块不代表完整回复。

**样例（片段）**：

```rust
use openjiuwen_core::models::{BaseMessage, UserMessage};

fn messages() -> Vec<BaseMessage> {
    let user = UserMessage::new("hello");
    vec![BaseMessage {
        role: user.role,
        content: user.content,
        name: user.name,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: user.metadata,
    }]
}
```

[返回 models 总览](../models.README.md)
