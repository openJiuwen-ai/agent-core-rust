//! SSL utilities - mirrors Java `com.openjiuwen.core.common.security.SslUtils`.
//!
//! Uses `reqwest` (rustls-tls backend) instead of `javax.net.ssl.SSLContext`.
//! TLS 1.2+ enforcement: rustls does not support TLS 1.0/1.1, so the rustls
//! backend is already TLS 1.2+ by default - satisfying Java's `TLSv1.2+`
//! protocol requirement without an explicit `min_tls_version` call (reqwest
//! 0.12 does not expose one). Strict CA validation is confined to
//! `SAFE_CERT_DIR`; an insecure trust-all mode exists for `verify=false`.
//!
//! Java `SSLContext` is replaced by `reqwest::ClientBuilder` (the rust HTTP
//! client owns its TLS configuration). `create_*_ssl_context` return a
//! configured `ClientBuilder` ready to `.build()`.
//!
//! The one constant here that is *not* Java-side is [`AES_KEY_LENGTH`], which
//! mirrors Python `common/security/crypt_utils.py:16` — the memory engine's
//! `crypto_key` validation (`memory/long_term/config.rs`) and its
//! `AesStorageCodec` both need it, and upstream keeps the two in the same
//! `common.security` package, so the port keeps them in the same module.
//!
//! reqwest 依赖随 `net-http` 刀（2026-11-26 optional 化）：仅三个返回
//! `ClientBuilder` 的函数受门控；`AES_KEY_LENGTH` / `SslConfig` /
//! `get_ssl_config` / `validate_cert_path` 不含 reqwest 类型，恒在。

use crate::common::exception::{build_error, build_error_with_cause, BaseError, StatusCode};
#[cfg(feature = "net-http")]
use reqwest::{Certificate, ClientBuilder};
use std::path::PathBuf;

const MAX_CERT_SIZE: u64 = 1024 * 1024;

/// Python `AES_KEY_LENGTH` (`common/security/crypt_utils.py:16`) — the AES-256
/// key size in bytes. A memory `crypto_key` is either empty (encryption off)
/// or exactly this long.
pub const AES_KEY_LENGTH: usize = 32;

/// SSL configuration resolved from environment (mirrors Java `getSslConfig`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SslConfig {
    pub ssl_verify: bool,
    pub ssl_cert_path: Option<String>,
    pub explicitly_enabled: bool,
}

/// Create a strict TLS client builder, optionally loading a CA certificate.
/// Mirrors Java `createStrictSslContext`. Enforces:
/// - `SAFE_CERT_DIR` env must be set when a cert path is provided
/// - cert path must resolve inside `SAFE_CERT_DIR`
/// - cert file size in `(0, 1MB]`
/// - TLS 1.2 minimum (rustls default)
#[cfg(feature = "net-http")]
pub fn create_strict_ssl_context(ssl_cert_path: Option<&str>) -> Result<ClientBuilder, BaseError> {
    let mut builder = ClientBuilder::new().use_rustls_tls();

    if let Some(cert_path) = ssl_cert_path {
        let cert_resolved = validate_cert_path(cert_path)?;
        let pem = std::fs::read(&cert_resolved).map_err(|e| {
            build_error_with_cause(
                StatusCode::CommonSslContextInitFailed,
                &format!("failed to create SSL context: {}", e),
                e,
            )
        })?;
        let cert = Certificate::from_pem(&pem).map_err(|e| {
            build_error_with_cause(
                StatusCode::CommonSslCertInvalid,
                &format!("failed to load CA certificate: {}", e),
                e,
            )
        })?;
        builder = builder.add_root_certificate(cert);
    }

    Ok(builder)
}

/// Validate that the cert path is inside `SAFE_CERT_DIR` and within size limits.
///
/// `pub` so TLS setup outside this module can reuse the same sandbox check —
/// notably `crate::a2a::http`（**随 `a2a_client` 刀 optional，P7b**；写 plain span
/// 以免关刀时 rustdoc 报 unresolved link），which builds its client with the
/// reqwest version the A2A SDK expects and therefore cannot go through
/// [`configure_http_client_ssl`] (different `ClientBuilder` type).
pub fn validate_cert_path(cert_path: &str) -> Result<PathBuf, BaseError> {
    let safe_cert_dir = std::env::var("SAFE_CERT_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| {
            build_error(
                StatusCode::CommonSslContextInitFailed,
                "SAFE_CERT_DIR is not set",
            )
        })?;

    let cert_resolved = std::fs::canonicalize(cert_path).map_err(|e| {
        build_error_with_cause(
            StatusCode::CommonSslContextInitFailed,
            &format!("failed to create SSL context: {}", e),
            e,
        )
    })?;

    let safe_prefix = std::fs::canonicalize(&safe_cert_dir).map_err(|e| {
        build_error_with_cause(
            StatusCode::CommonSslContextInitFailed,
            &format!("failed to create SSL context: {}", e),
            e,
        )
    })?;

    if !cert_resolved.starts_with(&safe_prefix) {
        return Err(build_error(
            StatusCode::CommonSslContextInitFailed,
            "certificate path is outside the allowed directory",
        ));
    }

    let size = std::fs::metadata(&cert_resolved)
        .map(|m| m.len())
        .map_err(|e| {
            build_error_with_cause(
                StatusCode::CommonSslContextInitFailed,
                &format!("failed to create SSL context: {}", e),
                e,
            )
        })?;
    if size == 0 || size > MAX_CERT_SIZE {
        return Err(build_error(
            StatusCode::CommonSslContextInitFailed,
            "file size is invalid",
        ));
    }

    Ok(cert_resolved)
}

