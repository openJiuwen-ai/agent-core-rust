//! Host-provided embedding backend for builtin Toollery.

use std::sync::Arc;

use crate::host_services::{
    PluginEmbeddingInputKind, PluginEmbeddingProvider, PluginEmbeddingRequest,
    PluginEmbeddingResponse, PLUGIN_EMBEDDING_SCHEMA_VERSION,
};

use crate::engine::index::EmbeddingBackend;

pub(crate) const DEFAULT_HOST_EMBEDDING_MAX_BATCH_SIZE: usize = 16;
pub(crate) const MAX_HOST_EMBEDDING_MAX_BATCH_SIZE: usize = 256;

/// Embedding backend that delegates to a runtime-owned host provider.
pub struct HostEmbeddingBackend {
    provider: Arc<dyn PluginEmbeddingProvider>,
    provider_id: String,
    backend_id: String,
    manifest_id: String,
    runtime_cache_key: String,
    vector_dimension: usize,
    max_batch_size: usize,
}

impl HostEmbeddingBackend {
    /// Creates a host backend with the identity expected from every response.
    pub fn new(
        provider: Arc<dyn PluginEmbeddingProvider>,
        provider_id: &str,
        backend_id: &str,
        vector_dimension: usize,
    ) -> anyhow::Result<Self> {
        Self::new_with_max_batch_size(
            provider,
            provider_id,
            backend_id,
            vector_dimension,
            DEFAULT_HOST_EMBEDDING_MAX_BATCH_SIZE,
        )
    }

    pub(crate) fn new_with_max_batch_size(
        provider: Arc<dyn PluginEmbeddingProvider>,
        provider_id: &str,
        backend_id: &str,
        vector_dimension: usize,
        max_batch_size: usize,
    ) -> anyhow::Result<Self> {
        let provider_id = provider_id.trim();
        let backend_id = backend_id.trim();
        anyhow::ensure!(
            !provider_id.is_empty(),
            "host embedding provider_id is required"
        );
        anyhow::ensure!(
            !backend_id.is_empty(),
            "host embedding backend_id is required"
        );
        anyhow::ensure!(
            vector_dimension > 0,
            "host embedding dimension must be non-zero"
        );
        anyhow::ensure!(
            (1..=MAX_HOST_EMBEDDING_MAX_BATCH_SIZE).contains(&max_batch_size),
            "host embedding max_batch_size must be between 1 and 256"
        );
        let provider_instance = Arc::as_ptr(&provider) as *const () as usize;
        let manifest_id = format!(
            "host-v2:{}:{provider_id}:{}:{backend_id}:{vector_dimension}",
            provider_id.len(),
            backend_id.len()
        );
        Ok(Self {
            provider,
            provider_id: provider_id.to_string(),
            backend_id: backend_id.to_string(),
            runtime_cache_key: format!("{manifest_id}:provider-{provider_instance:x}"),
            manifest_id,
            vector_dimension,
            max_batch_size,
        })
    }

    async fn embed(
        &self,
        input_kind: PluginEmbeddingInputKind,
        texts: Vec<String>,
    ) -> anyhow::Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let expected_count = texts.len();
        let response = self
            .provider
            .embed(PluginEmbeddingRequest {
                schema_version: PLUGIN_EMBEDDING_SCHEMA_VERSION,
                input_kind,
                texts,
            })
            .await
            .map_err(|_| anyhow::anyhow!("host embedding execution failed"))?;
        self.validate_response(&response, expected_count)?;
        Ok(response.vectors)
    }

    fn validate_response(
        &self,
        response: &PluginEmbeddingResponse,
        expected_count: usize,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            response.schema_version == PLUGIN_EMBEDDING_SCHEMA_VERSION,
            "host embedding response schema mismatch"
        );
        anyhow::ensure!(
            response.provider_id == self.provider_id,
            "host embedding response provider identity mismatch"
        );
        anyhow::ensure!(
            response.backend_id == self.backend_id,
            "host embedding response backend identity mismatch"
        );
        anyhow::ensure!(
            response.vectors.len() == expected_count,
            "host embedding response vector count mismatch"
        );

        let dimension = response
            .vectors
            .first()
            .map(Vec::len)
            .filter(|dimension| *dimension > 0)
            .ok_or_else(|| anyhow::anyhow!("host embedding response vector is empty"))?;
        anyhow::ensure!(
            response
                .vectors
                .iter()
                .all(|vector| vector.len() == dimension),
            "host embedding response vector dimensions differ"
        );
        anyhow::ensure!(
            response
                .vectors
                .iter()
                .flatten()
                .all(|value| value.is_finite()),
            "host embedding response contains a non-finite value"
        );

        anyhow::ensure!(
            dimension == self.vector_dimension,
            "host embedding response dimension mismatch"
        );
        Ok(())
    }
}

