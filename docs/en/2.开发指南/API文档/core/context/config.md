# openjiuwen_core::context::ContextEngineConfig

Context engine configuration used by [ContextEngine](context_engine.md) and [ModelContext](base.md).

Source: `crates/core/src/context/context_engine_config.rs`.

## struct ContextEngineConfig

| Field | Type | Default / meaning |
| --- | --- | --- |
| `max_context_message_num` | `u32` | `200`, message buffer cap |
| `default_window_round_num` | `Option<u32>` | `Some(10)`; `None` disables round slicing |
| `default_window_message_num` | `Option<u32>` | `None`, no message-count window slice |
| `enable_reload` | `bool` | `false`, include an offloaded-message recall prompt |
| `enable_kv_cache_release` | `bool` | `false`, a configuration flag; window creation does not currently release KV cache |
| `enable_tiktoken_counter` | `bool` | `false`, a compatibility flag; no tiktoken implementation is wired |
| `context_window_tokens` | `Option<u32>` | `None`, window token-budget metadata |
| `model_name` | `Option<String>` | `None`, default model name |
| `model_context_window_tokens` | `Option<HashMap<String, u32>>` | `None`, per-model context token limits |

### new / validate

```rust
pub fn new() -> Self;
pub fn validate(&self) -> Result<(), String>;
```

**Returns**: `new()` and `Default::default()` produce the same defaults. `validate()` returns `Ok(())` on success.

**Errors**: Returns a string when `max_context_message_num` is zero, or when `default_window_message_num`, `default_window_round_num`, or `context_window_tokens` is `Some(0)`. Validate explicitly before creating an engine.

**Example (snippet)**:

```rust
use openjiuwen_core::context::ContextEngineConfig;

fn config() -> Result<ContextEngineConfig, String> {
    let config = ContextEngineConfig {
        default_window_message_num: Some(40),
        ..ContextEngineConfig::default()
    };
    config.validate()?;
    Ok(config)
}
```

[Back to context overview](../context.README.md)
