# openjiuwen_core::controller

[模块总览](../controller.README.md)

源码门面：`crates/core/src/controller/mod.rs`。Controller 将输入事件转换为任务，选择 `TaskExecutor`，并通过调度器输出普通或流式结果。

## 公开 API

| 类别 | API | feature 要求 |
| --- | --- | --- |
| 执行契约 | `TaskExecutor`、`TaskExecutorDependencies`、`CancelCheckResult`、`PauseCheckResult` | `controller` |
| 事件处理 | `EventHandler`、`EventHandlerInput`、`EventQueue` | `controller` |
| 任务管理 | `AsyncTaskManager`、`TaskManagerState`、`TaskScheduler` | `controller` |
| 任务数据 | `Task`、`TaskFilter`、`TaskStatus` | 始终可用 |
| 事件数据 | `ControllerEvent`、`Event`、`EventType`、`InputEvent`、`FollowUpEvent`、`TaskInteractionEvent`、`TaskCompletionEvent`、`TaskFailedEvent` | 始终可用 |
| 输出 | `ControllerOutput`、`ControllerOutputChunk`、`ControllerOutputPayload`、`ControllerOutputConverter` | 始终可用 |
| 共享数据 | `DataFrame` | 始终可用 |
| 配置 | `ControllerConfig` | 始终可用 |

## 执行流程

以下执行与调度接口需要 `controller` feature；`controller_agent`、`duplex_agent` 会自动启用它，独立 `react_agent` 不会。关闭 `controller` 时，`task`、`schema`、`config` 仍会编译，保留 `agents::AgentResult.status` 使用的 `TaskStatus` 等共享契约。

内置 ReAct 执行器通过 [`openjiuwen_core::agents::ReactTaskExecutor`](../agents/agent.md#reacttaskexecutor) 导出，需要同时启用 `react_agent` 和 `controller`；独立使用 ReActAgent 无需此适配器。旧的 `controller::ReactTaskExecutor` 路径已移除。Controller 的执行契约保持在本模块。

`TaskExecutor::execute_ability` 负责实际任务执行；`can_pause` / `pause` 和 `can_cancel` / `cancel` 负责协作式控制。`EventHandler` 处理 `InputEvent`、`FollowUpEvent`、任务交互、完成和失败事件。`TaskScheduler` 管理调度循环和 Session 注册，`AsyncTaskManager` 管理任务状态和持久化快照。

下面的共享类型示例无需启用 `controller`：

```rust
use openjiuwen_core::controller::{ControllerConfig, TaskStatus};

fn status_name(status: TaskStatus) -> &'static str {
    status.as_str()
}

fn default_config() -> ControllerConfig {
    ControllerConfig::default()
}
```

事件和输出通常通过 `Session` 的 stream 发送端交付给调用方。取消和暂停是异步协作行为，不能假设调用后任务立即停止；执行器应在耗时边界检查对应状态并释放资源。
