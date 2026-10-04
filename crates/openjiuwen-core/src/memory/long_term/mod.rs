//! **E — the long-term memory engine** (`openjiuwen/core/memory/long_term_memory.py`
//! and the package directories it drives).
//!
//! One of the three parallel memory engines (D13), alongside `memory::lite` (L)
//! and `memory::graph` (G). The three are independent: nothing wires them
//! together, and E is the one with production consumers inside this crate — the
//! workflow `memory_write_comp` / `memory_retrieval_comp`, through the shared
//! contract at [`crate::memory::long_term_memory_contract`].
//!
//! Upstream spreads E across the `memory/` package root (`long_term_memory.py`)
//! plus `config/`, `codec/`, `common/`, `manage/`, `process/` and `prompts/`;
//! the port gathers all of it under this module (§4, D13), leaving the
//! module-level contract faces (`long_term_memory_contract`, `memory_events`,
//! `storage`) up in [`crate::memory`] because E, G and L share them.
//!
//! # Status
//!
//! [`config`] (Y04), the codec plus `common/` helpers (Y05), the
//! `manage/mem_model` vocabulary (Y06) and [`prompts`] (Y07) have landed. The
//! rest arrives in the commits that follow:
//!
//! ```text
//! mod.rs                        ← long_term_memory.py (1585): the engine body,
//!                                  singleton facade de-globalised (D6)
//! config.rs                     ← config/config.py (engine config types)  [Y04]
//!
//! codec/aes_storage_codec.rs     ← codec/aes_storage_codec.py            [Y05]
//! common/memory_naming.rs        ← common/base.py                        [Y05]
//! common/distributed_lock.rs     ← common/distributed_lock.py            [Y05]
//! common/kv_prefix_registry.rs   ← common/kv_prefix_registry.py          [Y05]
//! manage/mem_model/memory_unit.rs        ← memory_unit.py                [Y06]
//! manage/mem_model/data_id_manager.rs    ← data_id_manager.py            [Y06]
//! manage/mem_model/message_manager.rs    ← message_manager.py            [Y06]
//! manage/mem_model/db_model.rs           ← db_model.py                   [Y06]
//! manage/index/{base_memory_manager,fragment_memory_manager,summary_manager,
//!               variable_manager,write_manager}.rs
//! manage/search/search_manager.rs
//! manage/update/mem_update_checker.rs
//! manage/mem_model/{sql_db_store,sql_message_store,user_mem_store,
//!                   semantic_store,scope_user_mapping_manager}.rs
//! manage/mem_model/memory_meta_manager.rs   ← retained from migration/ (D11)
//! process/extract/{generation,memory_analyzer,long_term_memory_extractor,
//!                  extract_params}.rs
//! prompts/prompt_applier.rs       ← prompt_applier.py                    [Y07]
//! ```

pub mod codec;
pub mod common;
pub mod config;
pub mod manage;
pub mod process;
pub mod prompts;
