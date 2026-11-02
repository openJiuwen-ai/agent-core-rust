//! A2A agent-card discovery via the Well-Known URI — Rust sink.
//!
//! Rust port of Java
//! `com.openjiuwen.extensions.a2a.client.discovery.card.WellKnownAgentCardResolver`.
//! Fetches `/.well-known/agent-card.json` over HTTP (the A2A discovery
//! convention) and returns the raw JSON — the Java shell rehydrates it into the
//! SDK `AgentCard` via `JsonUtil.fromJson` (mirrors the transport wire boundary:
//! Rust owns the HTTP fetch, Java owns the SDK type hydration).
//!
//! Uses `reqwest` (workspace dep, already pulled by the a2a client + rmcp) — no
//! new dependency. Mirrors Java's 30s timeout + auth-header injection.

use std::time::Duration;

use async_trait::async_trait;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::security::configure_http_client_ssl;
use crate::a2a::client::discovery::card::agent_card_resolver::AgentCardResolver;
use crate::a2a::url_utils::strip_json_rpc_path;

/// The default well-known card path (mirrors Java's
/// `WellKnownAgentCardResolver.DEFAULT_AGENT_CARD_PATH`).
pub const DEFAULT_AGENT_CARD_PATH: &str = "/.well-known/agent-card.json";

/// Default fetch timeout in seconds (mirrors Java's `Duration.ofSeconds(30)`).
pub const DEFAULT_TIMEOUT_SECS: u64 = 30;

/// Mirrors Java `WellKnownAgentCardResolver` — the well-known URI
/// [`AgentCardResolver`]. The rust twin of Java's `remoteClientConfig` branch
/// is the `verify_ssl` / `ssl_cert` TLS pair (Java routes the card fetch
/// through `A2aHttpClients.create(config)`; rust applies
/// [`configure_http_client_ssl`]).
pub struct WellKnownAgentCardResolver {
    base_url: String,
    agent_card_path: Option<String>,
    auth_headers: Option<serde_json::Value>,
    verify_ssl: bool,
    ssl_cert: Option<String>,
}

impl WellKnownAgentCardResolver {
    /// Mirrors Java `AgentCardResolver.wellKnown(baseUrl)` — the A2A
    /// Well-Known URI resolver at `base_url`.
    pub fn well_known(base_url: impl Into<String>) -> WellKnownAgentCardResolver {
        WellKnownAgentCardResolver::builder()
            .base_url(base_url)
            .build()
    }

    /// Mirrors Java `WellKnownAgentCardResolver.builder()`.
    pub fn builder() -> Builder {
        Builder::default()
    }
}

#[async_trait]
impl AgentCardResolver for WellKnownAgentCardResolver {
    async fn get_agent_card(&self, agent_name: &str) -> Result<String, BaseError> {
        // Java's well-known impl ignores `agentName` — resolution is by base
        // URL only (the SDK A2ACardResolver takes no agent name).
        let _ = agent_name;
        fetch_well_known_agent_card_with_tls(
            &self.base_url,
            self.agent_card_path.as_deref(),
            self.auth_headers.as_ref(),
            0, // 0 → DEFAULT_TIMEOUT_SECS
            self.verify_ssl,
            self.ssl_cert.as_deref(),
        )
        .await
    }
}

/// Mirrors Java `WellKnownAgentCardResolver.Builder`.
pub struct Builder {
    base_url: String,
    agent_card_path: Option<String>,
    auth_headers: Option<serde_json::Value>,
    verify_ssl: bool,
    ssl_cert: Option<String>,
}

impl Default for Builder {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            agent_card_path: None,
            auth_headers: None,
            // Java default (no remoteClientConfig) verifies TLS.
            verify_ssl: true,
            ssl_cert: None,
        }
    }
}

impl Builder {
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Mirrors Java `relativeCardPath` — None/blank falls back to the default
    /// well-known path at fetch time.
    pub fn relative_card_path(mut self, agent_card_path: Option<String>) -> Self {
        self.agent_card_path = agent_card_path;
        self
    }

    /// Mirrors Java `authHeaders` (Map&lt;String,String&gt; over the wire as a
    /// JSON object).
    pub fn auth_headers(mut self, auth_headers: Option<serde_json::Value>) -> Self {
        self.auth_headers = auth_headers;
        self
    }

    /// Rust twin of the Java `remoteClientConfig` TLS branch.
    pub fn verify_ssl(mut self, verify_ssl: bool) -> Self {
        self.verify_ssl = verify_ssl;
        self
    }

    pub fn ssl_cert(mut self, ssl_cert: Option<String>) -> Self {
        self.ssl_cert = ssl_cert;
        self
    }

