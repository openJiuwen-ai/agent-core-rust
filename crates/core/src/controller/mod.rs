//! Controller 任务数据与运行时的公开门面。
//!
//! 任务、事件、配置和输出数据始终可用；任务执行、调度和事件队列需要
//! `controller` feature，由 `controller_agent` 和 `duplex_agent` 自动启用。
//! 独立使用 `react_agent` 不启用该运行时；同时启用 `controller` 才提供
//! `agents::ReactTaskExecutor` 适配器。

// 子模块一律 crate 内可见：外部只走下面的摊平门面（§15），
// crate 内部 `crate::controller::xxx::` 深路径不受影响。
#[cfg(feature = "controller")]
pub(crate) mod base;
pub(crate) mod config;
#[cfg(feature = "controller")]
pub(crate) mod controller_access;
#[cfg(feature = "controller")]
pub(crate) mod modules;
pub(crate) mod schema;
pub(crate) mod task;

// —— 公开门面：controller 对外只暴露下列条目（外部消费方 jni/napi/va）——

// 运行时及其公开导出同进同出；基础数据保留供 agent_base 等恒编译模块使用。
#[cfg(feature = "controller")]
pub use modules::{
    event_handler::{EventHandler, EventHandlerInput},
    event_queue::EventQueue,
    task_executor::{CancelCheckResult, PauseCheckResult, TaskExecutor, TaskExecutorDependencies},
    task_manager::{AsyncTaskManager, TaskManagerState},
    task_scheduler::TaskScheduler,
};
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
