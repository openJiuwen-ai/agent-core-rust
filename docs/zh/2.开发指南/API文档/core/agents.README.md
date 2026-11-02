# agents

源码门面：`crates/core/src/agents.rs`；实现分布在私有的 `agent_base/`、`react_agent/`、`controller_agent/` 和 `skills/`。外部 Rust 代码统一使用 `openjiuwen_core::agents`。

**feature**：`agents`、`ReActConfig`、共享契约和 `agents::skills` 始终存在；`ReActAgent`、`runtime` 需要 `react_agent`；`ReactTaskExecutor` 需要同时启用 `react_agent` 和 `controller`；`ControllerAgent` 需要 `controller_agent`；注册表条目随对应 Agent feature，记忆 Rail 随对应 memory feature。独立使用 ReActAgent 不会启用 Controller 运行时。

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [BaseAgent / ReActAgent / AgentCard](agents/agent.md) | 模块核心接口、使用约束和样例 |
| [agent_registry](agents/agent_registry.md) | ReAct / Controller Agent 注册与移除 |
| [rail](agents/rail.README.md) | 生命周期回调 |

[返回 core 总览](../core.README.md)
