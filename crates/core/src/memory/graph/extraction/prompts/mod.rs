//! Prompt assembly — the port of
//! `openjiuwen/core/memory/graph/extraction/prompts/`.
//!
//! The `.pr.md` assets and the machinery that loads them
//! ([`manager::PromptManager`]), the language strings and formatting helpers
//! the prompt bodies are built from ([`entity_extraction_base`]), and the two
//! languages themselves ([`entity_extraction_cn`], [`entity_extraction_en`]).
//!
//! ```text
//! prompts/
//!   manager.rs                 ← manager.py
//!   entity_extraction_base.rs  ← entity_extraction/base.py
//!   entity_extraction_cn.rs    ← entity_extraction/cn.py
//!   entity_extraction_en.rs    ← entity_extraction/en.py
//!   {cn,en}/*.pr.md            ← {cn,en}/*.pr.md
//! ```
//!
//! `prompts/__init__.py:9-10` re-exports the manager as `TemplateManager`; the
//! port calls it [`manager::PromptManager`] — the name it is defined under —
//! and [`entity_extraction_cn::CN`] / [`entity_extraction_en::EN`] replace
//! `entity_extraction/__init__.py`'s two `register_language()` calls (see
//! [`super`]'s note on the import-time registries).
//!
//! `{cn,en}/__init__.py` are docstrings and `{cn,en}/prompts.yaml` is read by
//! nothing — neither is ported.

pub mod entity_extraction_base;
pub mod entity_extraction_cn;
pub mod entity_extraction_en;
pub mod manager;
