//! `openjiuwen/core/memory/manage/update/` — the pre-write conflict check.
//!
//! One upstream file: `mem_update_checker.py`, the LLM call that decides, for a
//! batch of new fragments against the ones already stored, which to add and
//! which old ones to delete. It lands with the index managers (Y08) rather than
//! under its own stage: its only caller is
//! [`super::index::fragment_memory_manager`], and it needs nothing the four
//! managers do not already need (Y07's [`super::super::prompts`] and the
//! `models` layer).
//!
//! | upstream | here | stage |
//! |---|---|---|
//! | `mem_update_checker.py` — redundancy / conflict detection | [`mem_update_checker`] | Y08 |

pub mod mem_update_checker;
