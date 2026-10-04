//! Face 9 — the harness `Workspace` as `lite` uses it (plan §3.2, §7.3, D10).
//!
//! `lite` resolves every path it touches through the harness workspace; it
//! never builds one itself. The three members below are the whole surface used
//! by `memory/lite/**` — the plan's sketch (`node_dir`/`read`/`write`/`list`)
//! was a placeholder; this is what the call sites actually take:
//!
//! | member | upstream (`harness/workspace/workspace.py`) | `lite` call sites |
//! |---|---|---|
//! | [`WorkspaceView::node_path`] | `get_node_path` (`:135`) | `internal.py:51,69`, `manager.py:234,292,984,1539`, `memory_tools.py:30`, `coding_memory_tools.py:32`, `memory_tool_ops.py:25,27`, `coding_memory_tool_ops.py:48` |
//! | [`WorkspaceView::directory`] | `get_directory` (`:107`) | `internal.py:59`, `manager.py:748`, `memory_tool_ops.py:29,32` |
//! | [`WorkspaceView::root_path`] | `root_path` (`:101`) | `manager.py:755,986` |
//!
//! File reading, writing and directory creation stay in `lite` itself (it has
//! its own `ensure_dir`, `internal.py:27`), so the face is **path resolution
//! only** — no I/O.
//!
//! # Why a trait (D10)
//!
//! Upstream `lite` imports `openjiuwen.harness.workspace.Workspace`. The Rust
//! harness crate depends on `openjiuwen-core`, so naming it from here would
//! close a cycle. The face is injected instead: `core` defines it, the harness
//! crate implements it for its workspace, and tests supply their own double
//! (assertion 11 keeps the dependency out).
//!
//! # Divergences (documented)
//!
//! 1. **The workspace is injected** as `Option<Arc<dyn WorkspaceView>>` — the
//!    option mirrors upstream, where a tool context may carry no workspace
//!    (`memory_tool_context_base.py:36` guards on `self.workspace is None`).
//! 2. **Names are `&str`, not `str | WorkspaceNode`.** Every call site passes a
//!    literal (`"memory"`, `"coding_memory"`, `"USER.md"`, `"MEMORY.md"`,
//!    `"daily_memory"`), so the enum arm is not mirrored.
//! 3. **`get_directory` answers the relative path**, exactly as upstream — it
//!    returns the node's `path` field, and callers join it themselves.
//!    Upstream's `None` is kept, since its callers treat it as falsy.
//! 4. **`get_node_path` answers the absolute path.** Upstream joins
//!    `root_path / relative_path` (`workspace.py:153`) and only looks at
//!    top-level nodes; the same rule applies here, and it is the reason
//!    [`WorkspaceView::root_path`] is exposed separately for the two call
//!    sites that need the root itself.
//! 5. **`WorkspaceNode` / `DirectoryNode` / `set_directory` are not mirrored** —
//!    they belong to the harness's schema, which the core does not own.

use std::path::PathBuf;

/// The harness workspace as `memory::lite` uses it — path resolution only.
///
/// Synchronous: upstream's three members are plain property/node lookups with
/// no I/O.
pub trait WorkspaceView: Send + Sync {
    /// Python `get_node_path` (`workspace.py:135`) — the absolute path of a
    /// top-level workspace node, `None` when the node is not top-level.
    fn node_path(&self, node: &str) -> Option<PathBuf>;

    /// Python `get_directory` (`workspace.py:107`) — the **relative** `path` of
    /// a directory node, `None` when neither the configured nodes nor the
    /// default schema for the current language has it.
    fn directory(&self, name: &str) -> Option<String>;

    /// Python `root_path` (`workspace.py:101`) — the workspace root.
    fn root_path(&self) -> Option<PathBuf>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    /// An in-memory workspace shaped like the harness default schema.
    struct MapWorkspace {
        root: PathBuf,
        nodes: BTreeMap<String, String>,
        directories: BTreeMap<String, String>,
    }

    impl WorkspaceView for MapWorkspace {
        fn node_path(&self, node: &str) -> Option<PathBuf> {
            self.nodes.get(node).map(|rel| self.root.join(rel))
        }

        fn directory(&self, name: &str) -> Option<String> {
            self.directories.get(name).cloned()
        }

        fn root_path(&self) -> Option<PathBuf> {
            Some(self.root.clone())
        }
    }

    fn workspace() -> MapWorkspace {
        MapWorkspace {
            root: PathBuf::from("/tmp/ws"),
            nodes: BTreeMap::from([
                ("memory".to_string(), "memory".to_string()),
                ("USER.md".to_string(), "USER.md".to_string()),
            ]),
            directories: BTreeMap::from([("daily_memory".to_string(), "memory/daily".to_string())]),
        }
    }

    #[test]
    fn node_path_joins_the_root_and_the_relative_path() {
        // workspace.py:153 — `Path(self.root_path) / relative_path`.
        let view: Arc<dyn WorkspaceView> = Arc::new(workspace());
        assert_eq!(
            view.node_path("memory"),
            Some(PathBuf::from("/tmp/ws/memory"))
        );
        // A node the workspace does not define at top level is absent.
        assert_eq!(view.node_path("nested/thing"), None);
    }

    #[test]
    fn directory_answers_the_relative_path() {
        // workspace.py:107 — the node's `path` field, not joined to the root.
        let view = workspace();
        assert_eq!(
            view.directory("daily_memory"),
            Some("memory/daily".to_string())
        );
        assert_eq!(view.directory("absent"), None);
    }

    #[test]
    fn root_path_is_part_of_the_face() {
        // `manager.py:755,986` need the root itself.
        let view = workspace();
        assert_eq!(view.root_path(), Some(PathBuf::from("/tmp/ws")));
    }
}
