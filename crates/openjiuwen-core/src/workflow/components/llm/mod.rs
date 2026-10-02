//! LLM components — Rust port of
//! `openjiuwen/core/workflow/components/llm/` (v0.1.19).
//!
//! The package is four Python files; C34 lands them in five sub-batches
//! (`llm_comp.py` 806 lines is C34.2, splitting the 2320-line package):
//!
//! - [`llm_comp`] (C34.2) — `llm_comp.py`: [`LLMComponent`] / [`LLMExecutable`]
//!   plus the module's utility surface (`ValidationUtils` / `SchemaGenerator` /
//!   `JsonParser` / `OutputFormatter` / `LLMPromptFormatter` /
//!   `LLMExecutableState`), whose static-method classes are free functions here
//!   (same shape as `flow/end_comp.rs`'s `TemplateUtils` → `render_template`).
//! - C34.3 — `intent_detection_comp.py` (an embedded `BranchRouter`).
//! - C34.4 — `questioner_comp.py` (event state machine + `session.interact`).
//! - C34.5 — `react/` (a thin ReAct facade over `duplexagent`).
//!
//! The sub-package split is 1:1 with the Python files (same names) so the
//! alignment table in `docs/align/graph_workflow_pairs.tsv` maps row for row.

pub mod llm_comp;

pub use llm_comp::{LLMCompConfig, LLMComponent, LLMExecutable, LLMExecutableState};
