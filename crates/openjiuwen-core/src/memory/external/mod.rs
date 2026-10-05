//! **Pluggable external memory backends** — the port of
//! `openjiuwen/core/memory/external/`.
//!
//! The package defines the [`MemoryProvider`] interface and the backends that
//! implement it. This batch ports two of the six (D8, §1.4.4): the
//! self-provider [`OpenJiuwenMemoryProvider`], which drives this crate's own
//! engine, and — in Y24 — `Mem0MemoryProvider`. The other four
//! (`agentarts` / `lakebase` / `openviking` / `jiuwen_memory`) bind vendor
//! services and specialised SDKs and are out of scope; the interface is kept so
//! a same-shaped batch can add them later.
//!
//! # Layout
//!
//! | port | upstream | lines |
//! |---|---|---|
//! | [`provider`] | `provider.py` | 53 |
//! | [`openjiuwen_memory_provider`] | `openjiuwen_memory_provider.py` | 370 |
//!
//! `external/__init__.py` re-exports all six providers and a `try`/`except`
//! fallback for the optional `jiuwen_memory` dependency; the port keeps only
//! the re-exports it actually has (below).
//!
//! Nothing here is re-exported by [`crate::memory`]. See the module header of
//! each file for its divergences.

pub mod openjiuwen_memory_provider;
pub mod provider;

pub use openjiuwen_memory_provider::OpenJiuwenMemoryProvider;
pub use provider::{MemoryProvider, ProviderCallContext, SystemPromptBlock};
