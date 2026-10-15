//! **L — the file-based coding-memory engine** (`openjiuwen/core/memory/lite/`).
//!
//! One of the three parallel memory engines (D13), alongside
//! `memory::long_term` (E) and `memory::graph` (G) — both land in later
//! commits, so the names are written as code spans rather than intra-doc links.
//! L is not a stage of a pipeline: it stores memories as markdown files under a
//! workspace, and is driven by the agent's own tools rather than by an
//! extraction pipeline.
//!
//! # Status
//!
//! Y01 landed the injected face ([`workspace_view`], face 9, D10) — the
//! path-resolution view `lite` uses in place of a direct dependency on the
//! harness workspace. Y14 added the six leaf modules below (settings, the chunk
//! and write-result models, frontmatter, the path/file/hash/search helpers, and
//! the embedding provider); Y15 added the engine body ([`manager`]) and Y16 the
//! tool layer ([`memory_tool_context_base`] and its two contexts, the two ops
//! modules, and the two bootstraps). The whole engine is now in place; Y17 adds
//! the main-path cases.
//!
//! # Layout
//!
//! The modules below are the port's split of upstream's flat package; each
//! ports the upstream file of the same name:
//!
//! | port | upstream |
//! |---|---|
//! | [`config`] | `config.py` |
//! | [`types`] | `types.py` |
//! | [`conflict_types`] | `conflict_types.py` |
//! | [`frontmatter`] | `frontmatter.py` |
//! | [`internal`] | `internal.py` |
//! | [`embeddings`] | `embeddings.py` |
//! | [`manager`] | `manager.py` (1715 lines, the heaviest file) |
//! | [`memory_tool_context_base`] | `memory_tool_context_base.py` |
//! | [`memory_tool_context`] | `memory_tool_context.py` |
//! | [`coding_memory_tool_context`] | `coding_memory_tool_context.py` |
//! | [`memory_tool_ops`] | `memory_tool_ops.py` |
//! | [`coding_memory_tool_ops`] | `coding_memory_tool_ops.py` |
//! | [`memory_tools`] | `memory_tools.py` |
//! | [`coding_memory_tools`] | `coding_memory_tools.py` |
//! | [`workspace_view`] | harness `workspace.py` (face 9, mirrored) |
//! | `testing` | `tests/unit_tests/core/memory/lite/conftest.py` (test-only) |

// —— 2026-10-11（C12 门面收窄）：**组内平铺** ——
//
// 十五个子模块转 `pub(crate)`，对外只走下方 `pub use` 清单（按清单文档 §3.2 ⑤
// 表的 Python 消费项，`openjiuwen.core.memory.lite.*`）。crate 内深路径不变。
//
// 唯一保留 `pub mod` 的两个是 `memory_tools` / `coding_memory_tools`：两族**各有一个
// 同名入口** `init_memory_manager_async`（Python 侧就是两个不同模块的入口
// `memory_tools.init_memory_manager_async` / `coding_memory_tools.init_memory_manager_async`），
// 平铺到组根会撞名 ⇒ 按 Python 的形状保留这两个模块名（即这两族的消费面本就是
// 「模块 + 函数集」，不适用平铺）。
pub(crate) mod coding_memory_tool_context;
pub(crate) mod coding_memory_tool_ops;
pub mod coding_memory_tools;
pub(crate) mod config;
pub(crate) mod conflict_types;
pub(crate) mod embeddings;
pub(crate) mod frontmatter;
pub(crate) mod internal;
pub(crate) mod manager;
pub(crate) mod memory_tool_context;
pub(crate) mod memory_tool_context_base;
pub(crate) mod memory_tool_ops;
pub mod memory_tools;
#[cfg(test)]
pub(crate) mod testing;
pub(crate) mod types;
pub(crate) mod workspace_view;

// —— 组内平铺 ——
pub use coding_memory_tool_context::CodingMemoryToolContext;
pub use coding_memory_tool_ops::{validate_coding_memory_path, MAX_INDEX_LINES};
pub use config::{
    is_memory_enabled, CacheSettings, ChunkingSettings, HybridSettings, MemorySettings,
    QuerySettings, StoreSettings, StoreToggle, SyncSettings,
};
pub use conflict_types::{WriteMode, WriteResult};
pub use embeddings::{
    resolve_embedding_config_from_env, EmbeddingProvider, OpenAICompatibleEmbeddingProvider,
};
pub use frontmatter::{
    enrich_frontmatter, parse_frontmatter, rebuild_content_with_frontmatter, validate_frontmatter,
    Frontmatter,
};
pub use manager::{
    MemoryIndexManager, MemoryManagerCache, MemoryManagerParams, SearchOptions, SearchResult,
};
pub use memory_tool_context::MemoryToolContext;
pub use memory_tool_context_base::LiteMemoryToolContextBase;
pub use memory_tool_ops::validate_memory_path;
pub use types::MemoryChunk;
pub use workspace_view::WorkspaceView;
