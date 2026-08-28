//! HTTP transport configuration for the A2A client — TLS + dynamic auth headers.
//!
//! Rust port of the Java extension's client HTTP layer:
//! - [`build_http_client`] mirrors `A2aTransportHttpClientSupport.buildClientBuilder`
//!   (which delegates TLS to `SslUtils.configureHttpClientSsl`).
//! - [`AuthHeaderInterceptor`] mirrors `A2aDynamicAuthHttpClient`, whose
//!   `applyAuthHeaders` re-reads `RemoteClientConfig.getAuthHeaders()` on every
//!   `createGet`/`createPost`/`createDelete` — so a rotating token takes effect
//!   without rebuilding the transport. We keep that property by holding the
//!   config in an `Arc` and reading it inside `before()` rather than snapshotting
//!   the headers at construction time.
//! - [`build_client_factory`] wires both into an `A2AClientFactory`, replacing the
//!   SDK's default JSON-RPC transport factory (whose `reqwest::Client` has no TLS
//!   configuration) with one built from our config.
//!
//! Java's `A2aHttpClients.create(config)` composes the same two pieces:
//! `A2aDynamicAuthHttpClient.wrap(new JdkA2AHttpClient(tlsConfiguredClient), config)`.

use std::sync::Arc;
use std::time::Duration;

use a2a::A2AError;
use a2a_client::jsonrpc::JsonRpcTransportFactory;
use a2a_client::middleware::CallInterceptor;
use a2a_client::{A2AClientFactory, ServiceParams};
use async_trait::async_trait;
// reqwest 0.13 (aliased): the A2A SDK's `Client` type. Deliberately NOT the
// crate-wide `reqwest` 0.12 — the two `Client` structs are distinct types, and
// `JsonRpcTransportFactory::new` only accepts the SDK's.
use reqwest_sdk::{Certificate, ClientBuilder};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::security::validate_cert_path;
use crate::extension::a2a::A2aClientConfig;

/// Build the `reqwest::Client` the A2A JSON-RPC transport should use.
///
/// TLS handling mirrors Java `SslUtils.configureHttpClientSsl` (which
/// [`crate::common::security::configure_http_client_ssl`] ports for the rest of
/// core; this function repeats the branch structure because it must produce a
/// reqwest 0.13 client — see the import note above):
/// - non-`https` endpoint → no TLS settings applied (plain HTTP needs none)
/// - `verify_ssl == false` → trust every certificate (explicit opt-out only)
/// - `verify_ssl == true` + `ssl_cert` → add that PEM as an extra root CA, after
///   [`validate_cert_path`] sandbox-checks it against `SAFE_CERT_DIR`
/// - `verify_ssl == true` + no cert → system roots (reqwest default)
///
/// An unusable cert path (outside `SAFE_CERT_DIR`, unreadable, malformed PEM) is
/// skipped rather than fatal, matching Java: `configureHttpClientSsl` only
/// applies a strict context when the cert loads, leaving system roots otherwise.
///
/// `timeout` applies to the whole request, matching the Java client's per-call
/// timeout rather than a connect-only bound.
pub fn build_http_client(
    config: &A2aClientConfig,
    timeout: Duration,
) -> Result<reqwest_sdk::Client, BaseError> {
    let mut builder = ClientBuilder::new().timeout(timeout);

    let scheme = config
        .endpoint
        .split("://")
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if scheme == "https" {
        if !config.verify_ssl {
            builder = builder.danger_accept_invalid_certs(true);
        } else if let Some(cert_path) = config.ssl_cert.as_deref().filter(|s| !s.trim().is_empty())
        {
            match validate_cert_path(cert_path)
                .and_then(|p| {
                    std::fs::read(&p).map_err(|e| {
                        build_error(
                            StatusCode::CommonSslContextInitFailed,
                            format!("failed to read CA certificate {}: {e}", p.display()),
                        )
                    })
                })
                .and_then(|pem| {
                    Certificate::from_pem(&pem).map_err(|e| {
                        build_error(
                            StatusCode::CommonSslContextInitFailed,
                            format!("invalid CA certificate {cert_path}: {e}"),
                        )
                    })
                }) {
                Ok(cert) => builder = builder.add_root_certificate(cert),
                Err(e) => log::warn!(
                    "a2a client: ignoring ssl_cert {cert_path} ({}); falling back to system roots",
                    e.message()
                ),
            }
        }
    }

    builder.build().map_err(|e| {
        build_error(
            StatusCode::SysOperationError,
            format!("failed to build A2A http client: {e}"),
        )
    })
}

/// Injects [`A2aClientConfig::auth_headers`] into every outbound A2A call.
///
/// Mirrors Java `A2aDynamicAuthHttpClient.applyAuthHeaders`. The config is held
/// behind an `Arc` and read on each `before()` call, so callers that mutate a
/// shared config (token refresh) are picked up without rebuilding the client —
/// the same "dynamic" contract the Java wrapper provides by calling
/// `config.getAuthHeaders()` per request.
pub struct AuthHeaderInterceptor {
    config: Arc<A2aClientConfig>,
}

impl AuthHeaderInterceptor {
    pub fn new(config: Arc<A2aClientConfig>) -> Self {
        Self { config }
    }
}

