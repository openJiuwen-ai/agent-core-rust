mod controller_output_converter_test;
#[cfg(feature = "models-openai")]
use openjiuwen_core::models::{model_http as http, ModelClientConfig};
#[cfg(feature = "models-openai")]
static REGISTRY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
#[cfg(feature = "models-openai")]
struct Provider(std::sync::Arc<dyn http::ModelHttpEngine>);
#[cfg(feature = "models-openai")]
impl http::ModelHttpEngineProvider for Provider {
    fn create(&self, _: &ModelClientConfig) -> Option<std::sync::Arc<dyn http::ModelHttpEngine>> {
        Some(self.0.clone())
    }
}
#[cfg(feature = "models-openai")]
fn config() -> ModelClientConfig {
    let mut cfg = ModelClientConfig::new("OpenAI", "test-key", "http://127.0.0.1:9/v1///");
    cfg.timeout = 1.2348;
    cfg
}
#[cfg(feature = "models-openai")]
mod engine_backed_open_ai_compatible_model_client_test;
#[cfg(feature = "models-openai")]
mod model_call_id_aware_streaming_whitespace_test;
#[cfg(feature = "models-openai")]
mod model_http_engine_registry_test;
