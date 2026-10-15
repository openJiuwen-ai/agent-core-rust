//! McpTransportHttpClientSupport - builds HTTP clients for MCP transports
//! with per-server TLS settings.
//!
//! Mirrors Java
//! `com.openjiuwen.core.foundation.tool.mcp.client.McpTransportHttpClientSupport`
//! and the `SslUtils.configureHttpClientSsl` behavior it calls.
//! File name mirrors Java `McpTransportHttpClientSupport.java` (snake_case).

use reqwest::ClientBuilder;
use reqwest_sdk::Client as SdkClient;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::security::{create_strict_ssl_context, validate_cert_path};
use crate::tools::mcp::McpServerConfig;

pub fn configured_timeout(config: &McpServerConfig) -> Option<std::time::Duration> {
    config.params.get("request_timeout_seconds").and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
        .filter(|s| s.is_finite() && *s > 0.0)
        .and_then(|s| std::time::Duration::try_from_secs_f64(s).ok())
}

fn client_identity_pem(config: &McpServerConfig) -> Result<Option<Vec<u8>>, BaseError> {
    let cert = config.params.get("client_certificate").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let key = config.params.get("client_private_key").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    match (cert, key) {
        (None, None) => Ok(None),
        (Some(cert), Some(key)) => {
            validate_cert_path(cert)?;
            validate_cert_path(key)?;
            let mut pem = std::fs::read(cert).map_err(|e| build_error(StatusCode::CommonSslContextInitFailed, e.to_string()))?;
            pem.push(b'\n');
            pem.extend(std::fs::read(key).map_err(|e| build_error(StatusCode::CommonSslContextInitFailed, e.to_string()))?);
            Ok(Some(pem))
        }
        _ => Err(build_error(StatusCode::CommonSslContextInitFailed, "client certificate and private key must both be configured")),
    }
}

/// Build a reqwest client builder configured from an MCP server config.
///
/// Mirrors Java `McpTransportHttpClientSupport.buildClientBuilder`:
/// - forces HTTP/1.1 (Java `HttpClient.Version.HTTP_1_1`);
/// - TLS settings are applied only when the target URL is `https://`;
/// - `verifySsl=false` trusts all certs and disables hostname checks;
/// - a non-empty `sslCert` path loads an explicit CA cert via the same
///   `SAFE_CERT_DIR` sandbox checks as Java.
pub fn build_client_builder(config: &McpServerConfig) -> Result<ClientBuilder, BaseError> {
    let mut builder = ClientBuilder::new().http1_only();
    if let Some(timeout) = configured_timeout(config) { builder = builder.timeout(timeout).connect_timeout(timeout); }

    let target_url = config.server_path.trim();
    if target_url.is_empty() {
        return Ok(builder);
    }
    let scheme = target_url
        .split("://")
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if scheme != "https" {
        return Ok(builder);
    }

    if !config.verify_ssl {
        builder = builder
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true);
    }

    let ssl_cert_path = config.ssl_cert.as_deref().filter(|s| !s.trim().is_empty());
    if let Some(cert_path) = ssl_cert_path {
        // Same strict checks as Java `createStrictSslContext`: SAFE_CERT_DIR
        // containment + cert size before reading the PEM.
        validate_cert_path(cert_path)?;
        builder = create_strict_ssl_context(Some(cert_path))?.http1_only();
        if !config.verify_ssl { builder = builder.danger_accept_invalid_certs(true).danger_accept_invalid_hostnames(true); }
        if let Some(timeout) = configured_timeout(config) { builder = builder.timeout(timeout).connect_timeout(timeout); }
    }

    if let Some(pem) = client_identity_pem(config)? {
        builder = builder.identity(reqwest::Identity::from_pem(&pem)
            .map_err(|e| build_error(StatusCode::CommonSslContextInitFailed, e.to_string()))?);
    }

    Ok(builder)
}

/// Build a ready-to-use reqwest client (convenience wrapper over
/// [`build_client_builder`]).
pub fn build_http_client(config: &McpServerConfig) -> Result<reqwest::Client, BaseError> {
    build_client_builder(config)?
        .build()
        .map_err(|e| {
            build_error(
                StatusCode::ToolExecutionError,
                format!("HTTP client build failed: {e}"),
            )
        })
}

