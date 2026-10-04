//! Knowledge-graph memory — the port of `openjiuwen/core/memory/graph/`.
//!
//! Upstream's `graph/__init__.py` is a docstring and nothing else: the package
//! exports no name, and no module in the whole tree writes `import
//! memory.graph`. The graph engine is a self-contained island — it is ported
//! because the batch covers the whole subsystem, not because anything reaches
//! it (§4.2 ③, §7.2).
//!
//! ```text
//! graph/
//!   config.rs             ← memory/config/graph.py  (归属修正 §4.2 ①)
//!   query_expr.rs         ← foundation/store/query/{base.py,__init__.py}
//!   result_ranking.rs     ← foundation/store/graph/result_ranking.py
//!   graph_object.rs       ← foundation/store/graph/graph_object.py
//!   graph_utils.rs        ← foundation/store/graph/utils.py
//!   memory_graph_store.rs ← foundation/store/graph/{base_graph_store,constants,config}.py
//!   testing.rs            ← the in-memory store double (Rust-side only)
//!   extraction/           ← memory/graph/extraction/**
//!   graph_memory/         ← memory/graph/graph_memory/**  (Y19/Y20)
//! ```
//!
//! # Why the `foundation` mirrors live here
//!
//! `config.rs` names four types it imports from `foundation.store`, and the
//! extraction prompts and `graph_memory` add three more families on top
//! (`Entity`/`Relation`/`Episode`, the query-expression tree, the store-time
//! helpers). `core/foundation/store/**` is not ported (§1.4.1): like the nine
//! injected faces of [`crate::memory::storage`], those types are **mirrored**
//! here rather than reached. They sit beside the graph engine and not in
//! `storage/` because — unlike faces 2–7, which E/G/L share — every one of
//! them is graph-only vocabulary (plan §4.2 "归属修正"; recorded in the Y18
//! row of §9).
//!
//! The tenth injected face follows the same rule: [`memory_graph_store`] is
//! `foundation.store.graph.GraphStore`, reached by `graph_memory` and nothing
//! else, so it is mirrored here rather than in `storage/` — see that module's
//! header. Its test double lives in [`testing`].
//!
//! Nothing in this module is re-exported by [`crate::memory`]: the engine has
//! no production consumer, so its surface stays module-local.

pub mod config;
pub mod extraction;
pub mod graph_memory;
pub mod graph_object;
pub mod graph_utils;
pub mod memory_graph_store;
pub mod query_expr;
pub mod result_ranking;
pub mod testing;