    pub fn build(self) -> WellKnownAgentCardResolver {
        WellKnownAgentCardResolver {
            base_url: self.base_url,
            agent_card_path: self.agent_card_path,
            auth_headers: self.auth_headers,
            verify_ssl: self.verify_ssl,
            ssl_cert: self.ssl_cert,
        }
    }
}

/// Fetch an A2A agent card from the Well-Known URI.
///
/// Builds the URL as `<base>/<path>` (trailing slash on `base` is stripped; a
/// leading `/` on `path` is enforced), GETs it with optional auth headers,
/// 30s timeout, and returns the raw response body JSON. Non-200 → error.
///
/// `base_url` is required. `path` falls back to
/// [`DEFAULT_AGENT_CARD_PATH`] when `None`/empty. `auth_headers` is an optional
/// `Map<String,String>` of header → value (mirrors Java's `authHeaders`).
/// `timeout_secs` overrides the 30s default (`0` → default).
///
/// TLS mirrors Java `WellKnownAgentCardResolver`'s `remoteClientConfig` branch
/// (`:45-48`), which routes the card fetch through
/// `A2aHttpClients.create(config)` so a per-agent cert / `verify=false` applies
/// to card discovery too — not just to the JSON-RPC calls that follow.
/// [`fetch_well_known_agent_card`] keeps the historical no-TLS-args signature;
/// pass TLS settings via [`fetch_well_known_agent_card_with_tls`].
pub async fn fetch_well_known_agent_card(
    base_url: &str,
    path: Option<&str>,
    auth_headers: Option<&serde_json::Value>,
    timeout_secs: u64,
) -> Result<String, BaseError> {
    fetch_well_known_agent_card_with_tls(base_url, path, auth_headers, timeout_secs, true, None)
        .await
}

/// [`fetch_well_known_agent_card`] with explicit TLS settings.
///
/// `verify_ssl` / `ssl_cert` carry the same meaning as on
/// [`crate::a2a::A2aClientConfig`] and are applied by
/// [`configure_http_client_ssl`] (no-op for non-`https` `base_url`).
pub async fn fetch_well_known_agent_card_with_tls(
    base_url: &str,
    path: Option<&str>,
    auth_headers: Option<&serde_json::Value>,
    timeout_secs: u64,
    verify_ssl: bool,
    ssl_cert: Option<&str>,
) -> Result<String, BaseError> {
    if base_url.trim().is_empty() {
        return Err(build_error(
            StatusCode::ParamError,
            "a2a discovery: baseUrl is required",
        ));
    }
    let effective_path = path
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .unwrap_or(DEFAULT_AGENT_CARD_PATH);
    let url = card_url(base_url, effective_path);

    let timeout = Duration::from_secs(if timeout_secs == 0 {
        DEFAULT_TIMEOUT_SECS
    } else {
        timeout_secs
    });

    let client = configure_http_client_ssl(
        reqwest::Client::builder().timeout(timeout),
        &url,
        verify_ssl,
        ssl_cert,
    )
    .build()
    .map_err(|e| build_error(StatusCode::SysOperationError, format!("reqwest build: {e}")))?;

    let mut req = client.get(&url);
    if let Some(headers) = auth_headers {
        if let Some(map) = headers.as_object() {
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    if let (Ok(name), Ok(val)) = (
                        reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                        reqwest::header::HeaderValue::from_str(s),
                    ) {
                        req = req.header(name, val);
                    }
                }
            }
        }
    }

    let resp = req.send().await.map_err(|e| {
        build_error(
            StatusCode::SysOperationError,
            format!("a2a card fetch {url}: {e}"),
        )
    })?;

    let status = resp.status();
    if status != reqwest::StatusCode::OK {
        return Err(build_error(
            StatusCode::SysOperationError,
            format!("a2a card fetch from {base_url}: HTTP {status}"),
        ));
    }
    let body = resp.text().await.map_err(|e| {
        build_error(
            StatusCode::SysOperationError,
            format!("a2a card body read: {e}"),
        )
    })?;
    Ok(body)
}

/// Build the well-known card URL from a base that may be either a bare
/// `scheme://host:port` or the full JSON-RPC URL (`.../a2a/jsonrpc/`, what the
/// SA passes in its attach config). The JSON-RPC path is stripped before the
/// join — without this, `http://h:p/a2a/jsonrpc/` + `/.well-known/...`
/// produced `/a2a/jsonrpc/.well-known/...`, which the server's nest mounts
/// answer with 404.
fn card_url(base_url: &str, path: &str) -> String {
    build_url(&strip_json_rpc_path(base_url), path)
}

