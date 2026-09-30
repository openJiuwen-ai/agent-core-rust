//! LLM provider clients — mirrors Java
//! `com.openjiuwen.core.foundation.llm.model_clients` package.
//!
//! Each provider keeps its own request-body assembly (differences: request
//! sanitization / cache keys), plus the shared `ModelCallIdBuildRequestParams`
//! helper (framework `Before request ...` + `[LLM-WIRE-IN]` log tags). The
//! `BaseModelClient` trait / config merge / message conversion stay in
//! [`client`] so concrete clients reuse them per provider.

pub mod client;
pub mod dash_scope_client;
pub mod function_client;
pub mod inference_affinity_client;
pub mod model_call_id_aware_dash_scope_model_client;
pub mod model_call_id_aware_inference_affinity_model_client;
pub mod model_call_id_aware_openai_compatible_model_client;
pub mod model_call_id_build_request_params;
pub mod model_call_id_observability_registrar;
