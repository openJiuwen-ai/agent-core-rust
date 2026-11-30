# openjiuwen_core::context

[模块总览](../context.README.md)

源码门面：`crates/core/src/context.rs`。该模块负责按 Session 管理消息、Tool、上下文窗口和处理器链。

## 公开 API

| API | 用途 |
| --- | --- |
| `ContextEngine` | 创建、缓存、恢复、保存和清理 `ModelContext` |
| `ContextEngineConfig` | 配置消息数、Token 预算元数据和默认窗口 |
| `ModelContext` | 追加/读取消息、设置 Tool、生成窗口和执行压缩 |
| `ContextProcessor` | 自定义上下文处理策略的 trait |
| `ProcessResult`、`ProcessorContext` | 处理器返回值和执行上下文 |
| `ProcessorSpec` | 声明处理器类型和 JSON 参数 |
| `ContextWindow`、`ContextStats` | 窗口消息及统计信息 |
| `ProcessorFactory`、`register_processor`、`has_processor` | 注册和查询处理器工厂 |
| `OffloadCapableContext`、`StatefulContext` | 处理器卸载和状态持久化契约 |
| `SessionHistoryLoader` | 从会话存储加载历史消息 |
| `TokenCounter` | 注入模型对应的 Token 计数实现 |

## struct ContextEngine

### new / set_processor_specs / create_context / get_context / update_context

```rust
pub fn new(config: ContextEngineConfig) -> Self;
pub fn set_processor_specs(&mut self, specs: Vec<ProcessorSpec>);
pub fn create_context(&mut self, session_id: &str) -> ModelContext;
pub fn get_context(&self, session_id: &str) -> Option<&ModelContext>;
pub fn update_context(&mut self, session_id: &str, context: ModelContext);
```

**参数**：`config` 为引擎配置，字段和校验见 [ContextEngineConfig](config.md)；`specs` 为后续新建上下文的处理器链；`session_id` 是缓存键。

**返回与行为**：`create_context` 返回上下文的克隆，命中缓存时也返回克隆；本地追加消息后应通过 `update_context` 写回。`get_context` 借用引擎缓存，未找到时返回 `None`。`new` 注册内置处理器；未注册的处理器类型在创建上下文时记录警告并跳过。

## 基本流程

1. 用 `ContextEngineConfig` 创建 `ContextEngine`。
2. 为 Session 调用 `create_context`，得到 `ModelContext`。
3. 通过 `add_message` / `add_messages` 写入消息，在生成窗口时传入 Tool 声明。
4. 调用 `get_context_window` 获取模型窗口；需要时用 `compress_context` 主动运行压缩处理器。
5. 将本地修改通过 `update_context` 写回引擎后调用 `save_contexts`，释放时调用 `clear_context`。

```rust
use openjiuwen_core::context::{ContextEngine, ContextEngineConfig, ModelContext};

fn create_context(session_id: &str) -> ModelContext {
    let mut engine = ContextEngine::new(ContextEngineConfig::default());
    engine.create_context(session_id)
}
```

`ContextEngine` 的 Session id 是缓存键，调用方必须保持其稳定且唯一。处理器的异步方法可能执行模型调用或存储 I/O，调用时需要 Tokio runtime；Token 计数器的估算结果只用于窗口预算，不应当作 Provider 的最终计费数据。

## 相关接口

- [ContextEngineConfig](config.md)：配置字段、默认值与校验
- [ModelContext](base.md)：消息、Tool 与上下文窗口
- [processors](processors.README.md)：处理器契约与工厂注册