/// Create an insecure TLS client builder that trusts every certificate.
/// Mirrors Java `createInsecureSslContext`. For explicit `verify=false` only.
#[cfg(feature = "net-http")]
pub fn create_insecure_ssl_context() -> Result<ClientBuilder, BaseError> {
    Ok(ClientBuilder::new()
        .use_rustls_tls()
        .danger_accept_invalid_certs(true))
}

/// Configure SSL on a client builder for the given HTTPS target URL.
/// Mirrors Java `configureHttpClientSsl`. No-op for non-HTTPS URLs.
/// Returns the (moved) builder with TLS settings applied.
#[cfg(feature = "net-http")]
pub fn configure_http_client_ssl(
    mut builder: ClientBuilder,
    target_url: &str,
    verify_ssl: bool,
    ssl_cert_path: Option<&str>,
) -> ClientBuilder {
    if target_url.trim().is_empty() {
        return builder;
    }
    let scheme = target_url.split("://").next().unwrap_or("").to_lowercase();
    if scheme != "https" {
        return builder;
    }

    if !verify_ssl {
        builder = builder.danger_accept_invalid_certs(true);
        return builder;
    }

    if let Some(cert_path) = ssl_cert_path.filter(|s| !s.trim().is_empty()) {
        if let Ok(cert_resolved) = validate_cert_path(cert_path) {
            if let Ok(pem) = std::fs::read(&cert_resolved) {
                if let Ok(cert) = Certificate::from_pem(&pem) {
                    builder = builder.add_root_certificate(cert);
                }
            }
        }
    }

    builder
}

/// Get SSL config based on environment variables.
/// Mirrors Java `getSslConfig`. Returns:
/// - `{false, None, false}` when the URL is not HTTPS
/// - `{false, None, false}` when the verify switch matches a trigger value
/// - `{true, None, false}` when the verify switch is unset (use default CAs)
/// - `{true, cert, true}` when the verify switch is explicitly truthy
pub fn get_ssl_config(
    verify_switch_env: &str,
    ssl_cert_env: &str,
    trigger_values: &[&str],
    url_is_https: bool,
) -> SslConfig {
    if !url_is_https {
        return SslConfig {
            ssl_verify: false,
            ssl_cert_path: None,
            explicitly_enabled: false,
        };
    }
    let env_value = read_env_or_property(verify_switch_env);
    let is_off = env_value
        .as_deref()
        .map(|v| {
            let trimmed = v.trim().to_lowercase();
            trigger_values.iter().any(|t| *t == trimmed)
        })
        .unwrap_or(false);
    if is_off {
        return SslConfig {
            ssl_verify: false,
            ssl_cert_path: None,
            explicitly_enabled: false,
        };
    }
    if env_value
        .as_deref()
        .map(|v| v.trim().is_empty())
        .unwrap_or(true)
    {
        return SslConfig {
            ssl_verify: true,
            ssl_cert_path: None,
            explicitly_enabled: false,
        };
    }
    let ssl_cert = read_env_or_property(ssl_cert_env);
    SslConfig {
        ssl_verify: true,
        ssl_cert_path: ssl_cert,
        explicitly_enabled: true,
    }
}

/// Read an env var (Java checks env then system property; Rust has no system
/// property store, so env-only - the property path is N/A).
fn read_env_or_property(key: &str) -> Option<String> {
    match std::env::var(key) {
        Ok(v) if !v.trim().is_empty() => Some(v),
        _ => None,
    }
}

#[cfg(all(test, feature = "net-http"))]
mod tests {
    use super::*;

    #[test]
    fn get_ssl_config_non_https() {
        let cfg = get_ssl_config("X_VERIFY", "X_CERT", &["false"], false);
        assert_eq!(
            cfg,
            SslConfig {
                ssl_verify: false,
                ssl_cert_path: None,
                explicitly_enabled: false
            }
        );
    }

