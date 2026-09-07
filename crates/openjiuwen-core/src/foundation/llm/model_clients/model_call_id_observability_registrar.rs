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

use std::collections::HashMap;
use std::sync::Arc;

use super::client::OpenAICompatibleFactory;
use super::client::ModelClientFactory;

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
pub fn ensure_default_factories(map: &mut HashMap<String, Arc<dyn ModelClientFactory>>) {
    if map.contains_key("OpenAI") {
        return;
    }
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
    // InferenceAffinity (vLLM) — registered under PascalCase + snake_case alias.
    let inference_affinity: Arc<dyn ModelClientFactory> =
        Arc::new(crate::foundation::llm::inference_affinity_client::InferenceAffinityFactory::default_factory());
    for name in ["InferenceAffinity", "inference_affinity"] {
        map.insert(name.to_string(), inference_affinity.clone());
    }
    // DashScope multimodal (image/speech/video) — distinct from the chat
    // registration above.
    let dashscope_multimodal: Arc<dyn ModelClientFactory> =
        Arc::new(crate::foundation::llm::dash_scope_client::DashScopeMultimodalFactory);
    map.insert("DashScopeMultimodal".to_string(), dashscope_multimodal);
}
