//! Embedding providers for the coding-memory engine — the port of
//! `openjiuwen/core/memory/lite/embeddings.py`.
//!
//! `lite`'s vector half sits behind [`EmbeddingProvider`]: the manager keeps
//! one provider plus its [`EmbeddingProvider::config_fingerprint`], and a
//! fingerprint change is what triggers a full reindex and a fresh embedding
//! cache. Only one provider survives the port — the OpenAI-compatible HTTP
//! client, which covers DashScope and OpenAI alike — because plan §D8 drops the
//! four external SDK-backed providers.
//!
//! # Divergences (documented)
//!
//! 1. **The ABC is a trait.** `id` / `model` / `dims` were class attributes
//!    overridden by instance attributes; here they are accessor methods, and
//!    [`OpenAICompatibleEmbeddingProvider`] answers `""` for an absent model
//!    (upstream's `self.model` may be `None`, and its fingerprint already
//!    spells that as `self.model or ''`).
//! 2. **`httpx.AsyncClient` becomes `reqwest::Client`,** built eagerly in
//!    [`OpenAICompatibleEmbeddingProvider::new`] with upstream's 60-second
//!    timeout. Upstream defers construction to the first request; a
//!    `reqwest::Client` is a cheap `Arc` handle with a connection pool, so
//!    there is nothing to defer.
//! 3. **The api-key hash in the fingerprint is FNV-1a-64, not
//!    `sha256[:16]`** — the same substitution as `internal.rs` divergence 2
//!    (`sha2` is not a dependency). Like upstream's, it is a *truncated*
//!    digest, so the raw key never reaches a log line or a cache key.
//! 4. **Upstream's `ValueError`/`RuntimeError` become [`BaseError`].** A missing
//!    provider or api key is `PARAM_ERROR` (188001, the port's translation of a
//!    upstream `ValueError` — same treatment as
//!    `long_term/common/kv_prefix_registry.rs`); a failed HTTP call is
//!    `RETRIEVAL_EMBEDDING_REQUEST_CALL_FAILED` (155004, "reason:
//!    {error_msg}"), which is the retrieval band's existing code for exactly
//!    this failure.
//! 5. **`create_embedding_provider`'s `model` argument is ignored, as
//!    upstream.** The provider's model always comes from
//!    `embedding_config.model_name`; upstream's parameter is dead, and the port
//!    keeps the parameter (underscored) so the call site reads the same.
//! 6. **A non-object element in the response's `data` yields an empty vector.**
//!    Upstream would raise `AttributeError` on `item.get`; the port's
//!    `Value::get` answers `None` and the element degrades to `[]` (this is
//!    unreachable against a well-formed endpoint).
//! 7. **`create_embedding_provider` returns the concrete provider,** not the
//!    trait object upstream's return annotation names — only one concrete
//!    provider exists after D8, so the boxing decision belongs to the caller.
//! 8. **`resolve_embedding_config_from_env` keeps `os.getenv(name, fallback)`
//!    semantics exactly:** an environment variable that is *set but empty*
//!    suppresses the fallback and fails the final all-present check, as in
//!    Python. A non-UTF-8 value counts as unset.

use std::env;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::lite::internal::{hash_text, parse_embedding};
use crate::memory::storage::embedding::EmbeddingConfig;

/// Python `OpenAICompatibleEmbeddingProvider.id` (`embeddings.py:44`).
const OPENAI_COMPATIBLE_ID: &str = "openai_compatible";

/// Python `self.dims = 1024` (`embeddings.py:57`) — replaced by the first
/// response's vector length (`:130`).
const DEFAULT_DIMS: i64 = 1024;

/// Python `httpx.AsyncClient(timeout=60.0)` (`embeddings.py:79`).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Python `EmbeddingProvider` (`embeddings.py:11`).
#[async_trait]
pub trait EmbeddingProvider: Send + Sync {
    /// Python `id` (`:14`).
    fn id(&self) -> &str {
        "base"
    }

    /// Python `model` (`:15`).
    fn model(&self) -> &str {
        "base"
    }

    /// Python `dims` (`:16`).
    fn dims(&self) -> i64 {
        0
    }

    /// Python `config_fingerprint` (`:18`) — the base form; providers that have
    /// a config override it.
    fn config_fingerprint(&self) -> String {
        format!("{}:{}", self.id(), self.model())
    }

