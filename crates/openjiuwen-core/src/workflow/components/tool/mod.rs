//! Workflow tool components — Rust port of
//! `openjiuwen/core/workflow/components/tool/` (v0.1.19).
//!
//! Upstream's `tool/__init__.py` is **empty**, but `workflow/__init__.py:55-67`
//! re-exports both halves at the package root: `tool_comp`'s
//! `ToolComponent`/`ToolComponentConfig` and the twelve names
//! `tool/http/__init__.py` re-exports. The layout here is:
//!
//! - [`tool_comp`] — `tool_comp.py`: [`ToolComponent`] and its
//!   [`ToolExecutable`], with the tool arriving by **explicit injection**
//!   (Python's `Runner.resource_mgr.get_tool(tool_id)` path — see the module
//!   docs for the divergence and why it is the recorded 2026-10-03 decision).
//! - `http` (C36.2) — `tool/http/`: `HTTPRequestComponent`, whose `aiohttp`
//!   session becomes a `reqwest` client.

pub mod tool_comp;

pub use tool_comp::{
    ToolComponent, ToolComponentConfig, ToolComponentInput, ToolComponentOutput, ToolExecutable,
};
