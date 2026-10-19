//! mem0's backend call layer — the seam D8 introduced where upstream uses the
//! `mem0ai` Python SDK (`AsyncMemoryClient`).
//!
//! **No upstream counterpart.** Upstream `mem0_provider.py` reaches mem0
//! through `from mem0 import AsyncMemoryClient`, calls three of its methods by
//! name (`add` / `get_all` / `search`) and unwraps whatever comes back. Rust has
//! no mem0 SDK, so the port puts the same three calls behind the [`Mem0Client`]
//! trait and ships one implementation — [`HttpMem0Client`] — that speaks mem0's
//! REST API with the crate's existing `reqwest` (D8, §7.5). Tests substitute a
//! double; the provider itself never names `reqwest`.
//!
//! # Divergences (documented)
//!
//! 1. **Three named methods, not `_client_call(name, *args, **kwargs)`.** The
//!    provider's reflection over the SDK object (`getattr` + "await it if it is
//!    awaitable") has no Rust equivalent; the trait is the typed shape of the
//!    three calls upstream actually makes.
//! 2. **REST shaping is the port's.** The trait hands over a `filters` map (the
//!    provider's `_read_filters` / `_write_filters`) and this file decides where
//!    it goes: mem0 takes them as top-level body fields on the two POSTs and as
//!    query parameters on the `GET`. Upstream's SDK did that mapping inside the
//!    library.
//! 3. **`Authorization: Token <key>`** — the scheme the mem0 SDK sends, not
//!    bearer.
//! 4. **`infer` is `Option<bool>`.** `mem0_conclude` passes `infer=False`
//!    explicitly; `sync_turn` passes nothing and leaves the backend default
//!    (`true`). `None` omits the field rather than guessing at it.
//! 5. **Failures are `Result`, not exceptions.** A transport error, a non-2xx
//!    status and an unparsable body all become one [`BaseError`] carrying the
//!    memory band's store-connection code (158007, `store_type = "mem0"`);
//!    upstream let the SDK's own exception fly and the provider caught it.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};

/// The mem0 REST host the `mem0ai` SDK defaults to.
pub const DEFAULT_BASE_URL: &str = "https://api.mem0.ai";

/// Per-request timeout for the REST client.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The mem0 backend, as the provider uses it.
///
/// Exactly the three calls upstream makes through `_client_call`
/// (`mem0_provider.py:231`, `:245`, `:259`, `:277`). Answers stay [`Value`] and
/// are unwrapped by the provider's `_unwrap_results` port, mirroring upstream's
/// `Any`-typed replies.
#[async_trait]
pub trait Mem0Client: Send + Sync {
    /// `client.add(messages, **filters)` — `infer` toggles mem0's LLM
    /// extraction (divergence 4).
    async fn add(
        &self,
        messages: &[Value],
        filters: &Map<String, Value>,
        infer: Option<bool>,
    ) -> Result<Value, BaseError>;

    /// `client.get_all(filters=…)` — every memory for the filters.
    async fn get_all(&self, filters: &Map<String, Value>) -> Result<Value, BaseError>;

    /// `client.search(query=…, filters=…, rerank=…, top_k=…)`.
    async fn search(
        &self,
        query: &str,
        filters: &Map<String, Value>,
        rerank: bool,
        top_k: usize,
    ) -> Result<Value, BaseError>;
}

/// The default [`Mem0Client`] — mem0's REST API over `reqwest`.
///
/// Endpoints (raw HTTP, since there is no SDK to hide them):
/// `POST {base}/v1/memories/`, `GET {base}/v1/memories/`,
/// `POST {base}/v1/memories/search/`.
#[derive(Debug)]
pub struct HttpMem0Client {
    api_key: String,
    base_url: String,
    client: reqwest::Client,
}

impl HttpMem0Client {
    /// Build a client. `base_url` of `None` (or an all-slash string) means
    /// [`DEFAULT_BASE_URL`]; trailing slashes are dropped either way.
    pub fn new(api_key: impl Into<String>, base_url: Option<String>) -> Self {
        Self {
            api_key: api_key.into(),
            base_url: normalize_base_url(base_url.as_deref()),
            client: reqwest::Client::builder()
                .timeout(REQUEST_TIMEOUT)
                .build()
                .unwrap_or_default(),
        }
    }

