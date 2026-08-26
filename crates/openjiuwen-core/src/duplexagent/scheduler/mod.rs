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

pub mod background_completion_pin_policy;
pub mod duplex_task_executor;
pub mod duplex_task_scheduler;
pub mod parallel_event_queue;
pub mod routing_event_handler;
pub mod scheduler_session_registry;
pub mod task_execute_pipeline;
pub mod task_lifecycle_publisher;

pub use routing_event_handler::RoutingEventHandler;
