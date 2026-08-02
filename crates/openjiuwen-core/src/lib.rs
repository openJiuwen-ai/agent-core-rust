//! openjiuwen-core — Rust rewrite of the openjiuwen Python agent framework.
//!
//! This crate provides the core primitives for building ReAct agents:
//! - LLM integration (OpenAI-compatible API)
//! - Tool registration and execution
//! - Session/stream management
//! - ReAct agent loop (reasoning → acting → observation)
//!
//! Designed for cross-platform deployment including embedded/low-power targets.

pub mod common;
pub mod context_engine;
pub mod controller;
pub mod duplexagent;
pub mod extension;
pub mod foundation;
pub mod graph;
pub mod logging;
pub mod operator;
pub mod runner;
pub mod session;
pub mod single_agent;
pub mod sys_operation;
pub mod workflow;
