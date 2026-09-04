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
use crate::foundation::tool::mcp::McpServerConfig;

/// Build a reqwest client builder configured from an MCP server config.
///
/// Mirrors Java `McpTransportHttpClientSupport.buildClientBuilder`:
/// - forces HTTP/1.1 (Java `HttpClient.Version.HTTP_1_1`);
/// - TLS settings are applied only when the target URL is `https://`;
/// - `verifySsl=false` trusts all certs and disables hostname checks;
/// - a non-empty `sslCert` path loads an explicit CA cert via the same
///   `SAFE_CERT_DIR` sandbox checks as Java.
pub fn build_client_builder(config: &McpServerConfig) -> Result<ClientBuilder, BaseError> {
    let builder = ClientBuilder::new().http1_only();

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
        return Ok(builder
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true));
    }

    let ssl_cert_path = config.ssl_cert.as_deref().filter(|s| !s.trim().is_empty());
    if let Some(cert_path) = ssl_cert_path {
        // Same strict checks as Java `createStrictSslContext`: SAFE_CERT_DIR
        // containment + cert size before reading the PEM.
        validate_cert_path(cert_path)?;
        return create_strict_ssl_context(Some(cert_path)).map(|b| b.http1_only());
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

    let target_url = config.server_path.trim();
    if !target_url.is_empty() {
        let scheme = target_url
            .split("://")
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if scheme == "https" {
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
}
