# controller

Facade: `crates/core/src/controller/mod.rs`. Controller turns input events into tasks, selects a `TaskExecutor`, and emits normal or streaming results through a scheduler.

**Features**: Task, event, and output data and configuration are always available. Task execution, scheduling, task management, and event queues require `controller`, which is automatically enabled by `controller_agent` and `duplex_agent`. Standalone `react_agent` does not enable it. See the API page below for individual requirements.

**Types / traits / submodules**:

| API | Description |
| --- | --- |
| [Task / TaskExecutor / TaskScheduler](controller/controller.md) | Core interfaces, usage contracts, and examples |

[Back to core overview](../core.README.md)
