//! `openjiuwen/core/memory/manage/` — the long-term engine's storage tier
//! (plan §4, D13).
//!
//! The engine's own code sits above this tier: [`super::mod`] is the façade
//! (`long_term_memory.py`), `super::process` the extraction pipeline, and
//! everything that actually reads or writes memory lives here. Upstream splits
//! the directory into four subpackages; the port keeps that shape and gathers
//! them under the engine (D13).
//!
//! | upstream | here | stage |
//! |---|---|---|
//! | `mem_model/` — the unit vocabulary, the message façade, the SQL model | [`mem_model`] | Y06, Y10 |
//! | `index/` — one manager per memory type, plus the write entry point | [`index`] | Y08, Y09 |
//! | `search/` — retrieval over the index | `search/` | Y09 |
//! | `update/` — the pre-write conflict check | [`update`] | Y08 |
//!
//! Nothing outside `crate::memory::long_term` names these modules: the engine's
//! consumers go through the shared contract
//! ([`crate::memory::long_term_memory_contract`]), and the three memory engines
//! stay independent of one another (§4.2, D13).

pub mod index;
pub mod mem_model;
pub mod search;
pub mod update;
