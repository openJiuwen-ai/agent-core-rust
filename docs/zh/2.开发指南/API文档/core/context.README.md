# context

源码门面：`crates/core/src/context.rs`。该模块负责按 Session 管理消息、Tool、上下文窗口和处理器链。

**feature**：始终存在

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [ContextEngine / SessionHistoryLoader](context/context_engine.md) | 模块核心接口、使用约束和样例 |
| [ContextEngineConfig](context/config.md) | 配置字段、默认值与校验 |
| [ModelContext](context/base.md) | 消息、Tool 与上下文窗口 |
| [processors](context/processors.README.md) | 处理器契约与工厂注册 |

[返回 core 总览](../core.README.md)
