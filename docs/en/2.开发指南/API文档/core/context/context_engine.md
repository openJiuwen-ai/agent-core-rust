# openjiuwen_core::context

[Module overview](../context.README.md)

Facade: `crates/core/src/context.rs`. This module manages messages, Tools, context windows, and processor chains per Session.

## Public API

| API | Purpose |
| --- | --- |
| `ContextEngine` | Create, cache, restore, save, and clear `ModelContext` values |
| `ContextEngineConfig` | Configure message count, token-budget metadata, and default windows |
| `ModelContext` | Append/read messages, set Tools, create windows, and compress context |
| `ContextProcessor` | Trait for custom context processing |
| `ProcessResult`, `ProcessorContext` | Processor output and execution context |
| `ProcessorSpec` | Declare processor type and JSON arguments |
| `ContextWindow`, `ContextStats` | Window messages and statistics |
| `ProcessorFactory`, `register_processor`, `has_processor` | Register and query processor factories |
| `OffloadCapableContext`, `StatefulContext` | Offloading and state-persistence contracts |
| `SessionHistoryLoader` | Load history from session storage |
| `TokenCounter` | Inject a model-specific token counter |

## struct ContextEngine

### new / set_processor_specs / create_context / get_context / update_context

```rust
pub fn new(config: ContextEngineConfig) -> Self;
pub fn set_processor_specs(&mut self, specs: Vec<ProcessorSpec>);
pub fn create_context(&mut self, session_id: &str) -> ModelContext;
pub fn get_context(&self, session_id: &str) -> Option<&ModelContext>;
pub fn update_context(&mut self, session_id: &str, context: ModelContext);
```

**Parameters**: `config` configures the engine; see [ContextEngineConfig](config.md) for fields and validation. `specs` supplies the processor chain for newly created contexts. `session_id` is the cache key.

**Returns and behavior**: `create_context` returns a clone, including on a cache hit. Write local message changes back with `update_context`. `get_context` borrows the cached value, or returns `None` if absent. `new` registers built-in processors; unknown processor types are logged and skipped during context creation.

## Basic flow

1. Create a `ContextEngine` with `ContextEngineConfig`.
2. Call `create_context` for a Session to get a `ModelContext`.
3. Append messages with `add_message` / `add_messages`, and supply Tool declarations when creating a window.
4. Call `get_context_window` for the model window; use `compress_context` to run compression processors when needed.
5. Write local changes back with `update_context` before `save_contexts`, then call `clear_context` when releasing it.

```rust
use openjiuwen_core::context::{ContextEngine, ContextEngineConfig, ModelContext};

fn create_context(session_id: &str) -> ModelContext {
    let mut engine = ContextEngine::new(ContextEngineConfig::default());
    engine.create_context(session_id)
}
```

The Session id is the `ContextEngine` cache key and must remain stable and unique. Async processors may call models or storage and need a Tokio runtime. Token counts are estimates for window budgeting, not provider billing data.

## Related references

- [ContextEngineConfig](config.md): Configuration fields, defaults, and validation
- [ModelContext](base.md): Messages, tools, and context windows
- [processors](processors.README.md): Processor contract and factory registration
