//! `LiteMemoryToolContextBase` — the port of
//! `openjiuwen/core/memory/lite/memory_tool_context_base.py`.
//!
//! The workspace-scoped state every lite tool surface shares: the injected
//! workspace (face 9), the settings and node name the manager is built with,
//! and the lazily built [`MemoryIndexManager`] itself. Upstream's two concrete
//! dataclasses (`MemoryToolContext`, `CodingMemoryToolContext`) derive from
//! this one; Rust has no inheritance, so the general context aliases it and the
//! coding one composes it.
//!
//! # Divergences (documented)
//!
//! 1. **`sys_operation` is not a field.** Upstream's `lite` reached its file
//!    I/O through `SysOperation`; the port's face 9 carries no I/O (plan §7.3),
//!    so the field is gone along with the parameter that fed it, and the tool
//!    ops read and write through [`crate::memory::lite::internal`]'s mirrors.
//! 2. **`ensure_manager` takes the cache.** Upstream's `MemoryIndexManager.get`
//!    is a classmethod over the module-level `INDEX_CACHE`; the port's cache is
//!    an explicit handle (D6), so the caller lends it in — the tool ops pass the
//!    one their caller owns.
//! 3. **The closed probe is [`MemoryIndexManager::is_closed`].** Upstream reads
//!    `getattr(manager, "closed", False)`; the port's manager always carries
//!    the flag.
//! 4. **A failed initialization is only visible as `false`.** Upstream logs the
//!    exception from its own `try`; the port's cache logs it and answers `None`
//!    ([`MemoryManagerCache::get`]), so the only outcome left to report here is
//!    the boolean.
//! 5. **The settings default is written back.** Upstream evaluates
//!    `self.settings = self.settings or MemorySettings()` while building the
//!    parameters; the port assigns the same concrete value (`config.rs`
//!    divergence 2: `create_memory_settings` has no port, so its `workspace_dir`
//!    argument — computed by the bootstraps only to be dropped — is gone too).

use std::sync::Arc;

use crate::memory::lite::config::MemorySettings;
use crate::memory::lite::manager::{MemoryIndexManager, MemoryManagerCache, MemoryManagerParams};
use crate::memory::lite::workspace_view::WorkspaceView;
use crate::memory::storage::embedding::EmbeddingConfig;

/// Python `LiteMemoryToolContextBase` (`memory_tool_context_base.py:21`).
///
/// A bag of handles, so [`Clone`] is derived as upstream's dataclass copies.
#[derive(Clone)]
pub struct LiteMemoryToolContextBase {
    /// `workspace`, default `None` — the injected face 9.
    pub workspace: Option<Arc<dyn WorkspaceView>>,
    /// `settings`, default `None` — [`MemorySettings::default`] fills it in on
    /// the first [`Self::ensure_manager`].
    pub settings: Option<MemorySettings>,
    /// `agent_id`, default `"default"`.
    pub agent_id: String,
    /// `embedding_config`, default `None` — keyword search then (`:26`).
    pub embedding_config: Option<EmbeddingConfig>,
    /// `manager`, default `None` — built by [`Self::ensure_manager`].
    pub manager: Option<Arc<MemoryIndexManager>>,
    /// `node_name`, default `"memory"`.
    pub node_name: String,
}

impl Default for LiteMemoryToolContextBase {
    /// The dataclass's field defaults (`memory_tool_context_base.py:24-30`).
    fn default() -> Self {
        Self {
            workspace: None,
            settings: None,
            agent_id: "default".to_string(),
            embedding_config: None,
            manager: None,
            node_name: "memory".to_string(),
        }
    }
}

impl LiteMemoryToolContextBase {
    /// The injected workspace, if any.
    pub fn workspace(&self) -> Option<&Arc<dyn WorkspaceView>> {
        self.workspace.as_ref()
    }

    /// The live manager, if [`Self::ensure_manager`] has run.
    pub fn manager(&self) -> Option<&Arc<MemoryIndexManager>> {
        self.manager.as_ref()
    }

