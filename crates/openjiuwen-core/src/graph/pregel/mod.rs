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
//!
//! The remaining sub-modules (channels / router / builder / task / engine) land
//! in subsequent commits; see the porting design doc §11.7.
//!
//! `Interrupt` / `GraphInterrupt` / `GraphError` live in [`crate::graph::error`]
//! and are re-exported here for call-site convenience.

pub mod base;
pub mod channels;
pub mod config;
pub mod constants;
pub mod message;
pub mod router;

// Re-export the error model (its canonical home is `crate::graph::error`).
pub use crate::graph::error::{GraphError, GraphInterrupt, Interrupt};

// Re-export the abstractions so `graph::pregel::X` reads like the Python package.
pub use base::{Channel, ChannelSnapshot, IRouter, NodeCtx, NodeFn, NodeOutcome, PregelNode};
pub use config::PregelConfig;
pub use message::Message;