    /// `{base}/{path}` — `path` always starts with `/`.
    fn endpoint(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    /// `POST` with a JSON body, decoded by [`decode`](Self::decode).
    async fn post_json(&self, path: &str, body: &Value) -> Result<Value, BaseError> {
        let response = self
            .client
            .post(self.endpoint(path))
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Token {}", self.api_key),
            )
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .json(body)
            .send()
            .await
            .map_err(|error| call_error(error.to_string()))?;
        Self::decode(response).await
    }

    /// `GET` with the filter map as query parameters (`null` values dropped).
    async fn get_json(&self, path: &str, filters: &Map<String, Value>) -> Result<Value, BaseError> {
        let query: Vec<(String, String)> = filters
            .iter()
            .filter_map(|(key, value)| query_pair(key, value))
            .collect();
        let response = self
            .client
            .get(self.endpoint(path))
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Token {}", self.api_key),
            )
            .query(&query)
            .send()
            .await
            .map_err(|error| call_error(error.to_string()))?;
        Self::decode(response).await
    }

    /// Non-2xx → error carrying the body; a malformed body is an error too.
    async fn decode(response: reqwest::Response) -> Result<Value, BaseError> {
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(call_error(format!("mem0 API failed: {status} {body}")));
        }
        response
            .json()
            .await
            .map_err(|error| call_error(error.to_string()))
    }
}

#[async_trait]
impl Mem0Client for HttpMem0Client {
    async fn add(
        &self,
        messages: &[Value],
        filters: &Map<String, Value>,
        infer: Option<bool>,
    ) -> Result<Value, BaseError> {
        let mut body = filters.clone();
        body.insert("messages".to_string(), Value::Array(messages.to_vec()));
        if let Some(infer) = infer {
            body.insert("infer".to_string(), Value::Bool(infer));
        }
        self.post_json("/v1/memories/", &Value::Object(body)).await
    }

    async fn get_all(&self, filters: &Map<String, Value>) -> Result<Value, BaseError> {
        self.get_json("/v1/memories/", filters).await
    }

    async fn search(
        &self,
        query: &str,
        filters: &Map<String, Value>,
        rerank: bool,
        top_k: usize,
    ) -> Result<Value, BaseError> {
        let mut body = filters.clone();
        body.insert("query".to_string(), Value::from(query));
        body.insert("rerank".to_string(), Value::Bool(rerank));
        body.insert("top_k".to_string(), Value::from(top_k));
        self.post_json("/v1/memories/search/", &Value::Object(body))
            .await
    }
}

/// Trim and drop trailing slashes; empty falls back to [`DEFAULT_BASE_URL`].
fn normalize_base_url(base_url: Option<&str>) -> String {
    let Some(base_url) = base_url else {
        return DEFAULT_BASE_URL.to_string();
    };
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        DEFAULT_BASE_URL.to_string()
    } else {
        trimmed.to_string()
    }
}

/// One query parameter, or `None` for a `null` value (dropped).
fn query_pair(key: &str, value: &Value) -> Option<(String, String)> {
    match value {
        Value::Null => None,
        Value::String(text) => Some((key.to_string(), text.clone())),
        other => Some((key.to_string(), other.to_string())),
    }
}

