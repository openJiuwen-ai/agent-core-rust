# openjiuwen_core::controller

[Module overview](../controller.README.md)

Facade: `crates/core/src/controller/mod.rs`. Controller turns input events into tasks, selects a `TaskExecutor`, and emits normal or streaming results through a scheduler.

| Group | API | Required feature |
| --- | --- | --- |
| Execution contracts | `TaskExecutor`, `TaskExecutorDependencies`, `CancelCheckResult`, `PauseCheckResult` | `controller` |
| Event handling | `EventHandler`, `EventHandlerInput`, `EventQueue` | `controller` |
| Task management | `AsyncTaskManager`, `TaskManagerState`, `TaskScheduler` | `controller` |
| Task data | `Task`, `TaskFilter`, `TaskStatus` | Always available |
| Event data | `ControllerEvent`, `Event`, `EventType`, `InputEvent`, `FollowUpEvent`, `TaskInteractionEvent`, `TaskCompletionEvent`, `TaskFailedEvent` | Always available |
| Output | `ControllerOutput`, `ControllerOutputChunk`, `ControllerOutputPayload`, `ControllerOutputConverter` | Always available |
| Shared data | `DataFrame` | Always available |
| Configuration | `ControllerConfig` | Always available |

## Execution flow

The following execution and scheduling APIs require `controller`, which is automatically enabled by `controller_agent` and `duplex_agent`. Standalone `react_agent` does not enable it. Disabling `controller` keeps `task`, `schema`, and `config` compiled, including shared contracts such as `TaskStatus` used by `agents::AgentResult.status`.

The built-in ReAct executor is exported as [`openjiuwen_core::agents::ReactTaskExecutor`](../agents/agent.md#reacttaskexecutor) and requires both `react_agent` and `controller`. Standalone ReActAgent calls do not require this adapter. The old `controller::ReactTaskExecutor` path has been removed. Controller execution contracts remain in this module.

`TaskExecutor::execute_ability` performs a task. `can_pause` / `pause` and `can_cancel` / `cancel` provide cooperative control. `EventHandler` handles input, follow-up, interaction, completion, and failure events. `TaskScheduler` manages the scheduling loop and Session registration; `AsyncTaskManager` manages task state and persisted snapshots.

The following shared-type example does not require `controller`:

```rust
use openjiuwen_core::controller::{ControllerConfig, TaskStatus};

fn status_name(status: TaskStatus) -> &'static str {
    status.as_str()
}

fn default_config() -> ControllerConfig {
    ControllerConfig::default()
}
```

Events and output are commonly delivered through a Session stream sender. Pause and cancellation are cooperative async operations; an executor should check state at blocking boundaries and release resources rather than assuming a task stops immediately.