    /// `ensure_manager` (`memory_tool_context_base.py:32`) — `true` when
    /// `self.manager` is (or became) a live manager.
    ///
    /// A manager is built only when a workspace was injected; the settings
    /// default is written back on the way through (§5).
    pub async fn ensure_manager(&mut self, cache: &MemoryManagerCache) -> bool {
        // `if self.manager is not None and not getattr(manager, "closed", False)`
        // (`:34`) — divergence 3.
        if let Some(manager) = &self.manager {
            if !manager.is_closed() {
                return true;
            }
        }
        // `if self.workspace is None: return False` (`:36`).
        let Some(workspace) = self.workspace.clone() else {
            return false;
        };

        // `self.settings = self.settings or MemorySettings()` (`:39`).
        let settings = self.settings.clone().unwrap_or_default();
        self.settings = Some(settings.clone());

        let mut params = MemoryManagerParams::new(self.agent_id.clone(), workspace);
        params.settings = Some(settings);
        params.embedding_config = self.embedding_config.clone();
        params.node_name = self.node_name.clone();

        // `self.manager = await MemoryIndexManager.get(params); return
        // self.manager is not None` (`:48-49`, divergence 4).
        match cache.get(params).await {
            Some(manager) => {
                self.manager = Some(manager);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::lite::testing::{StubWorkspace, TempDir};

    /// The base over a temp directory with the default schema, watcher off.
    fn context(temp: &TempDir) -> LiteMemoryToolContextBase {
        let mut settings = MemorySettings::default();
        settings.sync.watch = false;
        LiteMemoryToolContextBase {
            workspace: Some(Arc::new(StubWorkspace::default_schema(temp.path()))),
            settings: Some(settings),
            ..Default::default()
        }
    }

    #[test]
    fn the_defaults_are_the_dataclasses() {
        // memory_tool_context_base.py:24-30.
        let base = LiteMemoryToolContextBase::default();
        assert!(base.workspace.is_none());
        assert!(base.settings.is_none());
        assert_eq!(base.agent_id, "default");
        assert!(base.embedding_config.is_none());
        assert!(base.manager.is_none());
        assert_eq!(base.node_name, "memory");
    }

    #[tokio::test]
    async fn ensure_manager_without_a_workspace_answers_false() {
        // `if self.workspace is None: return False` (`:36`).
        let cache = MemoryManagerCache::new();
        let mut base = LiteMemoryToolContextBase::default();
        assert!(!base.ensure_manager(&cache).await);
        assert!(base.manager.is_none());
    }

    #[tokio::test]
    async fn ensure_manager_builds_one_manager_and_reuses_it() {
        // `MemoryIndexManager.get` is cached by key (`:48`), and the second call
        // short-circuits on the live manager (`:34`).
        let temp = TempDir::new("ctx_base");
        let cache = MemoryManagerCache::new();
        let mut base = context(&temp);

        assert!(base.ensure_manager(&cache).await);
        let first = base.manager.clone().expect("manager");
        assert!(!first.is_closed());

        assert!(base.ensure_manager(&cache).await);
        let second = base.manager.clone().expect("manager");
        assert!(Arc::ptr_eq(&first, &second));

        first.close().await;
    }

    #[tokio::test]
    async fn ensure_manager_fills_in_the_settings_default() {
        // `self.settings = self.settings or MemorySettings()` (`:39`).
        let temp = TempDir::new("ctx_settings");
        let cache = MemoryManagerCache::new();
        let mut base = context(&temp);
        base.settings = None;

        assert!(base.ensure_manager(&cache).await);
        assert_eq!(base.settings.as_ref(), Some(&MemorySettings::default()));

        base.manager.clone().expect("manager").close().await;
    }

    #[tokio::test]
    async fn a_closed_manager_is_rebuilt() {
        // `not getattr(manager, "closed", False)` (`:34`) — a closed manager no
        // longer satisfies the first arm, so the cache hands out a fresh one.
        let temp = TempDir::new("ctx_closed");
        let cache = MemoryManagerCache::new();
        let mut base = context(&temp);

        assert!(base.ensure_manager(&cache).await);
        let first = base.manager.clone().expect("manager");
        first.close().await;

        assert!(base.ensure_manager(&cache).await);
        let second = base.manager.clone().expect("manager");
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(!second.is_closed());

        second.close().await;
    }
}
