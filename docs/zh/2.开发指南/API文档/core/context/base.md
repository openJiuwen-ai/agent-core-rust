# openjiuwen_core::context::ModelContext

维护单个会话的消息和 Tool，并生成模型调用窗口。配置见 [ContextEngineConfig](config.md)，处理器见 [processors](processors.README.md)。

源码：`crates/core/src/context/model_context.rs`。

## struct ModelContext

### new / add_message / add_messages / get_messages

```rust
pub fn new(session_id: &str, max_messages: u32) -> Self;
pub async fn add_message(&mut self, message: BaseMessage);
pub async fn add_messages(&mut self, messages: Vec<BaseMessage>) -> Vec<BaseMessage>;
pub fn get_messages(&self) -> &[BaseMessage];
```

**参数**：`session_id` 是会话关联键；`max_messages` 为正数消息上限；消息使用 `openjiuwen_core::models::BaseMessage`。

**返回及行为**：追加前运行已启用的处理器；`add_messages` 返回处理后的追加批次。缓存超过上限时从头部移除旧消息。`get_messages` 借用当前缓存。

### get_context_window

```rust
pub async fn get_context_window(
    &mut self,
    system_messages: Vec<BaseMessage>,
    tools: Vec<ToolInfo>,
    window_size: Option<u32>,
    dialogue_round: Option<u32>,
    kwargs: &mut HashMap<String, serde_json::Value>,
) -> ContextWindow;
```

**参数**：`system_messages` 为前置系统消息，`tools` 为本次模型调用的工具声明；`window_size` 和 `dialogue_round` 覆盖默认窗口限制，`None` 使用配置值；`kwargs` 为处理器附加上下文。

**返回**：包含系统消息、窗口消息、Tool 和统计的 `ContextWindow`。先按轮次和消息数截取，再运行窗口处理器并修复开头的孤立 Tool 消息。

**Panic**：显式传入 `Some(0)` 的窗口大小或轮次数会触发断言。

### compress_context

```rust
pub async fn compress_context(
    &mut self,
    processor_types: Option<&[String]>,
    _kwargs: &mut HashMap<String, serde_json::Value>,
) -> String;
```

**返回**：处理器事件报告消息修改时返回 `"compressed"`，否则返回 `"noop"`。当前 `_kwargs` 未使用。此方法不返回压缩文本。

**样例（片段，需要 Tokio runtime）**：

```rust
use openjiuwen_core::context::ModelContext;
use openjiuwen_core::models::BaseMessage;

async fn append() -> ModelContext {
    let mut context = ModelContext::new("session-1", 200);
    context.add_message(BaseMessage {
        role: "user".to_owned(),
        content: serde_json::json!("hello"),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }).await;
    context
}
```

[返回 context 总览](../context.README.md)
