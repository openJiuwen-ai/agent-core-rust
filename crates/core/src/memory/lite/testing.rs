//! Test fixtures for the `lite` engine — the port of
//! `tests/unit_tests/core/memory/lite/conftest.py`.
//!
//! Compiled only under `cfg(test)` (the module is declared that way in
//! [`crate::memory::lite`]), unlike [`crate::store::testing`], whose
//! doubles serve the integration crates too. `lite`'s fixtures are unit-test
//! furniture, and upstream keeps them in a `conftest.py` rather than in the
//! package.
//!
//! # The two fixtures
//!
//! - [`StubWorkspace`] — face 9 ([`WorkspaceView`]) over a real directory. It
//!   carries the same node/directory schema the harness default does
//!   (`memory`, `USER.md`, `daily_memory` under the node), because every
//!   `lite` call site resolves paths through those names.
//! - [`TempDir`] — a uniquely named directory under the system temp dir that
//!   removes itself on drop. The crate has no `tempfile` dependency; this is
//!   the same `env::temp_dir() + pid` pattern `session/store.rs` uses.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::memory::lite::workspace_view::WorkspaceView;

/// Face 9 over a real directory tree — the harness workspace reduced to the
/// three path lookups `lite` makes.
///
/// Upstream's `conftest.py` builds a real `Workspace` and writes files through
/// it; the port writes files directly and resolves them through this view,
/// which is the whole of what `lite` reads from the harness (plan §3.2 face 9).
#[derive(Debug, Clone)]
pub struct StubWorkspace {
    root: PathBuf,
    nodes: BTreeMap<String, String>,
    directories: BTreeMap<String, String>,
}

impl StubWorkspace {
    /// An empty schema: no node and no directory resolves.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            nodes: BTreeMap::new(),
            directories: BTreeMap::new(),
        }
    }

    /// The default coding-memory schema: the `memory` node, the `USER.md`
    /// node, and `daily_memory` as a directory of the memory node.
    ///
    /// The relative spellings mirror the harness defaults `lite` is written
    /// against (`internal.py:59` joins `daily_memory` under the node path).
    pub fn default_schema(root: impl Into<PathBuf>) -> Self {
        Self::new(root)
            .with_node("memory", "memory")
            .with_node("USER.md", "USER.md")
            .with_directory("daily_memory", "daily_memory")
    }

    /// Register a top-level node (`get_node_path` resolves it).
    pub fn with_node(mut self, node: &str, relative_path: &str) -> Self {
        self.nodes
            .insert(node.to_string(), relative_path.to_string());
        self
    }

    /// Register a directory node (`get_directory` resolves it).
    pub fn with_directory(mut self, name: &str, relative_path: &str) -> Self {
        self.directories
            .insert(name.to_string(), relative_path.to_string());
        self
    }
}

impl WorkspaceView for StubWorkspace {
    fn node_path(&self, node: &str) -> Option<PathBuf> {
        self.nodes
            .get(node)
            .map(|relative| self.root.join(relative))
    }

    fn directory(&self, name: &str) -> Option<String> {
        self.directories.get(name).cloned()
    }

    fn root_path(&self) -> Option<PathBuf> {
        Some(self.root.clone())
    }
}

/// A uniquely named directory under the system temp dir, removed on drop.
#[derive(Debug)]
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// Create `<temp>/jiuwen-core-lite-<prefix>-<pid>-<n>`, empty.
    pub fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "jiuwen-core-lite-{prefix}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    /// The directory itself.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Resolve a relative path inside the temp dir.
    pub fn join(&self, relative: &str) -> PathBuf {
        self.path.join(relative)
    }

    /// Write a file, creating its parent directories.
    pub fn write(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create parent dir");
        }
        std::fs::write(&path, content).expect("write temp file");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The path with every `\` spelled `/`, so the parity tests' path-shape
/// assertions read the same on Windows and POSIX hosts: the engine resolves
/// some paths through `std::path` primitives, which spell separators
/// natively, while the upstream Python it mirrors always runs on `/`.
pub fn forward_slashes(path: &str) -> String {
    path.replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_workspace_resolves_the_default_schema() {
        // The three lookups `internal.rs`/`manager.rs` make (plan §3.2 face 9).
        let workspace = StubWorkspace::default_schema("/ws");
        assert_eq!(
            workspace.node_path("memory"),
            Some(PathBuf::from("/ws/memory"))
        );
        assert_eq!(
            workspace.node_path("USER.md"),
            Some(PathBuf::from("/ws/USER.md"))
        );
        assert_eq!(workspace.node_path("coding_memory"), None);
        assert_eq!(
            workspace.directory("daily_memory"),
            Some("daily_memory".to_string())
        );
        assert_eq!(workspace.root_path(), Some(PathBuf::from("/ws")));

        assert_eq!(StubWorkspace::new("/ws").node_path("memory"), None);
    }

    #[test]
    fn the_temp_dir_is_unique_and_self_cleaning() {
        let first = TempDir::new("fixture");
        let second = TempDir::new("fixture");
        assert_ne!(first.path(), second.path());

        let file = first.write("memory/a.md", "content");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "content");
        assert!(first.path().is_dir());

        let path = first.path().to_path_buf();
        drop(first);
        assert!(!path.exists(), "removed on drop");
        assert!(second.path().is_dir());
    }
}
