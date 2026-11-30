//! ModelCallIdObservabilityRegistrar - installs model-client factories whose
//! requests carry `model_call_id` / `taskId` on the Before-request LLM logs.
//!
//! Mirrors Java
//! `com.openjiuwen.core.foundation.llm.model_clients.ModelCallIdObservabilityRegistrar`
//! (extension-side `ensureRegistered()` that first installs the built-in
//! factories, then replaces them with `ModelCallIdAware*` variants).
//!
//! Java needs the replace step because the `openjiuwen_src` base factories
//! build plain clients and the observability decorator lives in the extension
//! module. Rust has no base/extension split: the factories this registrar
//! installs construct clients whose `build_request_params` already ends in the
//! aware log tail (see `model_call_id_aware_*_model_client` modules), so a
//! single idempotent registration is the whole story — exactly the state Java
//! reaches only *after* `ModelCallIdObservabilityRegistrar.ensureRegistered()`.
//!
//! **二级刀（§3.2 models 组）**：本文件住在面里（恒在），但三个注册段各随自己
//! 的 provider 刀 —— 关刀即该 provider 不再有内置注册名（`setup` 时按需
//! `register_custom_model` 或宿主自注册仍可）。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::client::ModelClientFactory;
#[cfg(feature = "models-openai")]
use super::openai_client::OpenAICompatibleFactory;

/// Install the built-in factories under their known provider names.
/// Idempotent. Mirrors Java's
/// `DefaultModelClientFactories.ensureRegistered()` followed by the
/// `ModelCallIdObservabilityRegistrar` aware-factory replacement — here in one
/// step because the registered factories already build call-id-aware clients.
///
/// DashScope is registered here as OpenAI-compatible because jiuwen-bbp uses it
/// for text chat (DashScope exposes an OpenAI-compatible endpoint); the
/// multimodal DashScope client is registered separately under
/// `"DashScopeMultimodal"` so callers that need image/speech/video resolve to
/// the multimodal-capable client. InferenceAffinity is registered under both
/// `"InferenceAffinity"` and `"inference_affinity"` (PascalCase + snake_case
/// alias) so vLLM callers using either form resolve.
///
/// 幂等哨兵用**本模块 `OnceLock`**，不再探测 `"OpenAI"` 键——关 `models-openai`
/// 刀时该键永不出现，用键探测会让本函数每次调用都重装一遍。
pub fn ensure_default_factories(map: &mut HashMap<String, Arc<dyn ModelClientFactory>>) {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    if INSTALLED.get().is_some() {
        return;
    }
    // OpenAI 兼容族（含 DashScope 文本 chat）——随 `models-openai`。
    #[cfg(feature = "models-openai")]
    {
        let openai_compat: Arc<dyn ModelClientFactory> = Arc::new(OpenAICompatibleFactory);
        for name in [
            "OpenAI",
            "OpenRouter",
            "SiliconFlow",
            "DeepSeek",
            "DashScope",
            "intelli_router",
        ] {
            map.insert(name.to_string(), openai_compat.clone());
        }
    }
    // InferenceAffinity (vLLM) — registered under PascalCase + snake_case alias.
    #[cfg(feature = "models-inference-affinity")]
    {
        let inference_affinity: Arc<dyn ModelClientFactory> = Arc::new(
            crate::models::inference_affinity_client::InferenceAffinityFactory::default_factory(),
        );
        for name in ["InferenceAffinity", "inference_affinity"] {
            map.insert(name.to_string(), inference_affinity.clone());
        }
    }
    // DashScope multimodal (image/speech/video) — distinct from the chat
    // registration above.
    #[cfg(feature = "models-dashscope")]
    {
        let dashscope_multimodal: Arc<dyn ModelClientFactory> =
            Arc::new(crate::models::dash_scope_client::DashScopeMultimodalFactory);
        map.insert("DashScopeMultimodal".to_string(), dashscope_multimodal);
    }
    let _ = INSTALLED.set(());
}
