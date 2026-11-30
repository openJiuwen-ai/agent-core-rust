//! OpenAI-compatible remote embedding backend for toollery.
//!
//! Sends `POST {base_url}/embeddings` with bearer auth; parses the standard
//! `{ data: [{ embedding: [...] }] }` response shape.
//! Bounded retry (3 attempts) with exponential backoff on 429 / network errors.

use serde::{Deserialize, Serialize};
use std::time::Duration;
use crate::net_exec::{
    ExecutorHttpClient, HttpDiagnosticsHandle, HttpExecutionOptions, HttpReplayAuthorization,
    HttpRetryPolicy, NetworkRetryBudget, RetryBackoff, RetryPolicySource,
};

use crate::engine::config::EmbeddingConfig;

const MAX_ATTEMPTS: u8 = 3;
const EMBEDDING_LOGICAL_TIMEOUT: Duration = Duration::from_secs(30);
const INITIAL_RETRY_BACKOFF: Duration = Duration::from_millis(500);
const MAX_RETRY_BACKOFF: Duration = Duration::from_secs(8);

/// Remote embedding backend that calls an OpenAI-compatible `/embeddings` API.
pub struct RemoteEmbeddingBackend {
    client: ExecutorHttpClient,
    base_url: String,
    model: String,
    api_key: Option<String>,
    manifest_id: String,
    runtime_cache_key: String,
}

impl RemoteEmbeddingBackend {
    /// Build from an `EmbeddingConfig` using a host-managed HTTP capability.
    pub fn new(client: ExecutorHttpClient, cfg: &EmbeddingConfig) -> Self {
        let base_url = cfg.base_url.trim_end_matches('/').to_string();
        let model = cfg.model.clone();
        let vector_space_identity =
            format!("{}:{base_url}:{}:{model}", base_url.len(), model.len());
        let request_identity = format!(
            "{vector_space_identity}\0{}",
            cfg.api_key.as_deref().unwrap_or_default()
        );
        Self {
            client: client.with_retry_support(),
            base_url,
            model,
            api_key: cfg.api_key.clone(),
            manifest_id: format!(
                "remote-v2:{}",
                crate::engine::docs::compute_source_hash(vector_space_identity.as_bytes())
            ),
            runtime_cache_key: format!(
                "remote-request-v1:{}",
                crate::engine::docs::compute_source_hash(request_identity.as_bytes())
            ),
        }
    }

    /// Post a batch of texts and return the parsed embedding vectors.
    async fn call_api(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(vec![]);
        }

        let url = format!("{}/embeddings", self.base_url);
        let body = EmbeddingRequest {
            model: self.model.clone(),
            input: texts.to_vec(),
        };

        let mut request = self
            .client
            .post(&url)
            .timeout(EMBEDDING_LOGICAL_TIMEOUT)
            .json(&body);
        if let Some(ref key) = self.api_key {
            request = request.bearer_auth(key);
        }
        let diagnostics = HttpDiagnosticsHandle::new();
        let options = embedding_execution_options()?;
        let response = match self
            .client
            .execute_managed(request, options, diagnostics.clone())
            .await
        {
            Ok(response) => response,
            Err(_) => {
                let snapshot = diagnostics.snapshot();
                tracing::warn!(
                    attempts = snapshot.logical.attempts_started,
                    outcome = snapshot
                        .logical
                        .final_outcome
                        .map(|outcome| outcome.as_str())
                        .unwrap_or("unknown"),
                    failure_phase = snapshot
                        .request
                        .failure_phase
                        .map(|phase| phase.as_str())
                        .unwrap_or("unknown"),
                    error_category = snapshot
                        .request
                        .error
                        .map(|category| category.as_str())
                        .unwrap_or("unknown"),
                    "toollery: embedding HTTP execution failed"
                );
                anyhow::bail!("embedding API network error");
            }
        };

        if !response.status().is_success() {
            anyhow::bail!("embedding API returned HTTP {}", response.status());
        }

        let parsed: EmbeddingResponse = response
            .json()
            .await
            .map_err(|_| anyhow::anyhow!("embedding API returned invalid JSON"))?;

        Ok(parsed.data.into_iter().map(|d| d.embedding).collect())
    }
}

