//! Extraction — the port of `openjiuwen/core/memory/graph/extraction/`.
//!
//! Everything that turns a conversation, a document or a piece of JSON into
//! the declarations, summaries and relations `graph_memory` then merges into
//! the graph: the response models the LLM must fill, the prompt assemblies
//! that ask for them, the language strings they are written in, and the parser
//! that reads the answer back.
//!
//! ```text
//! extraction/
//!   base.rs                    ← extraction/base.py
//!   custom_types.rs            ← extraction/custom_types.py
//!   entity_type_definition.rs  ← extraction/entity_type_definition.py
//!   extraction_models.rs       ← extraction/extraction_models.py
//!   parse_response.rs          ← extraction/parse_response.py
//!   extraction_prompts.rs      ← extraction/extraction_prompts.py
//!   prompts/
//!     manager.rs                 ← extraction/prompts/manager.py
//!     entity_extraction_base.rs  ← extraction/prompts/entity_extraction/base.py
//!     entity_extraction_cn.rs    ← extraction/prompts/entity_extraction/cn.py
//!     entity_extraction_en.rs    ← extraction/prompts/entity_extraction/en.py
//!     {cn,en}/*.pr.md            ← extraction/prompts/{cn,en}/*.pr.md
//! ```
//!
//! `__init__.py` carries no name in any of the four packages except
//! `prompts/__init__.py`, which re-exports the manager as `TemplateManager`
//! (`prompts/__init__.py:9-10`); the port has no re-export to mirror — the
//! manager is named [`prompts::manager::PromptManager`].
//!
//! # Divergence: the import-time registries become explicit data
//!
//! Upstream four module globals are populated by an *import side effect*:
//! `MULTILINGUAL_DESCRIPTION` (`base.py:15`), the nine format strings and
//! `REGISTERED_LANGUAGE` (`prompts/entity_extraction/base.py:18-27`) and the
//! four entity-description tables (`entity_type_definition.py:16-19`) are all
//! written by `cn.register_language()` / `en.register_language()`, which
//! `prompts/entity_extraction/__init__.py:14-15` calls when the package is
//! first imported. Rust has no import-time side effect, so the port declares
//! the two languages as data and threads the one it was asked for:
//! [`base::LanguageTable`] holds a language's strings and its description
//! registry, [`prompts::entity_extraction_cn::CN`] and
//! [`prompts::entity_extraction_en::EN`] are the two tables, and
//! [`prompts::entity_extraction_base::language_table`] is the lookup
//! `REGISTERED_LANGUAGE` membership used to be. Schemas and prompts take
//! `&LanguageTable` where upstream passed a language *name* and looked it up in
//! a global.

pub mod base;
pub mod custom_types;
pub mod entity_type_definition;
pub mod extraction_models;
pub mod extraction_prompts;
pub mod parse_response;
pub mod prompts;
