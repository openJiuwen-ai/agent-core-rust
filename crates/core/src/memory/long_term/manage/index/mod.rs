//! `openjiuwen/core/memory/manage/index/` — one manager per memory type, plus
//! the write entry point that fans a batch out to all of them.
//!
//! | upstream | here | stage |
//! |---|---|---|
//! | `base_memory_manager.py` — the ABC and the two shared helpers | [`base_memory_manager`] | Y08 |
//! | `variable_manager.py` — variables, over the KV store | [`variable_manager`] | Y08 |
//! | `summary_manager.py` — summaries, over the index | [`summary_manager`] | Y08 |
//! | `write_manager.py` — the write/update/delete fan-out | [`write_manager`] | Y08 |
//! | `fragment_memory_manager.py` — profiles, semantic and episodic items | [`fragment_memory_manager`] | Y09 |
//!
//! `fragment_memory_manager.py` lands one commit after its four siblings: it is
//! the only manager that drives [`super::update::mem_update_checker`], so the
//! checker — upstream's `manage/update/` — lands with them rather than alone
//! (plan §9, Y08 note), and the manager itself with [`super::search`], which
//! downcasts to it.

pub mod base_memory_manager;
pub mod fragment_memory_manager;
pub mod summary_manager;
pub mod variable_manager;
pub mod write_manager;