    /// Python `embed_query` (`:26`).
    async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError>;

    /// Python `embed_documents` (`:31`).
    async fn embed_documents(&self, texts: &[String]) -> Result<Vec<Vec<f64>>, BaseError>;
}

/// Python `OpenAICompatibleEmbeddingProvider` (`embeddings.py:42`).
#[derive(Debug)]
pub struct OpenAICompatibleEmbeddingProvider {
    api_key: Option<String>,
    model: Option<String>,
    base_url: Option<String>,
    /// `self.dims` — rewritten after every response (`:130`).
    dims: AtomicI64,
    client: reqwest::Client,
}

impl OpenAICompatibleEmbeddingProvider {
    /// `__init__` (`embeddings.py:47`).
    pub fn new(api_key: Option<String>, model: Option<String>, base_url: Option<String>) -> Self {
        Self {
            api_key,
            model,
            base_url: Self::normalize_base_url(base_url.as_deref()),
            dims: AtomicI64::new(DEFAULT_DIMS),
            client: reqwest::Client::builder()
                .timeout(REQUEST_TIMEOUT)
                .build()
                .unwrap_or_default(),
        }
    }

    /// `normalize_base_url` (`embeddings.py:62`) — trim, drop trailing
    /// slashes, then drop a trailing `/embeddings`, so
    /// `https://x.com/embeddings/` and `https://x.com` agree.
    pub fn normalize_base_url(base_url: Option<&str>) -> Option<String> {
        let base_url = base_url?;
        let mut url = base_url.trim().to_string();
        while url.ends_with('/') {
            url.pop();
        }
        if let Some(stripped) = url.strip_suffix("/embeddings") {
            url = stripped.to_string();
        }
        Some(url)
    }

    /// The request endpoint (`:92`) — `f"{self.base_url}/embeddings"`.
    fn endpoint(&self) -> String {
        format!("{}/embeddings", self.base_url.as_deref().unwrap_or(""))
    }
}

#[async_trait]
impl EmbeddingProvider for OpenAICompatibleEmbeddingProvider {
    /// `id` (`embeddings.py:44`).
    fn id(&self) -> &str {
        OPENAI_COMPATIBLE_ID
    }

    /// `model` — `""` for an absent model (divergence 1).
    fn model(&self) -> &str {
        self.model.as_deref().unwrap_or("")
    }

    /// `dims` — 1024 until a response says otherwise.
    fn dims(&self) -> i64 {
        self.dims.load(Ordering::Relaxed)
    }

    /// `config_fingerprint` (`embeddings.py:67`) — id, model, normalized
    /// base_url and a **truncated** hash of the api key (divergence 3).
    fn config_fingerprint(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.id(),
            self.model(),
            self.base_url.as_deref().unwrap_or(""),
            hash_text(self.api_key.as_deref().unwrap_or(""))
        )
    }

    /// `embed_query` (`embeddings.py:84`) — the single-text form; an empty
    /// response answers an empty vector.
    async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
        let embeddings = self.embed_documents(&[text.to_string()]).await?;
        Ok(embeddings.into_iter().next().unwrap_or_default())
    }

    /// `embed_documents` (`embeddings.py:89`) — one POST to
    /// `{base_url}/embeddings`, response items sorted by `index`.
    async fn embed_documents(&self, texts: &[String]) -> Result<Vec<Vec<f64>>, BaseError> {
        let Some(api_key) = self.api_key.as_deref().filter(|key| !key.is_empty()) else {
            return Err(provider_error(
                "Embedding API key not configured. Set EMBEDDING_API_KEY environment variable or \
                 provide embedding_config parameter.",
            ));
        };

        let response = self
            .client
            .post(self.endpoint())
            .bearer_auth(api_key)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .json(&json!({
                "model": self.model,
                "input": texts,
                "encoding_format": "float",
            }))
            .send()
            .await
            .map_err(|error| call_error(error.to_string()))?;

        if response.status() != reqwest::StatusCode::OK {
            // `raise RuntimeError(f"Embedding API failed: {response.text}")`.
            let body = response.text().await.unwrap_or_default();
            return Err(call_error(format!("Embedding API failed: {body}")));
        }

        // `response.json()` failing is a malformed reply, not a config error.
        let data: Value = response
            .json()
            .await
            .map_err(|error| call_error(error.to_string()))?;

        let mut items: Vec<&Value> = data
            .get("data")
            .and_then(Value::as_array)
            .map(|items| items.iter().collect())
            .unwrap_or_default();
        // `sorted(..., key=lambda x: x.get("index", 0))` — stable, and both
        // sides default a missing index to 0.
        items.sort_by_key(|item| item.get("index").and_then(Value::as_i64).unwrap_or(0));

        let mut embeddings: Vec<Vec<f64>> = Vec::with_capacity(items.len());
        for item in items {
            let embedding = item.get("embedding").unwrap_or(&Value::Null);
            embeddings.push(parse_embedding(embedding).unwrap_or_default());
        }

        if let Some(first) = embeddings.first() {
            self.dims.store(first.len() as i64, Ordering::Relaxed);
        }

        Ok(embeddings)
    }
}

