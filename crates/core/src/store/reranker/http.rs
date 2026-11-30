//! Face 7's production backend — a vLLM-style `/rerank` HTTP endpoint
//! (upstream `retrieval/reranker/standard_reranker.py` over
//! `retrieval/utils/api_requests.py`).
//!
//! Wire shape (`standard_reranker.py:28-30`, `:101`, `:120`):
//!
//! | | |
//! |---|---|
//! | endpoint | `{api_base}` with one trailing `/` and a trailing `/rerank` stripped, then `/rerank` appended (`:44`, `:28`) |
//! | body | `{"model": …, "return_documents": false, "query": …, "documents": [str], "top_n": n}`, then `config.extra_body` over it |
//! | headers | `Content-Type: application/json`, `Authorization: Bearer <api_key>`, then any extra headers (each overriding) |
//! | reply | `{"results": [{"index": i, "relevance_score": s}, …]}`, optionally wrapped in `{"output": …}` |
//! | answer | document text → score, every document present (0.0 when unranked) |
//!
//! # Divergences (documented)
//!
//! 1. **The HTTP client is injectable** ([`HttpReranker::with_client`], plan
//!    D7) — the same seam as `store/embedding/openai_compatible.rs`, and what
//!    lets the tests below reach a local stub rather than a live service.
//! 2. **The request is built from a [`RerankRequest`], not from loose
//!    arguments.** Upstream's `_assemble_params` (`:103-121`) accepts
//!    `list[str | Document]` and branches on `Document` /
//!    `MultimodalDocument`; the face already narrowed documents to texts
//!    (its divergence 4), so the branches collapse to "the texts as given" and
//!    the multimodal warning (`:110-113`) has no counterpart.
//! 3. **`instruct` has three cases, not Python truthiness** (`:94-100`):
//!    [`RerankInstruction::Builtin`] fills `query_template` with
//!    `default_instruct`, [`RerankInstruction::Custom`] with the given text, and
//!    [`RerankInstruction::Omitted`] sends the bare query. Upstream spells the
//!    last two as "a truthy string" and "anything falsy".
//! 4. **The caller's `language` is not sent.** `_assemble_params` rebuilds the
//!    request dict from named arguments and never forwards the caller's
//!    `**kwargs` (`:120`), so the `language` the graph store passes
//!    (`foundation/store/graph/milvus/milvus_support.py:96`) is dropped. The
//!    port keeps the field on the request — the face's shape — and drops it
//!    here, as upstream.
//! 5. **Retries are `api_requests.async_request_with_retry`** (`:76-108`): up
//!    to `max_retries` attempts with a jittered `retry_wait * backoff` pause
//!    between them (`:90-92`). Every non-200 status and every failure to read
//!    the body retries — including a **400**, which upstream retries *without*
//!    the pause and logs, with a censored-content warning when the error body
//!    mentions safety/violation/policy/inspection/appropriate (`:131-139`).
//!    An empty body and a body that is not JSON retry as well: `_handle_response`
//!    (`:111-116`) raises on both and the loop's `except Exception` catches it.
//!    Note this is *not* the embedding backend's rule
//!    (`store/embedding/openai_compatible.rs`, divergence 5), which reads those
//!    two as malformed and gives up; each port follows its own upstream.
//! 6. **The terminal error is [`RETRIEVAL_RERANKER_REQUEST_CALL_FAILED`]** with
//!    `Failed to get Reranker after {n} attempts` (`api_requests.py:160,165`).
//!    Upstream builds a `RETRIEVAL_RERANKER_UNREACHABLE_CALL_FAILED` and a last
//!    `HTTPStatusError` only to attach them as the raised error's *cause*; the
//!    port carries no cause chain, so 155601 is never constructed.
//! 7. **A malformed reply is not retried** — it arrives after the retry loop has
//!    returned — and is reported as
//!    [`RETRIEVAL_RERANKER_REQUEST_CALL_FAILED`] with a message naming what was
//!    missing. Upstream lets `_parse_response`'s `KeyError`/`IndexError`
//!    (`:84-87`) escape uncoded; the reranker band has no
//!    `…_RESPONSE_INVALID` to use instead. One consequence: `index` is looked up
//!    in the document list, so an out-of-range index is an error rather than
//!    Python's `IndexError`.
//! 8. **`rerank_sync`, `_request_headers` and `_request_params` are not
//!    mirrored** — the face has one async method and no header/param hooks
//!    (see the face's divergence 3 for `rerank_sync`).
//! 9. **Two small liberties in the plumbing:** the backoff jitter
//!    (`random.random()`, `:57`) is drawn from the clock because the port takes
//!    no PRNG dependency, and a non-positive `RerankerConfig::timeout` falls
//!    back to the upstream default instead of panicking (`from_secs_f64`), where
//!    pydantic's `gt=0` would have rejected the config.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use serde_json::{Map, Value};

