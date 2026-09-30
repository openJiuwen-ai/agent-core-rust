//! ModelCallIdAwareDashScopeModelClient - stamps `model_call_id` / `taskId`
//! on the Before-request LLM log for the DashScope client.
//!
//! Mirrors Java
//! `com.openjiuwen.core.foundation.llm.model_clients.ModelCallIdAwareDashScopeModelClient`
//! (extension-side decorator that overrides `buildRequestParams` to route
//! through `ModelCallIdBuildRequestParams.build`).
//!
//! Rust wiring note: `DashScopeModelClient` (see [`super::dash_scope_client`])
//! delegates chat to an inner OpenAI-compatible client
//! (`self.chat_client`, built by the same factory registry entry the
//! observability registrar registers under `"DashScope"`), and that client's
//! `build_request_params` tail runs
//! [`model_call_id_aware_openai_compatible_model_client::log_before_request_ready`]
//! with `client_provider = "DashScope"`. So DashScope chat already rides the
//! aware log path Java provides through this class — there is no separate
//! DashScope request assembly to decorate, and no additional code lives here.
