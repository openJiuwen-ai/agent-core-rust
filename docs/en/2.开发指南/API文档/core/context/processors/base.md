# openjiuwen_core::context — processors

Extend processor chains through public traits and factories. The engine creates instances from `ProcessorSpec` when creating a context.

Source: `crates/core/src/context/processor/base.rs; crates/core/src/context/context_engine.rs`.

## trait ContextProcessor

`ContextProcessor: Send + Sync`. Implement `processor_type(&self) -> &str` to declare the registered type. Other hooks have defaults:

| Hook | Default behavior |
| --- | --- |
| `trigger_add_messages` | `false`, skip append processing |
| `on_add_messages` | Return the original batch |
| `trigger_get_context_window` | `false`, skip window processing |
| `on_get_context_window` | Return the original window |
| `save_state` / `load_state` | Empty state / no state changes |

## ProcessResult / ProcessorContext

`ProcessResult.messages` and `context_window` are optional replacements. Both `None` means no replacement. `ProcessorContext` provides message access, session id, workspace, and optional offload capability. Async hooks return `ProcessResult` without a separate `Result` error channel.

## register_processor / has_processor

```rust
pub type ProcessorFactory = Arc<
    dyn Fn(serde_json::Value) -> Box<dyn ContextProcessor + Send> + Send + Sync
>;
pub fn register_processor(processor_type: &str, factory: ProcessorFactory);
pub fn has_processor(processor_type: &str) -> bool;
```

**Parameters**: The name matches `ProcessorSpec.processor_type`. A factory accepts JSON configuration and returns a fresh instance.

**Behavior**: The registry is process-wide. Registration replaces an existing factory with the same name. Context creation logs a warning and skips unknown types. A poisoned registry lock causes a panic.

## ProcessorSpec

`ProcessorSpec::new(processor_type, config)` stores a type name and JSON configuration. `ContextEngine::set_processor_specs` selects the chain for contexts created later; it does not update existing contexts.

**Example (snippet)**:

```rust
use std::sync::Arc;
use openjiuwen_core::context::{
    ContextEngine, ContextEngineConfig, ContextProcessor, ProcessorSpec, register_processor,
};

struct PassThrough;
impl ContextProcessor for PassThrough {
    fn processor_type(&self) -> &str { "app-pass-through" }
}

fn engine() -> ContextEngine {
    register_processor("app-pass-through", Arc::new(|_| Box::new(PassThrough)));
    let mut engine = ContextEngine::new(ContextEngineConfig::default());
    engine.set_processor_specs(vec![ProcessorSpec::new(
        "app-pass-through", serde_json::Value::Null,
    )]);
    engine
}
```

[Back to processors overview](../processors.README.md)