use super::{RerankInstruction, RerankRequest, Reranker, RerankerConfig};
use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};

/// `StandardReranker.end_point` (`standard_reranker.py:28`).
const END_POINT: &str = "/rerank";
/// `StandardReranker.query_template` (`:29`).
const QUERY_TEMPLATE: &str = "<Instruct>: {instruct}\n<Query>: {query}\n";
/// `StandardReranker.default_instruct` (`:30`).
const DEFAULT_INSTRUCT: &str =
    "Given a search query, retrieve relevant candidates that answer the query.";
/// `max_retries: int = 3` (`:35`).
const DEFAULT_MAX_RETRIES: u32 = 3;
/// `retry_wait: float = 0.1` (`:36`).
const DEFAULT_RETRY_WAIT: f64 = 0.1;
/// `RerankerConfig.timeout`'s default of 10 seconds (`base_reranker.py:22`),
/// used when the config carries something `Duration` cannot hold.
const FALLBACK_TIMEOUT: Duration = Duration::from_secs(10);

/// A vLLM-style reranker service, driven over HTTP.
pub struct HttpReranker {
    /// `self.model_name` (`:42`).
    model_name: String,
    /// `self.api_key` (`:43`) — kept to rebuild the headers when they change.
    api_key: Option<String>,
    /// `self.api_url` (`:44`) after the strip; the request goes to
    /// [`Self::endpoint`].
    api_base: String,
    /// `config.extra_body` (`:101`) — merged over the three fixed keys.
    extra_body: Map<String, Value>,
    /// `self.max_retries` (`:46`).
    max_retries: u32,
    /// `retry_wait` (`:36`).
    retry_wait: f64,
    /// `extra_headers` (`:37`), kept for the same reason as `api_key`.
    extra_headers: Vec<(String, String)>,
    /// `self._headers` (`:47-51`), built once and cloned per request.
    headers: HeaderMap,
    client: reqwest::Client,
}

impl HttpReranker {
    /// `StandardReranker.__init__` (`standard_reranker.py:32`), with the
    /// options left at their upstream defaults.
    pub fn new(config: &RerankerConfig) -> Self {
        let api_base = normalize_api_base(&config.api_base);
        let api_key = Some(config.api_key.clone()).filter(|key| !key.is_empty());
        let timeout = timeout_from_secs(config.timeout);
        Self {
            model_name: config.model_name.clone(),
            headers: build_headers(api_key.as_deref(), &[]),
            api_key,
            api_base: api_base.clone(),
            extra_body: config.extra_body.clone(),
            max_retries: DEFAULT_MAX_RETRIES,
            retry_wait: DEFAULT_RETRY_WAIT,
            extra_headers: Vec::new(),
            client: build_client(&api_base, timeout),
        }
    }

    /// `max_retries: int = 3` (`standard_reranker.py:35`).
    pub fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// `retry_wait: float = 0.1` (`standard_reranker.py:36`) — the basis of the
    /// backoff pause (`api_requests.py:57`).
    pub fn with_retry_wait(mut self, retry_wait: f64) -> Self {
        self.retry_wait = retry_wait;
        self
    }

    /// `extra_headers` (`standard_reranker.py:37`) — merged over the defaults,
    /// so a repeated name overrides (`:51`).
    pub fn with_extra_headers(mut self, extra_headers: &[(&str, &str)]) -> Self {
        self.extra_headers = extra_headers
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        self.headers = build_headers(self.api_key.as_deref(), &self.extra_headers);
        self
    }

    /// The D7 injection point (divergence 1).
    pub fn with_client(mut self, client: reqwest::Client) -> Self {
        self.client = client;
        self
    }

    /// The request endpoint — `client.post(url=self.end_point)` against a
    /// client whose `base_url` is `self.api_url` (`standard_reranker.py:54-63`).
    fn endpoint(&self) -> String {
        format!("{}{END_POINT}", self.api_base)
    }

