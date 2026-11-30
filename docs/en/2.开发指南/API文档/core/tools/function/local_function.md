# openjiuwen_core::tools::LocalFunction

Wraps a Rust closure as a `Tool`. Requires `tools-local`. See [Tool](../tool.md) for cards and common invocation behavior.

Source: `crates/core/src/tools/function.rs`.

## struct LocalFunction

### new

```rust
pub fn new(
    card: ToolCard,
    handler: impl Fn(serde_json::Value) -> Result<serde_json::Value, BaseError>
        + Send + Sync + 'static,
) -> Self;
```

**Parameters**: `card` declares the name and input schema. `handler` accepts formatted JSON input and returns JSON or `BaseError`.

**Returns**: A local function implementing `Tool`. With a Tokio runtime, the synchronous handler runs in the `spawn_blocking` thread pool; without a runtime, it runs inline. A blocking handler that has already started may continue after the caller times out.

### new_with_context

Accepts a handler with two JSON arguments: `inputs` and per-call `kwargs`. The current implementation passes `serde_json::Value::Null` as `kwargs`; it does not automatically pass `ToolExecutionContext`.

### Invocation and errors

Call through `Tool::invoke` to retain the timeout wrapper. Inputs are formatted and validated against `ToolCard.input_params`. Streaming requires the handler to return a JSON array, with one result per element; other result types produce `ToolStreamNotSupported`.

**Example (snippet, requires a Tokio runtime)**:

```rust
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::tools::{LocalFunction, Tool, ToolCard};

async fn echo() -> Result<serde_json::Value, BaseError> {
    let tool = LocalFunction::new(ToolCard::new("echo", "echo", "Echo JSON"), Ok);
    tool.invoke(serde_json::json!({"message": "hello"})).await
}
```

[Back to function overview](../function.README.md)
