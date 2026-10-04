//! **L — the file-based coding-memory engine** (`openjiuwen/core/memory/lite/`).
//!
//! One of the three parallel memory engines (D13), alongside
//! `memory::long_term` (E) and `memory::graph` (G) — both land in later
//! commits, so the names are written as code spans rather than intra-doc links.
//! L is not a stage of a pipeline: it stores memories as markdown files under a
//! workspace, and is driven by the agent's own tools rather than by an
//! extraction pipeline.
//!
//! # Status — Y01 (this commit)
//!
//! Only the injected face landed: [`workspace_view`] (face 9, D10), the
//! path-resolution view `lite` uses in place of a direct dependency on the
//! harness workspace. The engine body arrives in Y14–Y17:
//!
//! ```text
//! manager.rs                     ← lite/manager.py (1715, the heaviest file)
//! config.rs / types.rs / conflict_types.rs / frontmatter.rs / internal.rs / embeddings.rs
//! memory_tool_context_base.rs / memory_tool_context.rs / coding_memory_tool_context.rs
//! memory_tool_ops.rs / coding_memory_tool_ops.rs
//! memory_tools.rs / coding_memory_tools.rs
//! ```

pub mod workspace_view;