    /// `_request_params` (`:93-101`) — the three fixed keys, `extra_body` over
    /// them, then the two the caller's arguments add (`documents`, `top_n`).
    fn payload(&self, request: &RerankRequest<'_>) -> Value {
        let query = match request.instruction {
            RerankInstruction::Builtin => render_query(DEFAULT_INSTRUCT, request.query),
            RerankInstruction::Custom(instruct) => render_query(instruct, request.query),
            RerankInstruction::Omitted => request.query.to_string(),
        };
        let documents = Value::Array(
            request
                .documents
                .iter()
                .map(|text| Value::String(text.clone()))
                .collect(),
        );

        let mut params = Map::new();
        params.insert("model".to_string(), Value::String(self.model_name.clone()));
        params.insert("return_documents".to_string(), Value::Bool(false));
        params.insert("query".to_string(), Value::String(query));
        for (key, value) in &self.extra_body {
            params.insert(key.clone(), value.clone());
        }
        params.insert("documents".to_string(), documents);
        params.insert("top_n".to_string(), Value::from(request.documents.len()));
        Value::Object(params)
    }

    /// `async_request_with_retry` (`api_requests.py:76`) — see divergence 5.
    async fn post_with_retry(&self, params: &Value) -> Result<Value, BaseError> {
        let mut sleep_needed = false;
        let mut last_body = "No request sent".to_string();

        for backoff in 1..=self.max_retries {
            if sleep_needed {
                tokio::time::sleep(backoff_pause(self.retry_wait, backoff)).await;
                sleep_needed = false;
            }

            let response = match self
                .client
                .post(self.endpoint())
                .headers(self.headers.clone())
                .body(params.to_string())
                .send()
                .await
            {
                Ok(response) => response,
                Err(error) => {
                    log::warn!(
                        "Reranker request failed (attempt {backoff}/{}): {error}",
                        self.max_retries
                    );
                    last_body = error.to_string();
                    sleep_needed = true;
                    continue;
                }
            };

            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            last_body = body.clone();

            // `_handle_response` (`:111-116`) — an empty body and a body that is
            // not JSON both surface as an exception the loop retries.
            if body.trim().is_empty() {
                log::warn!(
                    "Reranker returned an empty body (attempt {backoff}/{})",
                    self.max_retries
                );
                sleep_needed = true;
                continue;
            }
            let parsed: Value = match serde_json::from_str(&body) {
                Ok(parsed) => parsed,
                Err(error) => {
                    log::warn!(
                        "Reranker returned a body that is not JSON (attempt {backoff}/{}): {error}",
                        self.max_retries
                    );
                    sleep_needed = true;
                    continue;
                }
            };

            if status == reqwest::StatusCode::OK {
                return Ok(parsed);
            }

            // `_handle_response_by_status` (`:119-145`): a 400 logs and retries
            // without a pause; every other status retries after one.
            log::error!("Reranker Service Error ({}): {body}", status.as_u16());
            if status == reqwest::StatusCode::BAD_REQUEST && mentions_censorship(&parsed) {
                log::warn!("Reranker request may contain censored content");
            }
            sleep_needed = status != reqwest::StatusCode::BAD_REQUEST;
        }

        log::error!("Reranker Service Error: {last_body}");
        Err(request_call_failed(format!(
            "Failed to get Reranker after {} attempts",
            self.max_retries
        )))
    }
}

#[async_trait]
impl Reranker for HttpReranker {
    /// `rerank` (`standard_reranker.py:58`) — assemble, post, map the reply's
    /// indices back onto the documents.
    async fn rerank(&self, request: RerankRequest<'_>) -> Result<BTreeMap<String, f64>, BaseError> {
        let params = self.payload(&request);
        let result = self.post_with_retry(&params).await?;
        parse_response(&result, request.documents)
    }
}

/// `query_template.format(...)` (`standard_reranker.py:96,98`).
fn render_query(instruct: &str, query: &str) -> String {
    QUERY_TEMPLATE
        .replace("{instruct}", instruct)
        .replace("{query}", query)
}

/// The base URL in the form the request uses: one trailing `/`, then a trailing
/// `/rerank`, stripped (`standard_reranker.py:44`).
fn normalize_api_base(api_base: &str) -> String {
    let stripped = api_base.strip_suffix('/').unwrap_or(api_base);
    stripped
        .strip_suffix(END_POINT)
        .unwrap_or(stripped)
        .to_string()
}