/// Python `create_embedding_provider` (`embeddings.py:136`) — the provider from
/// an [`EmbeddingConfig`], or the config error upstream raises as `ValueError`
/// (divergences 4, 5, 7).
pub async fn create_embedding_provider(
    _model: Option<&str>,
    embedding_config: Option<&EmbeddingConfig>,
) -> Result<OpenAICompatibleEmbeddingProvider, BaseError> {
    let Some(config) = embedding_config else {
        return Err(provider_error(
            "Embedding provider not configured. Provide embedding_config parameter.",
        ));
    };

    // `if not api_key:` — absent and empty both fail.
    if config.api_key.as_deref().is_none_or(str::is_empty) {
        return Err(provider_error(
            "Embedding API key not configured. Set EMBEDDING_API_KEY environment variable or \
             provide embedding_config parameter.",
        ));
    }

    Ok(OpenAICompatibleEmbeddingProvider::new(
        config.api_key.clone(),
        Some(config.model_name.clone()),
        Some(config.base_url.clone()),
    ))
}

/// Python `resolve_embedding_config_from_env` (`embeddings.py:170`) — the
/// environment's `EMBEDDING_*` triple, each falling back to the argument, and
/// `None` unless all three are non-empty (divergence 8).
pub fn resolve_embedding_config_from_env(
    model_name: Option<&str>,
    fallback_base_url: Option<&str>,
    fallback_api_key: Option<&str>,
) -> Option<EmbeddingConfig> {
    let model_name = env_or("EMBEDDING_MODEL_NAME", model_name);
    let base_url = env_or("EMBEDDING_BASE_URL", fallback_base_url);
    let api_key = env_or("EMBEDDING_API_KEY", fallback_api_key);

    // `if model_name and base_url and api_key:` — truthiness, not presence.
    if !present(&model_name) || !present(&base_url) || !present(&api_key) {
        return None;
    }

    Some(EmbeddingConfig {
        model_name: model_name.unwrap_or_default(),
        base_url: base_url.unwrap_or_default(),
        api_key,
    })
}

/// `os.getenv(name, fallback)` (divergence 8).
fn env_or(name: &str, fallback: Option<&str>) -> Option<String> {
    match env::var(name) {
        Ok(value) => Some(value),
        Err(_) => fallback.map(String::from),
    }
}

/// Python truthiness for the resolved triple.
fn present(value: &Option<String>) -> bool {
    value.as_deref().is_some_and(|text| !text.is_empty())
}

/// The port's translation of upstream's `ValueError` (divergence 4). The
/// upstream text is both the message and the `error_msg` parameter, so a
/// structured consumer and a reader see the same sentence.
fn provider_error(error_msg: &str) -> BaseError {
    StatusCodeTemplate::new(StatusCode::ParamError)
        .with("error_msg", Value::from(error_msg))
        .build(error_msg)
}