#[async_trait::async_trait]
impl EmbeddingBackend for HostEmbeddingBackend {
    fn id(&self) -> &str {
        &self.manifest_id
    }

    fn runtime_cache_key(&self) -> String {
        self.runtime_cache_key.clone()
    }

    fn expected_dimension(&self) -> Option<usize> {
        Some(self.vector_dimension)
    }

    async fn embed_query(&self, text: &str) -> anyhow::Result<Vec<f32>> {
        let mut vectors = self
            .embed(PluginEmbeddingInputKind::Query, vec![text.to_string()])
            .await?;
        vectors
            .pop()
            .ok_or_else(|| anyhow::anyhow!("host embedding query response is empty"))
    }

    async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        let mut vectors = Vec::with_capacity(texts.len());
        for chunk in texts.chunks(self.max_batch_size) {
            vectors.extend(
                self.embed(PluginEmbeddingInputKind::Document, chunk.to_vec())
                    .await?,
            );
        }
        Ok(vectors)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use crate::host_services::{
        PluginEmbeddingError, PluginEmbeddingFuture, PluginEmbeddingInputKind,
        PluginEmbeddingProvider, PluginEmbeddingRequest, PluginEmbeddingResponse,
        PLUGIN_EMBEDDING_SCHEMA_VERSION,
    };

    use super::HostEmbeddingBackend;
    use crate::engine::index::EmbeddingBackend;

    struct RecordingProvider {
        requests: Arc<Mutex<Vec<PluginEmbeddingRequest>>>,
        responses: Mutex<VecDeque<Result<PluginEmbeddingResponse, PluginEmbeddingError>>>,
    }

    impl RecordingProvider {
        fn new(responses: Vec<PluginEmbeddingResponse>) -> Self {
            Self {
                requests: Arc::new(Mutex::new(Vec::new())),
                responses: Mutex::new(responses.into_iter().map(Ok).collect()),
            }
        }
    }

