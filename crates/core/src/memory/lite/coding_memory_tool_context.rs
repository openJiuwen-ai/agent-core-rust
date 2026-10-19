//! `CodingMemoryToolContext` — the port of
//! `openjiuwen/core/memory/lite/coding_memory_tool_context.py`.
//!
//! The node-`coding_memory` tool surface: the shared base plus the node's
//! directory, which the coding ops use to resolve files and the `MEMORY.md`
//! index. It is also the context whose `manager` the write path reads an LLM
//! from (`coding_memory_tool_ops.py:165`).
//!
//! # Divergences (documented)
//!
//! 1. **Composition, not inheritance.** Upstream's dataclass inherits
//!    `LiteMemoryToolContextBase` and overrides two field defaults; Rust has no
//!    inheritance, so the inherited fields live in a [`base`](Self::base) field.
//!    The `node_name` override (`"coding_memory"`, `:17`) is applied by
//!    [`Self::new`] and [`Default`], the two ways a context is built here.
//! 2. **The two accessors delegate.** The coding ops name the field they want
//!    (`ctx.workspace()`, `ctx.manager()`) instead of spelling `ctx.base.…`.
//! 3. **`ensure_manager` is a delegation.** Upstream inherits it, and its
//!    callers are the rails — out of the ported range, like the rest of the
//!    harness. Keeping it means a caller that later arrives finds the same
//!    entry point, with the same node name baked into the parameters.

use std::sync::Arc;

use crate::memory::lite::manager::{MemoryIndexManager, MemoryManagerCache};
use crate::memory::lite::memory_tool_context_base::LiteMemoryToolContextBase;
use crate::memory::lite::workspace_view::WorkspaceView;

/// Python `CodingMemoryToolContext` (`coding_memory_tool_context.py:12`).
pub struct CodingMemoryToolContext {
    /// The inherited fields (divergence 1).
    pub base: LiteMemoryToolContextBase,
    /// `coding_memory_dir`, default `""` — the node's directory, as
    /// `_resolve_memory_dir` (`coding_memory_tool_ops.py:55`) reads it.
    pub coding_memory_dir: String,
}

impl Default for CodingMemoryToolContext {
    /// The dataclass's field defaults (`:16-17`): the base's state, an empty
    /// `coding_memory_dir`, and `node_name = "coding_memory"`.
    fn default() -> Self {
        Self {
            base: LiteMemoryToolContextBase {
                node_name: "coding_memory".to_string(),
                ..Default::default()
            },
            coding_memory_dir: String::new(),
        }
    }
}

impl CodingMemoryToolContext {
    /// The context for one workspace and node directory (§1).
    pub fn new(
        workspace: Option<Arc<dyn WorkspaceView>>,
        coding_memory_dir: impl Into<String>,
    ) -> Self {
        Self {
            base: LiteMemoryToolContextBase {
                workspace,
                node_name: "coding_memory".to_string(),
                ..Default::default()
            },
            coding_memory_dir: coding_memory_dir.into(),
        }
    }

    /// The injected workspace, if any (§2).
    pub fn workspace(&self) -> Option<&Arc<dyn WorkspaceView>> {
        self.base.workspace()
    }

    /// The live manager, if [`Self::ensure_manager`] has run (§2).
    pub fn manager(&self) -> Option<&Arc<MemoryIndexManager>> {
        self.base.manager()
    }

    /// The inherited `ensure_manager` (§3).
    pub async fn ensure_manager(&mut self, cache: &MemoryManagerCache) -> bool {
        self.base.ensure_manager(cache).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::lite::testing::StubWorkspace;

    #[test]
    fn the_defaults_are_the_dataclasses() {
        // coding_memory_tool_context.py:16-17 — base defaults plus the two
        // overrides.
        let context = CodingMemoryToolContext::default();
        assert!(context.coding_memory_dir.is_empty());
        assert_eq!(context.base.node_name, "coding_memory");
        assert_eq!(context.base.agent_id, "default");
        assert!(context.workspace().is_none());
        assert!(context.manager().is_none());
    }

    #[test]
    fn the_constructor_carries_the_workspace_and_the_directory() {
        let workspace =
            Arc::new(StubWorkspace::new("/ws").with_node("coding_memory", "coding_memory"));
        let context = CodingMemoryToolContext::new(Some(workspace), "/ws/coding_memory");

        assert_eq!(context.coding_memory_dir, "/ws/coding_memory");
        assert_eq!(context.base.node_name, "coding_memory");
        assert!(context.workspace().is_some());
    }
}
