# openjiuwen_core::context::ModelContext

Maintains messages and tools for a session and builds model invocation windows. See [ContextEngineConfig](config.md) and [processors](processors.README.md).

Source: `crates/core/src/context/model_context.rs`.

## struct ModelContext

### new / add_message / add_messages / get_messages

```rust
pub fn new(session_id: &str, max_messages: u32) -> Self;
pub async fn add_message(&mut self, message: BaseMessage);
pub async fn add_messages(&mut self, messages: Vec<BaseMessage>) -> Vec<BaseMessage>;
pub fn get_messages(&self) -> &[BaseMessage];
```

**Parameters**: `session_id` identifies the session; `max_messages` is a positive message cap. Import `BaseMessage` from `openjiuwen_core::models`.

**Returns and behavior**: Enabled processors run before append. `add_messages` returns the transformed batch. Older messages are removed from the front when the cap is exceeded. `get_messages` borrows the current buffer.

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

**Parameters**: `system_messages` are prepended system messages; `tools` describes tools for this invocation. `window_size` and `dialogue_round` override configured limits; `None` uses configuration defaults. `kwargs` carries processor context.

**Returns**: A `ContextWindow` containing system messages, window messages, tools, and statistics. Slicing precedes processor execution and repair of orphaned leading Tool messages.

**Panics**: An explicit `Some(0)` for either window size or round count triggers an assertion.

### compress_context

```rust
pub async fn compress_context(
    &mut self,
    processor_types: Option<&[String]>,
    _kwargs: &mut HashMap<String, serde_json::Value>,
) -> String;
```

**Returns**: `"compressed"` when processor events report message changes, otherwise `"noop"`. `_kwargs` is currently unused. The result is a status string.

**Example (snippet, requires a Tokio runtime)**:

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

[Back to context overview](../context.README.md)
