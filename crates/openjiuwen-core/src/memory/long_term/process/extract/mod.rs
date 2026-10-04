//! `openjiuwen/core/memory/process/extract/` — turning messages into memory
//! units.
//!
//! | upstream | here |
//! |---|---|
//! | `common.py` — the two parameter dataclasses | [`extract_params`] |
//! | `memory_analyzer.py` — the conversation analysis | [`memory_analyzer`] |
//! | `long_term_memory_extractor.py` — the fragment extraction | [`long_term_memory_extractor`] |
//! | `generation.py` — the orchestration | [`generation`] |
//!
//! The four files split one job: [`memory_analyzer`] asks the model what the
//! conversation is about (variables, a summary, whether there is anything to
//! keep), [`long_term_memory_extractor`] asks it for the fragments themselves,
//! and [`generation`] turns both answers into
//! [`BaseMemoryUnit`](crate::memory::long_term::manage::mem_model::memory_unit::BaseMemoryUnit)s.

pub mod extract_params;
pub mod generation;
pub mod long_term_memory_extractor;
pub mod memory_analyzer;
