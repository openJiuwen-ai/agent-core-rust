# openjiuwen_core::context — processors

通过公开 trait 和工厂扩展处理链；引擎在创建上下文时根据 `ProcessorSpec` 装配实例。

源码：`crates/core/src/context/processor/base.rs; crates/core/src/context/context_engine.rs`。

## trait ContextProcessor

`ContextProcessor: Send + Sync`。实现 `processor_type(&self) -> &str` 声明注册类型。其余钩子有默认实现：

| 钩子 | 默认行为 |
| --- | --- |
| `trigger_add_messages` | `false`，不处理追加消息 |
| `on_add_messages` | 原样返回输入批次 |
| `trigger_get_context_window` | `false`，不处理窗口 |
| `on_get_context_window` | 原样返回窗口 |
| `save_state` / `load_state` | 空状态 / 不修改状态 |

## ProcessResult / ProcessorContext

`ProcessResult.messages` 与 `context_window` 为可选替换结果，均为 `None` 时不替换。`ProcessorContext` 提供消息读写、会话 id、工作目录和可选卸载能力。异步钩子返回 `ProcessResult`，没有独立 `Result` 错误通道。

## register_processor / has_processor

```rust
pub type ProcessorFactory = Arc<
    dyn Fn(serde_json::Value) -> Box<dyn ContextProcessor + Send> + Send + Sync
>;
pub fn register_processor(processor_type: &str, factory: ProcessorFactory);
pub fn has_processor(processor_type: &str) -> bool;
```

**参数**：类型名与 `ProcessorSpec.processor_type` 一致；工厂接收 JSON 配置并返回新实例。

**行为**：注册表为进程级共享；重复注册覆盖同名工厂。引擎创建上下文时，对未注册类型记录警告并跳过。注册表锁中毒会触发 panic。

## ProcessorSpec

`ProcessorSpec::new(processor_type, config)` 保存类型名和 JSON 配置。使用 `ContextEngine::set_processor_specs` 设置后续新建上下文的处理链，不追溯修改已创建上下文。

**样例（片段）**：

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

[返回 processors 总览](../processors.README.md)