    #[test]
    fn get_ssl_config_https_default_when_unset() {
        let env_name = "SSL_UTILS_TEST_VERIFY_DEFAULT_9f3a";
        std::env::remove_var(env_name);
        let cfg = get_ssl_config(env_name, "X_CERT", &["false"], true);
        assert_eq!(
            cfg,
            SslConfig {
                ssl_verify: true,
                ssl_cert_path: None,
                explicitly_enabled: false
            }
        );
    }

    #[test]
    fn get_ssl_config_https_trigger_off() {
        let env_name = "SSL_UTILS_TEST_VERIFY_OFF_9f3b";
        std::env::set_var(env_name, "false");
        let cfg = get_ssl_config(env_name, "X_CERT", &["false"], true);
        assert_eq!(
            cfg,
            SslConfig {
                ssl_verify: false,
                ssl_cert_path: None,
                explicitly_enabled: false
            }
        );
        std::env::remove_var(env_name);
    }

    #[test]
    fn get_ssl_config_https_explicit_truthy() {
        let verify_env = "SSL_UTILS_TEST_VERIFY_ON_9f3c";
        let cert_env = "SSL_UTILS_TEST_CERT_ON_9f3c";
        std::env::set_var(verify_env, "true");
        std::env::set_var(cert_env, "/some/ca.pem");
        let cfg = get_ssl_config(verify_env, cert_env, &["false"], true);
        assert_eq!(cfg.ssl_verify, true);
        assert_eq!(cfg.ssl_cert_path.as_deref(), Some("/some/ca.pem"));
        assert_eq!(cfg.explicitly_enabled, true);
        std::env::remove_var(verify_env);
        std::env::remove_var(cert_env);
    }

    #[test]
    fn create_insecure_ssl_context_builds() {
        let client = create_insecure_ssl_context().unwrap().build();
        assert!(client.is_ok());
    }

    #[test]
    fn create_strict_ssl_context_no_cert_builds() {
        let client = create_strict_ssl_context(None).unwrap().build();
        assert!(client.is_ok());
    }

    #[test]
    fn create_strict_ssl_context_bad_path_errors() {
        // Non-existent path -> canonicalize failure -> Err (regardless of SAFE_CERT_DIR).
        let r = create_strict_ssl_context(Some("/nonexistent/does-not-exist.pem"));
        assert!(r.is_err());
    }

    #[test]
    fn configure_http_client_ssl_non_https_noop() {
        let builder = ClientBuilder::new();
        let configured = configure_http_client_ssl(builder, "http://example.com", false, None);
        assert!(configured.build().is_ok());
    }

    #[test]
    fn configure_http_client_ssl_insecure() {
        let builder = ClientBuilder::new();
        let configured = configure_http_client_ssl(builder, "https://example.com", false, None);
        assert!(configured.build().is_ok());
    }

    #[test]
    fn configure_http_client_ssl_empty_url_noop() {
        let builder = ClientBuilder::new();
        let configured = configure_http_client_ssl(builder, "", true, None);
        assert!(configured.build().is_ok());
    }
}

/// 迁移自 `security/SslUtilsTest.java`：Java 用 `HttpClient.newBuilder()` +
/// `SslUtils.configureHttpClientSsl(builder, url, verify=false, null)` 关闭端到端校验；
/// Rust 用 `reqwest::ClientBuilder` + `configure_http_client_ssl`。Rust/rustls 不暴露
/// Java `SSLContext` / `sslParameters` 字段，故只迁移「verify=false 时 https 目标可
/// 正常构建 client」这一有效契约。
///
/// 原位于 `src/tests/rust/tests/migrate/common/security.rs`；2026-10-11（C01 门面收窄）
/// `common::security` 转 `pub(crate)` 后按既定口径内迁至本模块。
#[cfg(all(test, feature = "net-http"))]
mod migrate_tests {
    use super::*;

    #[test]
    fn configure_http_client_ssl_verify_false_builds_for_https() {
        let builder =
            configure_http_client_ssl(ClientBuilder::new(), "https://example.com/v1", false, None);
        assert!(builder.build().is_ok());
    }

    #[test]
    fn configure_http_client_ssl_non_https_is_noop() {
        let builder =
            configure_http_client_ssl(ClientBuilder::new(), "http://example.com/v1", false, None);
        assert!(builder.build().is_ok());
    }

    #[test]
    fn configure_http_client_ssl_empty_url_is_noop() {
        let builder = configure_http_client_ssl(ClientBuilder::new(), "", true, None);
        assert!(builder.build().is_ok());
    }
}