/// Build `<base>/<path>` with the Java rules: strip a single trailing slash
/// from `base`; ensure `path` starts with `/`.
fn build_url(base_url: &str, path: &str) -> String {
    let base = if base_url.ends_with('/') {
        &base_url[..base_url.len() - 1]
    } else {
        base_url
    };
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        // Java: `base + (path.startsWith("/") ? path : "/" + path)`
        format!("{base}/{path}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_url_strips_jsonrpc_path_from_base() {
        // Regression: the SA attach config carries the full JSON-RPC URL as
        // the endpoint; the card fetch must strip that path before joining.
        assert_eq!(
            card_url("http://host:8083/a2a/jsonrpc/", "/.well-known/agent-card.json"),
            "http://host:8083/.well-known/agent-card.json"
        );
        assert_eq!(
            card_url("http://host:8083/a2a/jsonrpc", "/.well-known/agent-card.json"),
            "http://host:8083/.well-known/agent-card.json"
        );
        // Bare bases keep working untouched.
        assert_eq!(
            card_url("http://host:8083", "/.well-known/agent-card.json"),
            "http://host:8083/.well-known/agent-card.json"
        );
        assert_eq!(
            card_url("http://host:8083/", "/.well-known/agent-card.json"),
            "http://host:8083/.well-known/agent-card.json"
        );
    }

    #[test]
    fn build_url_strips_trailing_slash_and_enforces_leading_slash() {
        assert_eq!(
            build_url("http://host:8083/", "/.well-known/agent-card.json"),
            "http://host:8083/.well-known/agent-card.json"
        );
        assert_eq!(
            build_url("http://host:8083", ".well-known/agent-card.json"),
            "http://host:8083/.well-known/agent-card.json"
        );
        assert_eq!(
            build_url("http://host:8083", "/custom/card.json"),
            "http://host:8083/custom/card.json"
        );
    }

    #[tokio::test]
    async fn empty_base_url_errors() {
        let err = fetch_well_known_agent_card("", None, None, 0)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("baseUrl is required"));
    }

    /// Round-trip against a tiny in-process HTTP server (no external dep beyond
    /// the stdlib + tokio + hyper via reqwest's test util). We bind a TcpListener
    /// and speak the minimal HTTP/1.1 to return 200 + a JSON body, then assert
    /// the fetch returns that body.
    #[tokio::test]
    async fn fetch_returns_body_on_200() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let port = addr.port();
        let base = format!("http://127.0.0.1:{port}");

        // Spawn a one-shot HTTP responder.
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            // Read the request line + headers (drain until empty line).
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await.unwrap();
            let body = r#"{"name":"test-agent","version":"1.0"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
            let _ = sock.flush().await;
        });

        let out = fetch_well_known_agent_card(&base, None, None, 5)
            .await
            .unwrap();
        assert!(out.contains("test-agent"));
        assert!(out.contains("1.0"));
    }

    #[tokio::test]
    async fn fetch_errors_on_non_200() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");

        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await.unwrap();
            let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            sock.write_all(resp.as_bytes()).await.unwrap();
            let _ = sock.flush().await;
        });

        let err = fetch_well_known_agent_card(&base, None, None, 5)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("HTTP 404"));
    }

    #[test]
    fn builder_mirrors_java_defaults() {
        let r = WellKnownAgentCardResolver::builder()
            .base_url("http://h:80")
            .build();
        assert_eq!(r.base_url, "http://h:80");
        assert!(r.agent_card_path.is_none());
        assert!(r.auth_headers.is_none());
        // Java default (no remoteClientConfig) verifies TLS.
        assert!(r.verify_ssl);
        assert!(r.ssl_cert.is_none());
    }

    #[test]
    fn well_known_factory_mirrors_java() {
        // Java `AgentCardResolver.wellKnown(baseUrl)` delegates to the
        // well-known builder; rust hosts the factory on the concrete
        // implementor so the trait stays object-safe.
        let r = WellKnownAgentCardResolver::well_known("http://h:80");
        assert_eq!(r.base_url, "http://h:80");
    }

    /// The resolver fetches by base URL regardless of the logical agent name
    /// (Java's well-known impl ignores `agentName`).
    #[tokio::test]
    async fn get_agent_card_ignores_agent_name_and_fetches_card() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");

        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await.unwrap();
            let body = r#"{"name":"test-agent","version":"1.0"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
            let _ = sock.flush().await;
        });

        let resolver = WellKnownAgentCardResolver::builder().base_url(base).build();
        let card = resolver.get_agent_card("any-logical-name").await.unwrap();
        assert!(card.contains("test-agent"));
        assert!(card.contains("1.0"));
    }
}
