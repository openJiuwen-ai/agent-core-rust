//! The long-term memory engine's storage codec (`openjiuwen/core/memory/codec/`).
//!
//! One module, as upstream: [`aes_storage_codec`] — the AES-256-GCM encoder the
//! engine installs on the memory index through
//! [`crate::memory::storage::memory_index::MemoryIndex::set_storage_codec`].

pub mod aes_storage_codec;
