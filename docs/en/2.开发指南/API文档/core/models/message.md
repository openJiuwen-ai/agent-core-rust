# openjiuwen_core::models — messages

Model inputs, complete outputs, and streaming chunks. Import all types through the `openjiuwen_core::models` root facade.

Source: `crates/core/src/models/message.rs; crates/core/src/models/chunk.rs`.

## struct BaseMessage

The common message has `role`, JSON `content`, and optional `name`, `tool_call_id`, `tool_calls`, `reasoning_content`, and `metadata`. `content_str()` returns text for string content and JSON text otherwise.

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

**Parameters**: Text is UTF-8. Multimodal `parts` depend on the provider format. A Tool result should carry the `tool_call_id` from the model-generated `ToolCall`.

**Returns**: The concrete message type. Construction performs no network requests. There is currently no `From`/`Into` implementation for conversion to `BaseMessage`; construct it explicitly from the fields.

## struct AssistantMessageChunk

`Model::stream` yields `Result<AssistantMessageChunk, BaseError>` increments. Preserve Tool call indexes and ids and handle failures during iteration. One chunk does not represent the complete response.

**Example (snippet)**:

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

[Back to models overview](../models.README.md)
