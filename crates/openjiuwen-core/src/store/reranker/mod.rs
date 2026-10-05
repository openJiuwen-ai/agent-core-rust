//! Face 7 — `foundation.store.base_reranker.Reranker` as the memory subsystem
//! needs it (plan §3.2).
//!
//! **`memory` never calls `rerank`.** The trait exists here because
//! `GraphMemory` *holds* a reranker and forwards it to the graph store, which
//! is where the one call in the tree happens:
//!
//! | step | upstream |
//! |---|---|
//! | accepted / validated | `graph/graph_memory/base.py:95,128,160-168` |
//! | required when a strategy enables rerank | `graph/graph_memory/base.py:645-651` |
//! | forwarded to the store | `graph/graph_memory/base.py:672` |
//! | called on the store's search | `foundation/store/graph/milvus/milvus_support.py:96` |
//!
//! The store-side call is
//! `reranker.rerank(query, [doc["content"] for doc in candidates], language=language, **kwargs)`
//! — plain texts in, a text-keyed score map out.
//!
//! # Divergences (documented)
//!
//! 1. **The reranker is injected** as `Arc<dyn Reranker>`. Upstream's concrete
//!    rerankers live in `retrieval/reranker/` (a subsystem this batch does not
//!    port), so `memory` ships no implementation — only [`super::testing`]'s
//!    double.
//! 2. **`attach_reranker`'s `isinstance` check disappears.**
//!    `base.py:162-168` validates that the argument is a `Reranker` and raises
//!    `MEMORY_STORE_VALIDATION_INVALID` otherwise; an `Arc<dyn Reranker>`
//!    cannot hold anything else, so the check has no counterpart. The other
//!    half of that method — the "strategy wants rerank but none is attached"
//!    error at `base.py:645-651` — is a graph-side check and stays there (Y20).
//! 3. **`rerank_sync` is not mirrored.** It is an exact duplicate of the async
//!    method for synchronous callers, and nothing in the ported range calls it.
//! 4. **The `str | Document` union collapses to texts.** Upstream accepts plain
//!    strings or `Document` objects; the one call site passes `doc["content"]`
//!    strings and reads the result back by the same strings
//!    (`milvus_support.py:96-99`), so the mirror takes `&[String]` and keys the
//!    answer by document text.
//! 5. **`dict[str, float]` becomes a `BTreeMap`.** A `BTreeMap` rather than a
//!    `HashMap` so the score map is ordered; the caller sorts candidates by
//!    score anyway, so nothing depends on the order of the map itself.
//! 6. **`RerankerConfig` is not mirrored** — no module in the ported range
//!    constructs one; only `retrieval/reranker/{chat,standard}_reranker.py` do.
//! 7. **`**kwargs` is narrowed to `language`.** The one call site's extra
//!    keyword is `language` (`"cn"` / `"en"`), so that is the one extra carried
//!    by [`RerankRequest`]; arbitrary keywords have no Rust spelling.

use std::collections::BTreeMap;

use async_trait::async_trait;

use crate::common::exception::BaseError;

// ---- Reranker.rerank's `instruct` (base_reranker.py:41) ----

/// Python `instruct: bool | str = True` — whether to send an instruction to the
/// reranker, or which one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RerankInstruction<'a> {
    /// `True` (the default) — the reranker's built-in instruction.
    #[default]
    Builtin,
    /// `False` — no instruction.
    Omitted,
    /// A custom instruction string.
    Custom(&'a str),
}

// ---- the rerank call (base_reranker.py:41-50) ----

/// The `rerank` call (base_reranker.py:41).
pub struct RerankRequest<'a> {
    /// `query`.
    pub query: &'a str,
    /// `doc` — the documents to score (divergence 4).
    pub documents: &'a [String],
    /// `instruct`, default `True`.
    pub instruction: RerankInstruction<'a>,
    /// The `language` keyword (`"cn"` / `"en"`, `milvus_support.py:96`).
    pub language: Option<&'a str>,
}

// ---- the injected reranker ----

/// The upstream reranker as `memory` uses it — held by `GraphMemory`, called by
/// the graph store.
#[async_trait]
pub trait Reranker: Send + Sync {
    /// Python `rerank` (line 41) — document text to relevance score.
    async fn rerank(&self, request: RerankRequest<'_>) -> Result<BTreeMap<String, f64>, BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instruction_defaults_to_the_builtin_one() {
        // base_reranker.py:41 — `instruct: bool | str = True`.
        assert_eq!(RerankInstruction::default(), RerankInstruction::Builtin);
        assert_ne!(RerankInstruction::Omitted, RerankInstruction::Builtin);
    }

    #[test]
    fn a_custom_instruction_carries_its_text() {
        let instruction = RerankInstruction::Custom("rank by relevance");
        match instruction {
            RerankInstruction::Custom(text) => assert_eq!(text, "rank by relevance"),
            other => panic!("expected a custom instruction, got {other:?}"),
        }
    }
}
