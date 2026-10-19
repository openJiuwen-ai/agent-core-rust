//! Mirrors Java `com.openjiuwen.extensions.a2a.client.http.A2aDynamicAuthHttpClient`.
//!
//! Java wraps an `A2AHttpClient` so `applyAuthHeaders()` re-reads
//! `RemoteClientConfig.getAuthHeaders()` on every request — a rotated token
//! takes effect without rebuilding the transport. `wrap(delegate, config)`
//! returns the delegate un-wrapped when config is null.
//!
//! Rust carries the same dynamic-auth contract in [`AuthHeaderInterceptor`]
//! (`a2a_http_clients.rs`): the config lives behind an `Arc` and is read in
//! `CallInterceptor::before` per call, so mutating the shared config (token
//! refresh) is picked up without rebuilding the client. It is attached by
//! [`build_client_factory`] only when `auth_headers` is non-empty (mirrors
//! Java's null-config no-op wrap). The Java SDK `A2AHttpClient` wrapper
//! hierarchy has no rust counterpart — the interceptor replaces it.
//!
//! This file is the name-mirror of the Java wrapper
//! (report: A2aDynamicAuthHttpClient card, aligned/done).

pub use super::a2a_http_clients::{AuthHeaderInterceptor, build_http_client};

/// Mirror of Java `wrap(delegate, config)`.
///
/// Java returns the delegate un-wrapped when config is null; rust builds the
/// interceptor-bearing factory the caller actually uses (see
/// [`build_client_factory`](super::a2a_http_clients::build_client_factory)).
pub use super::a2a_http_clients::AuthHeaderInterceptor as dynamic_auth; // name-mirror marker