fn embedding_execution_options() -> anyhow::Result<HttpExecutionOptions> {
    let backoff = RetryBackoff::new(INITIAL_RETRY_BACKOFF, MAX_RETRY_BACKOFF, 0)
        .ok_or_else(|| anyhow::anyhow!("invalid embedding retry backoff policy"))?;
    let policy = HttpRetryPolicy::new(MAX_ATTEMPTS, backoff)
        .map_err(|_| anyhow::anyhow!("invalid embedding retry attempt policy"))?
        .with_retryable_statuses([reqwest::StatusCode::TOO_MANY_REQUESTS.as_u16()]);
    Ok(HttpExecutionOptions::new(
        policy,
        HttpReplayAuthorization::ExplicitReplaySafe,
        RetryPolicySource::explicit("toollery_embedding"),
        NetworkRetryBudget::new(
            EMBEDDING_LOGICAL_TIMEOUT,
            usize::from(MAX_ATTEMPTS.saturating_sub(1)),
        ),
    ))
}

#[async_trait::async_trait]
impl crate::engine::index::EmbeddingBackend for RemoteEmbeddingBackend {
    fn id(&self) -> &str {
        &self.manifest_id
    }

    fn runtime_cache_key(&self) -> String {
        self.runtime_cache_key.clone()
    }

    async fn embed_query(&self, text: &str) -> anyhow::Result<Vec<f32>> {
        let mut vecs = self.call_api(&[text.to_string()]).await?;
        vecs.pop()
            .ok_or_else(|| anyhow::anyhow!("embedding API returned empty data array"))
    }

    async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        const MAX_BATCH: usize = 10;
        if texts.len() <= MAX_BATCH {
            return self.call_api(texts).await;
        }
        let mut all_vecs = Vec::with_capacity(texts.len());
        for chunk in texts.chunks(MAX_BATCH) {
            let vecs = self.call_api(chunk).await?;
            all_vecs.extend(vecs);
        }
        Ok(all_vecs)
    }
}

// ---- wire types (private) ------------------------------------------------

#[derive(Serialize)]
struct EmbeddingRequest {
    model: String,
    input: Vec<String>,
}

#[derive(Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingData>,
}

#[derive(Deserialize)]
struct EmbeddingData {
    embedding: Vec<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::config::EmbeddingConfig;
    use axum::{extract::State, http::StatusCode, routing::post, Json, Router};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    fn install_crypto_provider() {
        let _ = rustls::crypto::CryptoProvider::install_default(
            rustls_rustcrypto::provider(),
        );
    }

    fn managed_test_client() -> ExecutorHttpClient {
        install_crypto_provider();
        ExecutorHttpClient::unmanaged(reqwest::Client::new())
    }

    #[derive(Clone)]
    struct MockEmbeddingState {
        statuses: Arc<Mutex<VecDeque<StatusCode>>>,
        bodies: Arc<Mutex<Vec<serde_json::Value>>>,
    }

    async fn mock_embedding_handler(
        State(state): State<MockEmbeddingState>,
        Json(body): Json<serde_json::Value>,
    ) -> (StatusCode, Json<serde_json::Value>) {
        state.bodies.lock().expect("bodies lock").push(body);
        let status = state
            .statuses
            .lock()
            .expect("statuses lock")
            .pop_front()
            .unwrap_or(StatusCode::OK);
        (
            status,
            Json(serde_json::json!({"data": [{"embedding": [0.25, 0.75]}]})),
        )
    }

    async fn start_mock_embedding_server(
        statuses: impl IntoIterator<Item = StatusCode>,
    ) -> (String, MockEmbeddingState, tokio::task::JoinHandle<()>) {
        let state = MockEmbeddingState {
            statuses: Arc::new(Mutex::new(statuses.into_iter().collect())),
            bodies: Arc::new(Mutex::new(Vec::new())),
        };
        let app = Router::new()
            .route("/v1/embeddings", post(mock_embedding_handler))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock embedding server");
        let address = listener.local_addr().expect("mock server address");
        let task = tokio::spawn(async move {
            axum::serve(listener, app)
                .await
                .expect("serve mock embedding API");
        });
        (format!("http://{address}/v1"), state, task)
    }

    #[test]
    fn should_strip_trailing_slash_from_base_url() {
        install_crypto_provider();
        let cfg = EmbeddingConfig {
            base_url: "https://example.com/v1/".to_string(),
            model: "test".to_string(),
            api_key: None,
            ..EmbeddingConfig::default()
        };
        let backend = RemoteEmbeddingBackend::new(managed_test_client(), &cfg);
        assert_eq!(backend.base_url, "https://example.com/v1");
    }

