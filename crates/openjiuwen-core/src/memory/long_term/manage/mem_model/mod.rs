//! `openjiuwen/core/memory/manage/mem_model/` — the persistence vocabulary and
//! the two stores' building blocks (plan §4, §5.1).
//!
//! Upstream's `mem_model/` holds everything that describes *what* is persisted:
//! the unit vocabulary the extractor produces, the id generator, the message
//! façade over the message store, and the SQL table declarations. The port
//! keeps the split; the modules that need a live SQL handle land in Y10.
//!
//! | upstream | here | stage |
//! |---|---|---|
//! | `memory_unit.py` — the unit vocabulary | [`memory_unit`] | Y06 |
//! | `data_id_manager.py` — the id generator | [`data_id_manager`] | Y06 |
//! | `message_manager.py` — the message façade | [`message_manager`] | Y06 |
//! | `db_model.py` — table declarations + `create_tables` | [`db_model`] | Y06 |
//! | `sql_db_store.py` — table-oriented SQL CRUD | `sql_db_store` | Y10 |
//! | `sql_message_store.py` — the SQL [`MemoryMessageStore`] | `sql_message_store` | Y10 |
//! | `user_mem_store.py` — the KV user-memory store | `user_mem_store` | Y10 |
//! | `semantic_store.py` — the vector semantic store | `semantic_store` | Y10 |
//! | `scope_user_mapping_manager.py` — user ⇄ scope registration | `scope_user_mapping_manager` | Y10 |
//! | `memory_meta_manager.py` — retained from `migration/` (D11) | `memory_meta_manager` | Y10 |
//!
//! [`MemoryMessageStore`]: crate::memory::storage::message_store::MemoryMessageStore

pub mod data_id_manager;
pub mod db_model;
pub mod memory_meta_manager;
pub mod memory_unit;
pub mod message_manager;
pub mod scope_user_mapping_manager;
pub mod semantic_store;
pub mod sql_db_store;
pub mod sql_message_store;
pub mod user_mem_store;
