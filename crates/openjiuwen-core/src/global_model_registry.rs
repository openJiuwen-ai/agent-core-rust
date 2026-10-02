//! 进程级全局模型注册表端口 —— `workflow` 的 LLM 组件按 `model_id` 取模型的
//! 统一入口（Java origin：`Runner.resourceMgr().getModel(id)` 的静态访问习惯）。
//!
//! 依赖单向化：`workflow/components/llm`（C34）不再回指 `runner`，而是经本
//! 端口读同一份 `ResourceMgr`。`Runner::global()` 首次初始化时单实例两槽安装
//! （见 [`init`]）——本端口的 `Arc` 与 `Runner::global()` 返回的 `Arc` 指向同一
//! `RwLock` 分配，写经任一槽对另一槽立即可见。仅暴露读路径一个方法：
//! `get_model`（写路径仍走 `runner::ResourceMgr`）。
//!
//! 与 [`crate::global_tool_registry`] 同构：trait 方法是**同步**的，异步性落在
//! 调用方对 `RwLock` 的 `.read().await` 上（Python 的
//! `await Runner.resource_mgr.get_model(id=...)` 因此逐字对位：await 的那一步是
//! 取锁，取到后同 Python 一样是一条同步查表）。

use std::sync::{Arc, OnceLock};

use tokio::sync::RwLock;

use crate::models::model::Model;

/// Read-only model-query port (mirrors Java `Runner.resourceMgr().getModel`).
pub trait GlobalModelRegistry: Send + Sync {
    /// Get a model by id (any tag) — mirrors Java `getModel(id)` /
    /// Python `Runner.resource_mgr.get_model(id=...)` (llm_comp.py:633-634).
    fn get_model(&self, id: &str) -> Option<Arc<Model>>;
}

static GLOBAL: OnceLock<Arc<RwLock<dyn GlobalModelRegistry>>> = OnceLock::new();

/// The process-global model registry (mirrors `Runner.resourceMgr()` access).
///
/// Returns `None` when no runner has been started — the Rust analogue of
/// Python's `Runner.resource_mgr` being unset. Callers turn that into their own
/// typed error (llm_comp.py:625-630's `failed to create llm instance`).
pub fn global() -> Option<Arc<RwLock<dyn GlobalModelRegistry>>> {
    GLOBAL.get().cloned()
}

/// Install the single shared instance (called from `Runner::global()`'s
/// get_or_init; idempotent — repeated calls are ignored).
pub(crate) fn init(mgr: Arc<RwLock<dyn GlobalModelRegistry>>) {
    let _ = GLOBAL.set(mgr);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::AssistantMessage;
    use crate::models::model_clients::client::BaseModelClient;
    use crate::models::model_request_config::{ModelClientConfig, ModelRequestConfig};

    /// Stub `BaseModelClient` so the port test needs no live HTTP endpoint
    /// (same pattern as `single_agent::react_agent`'s `StubClient`).
    struct StubClient;

    #[async_trait::async_trait]
    impl BaseModelClient for StubClient {
        async fn invoke(
            &self,
            _model: &str,
            _messages: &[crate::models::message::BaseMessage],
            _tools: Option<&[crate::tools::tool_info::ToolInfo]>,
        ) -> Result<AssistantMessage, crate::common::exception::BaseError> {
            Ok(AssistantMessage::new("stub"))
        }
        fn stream(
            &self,
            _model: &str,
            _messages: &[crate::models::message::BaseMessage],
            _tools: Option<&[crate::tools::tool_info::ToolInfo]>,
        ) -> std::pin::Pin<
            Box<
                dyn futures::Stream<
                        Item = Result<
                            crate::models::chunk::AssistantMessageChunk,
                            crate::common::exception::BaseError,
                        >,
                    > + Send,
            >,
        > {
            Box::pin(futures::stream::empty())
        }
    }

    /// A registry that hands out one pre-built model under `"stub-model"`.
    struct StubRegistry {
        model: Option<Arc<Model>>,
    }

    impl GlobalModelRegistry for StubRegistry {
        fn get_model(&self, id: &str) -> Option<Arc<Model>> {
            if id == "stub-model" {
                self.model.clone()
            } else {
                None
            }
        }
    }

    /// The stub model both tests hang off (`"stub-model"` → `stub-model-name`).
    fn stub_model() -> Arc<Model> {
        Arc::new(Model::with_client(
            Box::new(StubClient),
            ModelClientConfig::new("OpenAI", "stub", "http://localhost"),
            Some(ModelRequestConfig {
                model_name: "stub-model-name".to_string(),
                ..Default::default()
            }),
        ))
    }

    #[tokio::test]
    async fn installed_registry_resolves_by_id() {
        // The port's read shape. Exercised directly on a local instance rather
        // than through `GLOBAL`: the whole crate's test suite shares one
        // process, and any test that calls `Runner::global()` has already
        // installed the real `ResourceMgr` slot (see the `init` test below for
        // the global path, which therefore skips in that situation).
        let registry = StubRegistry {
            model: Some(stub_model()),
        };
        assert_eq!(
            registry
                .get_model("stub-model")
                .expect("model")
                .model_name(),
            "stub-model-name"
        );
        assert!(registry.get_model("missing").is_none());
    }

    #[test]
    fn init_installs_the_global_slot_once() {
        // `init` is `OnceLock::set` — idempotent, and a no-op when another test
        // (or `Runner::global()`) got there first.
        if global().is_some() {
            return; // the runner slot won the race; nothing to assert here
        }
        init(Arc::new(RwLock::new(StubRegistry {
            model: Some(stub_model()),
        })));
        assert!(global().is_some(), "init installs the global slot");
    }

    #[test]
    fn re_init_is_ignored() {
        // Second call must not panic or replace the slot (`let _ = GLOBAL.set`).
        init(Arc::new(RwLock::new(StubRegistry { model: None })));
        init(Arc::new(RwLock::new(StubRegistry { model: None })));
    }
}
