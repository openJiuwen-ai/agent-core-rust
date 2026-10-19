//! Scheduler subsystem - Rust port of `com.openjiuwen.core.duplexagent.scheduler`.
//!
//! The duplex scheduler trio (`ParallelEventQueue`, `DuplexTaskScheduler`,
//! `RoutingEventHandler`) is fully coupled to `DuplexController`: the controller
//! builds all three in `init` and the routing handler downcasts the scheduler to
//! `DuplexTaskScheduler` to register per-task sessions. Unlike the base
//! single-agent path, the duplex scheduler rewrites the task-execution loop with
//! an `AgentSessionApi` session model (vs the base `Session`), so these are
//! modeled as **standalone structs** (not trait-object refinements of the sunk
//! base `TaskScheduler`/`EventQueue`) - composition would reuse almost nothing
//! and a base refactor would risk the working single-agent path.
//!
//! Sink order: [`parallel_event_queue`] (self-contained infra) first, then
//! `DuplexTaskScheduler`, then `RoutingEventHandler`, then the `DuplexController`
//! keystone that wires them.

// —— 2026-10-11（C15 门面收窄）：**组内平铺** ——
//
// 子文件/子目录一律 `pub(crate)`，对外只走下方 `pub use` 清单（清单文档 §5 ⑩
// 的目标项，实测 jni ∪ jiuwen-va 消费面）。crate 内深路径不变；非目标项的原
// `pub use` 就地改 `pub(crate) use`（crate 内旧路径照旧可用）。
pub(crate) mod background_completion_pin_policy;
pub(crate) mod duplex_task_executor;
pub(crate) mod duplex_task_scheduler;
pub(crate) mod parallel_event_queue;
pub(crate) mod routing_event_handler;
pub(crate) mod scheduler_session_registry;
pub(crate) mod task_execute_pipeline;
pub(crate) mod task_lifecycle_publisher;

// —— 组内平铺 ——
pub use duplex_task_executor::{DuplexTaskExecutor, PendingFirstDuplexTaskExecutor};

// crate 内沿用（深路径 `scheduler::routing_event_handler::…` 的便捷别名，非对外项）
pub(crate) use routing_event_handler::RoutingEventHandler;
