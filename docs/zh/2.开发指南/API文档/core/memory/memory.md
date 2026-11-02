# openjiuwen_core::memory

[模块总览](../memory.README.md)

源码门面：`crates/core/src/memory.rs`。记忆模块是存储 SPI 和 Agent/Workflow 能力之间的编排层，公开子模块按后端能力拆分。

## 子模块与 feature

| 路径 | 能力 | feature |
| --- | --- | --- |
| `memory::long_term` | `LongTermMemory`、Builder、消息/记忆操作和配置 | `memory-longterm` |
| `memory::graph` | 图记忆、实体/关系抽取和图检索 | `memory-graph` |
| `memory::lite` | 轻量本地记忆实现 | `memory-lite` |
| `memory::external` | 外部 MemoryProvider、事件和注入协议 | `memory-external` |
| `memory::dreaming` | 后台 dreaming / 记忆整理能力 | `memory-dreaming` |
| `memory::errors` | 记忆专用错误 | 始终存在 |
| `memory::long_term_memory_contract` | LongTermMemory 的构建契约和边界类型 | 始终存在 |
| `memory::memory_events` | 记忆生命周期事件 | 始终存在 |

## LongTermMemory

通过 `LongTermMemory::builder()` 注入 KV、`BaseMemoryIndex`、模型、消息存储、Embedding 和配置；这些存储类型从 `openjiuwen_core::store` 选择性导入。写入、检索、更新和删除操作均为异步，调用方需要处理 `BaseError` 并自行决定 scope/用户标识。

```rust
fn memory_type() -> Option<openjiuwen_core::memory::long_term::LongTermMemory> {
    None
}
```

完整装配示例和方法清单见 [LongTermMemory 接口](long_term_memory.md)。`agents::MemoryRail` 需要 `memory-external`，`agents::ReActAgentMemoryRail` 需要 `memory-longterm`；两者通过 Rail 契约接入 Agent 生命周期，见 [Rail 接口](../agents/rail/rail.md)。

ReAct 长期记忆 Rail 在召回失败时跳过失败部分并继续当前轮次，写入错误可通过等待后台任务获取；具体降级与 Prompt 数据边界见 [Memory rails](../agents/rail/rail.md#memory-rails)。这不改变本模块直接调用的返回值与错误处理方式。

## 边界

记忆引擎不拥有业务数据库连接的全局生命周期；Builder 注入的 Store、Model 和索引必须在使用期间保持可用。`memory-external-openjiuwen` 用于 OpenJiuwen 外部插件适配，动态库加载还需要 `plugin` feature。
