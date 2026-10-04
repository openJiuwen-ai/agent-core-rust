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

pub mod coding_memory_tool_context;
pub mod coding_memory_tool_ops;
pub mod coding_memory_tools;
pub mod config;
pub mod conflict_types;
pub mod embeddings;
pub mod frontmatter;
pub mod internal;
pub mod manager;
pub mod memory_tool_context;
pub mod memory_tool_context_base;
pub mod memory_tool_ops;
pub mod memory_tools;
#[cfg(test)]
pub mod testing;
pub mod types;
pub mod workspace_view;
