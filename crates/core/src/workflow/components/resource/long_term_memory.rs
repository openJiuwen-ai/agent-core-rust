//! The `memory` subsystem as [`super::memory_write_comp`] /
//! [`super::memory_retrieval_comp`] need it — **re-exported from layer 2**.
//!
//! [`super::memory_write_comp`] (Python `memory_write_comp.py`) and
//! [`super::memory_retrieval_comp`] (Python `memory_retrieval_comp.py`) reach
//! `openjiuwen.core.memory` for exactly one class and three of its methods.
//! This module used to define that surface; it now lives one layer down, at
//! [`crate::memory::long_term_memory_contract`], because the engine that
//! implements it is being ported into `crate::memory` (plan D5).
//!
//! The edge is `workflow` (L3) → `memory` (L2) — a legal downward edge — and
//! the re-export keeps every `use super::long_term_memory::{…}` in this
//! directory, and every `use crate::workflow::components::resource::
//! long_term_memory::{…}` outside it, resolving unchanged. **No component
//! changed when the surface moved.**
//!
//! The mirrored types, the mapping table to upstream and the documented
//! divergences are all on the target module.

pub use crate::memory::long_term_memory_contract::*;
