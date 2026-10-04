//! The node-`memory` bootstrap — the port of
//! `openjiuwen/core/memory/lite/memory_tools.py`.
//!
//! One entry point, [`init_memory_manager_async`], called by the harness's
//! `MemoryRail` to bring up the general memory surface: it reads the
//! environment switch, resolves the workspace's `memory` node, and asks the
//! cache for the manager.
//!
//! # Divergences (documented)
//!
//! 1. **`sys_operation` is not a parameter** (§7.3). Upstream threads it into
//!    `MemoryManagerParams`; the port's parameters carry no I/O handle
//!    (`manager.rs` divergence 4).
//! 2. **The cache is an explicit parameter** (D6). Upstream calls the
//!    classmethod `MemoryIndexManager.get`, which reads the module-level
//!    `INDEX_CACHE`; the port's caller owns the cache and lends it in.
//! 3. **The `try` / `except` is gone.** `create_memory_settings` has no port
//!    (`config.rs` divergence 2) and can no longer raise, and
//!    [`MemoryManagerCache::get`] absorbs an initialization failure — it logs
//!    and answers `None`, which is this function's failure arm too.
//! 4. **`memory_dir` is read only for the log line.** Upstream passes it to
//!    `create_memory_settings`; the port takes [`MemorySettings::default`], so
//!    the lookup survives as the argument to the ported `logger.info`.

use std::sync::Arc;

use crate::memory::lite::config::{is_memory_enabled, MemorySettings};
use crate::memory::lite::manager::{MemoryIndexManager, MemoryManagerCache, MemoryManagerParams};
use crate::memory::lite::workspace_view::WorkspaceView;
use crate::memory::storage::embedding::EmbeddingConfig;

/// `init_memory_manager_async` (`memory_tools.py:20`) — the manager for the
/// node-`memory` surface, or `None` when memory is switched off or
/// initialization failed.
pub async fn init_memory_manager_async(
    cache: &MemoryManagerCache,
    workspace: Arc<dyn WorkspaceView>,
    agent_id: impl Into<String>,
    embedding_config: Option<EmbeddingConfig>,
) -> Option<Arc<MemoryIndexManager>> {
    // `if not is_memory_enabled()` (`:26`).
    if !is_memory_enabled() {
        log::info!("[memory] Memory system is disabled");
        return None;
    }

    // `str(workspace.get_node_path("memory")) if … else ""` (`:30`).
    let memory_dir = workspace
        .node_path("memory")
        .map(|node| node.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut params = MemoryManagerParams::new(agent_id, workspace);
    params.settings = Some(MemorySettings::default());
    params.embedding_config = embedding_config;

    // `node_name` keeps `MemoryManagerParams::new`'s `"memory"` default, as
    // upstream's `MemoryManagerParams(...)` leaves it out of the call.
    let manager = cache.get(params).await;
    if manager.is_some() {
        log::info!("[memory] Memory manager initialized for: {memory_dir}");
    }
    manager
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::lite::testing::{StubWorkspace, TempDir};
    use serial_test::serial;
    use std::env;

    const SWITCH: &str = "MEMORY_ENABLED";

    /// Pins the switch for the duration of the test and restores the caller's
    /// value. Serial: the process environment is shared by every test thread.
    fn set_switch(value: Option<&str>) -> Option<String> {
        let previous = env::var(SWITCH).ok();
        match value {
            Some(value) => env::set_var(SWITCH, value),
            None => env::remove_var(SWITCH),
        }
        previous
    }

    fn restore_switch(previous: Option<String>) {
        match previous {
            Some(previous) => env::set_var(SWITCH, previous),
            None => env::remove_var(SWITCH),
        }
    }

    #[tokio::test]
    #[serial]
    async fn a_disabled_memory_system_builds_nothing() {
        // `if not is_memory_enabled()` (`:26`).
        let temp = TempDir::new("memory_tools_off");
        let cache = MemoryManagerCache::new();

        let previous = set_switch(Some("false"));
        let manager = init_memory_manager_async(
            &cache,
            Arc::new(StubWorkspace::default_schema(temp.path())),
            "default",
            None,
        )
        .await;
        restore_switch(previous);

        assert!(manager.is_none());
    }

    #[tokio::test]
    #[serial]
    async fn a_started_manager_carries_the_agents_node() {
        // `:33-40` — the manager for the workspace's `memory` node.
        let temp = TempDir::new("memory_tools_on");
        let cache = MemoryManagerCache::new();
        let workspace = Arc::new(StubWorkspace::default_schema(temp.path()));

        let previous = set_switch(Some("true"));
        let manager = init_memory_manager_async(&cache, workspace, "agent-7", None).await;
        restore_switch(previous);

        let manager = manager.expect("manager");
        assert_eq!(manager.agent_id(), "agent-7");
        assert_eq!(manager.node_name(), "memory");
        assert_eq!(manager.memory_dir(), temp.join("memory").to_string_lossy());
        manager.close().await;
    }
}
