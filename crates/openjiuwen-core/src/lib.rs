//! openjiuwen-core — Rust rewrite of the openjiuwen Python agent framework.

pub mod agent;
pub mod common;
pub mod context_engine;
pub mod controller;
pub mod duplexagent;
pub mod extension;
pub mod foundation;
pub mod graph;
pub mod logging;
pub mod operator;
pub mod plugin;
pub mod react_loop;
pub mod runner;
pub mod session;
pub mod sys_operation;
pub mod workflow;

// Compatibility aliases for existing Rust callers and foreign bindings.
pub use agent::{api as agent_api, single as single_agent};
