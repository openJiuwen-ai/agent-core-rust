//! `react/` — Rust port of `openjiuwen/core/workflow/components/llm/react/`
//! (v0.1.19).
//!
//! C34.5, the last sub-batch of C34. A three-file sub-package (136 Python
//! lines) holding the thinnest of the LLM components: `ReActAgentComp` wraps a
//! [`ReActAgent`](crate::single_agent::react_agent::ReActAgent) as a workflow
//! node, delegating both abilities to it.
//!
//! The sub-package split is 1:1 with the Python files (same names), so the
//! alignment table in `docs/align/graph_workflow_pairs.tsv` maps row for row.
//!
//! # Dependency note
//!
//! This is the crate's only `workflow → single_agent` consumer. The edge is a
//! 2026-10-03 拍板'd exemption scoped to `workflow/components/` (see
//! `jiuwen-core-openjiuwen-core-structure-rules.md` §3, §4 and assertion 八);
//! the workflow engine/facade must not grow the same dependency.

pub mod react_component;
pub mod react_config;
pub mod react_executable;

// Python `react/__init__.py` exports exactly the trio.
pub use react_component::ReActAgentComp;
pub use react_config::ReActAgentCompConfig;
pub use react_executable::ReActAgentCompExecutable;
