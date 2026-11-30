//! Face 4's production backend — an OpenAI-compatible HTTP embedding endpoint
//! (upstream `retrieval/embedding/{openai,api}_embedding.py`).
//!
//! Upstream has two layers: `APIEmbedding` is the universal HTTP client (one
//! POST, three accepted reply shapes), and `OpenAIEmbedding` subclasses it for
//! an OpenAI-compatible service (index-sorted `data[]`, base64 embeddings, a
//! stripped base URL, the `dimensions` keyword for Matryoshka models). The port
//! collapses the pair into one type — this file — because the SDK dependency
//! that separates them upstream (`openai.AsyncOpenAI`) has no counterpart here:
//! one `reqwest` POST carries both.
//!
//! Wire shape (`api_embedding.py:28-33`, `:235`):
//!
//! | | |
//! |---|---|
//! | endpoint | `{base_url}` with one trailing `/` and a trailing `/embeddings` stripped, then `/embeddings` appended (`openai_embedding.py:71`) |
//! | body | `{"model": <model_name>, "input": <str \| [str]>}` plus `dimensions` when Matryoshka |
//! | headers | `Content-Type: application/json`, `Authorization: Bearer <api_key>`, then any extra headers (each overriding) |
//! | reply | `{"embedding": …}`, `{"embeddings": …}` or `{"data": [{"index": i, "embedding": …}, …]}`; a vector is a number array or a base64 string |
//!
//! # Divergences (documented)
//!
//! 1. **The HTTP client is injectable** ([`OpenAiCompatibleEmbedding::with_client`],
//!    plan D7). Upstream builds an `openai.AsyncOpenAI` + `httpx.AsyncClient`
//!    inside `__init__`; here the built client can be replaced wholesale, which
//!    is what makes the tests below reach a local stub instead of a live
//!    endpoint.
//! 2. **One reply parser, not two.** `APIEmbedding._get_embeddings`
//!    (`:249-271`) reads three JSON shapes off a raw body; `OpenAIEmbedding`
//!    reads a `CreateEmbeddingResponse` *object*, sorts its `data` by `index`
//!    (default `-1`, `openai_embedding.py:108`), drops items without an
//!    `embedding`, and base64-decodes a string embedding. The port keeps the
//!    shape selection of the first and the `data` handling of the second, on
//!    raw JSON: `embedding`, then `embeddings`, then `data`; within `data`,
//!    sort by `index`, skip absent/null embeddings, decode each element. Two
//!    consequences worth naming: the `embeddings` branch answers the same
//!    sorted/base64-aware way (upstream returns it verbatim), and **any** reply
//!    that yields no vector at all is
//!    [`RETRIEVAL_EMBEDDING_RESPONSE_INVALID`], where upstream's `embeddings: []`
//!    branch returned an empty list and left the next `embeddings[0]` to raise
//!    `IndexError`.
//! 3. **Options are chainable setters, not nine positional arguments.**
//!    `__init__` (`openai_embedding.py:29-40`) takes `timeout`, `max_retries`,
//!    `extra_headers`, `max_batch_size`, `max_concurrent`, `dimension` and
//!    `verify` positionally; a nine-argument Rust call reads badly. `with_timeout`
//!    rebuilds the client, so call it **before** `with_client`, which is final.
//!    The request timeout lives on the client (`reqwest` has no per-request
//!    override of the same shape as `httpx`'s `timeout=`); `verify` and the
//!    `**kwargs` that fed `httpx` have no counterpart beyond the environment
//!    below.
//! 4. **`dimension` is a plain method with no I/O** (the face's signature).
//!    Upstream's property (`api_embedding.py:101`) makes a *synchronous* HTTP
//!    call with the text `"test"` when the dimension is unknown; this port
//!    answers the cached value instead and `0` while unknown. It is still
//!    seeded by a Matryoshka dimension and learned from the first reply
//!    (`:274-276`), which is what the callers that build a collection schema
//!    actually need.
//! 5. **Retries cover what `requests.exceptions.RequestException` covers**, as
//!    upstream: a transport failure and a non-success status are repeated up to
//!    `max_retries` times and, if the last attempt fails too, reported as
//!    [`RETRIEVAL_EMBEDDING_REQUEST_CALL_FAILED`] with the final transport
//!    error or HTTP status and a bounded, credential-redacted response body.
//!    The `OpenAIEmbedding` twin's message (`openai_embedding.py:159`) names
//!    an SDK error the port does not have.
//!    A body that is not JSON, or one in no known shape, is **not** retried
//!    (upstream's `json.JSONDecodeError` and its `build_error`s are not
//!    `RequestException`s) and is reported as
//!    [`RETRIEVAL_EMBEDDING_RESPONSE_INVALID`] — upstream lets the decode error
//!    escape as a bare `JSONDecodeError`. `max_retries == 0` never enters the
//!    loop and reaches the `RETRIEVAL_EMBEDDING_UNREACHABLE_CALL_FAILED` tail
//!    (`:292`), exactly as upstream.
//! 6. **`embed_documents` takes no callback**, so the `callback_cls` check
//!    (`api_embedding.py:128-136`, its own error code) has no counterpart; the
//!    two input checks stay. The `All texts are empty after filtering` guard
//!    (`:144`) is unreachable once the count check above it passes and is
//!    omitted.
//! 7. **Batches run concurrently under `max_concurrent`** (`futures::stream`'s
//!    `buffered`, which preserves order as `asyncio.gather` does). A
//!    `max_concurrent` of `0` is clamped to `1` — upstream's
//!    `Semaphore(0)` deadlocks.
//! 8. **Base64 embeddings must be standard-with-padding and a whole number of
//!    `f32`s.** `parse_base64_embedding` (`utils.py:15`) decodes with Python's
//!    lenient `b64decode` and lets `np.frombuffer` accept any `len % 4 == 0`;
//!    the port rejects both deviations as a malformed reply. The decoded words
//!    are little-endian `f32` (`frombuffer` reads native order), widened to
//!    `f64` as upstream's `.tolist()` does.
//! 9. **The SSL environment knobs go through [`crate::common::security`].**
//!    `EMBEDDING_SSL_VERIFY=false` disables verification and
//!    `EMBEDDING_SSL_CERT` adds a CA root, both only for an `https` base URL
//!    (`api_embedding.py:62-84`). Two consequences of reusing the port's
//!    helper: the certificate path is additionally confined to `SAFE_CERT_DIR`
//!    (the Java-lineage rule, out of scope for a cert path upstream would hand
//!    straight to `requests`), and a certificate that cannot be read or parsed
//!    is skipped with a warning instead of failing at request time.
//! 10. **`Content-Type` is written from the header map, not by a JSON body
//!     helper,** so an extra header can override it — upstream's
//!     `dict.update` (`:60`) has the same effect.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use futures::stream::{self, StreamExt};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use serde_json::{Map, Value};

