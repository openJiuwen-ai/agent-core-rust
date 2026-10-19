//! `MemoryToolContext` — the port of
//! `openjiuwen/core/memory/lite/memory_tool_context.py`.
//!
//! Upstream declares an empty `@dataclass` subclass of
//! `LiteMemoryToolContextBase` purely to name the node-`memory` surface. Rust
//! has no inheritance and nothing in the ported range distinguishes the two by
//! type (tool registration, where upstream's `isinstance` matters, lives in the
//! harness and is out of scope), so the subclass is a **type alias**: the
//! general tool ops name [`MemoryToolContext`] and get the base's state and
//! `ensure_manager` unchanged.

use crate::memory::lite::memory_tool_context_base::LiteMemoryToolContextBase;

/// Python `MemoryToolContext` (`memory_tool_context.py:13`) — the node-`memory`
/// tool surface, i.e. [`LiteMemoryToolContextBase`] under its own name.
pub type MemoryToolContext = LiteMemoryToolContextBase;
