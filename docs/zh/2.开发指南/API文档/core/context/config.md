# openjiuwen_core::context::ContextEngineConfig

上下文引擎配置；由 [ContextEngine](context_engine.md) 和 [ModelContext](base.md) 使用。

源码：`crates/core/src/context/context_engine_config.rs`。

## struct ContextEngineConfig

| 字段 | 类型 | 默认值 / 含义 |
| --- | --- | --- |
| `max_context_message_num` | `u32` | `200`，消息缓存上限 |
| `default_window_round_num` | `Option<u32>` | `Some(10)`；`None` 不按轮次截取 |
| `default_window_message_num` | `Option<u32>` | `None`，不按消息数截取窗口 |
| `enable_reload` | `bool` | `false`，是否添加卸载消息召回提示 |
| `enable_kv_cache_release` | `bool` | `false`，配置标志；当前窗口路径未执行 KV cache 释放 |
| `enable_tiktoken_counter` | `bool` | `false`，兼容配置标志，当前未接入 tiktoken |
| `context_window_tokens` | `Option<u32>` | `None`，窗口 Token 预算元数据 |
| `model_name` | `Option<String>` | `None`，默认模型名称 |
| `model_context_window_tokens` | `Option<HashMap<String, u32>>` | `None`，按模型声明窗口 Token 数 |

### new / validate

```rust
pub fn new() -> Self;
pub fn validate(&self) -> Result<(), String>;
```

**返回**：`new()` 与 `Default::default()` 返回相同默认配置。`validate()` 成功返回 `Ok(())`。

**错误**：`max_context_message_num == 0`，或 `default_window_message_num`、`default_window_round_num`、`context_window_tokens` 为 `Some(0)` 时返回错误字符串。构造引擎前应显式调用校验。

**样例（片段）**：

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

[返回 context 总览](../context.README.md)
