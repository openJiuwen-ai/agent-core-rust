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
//! injected faces of [`crate::store`], those types are **mirrored**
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

// —— 2026-10-11（C12 门面收窄）：九个子模块转 `pub(crate)`，**组内平铺** ——
//    对外只走下方 `pub use` 清单（按清单文档 §3.2 ⑤ 表的 Python 消费项，
//    `openjiuwen.core.memory.graph.*`）。crate 内深路径
//    （`crate::memory::graph::graph_memory::…` 等）不变；`testing` 一并下沉。
pub(crate) mod config;
pub(crate) mod extraction;
pub(crate) mod graph_memory;
pub(crate) mod graph_object;
pub(crate) mod graph_utils;
pub(crate) mod memory_graph_store;
pub(crate) mod query_expr;
pub(crate) mod result_ranking;
pub(crate) mod testing;

// —— 组内平铺 ——
//
// 清单文档 §3.2 ⑤ 表把 `EpisodeType` / `AddMemStrategy` / `SearchConfig` /
// `default_strategy` 记在 `memory::long_term::config`，实测定义在本组的
// `config.rs`（图谱引擎的取数策略）⇒ 落在本组（`long_term/mod.rs` 同款注记）。
pub use config::{default_strategy, AddMemStrategy, BaseStrategy, EpisodeRetrievalStrategy,
                 EpisodeType, RetrievalStrategy, SearchConfig};
pub use extraction::base::{LanguageStrings, LanguageTable};
pub use extraction::entity_type_definition::{EntityDef, RelationDef};
pub use extraction::extraction_models::EntityDeclaration;
pub use extraction::parse_response::{ensure_list, parse_json};
pub use extraction::prompts::entity_extraction_base::{
    ensure_valid_language, format_existing_entities, format_existing_relations,
    format_relation_definitions, format_schema_info, format_source_description,
    get_formatting_kwargs, language_table,
};
pub use extraction::prompts::manager::PromptManager;
pub use graph_memory::base::{GraphMemory, GraphMemoryConfig};
