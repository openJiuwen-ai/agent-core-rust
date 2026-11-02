# controller

源码门面：`crates/core/src/controller/mod.rs`。Controller 将输入事件转换为任务，选择 `TaskExecutor`，并通过调度器输出普通或流式结果。

**feature**：任务、事件、输出数据与配置始终可用；任务执行、调度、任务管理和事件队列需要 `controller`。`controller_agent`、`duplex_agent` 会自动启用该 feature，独立 `react_agent` 不会。各接口的要求见下方接口文档。

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [Task / TaskExecutor / TaskScheduler](controller/controller.md) | 模块核心接口、使用约束和样例 |

[返回 core 总览](../core.README.md)