/// `self._headers` (`standard_reranker.py:47-51`) — content type, then the
/// bearer token, then the extras, each overriding its predecessor.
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

/// `httpx.AsyncClient(timeout=self.timeout, base_url=self.api_url)` (`:54-56`).
fn build_client(api_base: &str, timeout: Duration) -> reqwest::Client {
    let builder = reqwest::Client::builder().timeout(timeout);
    // `client_kwargs = dict(verify=verify, timeout=..., base_url=...) | kwargs`
    // (`:54`) — the port's `verify` and extra kwargs have no counterpart beyond
    // the SSL environment the embedding backend also reads.
    crate::common::security::configure_http_client_ssl(builder, api_base, true, None)
        .build()
        .unwrap_or_default()
}

/// `RerankerConfig.timeout: float = 10` (`base_reranker.py:22`), guarded
/// against a value `Duration` cannot hold (divergence 9).
fn timeout_from_secs(seconds: f64) -> Duration {
    if seconds.is_finite() && seconds > 0.0 {
        Duration::from_secs_f64(seconds)
    } else {
        FALLBACK_TIMEOUT
    }
}

/// `random.random() * retry_wait * backoff` (`api_requests.py:57,92`), with the
/// fraction drawn from the clock (divergence 9).
fn backoff_pause(retry_wait: f64, backoff: u32) -> Duration {
    let seconds = random_fraction() * retry_wait * f64::from(backoff);
    if seconds.is_finite() && seconds > 0.0 {
        Duration::from_secs_f64(seconds)
    } else {
        Duration::ZERO
    }
}

/// A `[0, 1)` fraction — `random.random()`'s distribution, from the clock.
fn random_fraction() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| f64::from(elapsed.subsec_nanos()) / 1e9)
        .unwrap_or(0.0)
}

/// `_parse_response` (`:81-88`) — every document starts at `0.0`, then the
/// reply's `results` write scores by index.
fn parse_response(
    result: &Value,
    documents: &[String],
) -> Result<BTreeMap<String, f64>, BaseError> {
    let mut scores: BTreeMap<String, f64> = documents
        .iter()
        .map(|document| (document.clone(), 0.0))
        .collect();

    // `response_data.get("output", response_data)["results"]`
    let results = result
        .get("output")
        .unwrap_or(result)
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(format!("rerank reply has no results: {result}")))?;

    for entry in results {
        let index = entry
            .get("index")
            .and_then(Value::as_i64)
            .ok_or_else(|| malformed(format!("rerank result has no index: {entry}")))?;
        let document = usize::try_from(index)
            .ok()
            .and_then(|index| documents.get(index))
            .ok_or_else(|| malformed(format!("rerank result index {index} is out of range")))?;
        let score = entry
            .get("relevance_score")
            .and_then(Value::as_f64)
            .ok_or_else(|| malformed(format!("rerank result has no relevance_score: {entry}")))?;
        scores.insert(document.clone(), score);
    }

    Ok(scores)
}

