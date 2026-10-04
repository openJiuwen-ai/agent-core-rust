//! The node-`coding_memory` bootstrap — the port of
//! `openjiuwen/core/memory/lite/coding_memory_tools.py`.
//!
//! The same bring-up as [`crate::memory::lite::memory_tools`], for the coding
//! surface, with two differences upstream: the manager is built for the
//! `coding_memory` node, and an llm is attached to it afterwards — the checker
//! the write path consults (`coding_memory_tool_ops.rs:165`) reads it back off
//! the manager.
//!
//! # Divergences (documented)
//!
//! 1. **`sys_operation` is not a parameter** (§7.3), like the general
//!    bootstrap's divergence 1.
//! 2. **The cache is an explicit parameter** (D6), like divergence 2 there.
//! 3. **`manager.llm = llm` goes through [`MemoryIndexManager::set_llm`].** The
//!    port's manager holds the llm behind interior mutability, so the
//!    assignment is a method call (`manager.rs` divergence on the llm setter).
//! 4. **The `try` / `except` is gone**, with the same reasoning as
//!    `memory_tools` divergence 3.
//! 5. **`cm_dir` is read only for the log line** (`:36`), like divergence 4
//!    there: `create_memory_settings` has no port and the settings are
//!    [`MemorySettings::default`].

use std::sync::Arc;

use crate::memory::lite::config::{is_memory_enabled, MemorySettings};
use crate::memory::lite::manager::{MemoryIndexManager, MemoryManagerCache, MemoryManagerParams};
use crate::memory::lite::workspace_view::WorkspaceView;
use crate::memory::storage::embedding::EmbeddingConfig;
use crate::models::model::Model;

/// `init_memory_manager_async` (`coding_memory_tools.py:22`) — the manager for
/// the node-`coding_memory` surface, with `llm` attached when given.
///
/// Idempotent, as upstream's docstring says: [`MemoryManagerCache::get`] caches
/// by key, so a second call with the same parameters answers the same manager
/// (and re-attaches the llm).
pub async fn init_memory_manager_async(
    cache: &MemoryManagerCache,
    workspace: Arc<dyn WorkspaceView>,
    agent_id: impl Into<String>,
    embedding_config: Option<EmbeddingConfig>,
    llm: Option<Arc<Model>>,
) -> Option<Arc<MemoryIndexManager>> {
    // `if not is_memory_enabled()` (`:31`).
    if !is_memory_enabled() {
        log::info!("[memory] Memory system is disabled");
        return None;
    }

    // `node_path = workspace.get_node_path("coding_memory")` (`:35-36`).
    let coding_memory_dir = workspace
        .node_path("coding_memory")
        .map(|node| node.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut params = MemoryManagerParams::new(agent_id, workspace);
    params.settings = Some(MemorySettings::default());
    params.embedding_config = embedding_config;
    params.node_name = "coding_memory".to_string();

    let manager = cache.get(params).await;
    if let Some(manager) = &manager {
        // `if llm: manager.llm = llm` (`:49-50`, divergence 3).
        if llm.is_some() {
            manager.set_llm(llm);
        }
        log::info!("[memory] initialized Coding Memory manager for: {coding_memory_dir}");
    }
    manager
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::BaseError;
    use crate::memory::lite::testing::{StubWorkspace, TempDir};
    use crate::models::client::BaseModelClient;
    use crate::models::message::{AssistantMessage, BaseMessage};
    use crate::models::{AssistantMessageChunk, ModelClientConfig};
    use crate::tools::tool_info::ToolInfo;
    use futures::Stream;
    use serial_test::serial;
    use std::env;
    use std::pin::Pin;

    const SWITCH: &str = "MEMORY_ENABLED";

    /// An llm that is never invoked — the bootstrap test only reads the handle
    /// back off the manager.
    struct StubClient;

    #[async_trait::async_trait]
    impl BaseModelClient for StubClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Result<AssistantMessage, BaseError> {
            Ok(AssistantMessage::new(""))
        }

        fn stream(
            &self,
            _model: &str,
            _messages: &[BaseMessage],
            _tools: Option<&[ToolInfo]>,
        ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    fn stub_llm() -> Arc<Model> {
        Arc::new(Model::with_client(
            Box::new(StubClient),
            ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
            None,
        ))
    }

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
        // `if not is_memory_enabled()` (`:31`).
        let temp = TempDir::new("coding_tools_off");
        let cache = MemoryManagerCache::new();

        let previous = set_switch(Some("0"));
        let manager = init_memory_manager_async(
            &cache,
            Arc::new(StubWorkspace::default_schema(temp.path())),
            "default",
            None,
            None,
        )
        .await;
        restore_switch(previous);

        assert!(manager.is_none());
    }

    #[tokio::test]
    #[serial]
    async fn the_manager_is_the_coding_node_and_carries_the_llm() {
        // `:44-52` — `node_name="coding_memory"`, then `manager.llm = llm`.
        let temp = TempDir::new("coding_tools_on");
        let cache = MemoryManagerCache::new();
        let workspace = StubWorkspace::new(temp.path()).with_node("coding_memory", "coding_memory");
        assert_eq!(
            workspace.node_path("coding_memory"),
            Some(temp.join("coding_memory"))
        );

        let previous = set_switch(Some("true"));
        let manager =
            init_memory_manager_async(&cache, Arc::new(workspace.clone()), "default", None, None)
                .await;
        let without_llm = manager.clone().expect("manager");
        assert!(without_llm.llm().is_none());

        // Same key, so the cache answers the manager built above.
        let llm = stub_llm();
        let manager = init_memory_manager_async(
            &cache,
            Arc::new(workspace),
            "default",
            None,
            Some(Arc::clone(&llm)),
        )
        .await;
        restore_switch(previous);

        let manager = manager.expect("manager");
        assert!(Arc::ptr_eq(&manager, &without_llm));
        assert_eq!(manager.node_name(), "coding_memory");
        assert_eq!(
            manager.memory_dir(),
            temp.join("coding_memory").to_string_lossy()
        );
        assert!(manager.llm().is_some_and(|seen| Arc::ptr_eq(&seen, &llm)));

        manager.close().await;
    }
}
