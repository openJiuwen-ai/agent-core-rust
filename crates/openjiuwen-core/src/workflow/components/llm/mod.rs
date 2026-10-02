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
//! - [`intent_detection_comp`] (C34.3) — `intent_detection_comp.py`:
//!   [`IntentDetectionComponent`] / [`IntentDetectionExecutable`], which carry
//!   an embedded [`BranchRouter`](crate::workflow::components::flow::BranchRouter)
//!   (`get_default_template` and the literal parser are free functions).
//! - [`questioner_comp`] (C34.4) — `questioner_comp.py`: [`QuestionerComponent`]
//!   / [`QuestionerExecutable`] over the four-state questioner machine
//!   ([`QuestionerState`]) and the `session.interact` suspension point.
//! - [`react`] (C34.5) — `react/`: [`ReActAgentComp`] / [`ReActAgentCompExecutable`]
//!   / [`ReActAgentCompConfig`] — a thin `ReActAgent` facade (the crate's only
//!   `workflow → single_agent` consumer; see the structure rules §3/§4).
//!
//! The sub-package split is 1:1 with the Python files (same names) so the
//! alignment table in `docs/align/graph_workflow_pairs.tsv` maps row for row.

pub mod intent_detection_comp;
pub mod llm_comp;
pub mod questioner_comp;
pub mod react;

pub use intent_detection_comp::{
    AcceptLanguage, IntentDetectionCompConfig, IntentDetectionComponent, IntentDetectionExecutable,
    IntentDetectionInput, IntentDetectionOutput,
};
pub use llm_comp::{LLMCompConfig, LLMComponent, LLMExecutable, LLMExecutableState};
// Python `workflow/__init__.py:41-44` exports exactly the trio
// (`QuestionerComponent` / `QuestionerConfig` / `FieldInfo`) at the package
// root; the rest is reached through the module, as upstream.
pub use questioner_comp::{
    ExecutionStatus, FieldInfo, FieldType, QuestionerComponent, QuestionerConfig,
    QuestionerExecutable, QuestionerState, ResponseType,
};
// Python's `llm/__init__.py` is empty, so every `llm::…` re-export is this
// port's convenience layer (the four sub-modules are re-exported alike);
// `workflow/__init__.py` deliberately does **not** lift the react trio.
pub use react::{ReActAgentComp, ReActAgentCompConfig, ReActAgentCompExecutable};
