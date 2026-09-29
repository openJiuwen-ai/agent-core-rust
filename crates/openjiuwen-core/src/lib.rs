//! openjiuwen-core — Rust rewrite of the openjiuwen Python agent framework.

pub mod common;
pub mod context;
pub mod controller;
pub mod duplexagent;
pub mod extension;
pub mod graph;
pub mod global_tool_registry;
pub mod models;
pub mod operator;
pub mod plugin;
pub mod remote_agent_access;
pub mod runner;
pub mod session;
pub mod sys_operation;
pub mod tools;
pub mod workflow;

/// Public agent facade — the only external access to `single_agent`.
pub mod agents;
mod context_engine;
mod foundation;
mod single_agent;
