# processors

上下文处理器的公开契约和注册接口。该目录是文档分组，导入使用 `openjiuwen_core::context::{...}`。

源码：`crates/core/src/context.rs`。

| 类型 / 函数 | 说明 |
| --- | --- |
| [ContextProcessor](processors/base.md#trait-contextprocessor) | 消息追加与窗口生成钩子 |
| [ProcessResult / ProcessorContext](processors/base.md#processresult--processorcontext) | 处理结果与上下文访问 |
| [ProcessorFactory / register_processor / has_processor](processors/base.md#register_processor--has_processor) | 工厂注册表 |
| [ProcessorSpec](processors/base.md#processorspec) | 处理器类型与 JSON 配置 |

[返回 context 总览](../context.README.md)