    #[test]
    fn should_preserve_api_key_from_config() {
        install_crypto_provider();
        let cfg = EmbeddingConfig {
            base_url: "https://example.com".to_string(),
            model: "m".to_string(),
            api_key: Some("sk-secret".to_string()),
            ..EmbeddingConfig::default()
        };
        let backend = RemoteEmbeddingBackend::new(managed_test_client(), &cfg);
        assert_eq!(backend.api_key, Some("sk-secret".to_string()));
    }

    #[test]
    fn backend_identity_distinguishes_remote_vector_spaces_without_exposing_config() {
        let first = RemoteEmbeddingBackend::new(
            managed_test_client(),
            &EmbeddingConfig {
                base_url: "https://embedding-a.example.com/v1".to_string(),
                model: "model-a".to_string(),
                ..EmbeddingConfig::default()
            },
        );
        let second = RemoteEmbeddingBackend::new(
            managed_test_client(),
            &EmbeddingConfig {
                base_url: "https://embedding-b.example.com/v1".to_string(),
                model: "model-b".to_string(),
                ..EmbeddingConfig::default()
            },
        );

        let first_id = crate::engine::index::EmbeddingBackend::id(&first);
        let second_id = crate::engine::index::EmbeddingBackend::id(&second);
        assert_ne!(first_id, second_id);
        assert!(!first_id.contains("embedding-a.example.com"));
        assert!(!first_id.contains("model-a"));
    }

    #[tokio::test]
    async fn retries_429_with_the_same_json_body_and_stops_after_three_attempts() {
        let (base_url, state, server) = start_mock_embedding_server([
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::OK,
        ])
        .await;
        let cfg = EmbeddingConfig {
            base_url,
            model: "retry-model".to_string(),
            api_key: Some("sk-test".to_string()),
            ..EmbeddingConfig::default()
        };
        let backend = RemoteEmbeddingBackend::new(managed_test_client(), &cfg);

        let embeddings = backend
            .call_api(&["same input".to_string()])
            .await
            .expect("third attempt should succeed");

        server.abort();
        assert_eq!(embeddings, vec![vec![0.25, 0.75]]);
        let bodies = state.bodies.lock().expect("bodies lock");
        assert_eq!(bodies.len(), 3);
        assert!(bodies.windows(2).all(|pair| pair[0] == pair[1]));
    }

    #[tokio::test]
    async fn does_not_retry_unlisted_5xx_statuses() {
        let (base_url, state, server) =
            start_mock_embedding_server([StatusCode::INTERNAL_SERVER_ERROR]).await;
        let cfg = EmbeddingConfig {
            base_url,
            model: "one-shot-5xx".to_string(),
            api_key: Some("sk-test".to_string()),
            ..EmbeddingConfig::default()
        };
        let backend = RemoteEmbeddingBackend::new(managed_test_client(), &cfg);

        let error = backend
            .call_api(&["input".to_string()])
            .await
            .expect_err("500 should remain one-shot");

        server.abort();
        assert_eq!(
            error.to_string(),
            "embedding API returned HTTP 500 Internal Server Error"
        );
        assert_eq!(state.bodies.lock().expect("bodies lock").len(), 1);
    }

    /// Integration test against a real API; only runs when
    /// `TOOLLERY_EMBEDDING_SMOKE=1` and `DASHSCOPE_API_KEY` are set.
    #[tokio::test]
    async fn could_embed_single_text_against_live_api() {
        use crate::engine::index::EmbeddingBackend;

        if std::env::var("TOOLLERY_EMBEDDING_SMOKE").as_deref() != Ok("1") {
            return;
        }
        let api_key = match std::env::var("DASHSCOPE_API_KEY") {
            Ok(k) if !k.is_empty() => k,
            _ => return,
        };
        install_crypto_provider();
        let cfg = EmbeddingConfig {
            api_key: Some(api_key),
            ..EmbeddingConfig::default()
        };
        let backend = RemoteEmbeddingBackend::new(managed_test_client(), &cfg);
        let vec = backend.embed_query("search files").await.unwrap();
        assert!(!vec.is_empty());
        let norm: f32 = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!(norm > 0.5, "norm was {norm}");
    }
}
