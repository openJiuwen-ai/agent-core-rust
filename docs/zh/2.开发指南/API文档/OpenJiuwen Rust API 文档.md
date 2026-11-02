# OpenJiuwen Rust API 文档

原生 Rust API 已按 Python API 文档的组织形式拆分到 [core 模块 API](core.README.md)：模块总览为 `core/<模块>.README.md`，具体接口位于同名目录。`core` 是文档分组名，Rust 导入仍使用 `openjiuwen_core::...`。

本页保留旧入口和路径迁移索引。当前签名、参数、返回值、错误、feature 和可编译示例统一维护在模块页；[源码位置索引](<OpenJiuwen Rust API 对外接口完整索引.md>)用于定位实现，不代表实现目录都公开。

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
| 记忆和存储 | [memory](core/memory.README.md)、[store](core/store.README.md)、[LongTermMemory](LongTermMemory.md) |
| 多 Agent、Workflow 及其他模块 | [完整模块导航](core.README.md#模块导航) |

## 旧路径迁移

| 旧路径或名称 | 当前公开入口 | 兼容性与条件 |
| --- | --- | --- |
| `agents::ReActAgentConfig` | `agents::ReActConfig` | 旧名保留为 deprecated 别名；JSON 字段不变 |
| `controller::ReactTaskExecutor` | `agents::ReactTaskExecutor` | 旧路径已移除；需要同时启用 `react_agent` 和 `controller` |
| `duplexagent::agent_registry` 中的 ReAct / Controller 函数 | `agents::agent_registry` | 条目分别需要 `react_agent` / `controller_agent`；Duplex 函数保留原路径 |
| `agents::rail::AgentRef::as_controller_agent()` | `is_controller_agent() -> bool` | 旧方法已移除，自定义实现需更新 |
| `single_agent::*` | `agents::*` | 共享契约与实现目录私有，以门面列出的导出项为准 |
| `foundation::llm::*` | `models::*` | 使用 models 根门面选择性导出 |
| `foundation::tool::*` | `tools::*`、`tools::mcp::*` | MCP 需要 `tools-mcp` |
| `context_engine::*` | `context::*` | 使用公开上下文类型和处理器契约 |
| `runner::runner::{Runner, AgentRef}`、`runner::resource::ResourceMgr` | `runner::{Runner, AgentRef, ResourceMgr}` | 子模块为内部实现 |
| `session::session::Session` | `session::Session` | 使用 session 根门面 |
| `controller::modules::*` | `controller::*` | 使用 Controller 根门面导出的执行契约 |

以上名称对应原生 Rust。Java/JNI 的类名和生命周期约定见 [Java/JNI API](<OpenJiuwen Rust API (JNI) 文档.md>)，不能直接按 Rust 类型改名。

依赖配置、Rustdoc 校验命令和 feature 条件见 [core 总览](core.README.md#使用前提)。
