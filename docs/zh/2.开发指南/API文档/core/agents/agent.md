# openjiuwen_core::agents

[模块总览](../agents.README.md)

源码门面：`crates/core/src/agents.rs`；共享契约、ReAct 实现和 Controller Agent 实现分别位于私有目录 `agent_base/`、`react_agent/`、`controller_agent/`。外部 Rust 代码统一使用 `openjiuwen_core::agents`。

## 核心类型

| API | 用途 |
| --- | --- |
| `BaseAgent` | Agent 的调用、流式调用和资源释放契约；自定义 Agent 时实现此 trait |
| `ReActConfig` | 模型、Prompt、上下文和迭代配置；始终公开 |
| `ReActAgent` | 内置 ReAct Agent；需要 `react_agent` |
| `ReactTaskExecutor` | 将 ReAct 调用接入 Controller 的 `TaskExecutor`；需要同时启用 `react_agent` 和 `controller` |
| `AgentCard` | Agent id、名称、描述以及输入输出声明 |
| `AbilityManager` / `BaseAbilityManager` / `Ability` | 注册、解析和执行 Tool 或 Agent 能力 |
| `AgentResult`、`Artifact`、`Part` | Agent 结果及其多媒体/结构化内容 |
| `ControllerAgent` | 将 Controller 任务执行能力包装成 Agent；需要 `controller_agent` |
| `AgentCallback` / `AgentCallbackManager` | 管理回调实现和生命周期事件 |
| `PromptMode`、`PromptSection`、`SystemPromptBuilder` | 组合 System Prompt |
| `InterruptRequest`、`ToolCallInterruptRequest` 等 | 表达 Tool 或 Agent 的中断请求 |

## 分组门面

- `agents::rail`：`AgentRail`、`AgentCallbackContext`、`AgentCallbackEvent`、`RailExecutor`、`RailOutcome`、重试和强制结束请求。
- `agents::skills`：`Skill`、`SkillManager`、`SkillUtil`、`GitHubTree`，始终公开。
- `agents::runtime`：可恢复 ReAct runtime、Tool 决策、交互请求、执行快照、会话存储和预算类型；需要 `react_agent`。
- `agents::agent_registry`：ReAct / Controller Agent 的进程内注册表，条目分别需要 `react_agent` / `controller_agent`，见[注册表接口](agent_registry.md)。

`MemoryRail` 需要 `memory-external`；`ReActAgentMemoryRail` 需要 `memory-longterm`。这两个类型不存在于不含对应 feature 的构建中。

```rust
use openjiuwen_core::agents::{AgentCard, ReActConfig};
use openjiuwen_core::agents::rail::AgentRail;

fn describe(card: &AgentCard, _config: &ReActConfig) {
    println!("agent={:?}", card);
}

fn install_rail<T: AgentRail + 'static>(_rail: T) {}
```

## ReActConfig

`ReActConfig::new()` 与 `Default::default()` 的默认值一致：`model_provider="openai"`、`max_iterations=5`、`prompt_mode="full"`；模型名、密钥、地址和 Prompt 模板名为空，模板和处理器列表为空，其余可选配置为 `None`，上下文配置使用 `ContextEngineConfig::default()`。实际调用模型前应配置有效的模型连接和请求参数。

字段支持 serde 默认值，部分 JSON 配置可以反序列化。旧名 `ReActAgentConfig` 保留为带 `#[deprecated]` 的类型别名，JSON 字段名不因 Rust 类型改名而改变。新代码使用 `ReActConfig`；Java/JNI 的 `ReActAgentConfig` 类名以 Java 绑定为准。

## ReactTaskExecutor

需要同时启用 `react_agent` 和 `controller`。独立使用 ReActAgent 时无需此适配器；仅启用 `react_agent` 不会编译它，也不会启用 Controller 运行时。需要该适配器的消费方应在现有 `react_agent` 配置中显式增加 `controller`；默认 `full` 配置已包含两者。

公开路径为 `openjiuwen_core::agents::ReactTaskExecutor`，构造函数为 `new(card: AgentCard, react_config: ReActConfig, task_manager: Arc<AsyncTaskManager>) -> Self`，其中 `AsyncTaskManager` 从 `openjiuwen_core::controller` 导入。它为每个任务创建 ReAct Agent 和独立会话，输出任务完成或失败块；当前不支持暂停和取消。旧的 `controller::ReactTaskExecutor` 路径已移除。

## 生命周期约束

Agent 通常由 `runner::ResourceMgr` 持有并通过工厂创建；注册后应保持 `AgentCard` 的身份字段稳定。异步回调必须遵守 trait 的 `Send + Sync` 要求；同次调用内的扩展数据可使用 `InvocationContext`，跨轮次状态则通过 Session 或 runtime 的状态提供器保存。

## 旧路径

历史文档中的 `openjiuwen_core::single_agent::*` 以及 `foundation` 路径不属于当前外部门面。`agent_base`、`react_agent`、`controller_agent` 和 `skills` 也不是公开根模块；新代码请使用本文列出的 `agents` 路径。

## 相关接口

- [rail](rail.README.md)：生命周期回调
- [agent_registry](agent_registry.md)：进程内 Agent 注册与移除
