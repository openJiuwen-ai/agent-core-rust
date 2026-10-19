//! `openjiuwen/core/memory/manage/search/` — retrieval over the index, across
//! every manager at once.
//!
//! | upstream | here | stage |
//! |---|---|---|
//! | `search_manager.py` — the fan-out search and the typed list/get calls | [`search_manager`] | Y09 |
//!
//! The manager holds the same `dict[str, BaseMemoryManager]` the write side
//! holds (`long_term_memory.py:332-338` builds one map and hands it to both), and
//! is the only place the engine's read path crosses into the managers: it fans a
//! query out to each distinct manager, merges by score and applies the
//! threshold, and serves the three type-specific listings by downcasting to the
//! manager that owns the type.

pub mod search_manager;
