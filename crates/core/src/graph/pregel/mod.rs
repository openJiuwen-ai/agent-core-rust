//! Pregel BSP execution engine.
//!
//! Ported from Python `openjiuwen.core.graph.pregel` (v0.1.19). The sub-module
//! split follows the upstream package layout:
//!
//! - [`constants`] — sentinel names, status keys, namespace keys.
//! - [`config`] — `PregelConfig` (Python's `PregelConfig` + `InnerPregelConfig`).
//! - [`message`] — `Message` (Python's `Message` / `TriggerMessage` /
//!   `BarrierMessage` hierarchy as one tagged enum).
//! - [`base`] — `Channel` / `IRouter` / `PregelNode` / `NodeFn` / `NodeOutcome`.
//! - [`channels`] — `TriggerChannel` / `BarrierChannel` (CNF barrier) /
//!   `ChannelManager`.
//! - [`router`] — `StaticRouter` / `BarrierRouter` / `ConditionalRouter`.
//! - [`task`] — `TaskExecutorPool` / `NodeTask` (one super-step's execution).
//! - [`engine`] — `PregelLoop` (super-step loop) / `Pregel` (runnable graph).
//! - [`builder`] — `PregelBuilder` (assembly DSL; mirrors the upstream layout).
//!
//! The Python package's files are all ported (design doc §11.7, phase 1);
//! what remains for later phases are the store implementations and the layers
//! above (`executable` / `vertex` / `graph` / `workflow`).
//!
//! `Interrupt` / `GraphInterrupt` / `GraphError` live in [`crate::graph::error`]
//! and are re-exported here for call-site convenience.

pub mod base;
pub mod builder;
pub mod channels;
pub mod config;
pub mod constants;
pub mod engine;
pub mod message;
pub mod router;
pub mod task;

// Re-export the error model (its canonical home is `crate::graph::error`).
pub use crate::graph::error::{GraphError, GraphInterrupt, Interrupt};

// Re-export the abstractions so `graph::pregel::X` reads like the Python package.
pub use base::{Channel, ChannelSnapshot, IRouter, NodeCtx, NodeFn, NodeOutcome, PregelNode};
pub use builder::{BarrierSource, EdgeEnd, EdgeStart, PregelBuilder};
pub use config::PregelConfig;
pub use engine::{AfterStep, Pregel, PregelLoop, PregelRunOutcome};
pub use message::Message;
pub use task::{NodeTask, TaskExecutorPool};
