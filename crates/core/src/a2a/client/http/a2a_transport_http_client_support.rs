//! Mirrors Java `com.openjiuwen.extensions.a2a.client.http.A2aTransportHttpClientSupport`.
//!
//! Java builds an `HttpClient.Builder` with per-agent TLS from a
//! `RemoteClientConfig` (`buildClientBuilder` → `SslUtils.configureHttpClientSsl`).
//!
//! Rust carries the same logic in [`build_http_client`] (`a2a_http_clients.rs`):
//! it produces the reqwest 0.13 `Client` (the A2A SDK transport's type) with the
//! same TLS behavior — non-https → no TLS; `verify_ssl=false` → trust-all;
//! `verify_ssl=true` + `ssl_cert` → extra root CA after sandbox check; else
//! system roots — plus the per-call timeout. The Java builder output type
//! (`java.net.http.HttpClient.Builder`) has no rust counterpart; the functer
//! output is the concrete `Client`.
//!
//! This file is the name-mirror of the Java utility
//! (report: A2aTransportHttpClientSupport card, aligned/done).

pub use super::a2a_http_clients::build_http_client;

/// Mirror of Java `buildClientBuilder(config)`.
///
/// Java returns a builder; rust returns the built `Client` with TLS + timeout
/// applied. `config.url`/`verify_ssl`/`ssl_cert` map to `A2aClientConfig`'s
/// `url`/`verify_ssl`/`ssl_cert` fields.
pub use super::a2a_http_clients::build_http_client as build_client;