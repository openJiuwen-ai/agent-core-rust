//! `GitHubTree`：GitHub 仓库/树引用（owner / repo / ref / directory）。

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// GitHubTree
// ---------------------------------------------------------------------------

/// GitHub directory tree reference.
///
/// Java `com.openjiuwen.core.singleagent.skills.GitHubTree`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GitHubTree {
    pub repo_owner: String,
    pub repo_name: String,
    #[serde(default = "default_tree_ref")]
    pub tree_ref: String,
    #[serde(default)]
    pub directory: String,
}

fn default_tree_ref() -> String {
    "HEAD".to_string()
}

impl GitHubTree {
    pub fn new(repo_owner: impl Into<String>, repo_name: impl Into<String>) -> Self {
        Self {
            repo_owner: repo_owner.into(),
            repo_name: repo_name.into(),
            tree_ref: "HEAD".to_string(),
            directory: String::new(),
        }
    }

    pub fn with_ref_and_dir(
        repo_owner: impl Into<String>,
        repo_name: impl Into<String>,
        tree_ref: impl Into<String>,
        directory: impl Into<String>,
    ) -> Self {
        Self {
            repo_owner: repo_owner.into(),
            repo_name: repo_name.into(),
            tree_ref: tree_ref.into(),
            directory: directory.into(),
        }
    }

    pub fn repo_owner(&self) -> &str {
        &self.repo_owner
    }
    pub fn repo_name(&self) -> &str {
        &self.repo_name
    }
    pub fn tree_ref(&self) -> &str {
        &self.tree_ref
    }
    pub fn directory(&self) -> &str {
        &self.directory
    }
    pub fn set_tree_ref(&mut self, tree_ref: impl Into<String>) {
        self.tree_ref = tree_ref.into();
    }
    pub fn set_directory(&mut self, directory: impl Into<String>) {
        self.directory = directory.into();
    }

    /// Shallow copy (java `copy()`).
    pub fn copy(&self) -> Self {
        self.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_tree_defaults_and_copy() {
        let t = GitHubTree::new("owner", "repo");
        assert_eq!(t.repo_owner(), "owner");
        assert_eq!(t.repo_name(), "repo");
        assert_eq!(t.tree_ref(), "HEAD");
        assert_eq!(t.directory(), "");
        let c = t.copy();
        assert_eq!(c, t);
        assert_ne!(std::ptr::addr_of!(c), std::ptr::addr_of!(t)); // distinct
    }
}