use super::{Embedding, EmbeddingConfig};
use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};

/// `timeout: int = 60` (`api_embedding.py:42`).
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
/// `max_retries: int = 3` (`api_embedding.py:43`).
const DEFAULT_MAX_RETRIES: u32 = 3;
/// Keep provider diagnostics useful without forwarding unbounded error bodies.
const MAX_ERROR_BODY_BYTES: usize = 1024;
/// `max_batch_size: int = 8` (`api_embedding.py:45`).
const DEFAULT_MAX_BATCH_SIZE: i64 = 8;
/// `max_concurrent: int = 50` (`api_embedding.py:46`).
const DEFAULT_MAX_CONCURRENT: usize = 50;

/// `APIEmbedding._EMBEDDING_SSL_VERIFY` (`:36`).
const SSL_VERIFY_ENV: &str = "EMBEDDING_SSL_VERIFY";
/// `APIEmbedding._EMBEDDING_SSL_CERT` (`:37`).
const SSL_CERT_ENV: &str = "EMBEDDING_SSL_CERT";

/// An OpenAI-compatible embedding service, driven over HTTP.
pub struct OpenAiCompatibleEmbedding {
    /// `self.model_name` (`:49`).
    model_name: String,
    /// `self.api_key` (`:50`) — kept to rebuild the headers when they change.
    api_key: Option<String>,
    /// `self.api_url` (`:52`) after `OpenAIEmbedding`'s strip (`:71`); the
    /// request goes to [`Self::endpoint`].
    api_url: String,
    /// The client timeout — only ever used to (re)build `client`.
    timeout: Duration,
    /// `self.max_retries` (`:54`).
    max_retries: u32,
    /// `self.max_batch_size` (`:51`).
    max_batch_size: i64,
    /// `self._max_concurrent` (`:90`).
    max_concurrent: usize,
    /// `extra_headers` (`:44`), kept for the same reason as `api_key`.
    extra_headers: Vec<(String, String)>,
    /// `self._headers` (`:56-60`), built once and cloned per request.
    headers: HeaderMap,
    /// `self.matryoshka_dimension` (`openai_embedding.py:67`) — whether a
    /// `dimension` was configured, which is what makes `dimensions` go out.
    matryoshka: bool,
    /// `self._dimension` (`:87`) — seeded by a configured dimension, learned
    /// from the first reply; `0` means "not known yet" (divergence 4).
    dimension_cache: AtomicI64,
    client: reqwest::Client,
}

impl OpenAiCompatibleEmbedding {
    /// `APIEmbedding.__init__` + `OpenAIEmbedding.__init__` (`api_embedding.py:39`,
    /// `openai_embedding.py:29`), with the options left at their upstream
    /// defaults (divergence 3).
    pub fn new(config: &EmbeddingConfig) -> Self {
        let api_url = normalize_api_url(&config.base_url);
        let api_key = config.api_key.clone().filter(|key| !key.is_empty());
        let timeout = DEFAULT_TIMEOUT;
        Self {
            model_name: config.model_name.clone(),
            headers: build_headers(api_key.as_deref(), &[]),
            api_key,
            api_url: api_url.clone(),
            timeout,
            max_retries: DEFAULT_MAX_RETRIES,
            max_batch_size: DEFAULT_MAX_BATCH_SIZE,
            max_concurrent: DEFAULT_MAX_CONCURRENT,
            extra_headers: Vec::new(),
            matryoshka: false,
            dimension_cache: AtomicI64::new(0),
            client: build_client(&api_url, timeout),
        }
    }

