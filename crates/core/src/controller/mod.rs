// 子模块一律 crate 内可见：外部只走下面的摊平门面（§15），
// crate 内部 `crate::controller::xxx::` 深路径不受影响。
pub(crate) mod base;
pub(crate) mod config;
pub(crate) mod controller_access;
pub(crate) mod modules;
pub(crate) mod schema;
pub(crate) mod task;

// —— 公开门面：controller 对外只暴露下列条目（外部消费方 jni/napi/va）——

// 任务执行（modules::task_executor 削减为 controller::）
pub use modules::task_executor::{
    CancelCheckResult, PauseCheckResult, TaskExecutor, TaskExecutorDependencies,
};
pub use modules::event_handler::{EventHandler, EventHandlerInput};
pub use modules::task_manager::{AsyncTaskManager, TaskManagerState};
pub use modules::task_scheduler::TaskScheduler;
pub use modules::event_queue::EventQueue;
// 2026-11-01（C05a）：内置 ReAct 任务执行器迁入 `react_agent`，对外门面改由
// `agents` 导出（旧 `controller::…` 路径一并删除）。

// 任务模型
pub use task::{Task, TaskFilter, TaskStatus};

// schema（schema::xxx 削减为 controller::）
pub use schema::controller_output::{
    ControllerOutput, ControllerOutputChunk, ControllerOutputPayload,
};
pub use schema::controller_output_converter::ControllerOutputConverter;
pub use schema::data_frame::DataFrame;
pub use schema::event::{
    ControllerEvent, Event, FollowUpEvent, InputEvent, TaskCompletionEvent, TaskFailedEvent,
    TaskInteractionEvent,
};
pub use schema::EventType;

// 配置
pub use config::ControllerConfig;