/// A [`Mem0Client`] failure (divergence 5) — `MEMORY_CONNECT_STORE_EXECUTION_ERROR`
/// with `store_type = "mem0"`.
fn call_error(message: impl Into<String>) -> BaseError {
    let message = message.into();
    StatusCodeTemplate::new(StatusCode::MemoryConnectStoreExecutionError)
        .with("store_type", Value::from("mem0"))
        .with("error_msg", Value::from(message.clone()))
        .build(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    use serde_json::json;

    fn filters(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), Value::from(*v)))
            .collect()
    }

    /// One canned response per accepted connection; hands back the request
    /// line + body it saw. Mirrors the `TcpListener` pattern
    /// `memory/lite/embeddings.rs` uses for its HTTP client.
    fn serve(
        times: usize,
        status: &'static str,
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

    #[test]
    fn the_base_url_defaults_and_normalizes() {
        assert_eq!(normalize_base_url(None), DEFAULT_BASE_URL);
        assert_eq!(normalize_base_url(Some("  ")), DEFAULT_BASE_URL);
        assert_eq!(normalize_base_url(Some("/")), DEFAULT_BASE_URL);
        assert_eq!(
            normalize_base_url(Some(" https://mem0.example.com/ ")),
            "https://mem0.example.com"
        );
    }

    #[tokio::test]
    async fn search_posts_the_documented_endpoint_and_fields() {
        let (base_url, requests, handle) =
            serve(1, "200 OK", r#"{"results":[{"memory":"m","score":0.5}]}"#);
        let client = HttpMem0Client::new("sk-secret", Some(base_url));

        let answer = client
            .search("who am I", &filters(&[("user_id", "u1")]), true, 7)
            .await
            .expect("search");
        assert_eq!(answer["results"][0]["memory"], json!("m"));

        let request = requests.recv().expect("request");
        assert!(
            request.starts_with("POST /v1/memories/search/ HTTP/1.1"),
            "{request}"
        );
        let headers = request.to_ascii_lowercase();
        assert!(
            headers.contains("authorization: token sk-secret"),
            "{request}"
        );
        assert!(request.contains(r#""query":"who am I""#), "{request}");
        assert!(request.contains(r#""user_id":"u1""#), "{request}");
        assert!(request.contains(r#""rerank":true"#), "{request}");
        assert!(request.contains(r#""top_k":7"#), "{request}");
        handle.join().expect("join");
    }

    #[tokio::test]
    async fn add_posts_messages_with_the_filters_at_the_top_level() {
        let (base_url, requests, handle) = serve(1, "200 OK", r#"{"ok":true}"#);
        let client = HttpMem0Client::new("k", Some(base_url));

        client
            .add(
                &[json!({"role": "user", "content": "hi"})],
                &filters(&[("user_id", "u1"), ("agent_id", "a1")]),
                Some(false),
            )
            .await
            .expect("add");

        let request = requests.recv().expect("request");
        assert!(
            request.starts_with("POST /v1/memories/ HTTP/1.1"),
            "{request}"
        );
        assert!(
            request.contains(r#""messages":[{"role":"user","content":"hi"}]"#),
            "{request}"
        );
        assert!(request.contains(r#""agent_id":"a1""#), "{request}");
        assert!(request.contains(r#""infer":false"#), "{request}");
        handle.join().expect("join");
    }

    #[tokio::test]
    async fn add_omits_infer_when_it_is_unspecified() {
        // Divergence 4 — `sync_turn` passes nothing and lets mem0 default it.
        let (base_url, requests, handle) = serve(1, "200 OK", "{}");
        let client = HttpMem0Client::new("k", Some(base_url));

        client
            .add(
                &[json!({"role": "user", "content": "hi"})],
                &filters(&[("user_id", "u1")]),
                None,
            )
            .await
            .expect("add");

        let request = requests.recv().expect("request");
        assert!(!request.contains("infer"), "{request}");
        handle.join().expect("join");
    }

    #[tokio::test]
    async fn get_all_puts_the_filters_in_the_query_string() {
        let (base_url, requests, handle) =
            serve(1, "200 OK", r#"{"results":[{"memory":"hello"}]}"#);
        let client = HttpMem0Client::new("k", Some(base_url));

        let answer = client
            .get_all(&filters(&[("user_id", "u1"), ("agent_id", "a1")]))
            .await
            .expect("get_all");
        assert_eq!(answer["results"][0]["memory"], json!("hello"));

        let request = requests.recv().expect("request");
        assert!(request.starts_with("GET /v1/memories/?"), "{request}");
        assert!(request.contains("user_id=u1"), "{request}");
        assert!(request.contains("agent_id=a1"), "{request}");
        handle.join().expect("join");
    }

    #[tokio::test]
    async fn a_non_2xx_status_is_an_error_carrying_the_body() {
        let (base_url, _requests, handle) = serve(1, "401 Unauthorized", r#"{"detail":"bad key"}"#);
        let client = HttpMem0Client::new("k", Some(base_url));

        let error = client
            .get_all(&filters(&[("user_id", "u1")]))
            .await
            .expect_err("401");
        // MEMORY_CONNECT_STORE_EXECUTION_ERROR (158007), divergence 5.
        assert_eq!(error.code(), 158007);
        assert!(error.to_string().contains("bad key"), "{error}");
        handle.join().expect("join");
    }
}
