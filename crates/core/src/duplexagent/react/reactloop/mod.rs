//! Support modules extracted from [`super::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop` — the
//! 1-orchestrator-shell + N-support decomposition of the old monolithic
//! `ReactLoop.java`. Each module carries the responsibilities of one Java
//! support class; `ReactLoop` (in [`super::react_loop`]) retains the
//! `run` / `run_from_pending` / `executeLoop` shell.

pub(crate) mod react_context_write_support;
pub(crate) mod react_force_finish_support;
pub(crate) mod react_gated_tool_support;
pub(crate) mod react_loop_stages;
pub(crate) mod react_loop_stream_support;
pub(crate) mod react_loop_utils;
pub(crate) mod react_model_invoke;
pub(crate) mod react_round_policy;
pub(crate) mod react_tool_invoke;