/// The port's translation of upstream's `RuntimeError` for a failed call
/// (divergence 4). Same message/parameter rule as [`provider_error`].
fn call_error(error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::RetrievalEmbeddingRequestCallFailed)
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    fn config(api_key: &str) -> EmbeddingConfig {
        EmbeddingConfig {
            model_name: "text-embedding-v3".to_string(),
            base_url: "https://example.com".to_string(),
            api_key: Some(api_key.to_string()),
        }
    }

    fn provider() -> OpenAICompatibleEmbeddingProvider {
        OpenAICompatibleEmbeddingProvider::new(
            Some("sk-secret".to_string()),
            Some("text-embedding-v3".to_string()),
            Some("https://example.com".to_string()),
        )
    }

    #[test]
    fn base_urls_normalize_to_one_form() {
        // embeddings.py:62-83 — trim, trailing slashes, then /embeddings.
        assert_eq!(
            OpenAICompatibleEmbeddingProvider::normalize_base_url(Some("https://x.com/embeddings")),
            Some("https://x.com".to_string())
        );
        assert_eq!(
            OpenAICompatibleEmbeddingProvider::normalize_base_url(Some("https://x.com/")),
            Some("https://x.com".to_string())
        );
        assert_eq!(
            OpenAICompatibleEmbeddingProvider::normalize_base_url(Some(
                " https://x.com/embeddings/ "
            )),
            Some("https://x.com".to_string())
        );
        assert_eq!(
            OpenAICompatibleEmbeddingProvider::normalize_base_url(Some("https://x.com/v1")),
            Some("https://x.com/v1".to_string())
        );
        assert_eq!(
            OpenAICompatibleEmbeddingProvider::normalize_base_url(None),
            None
        );
    }

    /// The trait's default methods need one implementor that overrides
    /// nothing (embeddings.py:14-24).
    struct MinimalProvider;

    #[async_trait]
    impl EmbeddingProvider for MinimalProvider {
        async fn embed_query(&self, _text: &str) -> Result<Vec<f64>, BaseError> {
            Ok(Vec::new())
        }

        async fn embed_documents(&self, _texts: &[String]) -> Result<Vec<Vec<f64>>, BaseError> {
            Ok(Vec::new())
        }
    }

    #[tokio::test]
    async fn the_dispatcher_never_ships_without_a_config_or_key() {
        // embeddings.py:150-167 — both ValueErrors, as PARAM_ERROR
        // (divergence 4).
        let error = create_embedding_provider(None, None).await.unwrap_err();
        assert_eq!(error.code(), 188001, "PARAM_ERROR");
        assert!(error
            .message()
            .contains("Embedding provider not configured"));

        let mut without_key = config("sk-secret");
        without_key.api_key = None;
        let error = create_embedding_provider(Some("text-embedding-v3"), Some(&without_key))
            .await
            .unwrap_err();
        assert!(error.message().contains("Embedding API key not configured"));

        // An empty key is as good as absent (`if not api_key:`).
        let mut empty_key = config("");
        empty_key.api_key = Some(String::new());
        assert!(create_embedding_provider(None, Some(&empty_key))
            .await
            .is_err());

        // `model` is ignored; the provider's model is the config's
        // (divergence 5).
        let provider = create_embedding_provider(Some("ignored"), Some(&config("sk-secret")))
            .await
            .expect("provider");
        assert_eq!(provider.id(), "openai_compatible");
        assert_eq!(provider.model(), "text-embedding-v3");
        assert_eq!(provider.dims(), 1024);
    }

    #[test]
    fn the_trait_defaults_are_upstreams_class_attributes() {
        // embeddings.py:14-24 — `id`/`model`/`dims`/`config_fingerprint`.
        let provider = MinimalProvider;
        assert_eq!(provider.id(), "base");
        assert_eq!(provider.model(), "base");
        assert_eq!(provider.dims(), 0);
        assert_eq!(provider.config_fingerprint(), "base:base");
    }

    #[test]
    fn the_fingerprint_covers_the_config_without_leaking_the_key() {
        // embeddings.py:67-78.
        let provider = provider();
        let fingerprint = provider.config_fingerprint();
        assert!(!fingerprint.contains("sk-secret"), "{fingerprint}");
        assert!(fingerprint.starts_with("openai_compatible:text-embedding-v3:https://example.com:"));
        assert_eq!(fingerprint, provider.config_fingerprint(), "stable");

        let other_key = OpenAICompatibleEmbeddingProvider::new(
            Some("sk-other".to_string()),
            Some("text-embedding-v3".to_string()),
            Some("https://example.com".to_string()),
        );
        assert_ne!(fingerprint, other_key.config_fingerprint());

        let other_model = OpenAICompatibleEmbeddingProvider::new(
            Some("sk-secret".to_string()),
            Some("other-model".to_string()),
            Some("https://example.com".to_string()),
        );
        assert_ne!(fingerprint, other_model.config_fingerprint());

        // An equivalent spelling of the same endpoint fingerprints alike.
        let same_endpoint = OpenAICompatibleEmbeddingProvider::new(
            Some("sk-secret".to_string()),
            Some("text-embedding-v3".to_string()),
            Some("https://example.com/embeddings/".to_string()),
        );
        assert_eq!(fingerprint, same_endpoint.config_fingerprint());

        // An absent model is the empty string, as upstream's `self.model or ''`.
        let no_model = OpenAICompatibleEmbeddingProvider::new(
            Some("sk-secret".to_string()),
            None,
            Some("https://example.com".to_string()),
        );
        assert_eq!(no_model.model(), "");
        assert!(no_model
            .config_fingerprint()
            .contains("openai_compatible::"));
    }

    #[tokio::test]
    async fn an_absent_api_key_fails_before_any_request() {
        // embeddings.py:91-95 → PARAM_ERROR (divergence 4).
        let provider = OpenAICompatibleEmbeddingProvider::new(
            None,
            Some("m".to_string()),
            Some("https://example.com".to_string()),
        );
        let error = provider
            .embed_documents(&["a".to_string()])
            .await
            .unwrap_err();
        assert_eq!(error.code(), 188001, "PARAM_ERROR");
        assert!(error.message().contains("Embedding API key not configured"));
    }

    /// A one-shot HTTP server: answers `times` requests with `status` and
    /// `body`, and reports each raw request back through the channel. The reply
    /// carries `Connection: close`, so each request arrives on a fresh socket
    /// and the accept loop cannot be starved by connection reuse.
    fn serve(
        times: usize,
        status: u16,
        body: &'static str,
    ) -> (String, mpsc::Receiver<String>, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base_url = format!("http://{}", listener.local_addr().expect("addr"));
        let (sender, receiver) = mpsc::channel();

        let handle = std::thread::spawn(move || {
            for _ in 0..times {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut request = String::new();
                let mut content_length = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        content_length = value.trim().parse().unwrap_or(0);
                    }
                    let done = line == "\r\n";
                    request.push_str(&line);
                    if done {
                        break;
                    }
                }
                let mut body_bytes = vec![0u8; content_length];
                reader.read_exact(&mut body_bytes).expect("read body");
                request.push_str(&String::from_utf8_lossy(&body_bytes));
                sender.send(request).expect("send request");

                let response = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
                stream.write_all(response.as_bytes()).expect("write");
            }
        });

        (base_url, receiver, handle)
    }

    #[tokio::test]
    async fn a_successful_call_sends_upstreams_request_and_sorts_the_reply() {
        // embeddings.py:97-133 — the URL path, the bearer header, the body
        // keys, and `sorted(..., key=index)`.
        let (base_url, requests, server) = serve(
            1,
            200,
            r#"{"data": [{"index": 1, "embedding": [3.0, 4.0]}, {"index": 0, "embedding": [1.0, 2.0]}]}"#,
        );
        let provider = OpenAICompatibleEmbeddingProvider::new(
            Some("sk-secret".to_string()),
            Some("text-embedding-v3".to_string()),
            Some(format!("{base_url}/embeddings/")),
        );

        let embeddings = provider
            .embed_documents(&["first".to_string(), "second".to_string()])
            .await
            .expect("embeddings");
        // The reply arrived index-1-first; the provider sorts by index.
        assert_eq!(embeddings, vec![vec![1.0, 2.0], vec![3.0, 4.0]]);
        // `self.dims = len(embeddings[0])` (`:130`).
        assert_eq!(provider.dims(), 2);

        let request = requests.recv().expect("request");
        let (head, body) = request.split_once("\r\n\r\n").expect("head/body");
        assert!(head.starts_with("POST /embeddings HTTP/1.1"), "{head}");
        assert!(
            head.to_ascii_lowercase()
                .contains("authorization: bearer sk-secret"),
            "{head}"
        );
        let body: Value = serde_json::from_str(body).expect("json body");
        assert_eq!(
            body,
            json!({
                "model": "text-embedding-v3",
                "input": ["first", "second"],
                "encoding_format": "float",
            })
        );
        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_query_uses_the_same_endpoint_and_answers_one_vector() {
        // embeddings.py:84-87 — `embed_query` is `embed_documents([text])[0]`.
        let (base_url, _requests, server) = serve(
            1,
            200,
            r#"{"data": [{"index": 0, "embedding": [0.5, 0.25]}]}"#,
        );
        let provider = OpenAICompatibleEmbeddingProvider::new(
            Some("sk-secret".to_string()),
            Some("m".to_string()),
            Some(base_url),
        );

        assert_eq!(
            provider.embed_query("hello").await.expect("vector"),
            vec![0.5, 0.25]
        );
        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_non_200_reply_is_a_call_failure() {
        // embeddings.py:117-118 — `RuntimeError` → 155004 (divergence 4).
        let (base_url, _requests, server) = serve(1, 500, r#"{"error": "boom"}"#);
        let provider = OpenAICompatibleEmbeddingProvider::new(
            Some("sk-secret".to_string()),
            Some("m".to_string()),
            Some(base_url),
        );

        let error = provider
            .embed_documents(&["a".to_string()])
            .await
            .unwrap_err();
        assert_eq!(
            error.code(),
            155004,
            "RETRIEVAL_EMBEDDING_REQUEST_CALL_FAILED"
        );
        assert!(
            error
                .message()
                .contains("Embedding API failed: {\"error\": \"boom\"}"),
            "message was {}",
            error.message()
        );
        server.join().expect("server");
    }

    #[tokio::test]
    async fn an_empty_data_array_answers_nothing_and_keeps_dims() {
        // `if embeddings:` guards the dims update (`:129-130`).
        let (base_url, _requests, server) = serve(2, 200, r#"{"data": []}"#);
        let provider = OpenAICompatibleEmbeddingProvider::new(
            Some("sk-secret".to_string()),
            Some("m".to_string()),
            Some(base_url),
        );

        assert!(provider
            .embed_documents(&["a".to_string()])
            .await
            .expect("empty")
            .is_empty());
        assert_eq!(provider.dims(), 1024);
        assert!(provider.embed_query("a").await.expect("none").is_empty());
        server.join().expect("server");
    }

    #[test]
    fn the_env_triple_resolves_each_field_independently() {
        // embeddings.py:170-189 — `os.getenv(name, fallback)` then an
        // all-present check (divergence 8). No environment writes here: the
        // assertions use the fallback arms, which is what the unset case
        // exercises.
        let resolved =
            resolve_embedding_config_from_env(Some("m"), Some("https://x.com"), Some("sk-secret"))
                .expect("all three present");
        assert_eq!(resolved.model_name, "m");
        assert_eq!(resolved.base_url, "https://x.com");
        assert_eq!(resolved.api_key.as_deref(), Some("sk-secret"));

        assert!(
            resolve_embedding_config_from_env(Some("m"), Some("https://x.com"), None).is_none(),
            "a missing api key resolves to None"
        );
        assert!(resolve_embedding_config_from_env(None, None, None).is_none());
    }

    #[test]
    #[serial_test::serial]
    fn the_env_triple_prefers_the_environment_over_the_fallback() {
        // embeddings.py:183-185 — the env var wins when set.
        let previous = env::var("EMBEDDING_MODEL_NAME").ok();
        env::set_var("EMBEDDING_MODEL_NAME", "env-model");
        let resolved = resolve_embedding_config_from_env(
            Some("arg-model"),
            Some("https://x.com"),
            Some("sk-secret"),
        )
        .expect("resolved");
        assert_eq!(resolved.model_name, "env-model");

        // Set but empty is not "absent": it suppresses the fallback and the
        // all-present check fails (divergence 8).
        env::set_var("EMBEDDING_MODEL_NAME", "");
        assert!(resolve_embedding_config_from_env(
            Some("arg-model"),
            Some("https://x.com"),
            Some("sk-secret")
        )
        .is_none());

        match previous {
            Some(previous) => env::set_var("EMBEDDING_MODEL_NAME", previous),
            None => env::remove_var("EMBEDDING_MODEL_NAME"),
        }
    }
}
