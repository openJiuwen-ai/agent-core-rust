//! `ExtractMemoryParams` / `MemoryOperationParams` — the port of
//! `openjiuwen/core/memory/process/extract/common.py`.
//!
//! The two shapes the extractor's calls are bundled into: the four inputs of
//! the fragment extraction
//! ([`Generator::categories_to_memory_unit`](super::generation::Generator)),
//! and the six of one instruct-driven update or delete
//! ([`MemoryOperationParams`]).
//!
//! # Divergences (documented)
//!
//! 1. **Both are borrows, not owners.** Upstream's dataclasses hold the lists
//!    and the model they were built from; the port's are lifetime-parameterised
//!    references to the caller's, so building one copies nothing. The engine
//!    builds each for the length of one call and drops it
//!    (`generation.py:54-60`, `:176-183`).
//! 2. **`MemoryOperationParams.semantic_store` is dropped.** Upstream carries
//!    it as `Any` and forwards it to `SearchManager.search(**kwargs)`
//!    (`generation.py:182`, `:379`); the port's
//!    [`SearchManager::search`](crate::memory::long_term::manage::search::search_manager::SearchManager::search)
//!    takes only its `SearchParams` (Y09), and the engine never fills the field
//!    in (`long_term_memory.py:637-649` passes no `semantic_store`), so the
//!    value is always `None` upstream.
//! 3. **`base_chat_model` is a `&Model`.** Upstream stores the model object;
//!    the port borrows the caller's, as every other memory type does
//!    ([`MemUpdateChecker::check`](crate::memory::long_term::manage::update::mem_update_checker::MemUpdateChecker::check)).

use crate::models::message::BaseMessage;
use crate::models::model::Model;

/// Python `ExtractMemoryParams` (`common.py:9-15`) — what
/// [`Generator::gen_all_memory`](super::generation::Generator::gen_all_memory)
/// bundles for the fragment extraction.
pub struct ExtractMemoryParams<'a> {
    /// `user_id` — the user the memories belong to.
    pub user_id: &'a str,
    /// `scope_id` — the scope they belong to.
    pub scope_id: &'a str,
    /// `messages` — the batch being written.
    pub messages: &'a [BaseMessage],
    /// `history_messages` — the window the engine pulled in front of them
    /// (`long_term_memory.py:590-602`).
    pub history_messages: &'a [BaseMessage],
    /// `base_chat_model` — the model the extraction calls (divergence 3).
    pub base_chat_model: &'a Model,
}

/// Python `MemoryOperationParams` (`common.py:18-25`) — what one instruct-driven
/// update or delete needs beyond the batch.
pub struct MemoryOperationParams<'a> {
    /// `user_id` — whose memories to search.
    pub user_id: &'a str,
    /// `scope_id` — which scope to search.
    pub scope_id: &'a str,
    /// `message_mem_id` — the message the new fragments are filed under.
    pub message_mem_id: &'a str,
    /// `timestamp` — the batch's timestamp, copied onto every unit the
    /// operation produces.
    pub timestamp: &'a str,
    /// `base_chat_model` — the model the semantic validation calls
    /// (divergence 3).
    pub base_chat_model: &'a Model,
}