    /// `timeout: int = 60` (`api_embedding.py:42`). Rebuilds the client, so it
    /// must precede [`Self::with_client`] (divergence 3).
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self.client = build_client(&self.api_url, timeout);
        self
    }

    /// `max_retries: int = 3` (`api_embedding.py:43`).
    pub fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// `max_batch_size: int = 8` (`api_embedding.py:45`).
    pub fn with_max_batch_size(mut self, max_batch_size: i64) -> Self {
        self.max_batch_size = max_batch_size;
        self
    }

    /// `max_concurrent: int = 50` (`api_embedding.py:46`).
    pub fn with_max_concurrent(mut self, max_concurrent: usize) -> Self {
        self.max_concurrent = max_concurrent;
        self
    }

    /// `extra_headers` (`api_embedding.py:44`) — merged over the defaults, so
    /// a repeated name overrides (`:60`).
    pub fn with_extra_headers(mut self, extra_headers: &[(&str, &str)]) -> Self {
        self.extra_headers = extra_headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        self.headers = build_headers(self.api_key.as_deref(), &self.extra_headers);
        self
    }

    /// `dimension: Optional[int]` (`openai_embedding.py:37`) — a Matryoshka
    /// dimension, which is both cached (`:69`) and sent as `dimensions`
    /// (`:135-136`).
    pub fn with_dimension(mut self, dimension: i64) -> Self {
        self.dimension_cache.store(dimension, Ordering::Relaxed);
        self.matryoshka = true;
        self
    }

    /// The D7 injection point (divergence 1): replace the built client, e.g.
    /// with one that has a proxy, a different TLS stack, or a stub transport.
    pub fn with_client(mut self, client: reqwest::Client) -> Self {
        self.client = client;
        self
    }

    /// The request endpoint — the OpenAI SDK appends `/embeddings` to the base
    /// URL it is handed (`openai_embedding.py:77-84`), so the stripped base
    /// plus this suffix is what goes on the wire.
    fn endpoint(&self) -> String {
        format!("{}/embeddings", self.api_url)
    }

    /// `payload = {"model": self.model_name, "input": text, **kwargs}`
    /// (`api_embedding.py:235`), with `dimensions` injected for a Matryoshka
    /// model (`:134-136`).
    fn payload(&self, input: Value) -> Value {
        let mut payload = Map::new();
        payload.insert("model".to_string(), Value::String(self.model_name.clone()));
        payload.insert("input".to_string(), input);
        if self.matryoshka {
            payload.insert(
                "dimensions".to_string(),
                Value::from(self.dimension_cache.load(Ordering::Relaxed)),
            );
        }
        Value::Object(payload)
    }

    /// `_get_embeddings` (`api_embedding.py:231`) — the retry loop. A failure
    /// that is worth repeating is logged and retried; one that is not is
    /// returned at once (divergence 5).
    async fn get_embeddings(&self, input: Value) -> Result<Vec<Vec<f64>>, BaseError> {
        let payload = self.payload(input);
        for attempt in 0..self.max_retries {
            match self.try_once(&payload).await {
                Ok(embeddings) => {
                    self.remember_dimension(&embeddings);
                    return Ok(embeddings);
                }
                Err(Failure::Fatal(error)) => return Err(error),
                Err(Failure::Retryable(error)) => {
                    if attempt == self.max_retries - 1 {
                        return Err(call_failed(format!(
                            "Failed to get embedding after {} attempts: {}",
                            self.max_retries,
                            error.message()
                        )));
                    }
                    log::warn!(
                        "Embedding request failed (attempt {}/{})",
                        attempt + 1,
                        self.max_retries
                    );
                }
            }
        }
        // Only reachable with `max_retries == 0`, as upstream's tail (`:292`).
        Err(unreachable(
            "Unreachable code in _get_embeddings".to_string(),
        ))
    }

    /// One attempt: POST, then parse. The errors carry whether to repeat.
    async fn try_once(&self, payload: &Value) -> Result<Vec<Vec<f64>>, Failure> {
        let response = self
            .client
            .post(self.endpoint())
            .headers(self.headers.clone())
            .body(payload.to_string())
            .send()
            .await
            .map_err(|error| {
                let message = self.redact_diagnostic(&error.without_url().to_string());
                Failure::Retryable(call_failed(format!("Embedding request transport error: {message}")))
            })?;

        let status = response.status();
        if !status.is_success() {
            // `resp.raise_for_status()` (`:247`) — an HTTP error is an
            // `HTTPError`, and so a `RequestException`: retried like a
            // transport failure.
            let body = self.redact_diagnostic(&response_error_body(response).await);
            return Err(Failure::Retryable(call_failed(format!(
                "Embedding API failed: HTTP {}: {body}",
                status.as_u16()
            ))));
        }

        // `resp.json()` (`:248`) — a body that is not JSON is not a
        // `RequestException` upstream, so it is not retried.
        let result: Value = response.json().await.map_err(|error| {
            Failure::Fatal(response_invalid(format!("response is not JSON: {error}")))
        })?;

        parse_response(&result).map_err(Failure::Fatal)
    }

    fn redact_diagnostic(&self, message: &str) -> String {
        let mut message = message.to_string();
        for secret in self
            .api_key
            .iter()
            .chain(self.extra_headers.iter().map(|(_, value)| value))
            .filter(|secret| !secret.is_empty())
        {
            message = message.replace(secret, "[REDACTED]");
        }
        message
    }

    /// `if self._dimension is None and embeddings and embeddings[0]` (`:274`).
    fn remember_dimension(&self, embeddings: &[Vec<f64>]) {
        if self.dimension_cache.load(Ordering::Relaxed) != 0 {
            return;
        }
        let Some(first) = embeddings.first().filter(|vector| !vector.is_empty()) else {
            return;
        };
        log::debug!("Determined embedding dimension: {}", first.len());
        self.dimension_cache
            .store(first.len() as i64, Ordering::Relaxed);
    }

    /// `bsz = batch_size or self.max_batch_size or 1` then
    /// `bsz = min(bsz, self.max_batch_size)` (`api_embedding.py:176-178`).
    fn batch_stride(&self, batch_size: Option<i64>) -> i64 {
        let mut stride = match batch_size {
            // Python's `or`: a zero batch size is falsy.
            Some(size) if size != 0 => size,
            _ => self.max_batch_size,
        };
        if stride == 0 {
            stride = 1;
        }
        if self.max_batch_size != 0 {
            stride = stride.min(self.max_batch_size);
        }
        stride
    }
}

