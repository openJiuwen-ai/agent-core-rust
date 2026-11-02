# OpenJiuwen Rust API 文档

## 模块入口

| 使用目标 | 接口文档 |
| --- | --- |
| Agent、配置、执行器和注册表 | [agents](core/agents.README.md)、[agent_registry](core/agents/agent_registry.md) |
| 运行入口和资源注册 | [Runner](core/runner/runner.md)、[ResourceMgr](core/runner/resource_manager/resource_manager.md) |
| 模型、消息和 Prompt | [models](core/models.README.md) |
| 上下文和会话 | [context](core/context.README.md)、[session](core/session.README.md) |
| 任务、事件和调度 | [controller](core/controller.README.md) |
| Tool 与 MCP | [tools](core/tools.README.md) |
| 生命周期回调和记忆 Rail | [rail](core/agents/rail.README.md) |
| 双工 Agent 与远程访问 | [duplexagent](core/duplexagent.README.md)、[remote_agent_access](core/remote_agent_access.README.md)、[a2a](core/a2a.README.md) |
| 记忆和存储 | [memory](core/memory.README.md)、[store](core/store.README.md)、[LongTermMemory](core/memory/long_term_memory.md) |
| 多 Agent、Workflow 及其他模块 | [完整模块导航](core.README.md#模块导航) |


以上名称对应原生 Rust。Java/JNI 的类名和生命周期约定见 [Java/JNI API](<OpenJiuwen Rust API (JNI) 文档.md>)，不能直接按 Rust 类型改名。

依赖配置、Rustdoc 校验命令和 feature 条件见 [core 总览](core.README.md#使用前提)。
