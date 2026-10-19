//! `MemoryChunk` — the port of `openjiuwen/core/memory/lite/types.py`.
//!
//! The chunker's output unit: a slice of a markdown file plus its 1-based line
//! span. Produced by [`chunk_markdown`], consumed by the manager's FTS writer
//! (the chunk index keeps the line span so a hit can be located back in the
//! file).
//!
//! [`chunk_markdown`]: crate::memory::lite::internal::chunk_markdown
//!
//! # Divergences (documented)
//!
//! 1. **The line numbers are `usize`.** Upstream's `int` is unbounded; the
//!    values are line indices into a file, so the unsigned width is the honest
//!    one. `chunk_markdown` is the only producer.

/// Python `MemoryChunk` (`types.py:9`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryChunk {
    /// `text` — the chunk's content, its lines joined with `\n`.
    pub text: String,
    /// `start_line` — 1-based, inclusive.
    pub start_line: usize,
    /// `end_line` — 1-based, inclusive.
    pub end_line: usize,
}