#[async_trait]
impl Embedding for OpenAiCompatibleEmbedding {
    /// `embed_query` (`api_embedding.py:150`) — a blank text is rejected, then
    /// `embeddings[0]`.
    async fn embed_query(&self, text: &str) -> Result<Vec<f64>, BaseError> {
        if blank(text) {
            return Err(input_invalid(
                "Empty text provided for embedding".to_string(),
            ));
        }
        let embeddings = self.get_embeddings(Value::String(text.to_string())).await?;
        Ok(embeddings.into_iter().next().unwrap_or_default())
    }

    /// `embed_documents` (`api_embedding.py:167`) — validate, chunk, run the
    /// batches concurrently, and chain them back in order (`:180-195`).
    async fn embed_documents(
        &self,
        texts: &[String],
        batch_size: Option<i64>,
    ) -> Result<Vec<Vec<f64>>, BaseError> {
        let non_empty = validate_embed_docs(texts)?;
        let stride = self.batch_stride(batch_size);
        if stride <= 0 {
            // Python's `range(0, n, bsz)` with a negative stride is empty.
            return Ok(Vec::new());
        }

        let batches: Vec<Vec<String>> = non_empty
            .chunks(stride as usize)
            .map(|batch| batch.iter().map(|text| (*text).clone()).collect())
            .collect();
        let results: Vec<Result<Vec<Vec<f64>>, BaseError>> = stream::iter(batches)
            .map(|batch| async move { self.get_embeddings(texts_value(&batch)).await })
            .buffered(self.max_concurrent.max(1))
            .collect()
            .await;

        let mut all = Vec::new();
        for result in results {
            all.extend(result?);
        }
        Ok(all)
    }

    /// `dimension` (`api_embedding.py:101`) — see divergence 4.
    fn dimension(&self) -> i64 {
        self.dimension_cache.load(Ordering::Relaxed)
    }
}

/// Whether a failed attempt should be repeated (divergence 5).
enum Failure {
    /// A transport failure or a non-success status — `RequestException`
    /// upstream.
    Retryable(BaseError),
    /// A malformed reply — returned on the first occurrence.
    Fatal(BaseError),
}

async fn response_error_body(mut response: reqwest::Response) -> String {
    let mut bytes = Vec::with_capacity(MAX_ERROR_BODY_BYTES);
    let mut truncated = false;
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let remaining = MAX_ERROR_BODY_BYTES.saturating_add(1).saturating_sub(bytes.len());
                let count = chunk.len().min(remaining);
                bytes.extend_from_slice(&chunk[..count]);
                if bytes.len() > MAX_ERROR_BODY_BYTES {
                    bytes.truncate(MAX_ERROR_BODY_BYTES);
                    truncated = true;
                    break;
                }
            }
            Ok(None) | Err(_) => break,
        }
    }

    let mut body = String::from_utf8_lossy(&bytes).trim().to_string();
    if truncated {
        body.push_str(" ... [truncated]");
    }
    if body.is_empty() {
        "(empty response body)".to_string()
    } else {
        body
    }
}

/// The base URL in the form the request uses: one trailing `/`, then a
/// trailing `/embeddings`, stripped (`openai_embedding.py:71`). Upstream's
/// generic base uses `config.base_url` verbatim (`api_embedding.py:52`); this
/// type takes the OpenAI form, since that is the service it names.
fn normalize_api_url(base_url: &str) -> String {
    let base_url = base_url.strip_suffix('/').unwrap_or(base_url);
    base_url
        .strip_suffix("/embeddings")
        .unwrap_or(base_url)
        .to_string()
}