#[async_trait]
impl CallInterceptor for AuthHeaderInterceptor {
    async fn before(&self, _method: &str, params: &mut ServiceParams) -> Result<(), A2AError> {
        for (name, value) in &self.config.auth_headers {
            if name.is_empty() {
                continue;
            }
            // Same shape as the SDK's own AuthInterceptor: append to the
            // multi-value entry rather than replacing it.
            params.entry(name.clone()).or_default().push(value.clone());
        }
        Ok(())
    }
}

/// Build an [`A2AClientFactory`] whose JSON-RPC transport carries our TLS
/// settings and whose calls carry our auth headers.
///
/// Registering a [`JsonRpcTransportFactory`] built from [`build_http_client`]
/// overrides the SDK default (`default_reqwest_client(None)` — system roots, no
/// per-agent TLS, no timeout). The interceptor is only attached when there are
/// headers to inject, keeping the no-auth path free of per-call work.
pub fn build_client_factory(
    config: &Arc<A2aClientConfig>,
    timeout: Duration,
) -> Result<A2AClientFactory, BaseError> {
    let http = build_http_client(config, timeout)?;
    let mut builder =
        A2AClientFactory::builder().register(Arc::new(JsonRpcTransportFactory::new(Some(http))));
    if !config.auth_headers.is_empty() {
        builder =
            builder.with_interceptor(Arc::new(AuthHeaderInterceptor::new(Arc::clone(config))));
    }
    Ok(builder.build())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(endpoint: &str) -> A2aClientConfig {
        A2aClientConfig::new(endpoint)
    }

    #[test]
    fn http_endpoint_needs_no_tls_settings() {
        // Plain HTTP: mirrors Java's early return for a non-https scheme.
        let c = cfg("http://127.0.0.1:8001/a2a/jsonrpc/");
        assert!(build_http_client(&c, Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn https_with_default_verify_uses_system_roots() {
        let c = cfg("https://example.invalid/a2a/jsonrpc/");
        assert!(c.verify_ssl, "verify_ssl must default to true");
        assert!(build_http_client(&c, Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn https_with_verify_disabled_builds_trust_all_client() {
        let mut c = cfg("https://example.invalid/a2a/jsonrpc/");
        c.verify_ssl = false;
        assert!(build_http_client(&c, Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn missing_cert_path_does_not_fail_the_build() {
        // Java's configureHttpClientSsl swallows an unusable cert path (the
        // strict-context helper throws, but the builder is left on system roots);
        // our port mirrors that: no extra root added, client still constructed.
        let mut c = cfg("https://example.invalid/a2a/jsonrpc/");
        c.ssl_cert = Some("/nonexistent/ca.pem".to_string());
        assert!(build_http_client(&c, Duration::from_secs(5)).is_ok());
    }

    #[tokio::test]
    async fn interceptor_injects_configured_headers() {
        let mut c = cfg("https://example.invalid/a2a/jsonrpc/");
        c.auth_headers
            .insert("Authorization".to_string(), "Bearer t0".to_string());
        c.auth_headers
            .insert("X-Tenant".to_string(), "acme".to_string());
        let it = AuthHeaderInterceptor::new(Arc::new(c));

        let mut params: ServiceParams = HashMap::new();
        it.before("message/stream", &mut params).await.unwrap();

        assert_eq!(
            params.get("Authorization").map(|v| v.as_slice()),
            Some(["Bearer t0".to_string()].as_slice())
        );
        assert_eq!(
            params.get("X-Tenant").map(|v| v.as_slice()),
            Some(["acme".to_string()].as_slice())
        );
    }

    #[tokio::test]
    async fn interceptor_is_a_noop_without_headers() {
        let it = AuthHeaderInterceptor::new(Arc::new(cfg("https://example.invalid/")));
        let mut params: ServiceParams = HashMap::new();
        it.before("message/stream", &mut params).await.unwrap();
        assert!(params.is_empty());
    }

    #[tokio::test]
    async fn interceptor_preserves_existing_values() {
        let mut c = cfg("https://example.invalid/");
        c.auth_headers
            .insert("X-Trace".to_string(), "from-config".to_string());
        let it = AuthHeaderInterceptor::new(Arc::new(c));

        let mut params: ServiceParams = HashMap::new();
        params.insert("X-Trace".to_string(), vec!["preset".to_string()]);
        it.before("message/send", &mut params).await.unwrap();

        assert_eq!(
            params.get("X-Trace").map(|v| v.as_slice()),
            Some(["preset".to_string(), "from-config".to_string()].as_slice())
        );
    }

    #[test]
    fn factory_builds_with_and_without_auth() {
        let plain = Arc::new(cfg("http://127.0.0.1:8001/a2a/jsonrpc/"));
        assert!(build_client_factory(&plain, Duration::from_secs(5)).is_ok());

        let mut with_auth = cfg("http://127.0.0.1:8001/a2a/jsonrpc/");
        with_auth
            .auth_headers
            .insert("Authorization".to_string(), "Bearer t0".to_string());
        assert!(build_client_factory(&Arc::new(with_auth), Duration::from_secs(5)).is_ok());
    }
}