/// Build the reqwest 0.13 client used by rmcp's streamable-http transport.
///
/// rmcp depends on reqwest 0.13 (distinct from this crate's 0.12 `reqwest`
/// client), so the TLS settings must be applied to the SDK-version client.
pub fn build_rmcp_http_client(
    config: &McpServerConfig,
) -> Result<SdkClient, BaseError> {
    let mut builder = reqwest_sdk::ClientBuilder::new().http1_only();
    if let Some(timeout) = configured_timeout(config) { builder = builder.timeout(timeout).connect_timeout(timeout); }

    let target_url = config.server_path.trim();
    if !target_url.is_empty() {
        let scheme = target_url
            .split("://")
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if scheme == "https" {
            if let Some(pem) = client_identity_pem(config)? {
                builder = builder.identity(reqwest_sdk::Identity::from_pem(&pem)
                    .map_err(|e| build_error(StatusCode::CommonSslContextInitFailed, e.to_string()))?);
            }
            if !config.verify_ssl {
                builder = builder
                    .danger_accept_invalid_certs(true)
                    .danger_accept_invalid_hostnames(true);
            } else if let Some(cert_path) =
                config.ssl_cert.as_deref().filter(|s| !s.trim().is_empty())
            {
                validate_cert_path(cert_path)?;
                let pem = std::fs::read(
                    std::fs::canonicalize(cert_path).map_err(|e| {
                        build_error(
                            StatusCode::CommonSslContextInitFailed,
                            format!("failed to resolve certificate path: {e}"),
                        )
                    })?,
                )
                .map_err(|e| {
                    build_error(
                        StatusCode::CommonSslContextInitFailed,
                        format!("failed to read CA certificate: {e}"),
                    )
                })?;
                let cert = reqwest_sdk::Certificate::from_pem(&pem).map_err(|e| {
                    build_error(
                        StatusCode::CommonSslContextInitFailed,
                        format!("failed to load CA certificate: {e}"),
                    )
                })?;
                builder = builder.add_root_certificate(cert);
            }
        }
    }

    builder.build().map_err(|e| {
        build_error(
            StatusCode::ToolExecutionError,
            format!("MCP rmcp HTTP client build failed: {e}"),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(path: &str, verify_ssl: bool, ssl_cert: Option<String>) -> McpServerConfig {
        McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: path.into(),
            client_type: "streamable_http".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl,
            ssl_cert,
        }
    }

    #[test]
    fn blank_path_and_http_return_ok_builder() {
        assert!(build_client_builder(&cfg("", true, None)).is_ok());
        assert!(build_client_builder(&cfg("http://host/mcp", true, None)).is_ok());
    }

    #[test]
    fn https_without_custom_cert_is_ok() {
        assert!(build_client_builder(&cfg("https://host/mcp", true, None)).is_ok());
    }

    #[test]
    fn insecure_https_is_ok() {
        assert!(build_client_builder(&cfg("https://host/mcp", false, None)).is_ok());
    }

    #[test]
    fn client_identity_requires_both_files_even_without_server_verification() {
        let mut config = cfg("https://host/mcp", false, None);
        config.params.insert("client_private_key".into(), serde_json::json!("private.pem"));
        assert!(build_client_builder(&config).is_err());
        assert!(build_rmcp_http_client(&config).is_err());
    }

    #[tokio::test]
    async fn configured_timeout_bounds_http_wait() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut config = cfg(&format!("http://{}/mcp", listener.local_addr().unwrap()), true, None);
        config.params.insert("request_timeout_seconds".into(), serde_json::json!(0.05));
        let server = tokio::spawn(async move {
            let (_stream, _) = listener.accept().await.unwrap();
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        });
        let start = std::time::Instant::now();
        let response = build_http_client(&config).unwrap().get(&config.server_path).send().await;
        server.abort();
        assert!(response.unwrap_err().is_timeout());
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }
}