/// `self._headers` (`api_embedding.py:56-60`) — content type, then the bearer
/// token, then the extras, each overriding its predecessor.
fn build_headers(api_key: Option<&str>, extra_headers: &[(String, String)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Some(api_key) = api_key {
        match HeaderValue::from_str(&format!("Bearer {api_key}")) {
            Ok(value) => {
                headers.insert(AUTHORIZATION, value);
            }
            Err(error) => log::warn!("ignoring an unusable api key: {error}"),
        }
    }
    for (name, value) in extra_headers {
        let parsed = HeaderName::from_bytes(name.as_bytes())
            .map_err(|error| error.to_string())
            .and_then(|name| {
                HeaderValue::from_str(value)
                    .map(|value| (name, value))
                    .map_err(|error| error.to_string())
            });
        match parsed {
            Ok((name, value)) => {
                headers.insert(name, value);
            }
            // `dict.update` accepts anything; a header the HTTP stack cannot
            // spell is dropped instead.
            Err(error) => log::warn!("ignoring invalid extra header {name}: {error}"),
        }
    }
    headers
}

/// The client, with the two SSL environment knobs applied for an `https` base
/// URL through [`crate::common::security`] (divergence 9).
fn build_client(api_url: &str, timeout: Duration) -> reqwest::Client {
    // `SslUtils._bool_env("EMBEDDING_SSL_VERIFY", ["false"])`
    let verify_off = std::env::var(SSL_VERIFY_ENV)
        .map(|value| value.trim().eq_ignore_ascii_case("false"))
        .unwrap_or(false);
    let cert = std::env::var(SSL_CERT_ENV)
        .ok()
        .filter(|path| !path.is_empty());

    let builder = reqwest::Client::builder().timeout(timeout);
    crate::common::security::configure_http_client_ssl(
        builder,
        api_url,
        !verify_off,
        cert.as_deref(),
    )
    .build()
    .unwrap_or_default()
}

/// `validate_embed_docs` (`api_embedding.py:123`) — an empty list is rejected
/// outright, and so is any blank entry (divergence 6).
fn validate_embed_docs(texts: &[String]) -> Result<Vec<&String>, BaseError> {
    if texts.is_empty() {
        return Err(input_invalid("Empty texts list provided".to_string()));
    }
    let non_empty: Vec<&String> = texts.iter().filter(|text| !blank(text)).collect();
    if non_empty.len() != texts.len() {
        return Err(input_invalid(format!(
            "{} chunks are empty while embedding",
            texts.len() - non_empty.len()
        )));
    }
    Ok(non_empty)
}

/// The list form of `input` — `request_batch` sends `non_empty[i:j]`
/// (`api_embedding.py:188`).
fn texts_value(batch: &[String]) -> Value {
    Value::Array(
        batch
            .iter()
            .map(|text| Value::String(text.clone()))
            .collect(),
    )
}

/// Python `str.strip()` truthiness.
fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// The three reply shapes (`api_embedding.py:249-271`) plus the OpenAI details
/// (divergence 2).
fn parse_response(result: &Value) -> Result<Vec<Vec<f64>>, BaseError> {
    let embeddings = if let Some(value) = result.get("embedding") {
        parse_embedding_field(value)?
    } else if let Some(value) = result.get("embeddings") {
        parse_embedding_field(value)?
    } else if let Some(data) = result.get("data").filter(|value| !value.is_null()) {
        parse_data_field(data)?
    } else {
        return Err(response_invalid(format!(
            "No embeddings in response: {result}"
        )));
    };

    if embeddings.is_empty() {
        return Err(response_invalid(format!(
            "No embedding field found in data items: {result}"
        )));
    }
    Ok(embeddings)
}

/// `{"embedding": ...}` / `{"embeddings": ...}` — a vector, or a list of them
/// (`api_embedding.py:249-256`, decided by `isinstance(emb[0], list)`).
fn parse_embedding_field(value: &Value) -> Result<Vec<Vec<f64>>, BaseError> {
    match value.as_array() {
        Some(items) if items.is_empty() => Ok(Vec::new()),
        Some(items) if items[0].is_array() || items[0].is_string() => {
            items.iter().map(decode_vector).collect()
        }
        _ => Ok(vec![decode_vector(value)?]),
    }
}

/// `{"data": [...]}` — sorted by `index` (default `-1`), items without an
/// `embedding` skipped (`api_embedding.py:257-266`, `openai_embedding.py:108-110`).
fn parse_data_field(data: &Value) -> Result<Vec<Vec<f64>>, BaseError> {
    let Some(items) = data.as_array() else {
        // `parse_openai_response` wraps a non-list `data` (`:106-107`).
        return Ok(vec![decode_vector(data)?]);
    };

    let mut sorted: Vec<&Value> = items.iter().collect();
    // `sort(key=lambda emb_obj: getattr(emb_obj, "index", -1))` — stable.
    sorted.sort_by_key(|item| item.get("index").and_then(Value::as_i64).unwrap_or(-1));

    let mut embeddings = Vec::new();
    for item in sorted {
        match item.get("embedding") {
            None | Some(Value::Null) => continue,
            Some(value) => embeddings.push(decode_vector(value)?),
        }
    }
    Ok(embeddings)
}

/// One embedding value: a number array, or a base64 string
/// (`parse_base64_embedding`, `utils.py:15`).
fn decode_vector(value: &Value) -> Result<Vec<f64>, BaseError> {
    if let Some(text) = value.as_str() {
        return decode_base64_vector(text);
    }
    let Some(items) = value.as_array() else {
        return Err(response_invalid(format!(
            "embedding is neither an array nor a base64 string: {value}"
        )));
    };
    items
        .iter()
        .map(|item| {
            item.as_f64().ok_or_else(|| {
                response_invalid(format!("embedding element is not a number: {item}"))
            })
        })
        .collect()
}

/// `np.frombuffer(base64.b64decode(text), dtype=np.float32)` (`utils.py:17-18`),
/// widened to `f64` (divergence 8).
fn decode_base64_vector(text: &str) -> Result<Vec<f64>, BaseError> {
    let bytes = STANDARD.decode(text).map_err(|error| {
        response_invalid(format!(
            "OpenAI service returned invalid base64 string embedding: {error}"
        ))
    })?;
    if bytes.len() % 4 != 0 {
        return Err(response_invalid(format!(
            "base64 embedding is {} bytes, not a whole number of float32s",
            bytes.len()
        )));
    }
    Ok(bytes
        .chunks_exact(4)
        .map(|word| f32::from_le_bytes([word[0], word[1], word[2], word[3]]) as f64)
        .collect())
}

/// `build_error(StatusCode.RETRIEVAL_EMBEDDING_INPUT_INVALID, error_msg=…)`
/// (155000).
fn input_invalid(error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::RetrievalEmbeddingInputInvalid)
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// `build_error(StatusCode.RETRIEVAL_EMBEDDING_RESPONSE_INVALID, error_msg=…)`
/// (155003).
fn response_invalid(error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::RetrievalEmbeddingResponseInvalid)
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// `build_error(StatusCode.RETRIEVAL_EMBEDDING_REQUEST_CALL_FAILED, error_msg=…)`
/// (155004).
fn call_failed(error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::RetrievalEmbeddingRequestCallFailed)
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// `build_error(StatusCode.RETRIEVAL_EMBEDDING_UNREACHABLE_CALL_FAILED, …)`
/// (155005).
fn unreachable(error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::RetrievalEmbeddingUnreachableCallFailed)
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    fn config(base_url: &str) -> EmbeddingConfig {
        EmbeddingConfig {
            model_name: "text-embedding-v3".to_string(),
            base_url: base_url.to_string(),
            api_key: Some("sk-secret".to_string()),
        }
    }

    /// A one-shot HTTP server: answers `times` requests with `status` and
    /// `body`, and reports each raw request back through the channel. The reply
    /// carries `Connection: close`, so every request arrives on a fresh socket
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

    /// The JSON body of a captured request (after the blank line).
    fn request_body(request: &str) -> Value {
        let (_, body) = request.split_once("\r\n\r\n").expect("headers/body split");
        serde_json::from_str(body).expect("request body is JSON")
    }

    #[test]
    fn base_urls_normalize_to_the_endpoint_form() {
        // openai_embedding.py:71 — one trailing slash, then /embeddings.
        assert_eq!(
            normalize_api_url("https://x.com/embeddings/"),
            "https://x.com"
        );
        assert_eq!(
            normalize_api_url("https://x.com/embeddings"),
            "https://x.com"
        );
        assert_eq!(normalize_api_url("https://x.com/"), "https://x.com");
        assert_eq!(normalize_api_url("https://x.com"), "https://x.com");
        assert_eq!(normalize_api_url("https://x.com/v1"), "https://x.com/v1");
        // Only the first strip is a slash, as upstream's `removesuffix` chain.
        assert_eq!(normalize_api_url(""), "");
    }

    #[tokio::test]
    async fn a_document_batch_sends_the_openai_request_body() {
        // api_embedding.py:235 — model, input list; the endpoint is
        // `{base}/embeddings` and the bearer header carries the key.
        let (base_url, requests, server) = serve(
            1,
            200,
            r#"{"data": [{"index": 0, "embedding": [1.0, 2.0]}, {"index": 1, "embedding": [3.0, 4.0]}]}"#,
        );
        let embedding = OpenAiCompatibleEmbedding::new(&config(&format!("{base_url}/embeddings/")));

        let vectors = embedding
            .embed_documents(&["first".to_string(), "second".to_string()], None)
            .await
            .expect("embeddings");

        assert_eq!(vectors, vec![vec![1.0, 2.0], vec![3.0, 4.0]]);
        let request = requests.recv().expect("one request");
        assert!(
            request.starts_with("POST /embeddings HTTP/1.1"),
            "{request}"
        );
        let lower = request.to_ascii_lowercase();
        assert!(
            lower.contains("authorization: bearer sk-secret"),
            "{request}"
        );
        assert!(
            lower.contains("content-type: application/json"),
            "{request}"
        );
        assert_eq!(
            request_body(&request),
            serde_json::json!({"model": "text-embedding-v3", "input": ["first", "second"]})
        );

        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_query_sends_a_string_input_and_answers_one_vector() {
        // api_embedding.py:155 — `_get_embeddings(text)` with a bare string.
        let (base_url, requests, server) = serve(
            1,
            200,
            r#"{"data": [{"index": 0, "embedding": [0.5, -0.5]}]}"#,
        );
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url));

        let vector = embedding.embed_query("hello").await.expect("vector");

        assert_eq!(vector, vec![0.5, -0.5]);
        assert_eq!(
            request_body(&requests.recv().expect("one request")),
            serde_json::json!({"model": "text-embedding-v3", "input": "hello"})
        );

        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_data_reply_is_sorted_by_index() {
        // openai_embedding.py:108 — the reply arrives out of order.
        let (base_url, _requests, server) = serve(
            1,
            200,
            r#"{"data": [{"index": 2, "embedding": [5.0]}, {"index": 0, "embedding": [1.0]}, {"index": 1, "embedding": [3.0]}]}"#,
        );
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url));

        let vectors = embedding
            .embed_documents(&["a".to_string(), "b".to_string(), "c".to_string()], None)
            .await
            .expect("embeddings");

        assert_eq!(vectors, vec![vec![1.0], vec![3.0], vec![5.0]]);
        server.join().expect("server");
    }

    #[tokio::test]
    async fn base64_embeddings_decode_as_little_endian_float32() {
        // utils.py:17-18 — float32 words, base64-spelled.
        let mut bytes = Vec::new();
        for value in [1.0f32, -2.5, 0.25] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let encoded = STANDARD.encode(&bytes);
        let body: &'static str = Box::leak(
            format!(r#"{{"data": [{{"index": 0, "embedding": "{encoded}"}}]}}"#).into_boxed_str(),
        );
        let (base_url, _requests, server) = serve(1, 200, body);
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url));

        let vector = embedding.embed_query("hello").await.expect("vector");

        assert_eq!(vector, vec![1.0, -2.5, 0.25]);
        server.join().expect("server");
    }

    #[tokio::test]
    async fn the_two_generic_reply_shapes_are_understood() {
        // api_embedding.py:249-256 — `embedding` and `embeddings`.
        let (base_url, _requests, server) =
            serve(1, 200, r#"{"embeddings": [[1.0, 2.0], [3.0, 4.0]]}"#);
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url));
        let vectors = embedding
            .embed_documents(&["a".to_string(), "b".to_string()], None)
            .await
            .expect("embeddings");
        assert_eq!(vectors, vec![vec![1.0, 2.0], vec![3.0, 4.0]]);
        server.join().expect("server");

        // A bare one-dimensional `embedding` is one vector.
        let (base_url, _requests, server) = serve(1, 200, r#"{"embedding": [7.0, 8.0]}"#);
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url));
        assert_eq!(
            embedding.embed_query("x").await.expect("vector"),
            vec![7.0, 8.0]
        );
        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_reply_in_no_known_shape_is_invalid_without_a_retry() {
        // divergence 5 — a malformed reply is not a RequestException: one shot.
        let (base_url, requests, server) = serve(1, 200, r#"{"unexpected": true}"#);
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url));

        let error = embedding.embed_query("hello").await.unwrap_err();

        assert_eq!(error.code(), 155003, "RETRIEVAL_EMBEDDING_RESPONSE_INVALID");
        assert!(error.message().contains("No embeddings in response"));
        // Only one request was made; `serve(1, …)` would panic on a second.
        requests.recv().expect("one request");
        assert!(requests.try_recv().is_err());
        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_non_success_status_is_retried_and_then_reported() {
        // api_embedding.py:247-285 — raise_for_status is retried, then
        // REQUEST_CALL_FAILED.
        let (base_url, requests, server) =
            serve(3, 500, r#"{"error": "boom", "echo": "sk-secret"}"#);
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url));

        let error = embedding.embed_query("hello").await.unwrap_err();

        assert_eq!(
            error.code(),
            155004,
            "RETRIEVAL_EMBEDDING_REQUEST_CALL_FAILED"
        );
        assert!(error.message().contains("Failed to get embedding after 3 attempts"));
        assert!(error.message().contains("HTTP 500"));
        assert!(error.message().contains("boom"));
        assert!(error.message().contains("[REDACTED]"));
        assert!(!error.message().contains("sk-secret"));
        for _ in 0..3 {
            requests.recv().expect("an attempt");
        }
        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_transport_failure_is_retried_the_same_way() {
        // A port nothing listens on: the same three attempts, the same error.
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("addr").port()
        };
        let embedding =
            OpenAiCompatibleEmbedding::new(&config(&format!("http://127.0.0.1:{port}")));

        let error = embedding.embed_query("hello").await.unwrap_err();

        assert_eq!(
            error.code(),
            155004,
            "RETRIEVAL_EMBEDDING_REQUEST_CALL_FAILED"
        );
        assert!(error.message().contains("Failed to get embedding after 3 attempts"));
        assert!(error.message().contains("transport error"));
        assert!(!error.message().contains("127.0.0.1"));
    }

    #[tokio::test]
    async fn zero_retries_reaches_the_unreachable_error() {
        // api_embedding.py:292 — an empty `range` falls straight through.
        let (base_url, _requests, server) = serve(0, 200, "{}");
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url)).with_max_retries(0);

        let error = embedding.embed_query("hello").await.unwrap_err();

        assert_eq!(
            error.code(),
            155005,
            "RETRIEVAL_EMBEDDING_UNREACHABLE_CALL_FAILED"
        );
        assert!(error.message().contains("Unreachable code"));
        server.join().expect("server");
    }

    #[tokio::test]
    async fn an_empty_or_blank_input_is_rejected_before_any_request() {
        // api_embedding.py:126,138,151 — three INPUT_INVALID doors.
        let (base_url, _requests, server) = serve(0, 200, "{}");
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url));

        let error = embedding.embed_documents(&[], None).await.unwrap_err();
        assert_eq!(error.code(), 155000, "RETRIEVAL_EMBEDDING_INPUT_INVALID");
        assert!(error.message().contains("Empty texts list provided"));

        let error = embedding
            .embed_documents(&["ok".to_string(), "  ".to_string()], None)
            .await
            .unwrap_err();
        assert_eq!(error.code(), 155000);
        assert!(error
            .message()
            .contains("1 chunks are empty while embedding"));

        let error = embedding.embed_query(" \t ").await.unwrap_err();
        assert_eq!(error.code(), 155000);
        assert!(error
            .message()
            .contains("Empty text provided for embedding"));

        server.join().expect("server");
    }

    #[tokio::test]
    async fn documents_are_split_into_batches_capped_by_max_batch_size() {
        // api_embedding.py:176-178 — four texts at a stride of two is two
        // requests, and the results stay in the caller's order (the stub
        // answers every batch the same way).
        let (base_url, requests, server) = serve(2, 200, r#"{"embeddings": [[1.0], [2.0]]}"#);
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url)).with_max_batch_size(2);
        let texts: Vec<String> = ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();

        let vectors = embedding
            .embed_documents(&texts, None)
            .await
            .expect("embeddings");

        assert_eq!(vectors, vec![vec![1.0], vec![2.0], vec![1.0], vec![2.0]]);
        for _ in 0..2 {
            let body = request_body(&requests.recv().expect("a batch"));
            assert_eq!(body["input"].as_array().expect("input list").len(), 2);
        }
        server.join().expect("server");

        // A caller's batch size is capped by `max_batch_size`, never raised.
        let (base_url, requests, server) = serve(2, 200, r#"{"embedding": [[1.0]]}"#);
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url)).with_max_batch_size(2);
        embedding
            .embed_documents(&texts, Some(8))
            .await
            .expect("embeddings");
        assert_eq!(
            request_body(&requests.recv().expect("a batch"))["input"]
                .as_array()
                .expect("input list")
                .len(),
            2
        );
        server.join().expect("server");
    }

    #[tokio::test]
    async fn the_dimension_is_learned_from_the_first_reply() {
        // api_embedding.py:274-276 — `_dimension` from `len(embeddings[0])`.
        let (base_url, _requests, server) = serve(
            1,
            200,
            r#"{"data": [{"index": 0, "embedding": [1.0, 2.0, 3.0]}]}"#,
        );
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url));

        assert_eq!(embedding.dimension(), 0, "unknown before any reply");
        embedding
            .embed_documents(&["a".to_string()], None)
            .await
            .expect("embeddings");
        assert_eq!(embedding.dimension(), 3);
        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_matryoshka_dimension_is_sent_and_known_before_any_request() {
        // openai_embedding.py:68-70,135-136 — configured once, then sent as
        // `dimensions`, and `dimension()` answers without I/O (divergence 4).
        let (base_url, requests, server) = serve(1, 200, r#"{"embedding": [1.0, 2.0]}"#);
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url)).with_dimension(256);

        assert_eq!(embedding.dimension(), 256);
        embedding.embed_query("hello").await.expect("vector");

        assert_eq!(
            request_body(&requests.recv().expect("one request")),
            serde_json::json!({"model": "text-embedding-v3", "input": "hello", "dimensions": 256})
        );
        // The reply does not overwrite a configured dimension.
        assert_eq!(embedding.dimension(), 256);
        server.join().expect("server");
    }

    #[tokio::test]
    async fn extra_headers_override_the_defaults() {
        // api_embedding.py:60 — `self._headers.update(extra_headers)`.
        let (base_url, requests, server) = serve(1, 200, r#"{"embedding": [1.0]}"#);
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url))
            .with_extra_headers(&[("X-Trace", "abc"), ("Authorization", "Bearer other")]);

        embedding.embed_query("hello").await.expect("vector");

        let request = requests.recv().expect("one request");
        let lower = request.to_ascii_lowercase();
        assert!(lower.contains("x-trace: abc"), "{request}");
        assert!(lower.contains("authorization: bearer other"), "{request}");
        assert!(!lower.contains("sk-secret"), "{request}");
        server.join().expect("server");
    }

    #[tokio::test]
    async fn the_injected_client_replaces_the_built_one() {
        // D7 — the seam the offline tests and embedded callers use.
        let (base_url, _requests, server) = serve(1, 200, r#"{"embedding": [1.0]}"#);
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .no_proxy()
            .build()
            .expect("client");
        let embedding = OpenAiCompatibleEmbedding::new(&config(&base_url)).with_client(client);

        assert_eq!(
            embedding.embed_query("hello").await.expect("vector"),
            vec![1.0]
        );
        server.join().expect("server");
    }

    #[test]
    fn the_face_errors_carry_their_own_codes() {
        assert_eq!(input_invalid("x".to_string()).code(), 155000);
        assert_eq!(response_invalid("x".to_string()).code(), 155003);
        assert_eq!(call_failed("x".to_string()).code(), 155004);
        assert_eq!(unreachable("x".to_string()).code(), 155005);
    }
}