/// The censored-content heuristic (`api_requests.py:136-139`) — the error's
/// numeric code, message and content, concatenated and lowercased.
fn mentions_censorship(parsed: &Value) -> bool {
    let error = parsed.get("error").unwrap_or(parsed);
    let code = match error.get("code") {
        Some(Value::String(code)) => code.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    let haystack = format!(
        "{code}{}{}",
        error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        error
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    )
    .to_lowercase();

    ["safety", "violation", "policy", "inspection", "appropriate"]
        .iter()
        .any(|needle| haystack.contains(needle))
}

/// `build_error(StatusCode.RETRIEVAL_RERANKER_REQUEST_CALL_FAILED, error_msg=…)`
/// (155600).
fn request_call_failed(error_msg: String) -> BaseError {
    StatusCodeTemplate::new(StatusCode::RetrievalRerankerRequestCallFailed)
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

/// A reply the parser cannot read (divergence 7) — the same band upstream's
/// terminal failure uses, since the reranker has no response-invalid code.
fn malformed(error_msg: String) -> BaseError {
    request_call_failed(error_msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    fn config(api_base: &str) -> RerankerConfig {
        RerankerConfig {
            api_key: "sk-secret".to_string(),
            api_base: api_base.to_string(),
            model_name: "bge-reranker-v2".to_string(),
            timeout: 10.0,
            ..RerankerConfig::default()
        }
    }

    fn request<'a>(query: &'a str, documents: &'a [String]) -> RerankRequest<'a> {
        RerankRequest {
            query,
            documents,
            instruction: RerankInstruction::Builtin,
            language: None,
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
                let mut raw = String::new();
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
                    raw.push_str(&line);
                    if done {
                        break;
                    }
                }
                let mut body_bytes = vec![0u8; content_length];
                reader.read_exact(&mut body_bytes).expect("read body");
                raw.push_str(&String::from_utf8_lossy(&body_bytes));
                sender.send(raw).expect("send request");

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
    fn request_body(raw: &str) -> Value {
        let (_, body) = raw.split_once("\r\n\r\n").expect("headers/body split");
        serde_json::from_str(body).expect("request body is JSON")
    }

    /// A reranker that never sleeps, for the retry tests.
    fn without_pause(reranker: HttpReranker) -> HttpReranker {
        reranker.with_retry_wait(0.0)
    }

    #[test]
    fn api_bases_normalize_to_the_rerank_endpoint() {
        // standard_reranker.py:44 — one trailing slash, then /rerank.
        assert_eq!(normalize_api_base("http://x/v1/rerank/"), "http://x/v1");
        assert_eq!(normalize_api_base("http://x/v1/rerank"), "http://x/v1");
        assert_eq!(normalize_api_base("http://x/v1/"), "http://x/v1");
        assert_eq!(normalize_api_base("http://x/v1"), "http://x/v1");
    }

    #[test]
    fn the_instruction_templates_the_query() {
        // standard_reranker.py:29,94-100.
        assert_eq!(
            render_query(DEFAULT_INSTRUCT, "why?"),
            "<Instruct>: Given a search query, retrieve relevant candidates that answer the query.\n<Query>: why?\n"
        );
        assert_eq!(
            render_query("rank these", "why?"),
            "<Instruct>: rank these\n<Query>: why?\n"
        );
    }

    #[test]
    fn a_non_positive_timeout_falls_back_to_the_default() {
        // divergence 9 — pydantic's `gt=0` would have rejected the config.
        assert_eq!(timeout_from_secs(2.5), Duration::from_millis(2500));
        assert_eq!(timeout_from_secs(0.0), FALLBACK_TIMEOUT);
        assert_eq!(timeout_from_secs(-1.0), FALLBACK_TIMEOUT);
        assert_eq!(timeout_from_secs(f64::NAN), FALLBACK_TIMEOUT);
    }

    #[test]
    fn the_censored_hint_reads_the_error_fields() {
        // api_requests.py:136-139.
        assert!(mentions_censorship(&serde_json::json!({
            "error": {"code": 400, "message": "content policy violation"}
        })));
        assert!(mentions_censorship(&serde_json::json!({
            "error": {"message": "SAFETY inspection failed"}
        })));
        assert!(!mentions_censorship(&serde_json::json!({
            "error": {"code": 500, "message": "internal error"}
        })));
        // No `error` wrapper: the body itself is inspected.
        assert!(mentions_censorship(
            &serde_json::json!({"message": "not appropriate"})
        ));
    }

    #[tokio::test]
    async fn the_request_body_carries_the_templated_query() {
        // standard_reranker.py:101,120 — model, no documents returned, the
        // templated query, the documents and their count.
        let (base_url, requests, server) = serve(
            1,
            200,
            r#"{"results": [{"index": 0, "relevance_score": 0.5}, {"index": 1, "relevance_score": 0.4}]}"#,
        );
        let reranker = HttpReranker::new(&config(&format!("{base_url}/rerank/")));
        let documents = vec!["alpha".to_string(), "beta".to_string()];

        let scores = reranker
            .rerank(request("why?", &documents))
            .await
            .expect("scores");

        assert_eq!(scores.get("alpha"), Some(&0.5));
        assert_eq!(scores.get("beta"), Some(&0.4));
        let raw = requests.recv().expect("one request");
        assert!(raw.starts_with("POST /rerank HTTP/1.1"), "{raw}");
        let lower = raw.to_ascii_lowercase();
        assert!(lower.contains("authorization: bearer sk-secret"), "{raw}");
        assert_eq!(
            request_body(&raw),
            serde_json::json!({
                "model": "bge-reranker-v2",
                "return_documents": false,
                "query": "<Instruct>: Given a search query, retrieve relevant candidates that answer the query.\n<Query>: why?\n",
                "documents": ["alpha", "beta"],
                "top_n": 2,
            })
        );
        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_custom_instruction_and_an_omitted_one_change_the_query() {
        // standard_reranker.py:96-100 — the two non-default cases.
        let (base_url, requests, server) = serve(1, 200, r#"{"results": []}"#);
        let reranker = HttpReranker::new(&config(&base_url));
        let documents = vec!["alpha".to_string()];
        let custom = RerankRequest {
            query: "why?",
            documents: &documents,
            instruction: RerankInstruction::Custom("rank these"),
            language: None,
        };
        let scores = reranker.rerank(custom).await.expect("scores");
        assert_eq!(scores.get("alpha"), Some(&0.0), "unranked stays at zero");
        assert_eq!(
            request_body(&requests.recv().expect("one request"))["query"],
            serde_json::json!("<Instruct>: rank these\n<Query>: why?\n")
        );
        server.join().expect("server");

        let (base_url, requests, server) = serve(1, 200, r#"{"results": []}"#);
        let reranker = HttpReranker::new(&config(&base_url));
        let omitted = RerankRequest {
            query: "why?",
            documents: &documents,
            instruction: RerankInstruction::Omitted,
            language: None,
        };
        reranker.rerank(omitted).await.expect("scores");
        assert_eq!(
            request_body(&requests.recv().expect("one request"))["query"],
            serde_json::json!("why?")
        );
        server.join().expect("server");
    }

    #[tokio::test]
    async fn extra_body_overrides_the_fixed_keys() {
        // standard_reranker.py:101 — `dict(...) | self.config.extra_body | kwargs`.
        let (base_url, requests, server) = serve(1, 200, r#"{"results": []}"#);
        let mut config = config(&base_url);
        config
            .extra_body
            .insert("return_documents".to_string(), Value::Bool(true));
        config
            .extra_body
            .insert("truncate".to_string(), Value::Bool(true));
        let reranker = HttpReranker::new(&config);
        let documents = vec!["alpha".to_string()];

        reranker
            .rerank(request("why?", &documents))
            .await
            .expect("scores");

        assert_eq!(
            request_body(&requests.recv().expect("one request")),
            serde_json::json!({
                "model": "bge-reranker-v2",
                "return_documents": true,
                "query": "<Instruct>: Given a search query, retrieve relevant candidates that answer the query.\n<Query>: why?\n",
                "truncate": true,
                "documents": ["alpha"],
                "top_n": 1,
            })
        );
        server.join().expect("server");
    }

    #[tokio::test]
    async fn an_output_wrapped_reply_is_unwrapped() {
        // standard_reranker.py:84 — `response_data.get("output", response_data)`.
        let (base_url, _requests, server) = serve(
            1,
            200,
            r#"{"output": {"results": [{"index": 0, "relevance_score": 0.7}]}}"#,
        );
        let reranker = HttpReranker::new(&config(&base_url));
        let documents = vec!["alpha".to_string(), "beta".to_string()];

        let scores = reranker
            .rerank(request("why?", &documents))
            .await
            .expect("scores");

        assert_eq!(
            scores,
            BTreeMap::from([("alpha".to_string(), 0.7), ("beta".to_string(), 0.0),])
        );
        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_malformed_reply_is_not_retried() {
        // divergence 7 — the index is out of range, so the reply is refused
        // after exactly one request (a second would panic the stub).
        for body in [
            r#"{"unexpected": true}"#,
            r#"{"results": [{"relevance_score": 0.5}]}"#,
            r#"{"results": [{"index": 5, "relevance_score": 0.5}]}"#,
            r#"{"results": [{"index": 0}]}"#,
        ] {
            let body: &'static str = Box::leak(body.to_string().into_boxed_str());
            let (base_url, requests, server) = serve(1, 200, body);
            let reranker = HttpReranker::new(&config(&base_url));
            let documents = vec!["alpha".to_string()];

            let error = reranker
                .rerank(request("why?", &documents))
                .await
                .unwrap_err();

            assert_eq!(
                error.code(),
                155600,
                "RETRIEVAL_RERANKER_REQUEST_CALL_FAILED"
            );
            requests.recv().expect("one request");
            assert!(requests.try_recv().is_err());
            server.join().expect("server");
        }
    }

    #[tokio::test]
    async fn a_non_success_status_is_retried_and_then_reported() {
        // api_requests.py:141-145 — a 500 takes the default retry path.
        let (base_url, requests, server) = serve(3, 500, r#"{"error": "boom"}"#);
        let reranker = without_pause(HttpReranker::new(&config(&base_url)));
        let documents = vec!["alpha".to_string()];

        let error = reranker
            .rerank(request("why?", &documents))
            .await
            .unwrap_err();

        assert_eq!(
            error.code(),
            155600,
            "RETRIEVAL_RERANKER_REQUEST_CALL_FAILED"
        );
        assert_eq!(error.message(), "Failed to get Reranker after 3 attempts");
        for _ in 0..3 {
            requests.recv().expect("an attempt");
        }
        server.join().expect("server");
    }

    #[tokio::test]
    async fn a_400_is_retried_too() {
        // api_requests.py:131-139 — the 400 branch logs and retries as well.
        let (base_url, requests, server) = serve(
            3,
            400,
            r#"{"error": {"code": 400, "message": "content policy violation"}}"#,
        );
        let reranker = without_pause(HttpReranker::new(&config(&base_url)));
        let documents = vec!["alpha".to_string()];

        let error = reranker
            .rerank(request("why?", &documents))
            .await
            .unwrap_err();

        assert_eq!(error.code(), 155600);
        for _ in 0..3 {
            requests.recv().expect("an attempt");
        }
        server.join().expect("server");
    }

    #[tokio::test]
    async fn an_unreadable_body_and_a_transport_failure_are_retried() {
        // api_requests.py:95-100,111-116 — an empty body and a refused
        // connection both take the retry path.
        let (base_url, requests, server) = serve(3, 200, "");
        let reranker = without_pause(HttpReranker::new(&config(&base_url)));
        let documents = vec!["alpha".to_string()];
        let error = reranker
            .rerank(request("why?", &documents))
            .await
            .unwrap_err();
        assert_eq!(error.code(), 155600);
        assert_eq!(error.message(), "Failed to get Reranker after 3 attempts");
        for _ in 0..3 {
            requests.recv().expect("an attempt");
        }
        server.join().expect("server");

        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("addr").port()
        };
        let reranker = without_pause(HttpReranker::new(&config(&format!(
            "http://127.0.0.1:{port}"
        ))));
        let error = reranker
            .rerank(request("why?", &documents))
            .await
            .unwrap_err();
        assert_eq!(error.code(), 155600);
        assert_eq!(error.message(), "Failed to get Reranker after 3 attempts");
    }

    #[tokio::test]
    async fn extra_headers_override_the_defaults() {
        // standard_reranker.py:51 — `self._headers.update(extra_headers)`.
        let (base_url, requests, server) = serve(1, 200, r#"{"results": []}"#);
        let reranker = HttpReranker::new(&config(&base_url))
            .with_extra_headers(&[("X-Trace", "abc"), ("Authorization", "Bearer other")]);
        let documents = vec!["alpha".to_string()];

        reranker
            .rerank(request("why?", &documents))
            .await
            .expect("scores");

        let raw = requests.recv().expect("one request");
        let lower = raw.to_ascii_lowercase();
        assert!(lower.contains("x-trace: abc"), "{raw}");
        assert!(lower.contains("authorization: bearer other"), "{raw}");
        assert!(!lower.contains("sk-secret"), "{raw}");
        server.join().expect("server");
    }

    #[tokio::test]
    async fn the_injected_client_replaces_the_built_one() {
        // D7 — the seam the offline tests and embedded callers use.
        let (base_url, _requests, server) = serve(1, 200, r#"{"results": []}"#);
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .no_proxy()
            .build()
            .expect("client");
        let reranker = HttpReranker::new(&config(&base_url)).with_client(client);
        let documents = vec!["alpha".to_string()];

        let scores = reranker
            .rerank(request("why?", &documents))
            .await
            .expect("scores");

        assert_eq!(scores.get("alpha"), Some(&0.0));
        server.join().expect("server");
    }

    #[test]
    fn the_face_errors_carry_their_own_codes() {
        assert_eq!(request_call_failed("x".to_string()).code(), 155600);
        assert_eq!(malformed("x".to_string()).code(), 155600);
    }
}
