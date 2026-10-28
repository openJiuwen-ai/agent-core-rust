# 移除内置 tiktoken-rs 后的迁移

Core 不再依赖 tiktoken-rs，也不再内置 BPE 分词和词表缓存。
删除了 Cargo feature `tokenizer-tiktoken`、`BpeTokenCounter` 和
`ReactRuntimeConfig::for_model`。下游 manifest 若显式启用了该 feature，需一并移除。

## 使用默认预算

`ReactRuntimeConfig::default()` 继续使用原有的 `ByteTokenCounter`，按消息和
工具 schema 的 JSON 序列化字节数估算，再加上输出预留。默认行为不变。
该估算不等同于模型实际 token 数或计费 usage；原先使用 BPE 的调用方改用默认值后，
可能更早触发上下文裁剪或超预算失败，也不能保证覆盖所有供应商的特殊计费规则。

## 注入模型计数器

需要按模型计数的调用方实现现通过 `context::TokenCounter` 公开导出的 trait，
再使用新构造器：

```rust
use std::sync::Arc;
use openjiuwen_core::{
    context::TokenCounter,
    agents::runtime::{react::ReactRuntimeConfig, Result},
};

fn config_for_model(counter: Arc<dyn TokenCounter>) -> Result<ReactRuntimeConfig> {
    ReactRuntimeConfig::with_counter(counter, 128_000, 4_096)
}
```

计数器由调用方持有并可共享。运行时将 agent 当前配置的模型名传给计数器；
`count_messages` 和 `count_tools` 需覆盖完整消息字段、工具定义及供应商的 framing
开销，而非仅统计可见文本。输出预留必须大于零且小于上下文上限。

已有的 Rust/Java `ContextEngineConfig.enable_tiktoken_counter` 字段继续保留，
用于配置和序列化兼容；该字段原本就不选择运行时计数器，设置它不会启用 BPE。