    impl PluginEmbeddingProvider for RecordingProvider {
        fn embed(&self, request: PluginEmbeddingRequest) -> PluginEmbeddingFuture<'_> {
            self.requests.lock().expect("requests").push(request);
            let response = self.responses.lock().expect("responses").pop_front();
            Box::pin(async move {
                response.unwrap_or_else(|| {
                    Err(PluginEmbeddingError::Execution(
                        "missing fake response".to_string(),
                    ))
                })
            })
        }
    }

    fn response(vectors: Vec<Vec<f32>>) -> PluginEmbeddingResponse {
        PluginEmbeddingResponse {
            schema_version: PLUGIN_EMBEDDING_SCHEMA_VERSION,
            provider_id: "huawei-label-analyzer".to_string(),
            backend_id: "doc-embedding-v1".to_string(),
            vectors,
        }
    }

    #[tokio::test]
    async fn forwards_query_and_document_kinds_and_preserves_vectors() {
        let provider = Arc::new(RecordingProvider::new(vec![
            response(vec![vec![1.0, 0.0]]),
            response(vec![vec![0.0, 1.0], vec![0.5, 0.5]]),
        ]));
        let backend = HostEmbeddingBackend::new(
            provider.clone(),
            "huawei-label-analyzer",
            "doc-embedding-v1",
            2,
        )
        .expect("host backend");

        assert_eq!(
            backend.id(),
            "host-v2:21:huawei-label-analyzer:16:doc-embedding-v1:2"
        );
        assert_eq!(backend.embed_query("query").await.unwrap(), vec![1.0, 0.0]);
        assert_eq!(
            backend
                .embed_batch(&["first".to_string(), "second".to_string()])
                .await
                .unwrap(),
            vec![vec![0.0, 1.0], vec![0.5, 0.5]]
        );

        let requests = provider.requests.lock().expect("requests");
        assert_eq!(requests[0].input_kind, PluginEmbeddingInputKind::Query);
        assert_eq!(requests[0].texts, vec!["query"]);
        assert_eq!(requests[1].input_kind, PluginEmbeddingInputKind::Document);
        assert_eq!(requests[1].texts, vec!["first", "second"]);
    }

    #[tokio::test]
    async fn splits_document_embeddings_at_the_configured_host_batch_boundary() {
        let provider = Arc::new(RecordingProvider::new(vec![
            response(vec![vec![1.0, 0.0], vec![2.0, 0.0]]),
            response(vec![vec![3.0, 0.0]]),
        ]));
        let backend = HostEmbeddingBackend::new_with_max_batch_size(
            provider.clone(),
            "huawei-label-analyzer",
            "doc-embedding-v1",
            2,
            2,
        )
        .expect("host backend");

        let vectors = backend
            .embed_batch(&[
                "first".to_string(),
                "second".to_string(),
                "third".to_string(),
            ])
            .await
            .expect("chunked host embeddings");

        assert_eq!(
            vectors,
            vec![vec![1.0, 0.0], vec![2.0, 0.0], vec![3.0, 0.0]]
        );
        let requests = provider.requests.lock().expect("requests");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].input_kind, PluginEmbeddingInputKind::Document);
        assert_eq!(requests[0].texts, vec!["first", "second"]);
        assert_eq!(requests[1].input_kind, PluginEmbeddingInputKind::Document);
        assert_eq!(requests[1].texts, vec!["third"]);
    }

    #[tokio::test]
    async fn defaults_host_document_batches_to_16_texts() {
        let first_batch = (0..16).map(|index| vec![index as f32, 0.0]).collect();
        let provider = Arc::new(RecordingProvider::new(vec![
            response(first_batch),
            response(vec![vec![16.0, 0.0]]),
        ]));
        let backend = HostEmbeddingBackend::new(
            provider.clone(),
            "huawei-label-analyzer",
            "doc-embedding-v1",
            2,
        )
        .expect("host backend");
        let texts = (0..17).map(|index| format!("document-{index}")).collect::<Vec<_>>();

        let vectors = backend
            .embed_batch(&texts)
            .await
            .expect("default chunked host embeddings");

        assert_eq!(vectors.len(), 17);
        assert_eq!(vectors[16], vec![16.0, 0.0]);
        let requests = provider.requests.lock().expect("requests");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].texts.len(), 16);
        assert_eq!(requests[1].texts.len(), 1);
    }

    #[test]
    fn rejects_host_batch_sizes_outside_the_supported_range() {
        for max_batch_size in [0, 257] {
            let provider = Arc::new(RecordingProvider::new(Vec::new()));
            let error = match HostEmbeddingBackend::new_with_max_batch_size(
                provider,
                "huawei-label-analyzer",
                "doc-embedding-v1",
                2,
                max_batch_size,
            ) {
                Err(error) => error,
                Ok(_) => panic!("invalid host batch size must fail fast"),
            };

            assert_eq!(
                error.to_string(),
                "host embedding max_batch_size must be between 1 and 256"
            );
        }
    }

    #[tokio::test]
    async fn rejects_identity_count_dimension_and_non_finite_contract_violations() {
        let wrong_identity = PluginEmbeddingResponse {
            provider_id: "unexpected-provider".to_string(),
            ..response(vec![vec![1.0, 0.0]])
        };
        let provider = Arc::new(RecordingProvider::new(vec![
            wrong_identity,
            response(vec![vec![1.0, 0.0]]),
            response(vec![vec![1.0], vec![0.0, 1.0]]),
            response(vec![vec![f32::NAN, 0.0]]),
        ]));
        let backend = HostEmbeddingBackend::new(
            provider,
            "huawei-label-analyzer",
            "doc-embedding-v1",
            2,
        )
        .expect("host backend");

        assert!(backend.embed_query("query").await.is_err());
        assert!(backend
            .embed_batch(&["first".to_string(), "second".to_string()])
            .await
            .is_err());
        assert!(backend
            .embed_batch(&["first".to_string(), "second".to_string()])
            .await
            .is_err());
        assert!(backend.embed_query("query").await.is_err());
    }

    #[tokio::test]
    async fn rejects_dimension_different_from_configured_contract() {
        let provider = Arc::new(RecordingProvider::new(vec![response(vec![vec![
            1.0, 0.0, 0.0,
        ]])]));
        let backend = HostEmbeddingBackend::new(
            provider,
            "huawei-label-analyzer",
            "doc-embedding-v1",
            2,
        )
        .expect("host backend");

        let error = backend
            .embed_query("query")
            .await
            .expect_err("configured dimension must be enforced on the first response");

        assert_eq!(error.to_string(), "host embedding response dimension mismatch");
    }
}
