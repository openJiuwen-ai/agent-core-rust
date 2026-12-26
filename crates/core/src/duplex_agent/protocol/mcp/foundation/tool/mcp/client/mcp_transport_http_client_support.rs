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

/// 读取服务请求超时秒数，忽略非正值、非法格式和溢出值。
pub fn configured_timeout(config: &McpServerConfig) -> Option<std::time::Duration> {
    config
        .params
        .get("request_timeout_seconds")
        .and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
        .filter(|s| s.is_finite() && *s > 0.0)
        .and_then(|s| std::time::Duration::try_from_secs_f64(s).ok())
}

fn client_identity_pem(config: &McpServerConfig) -> Result<Option<Vec<u8>>, BaseError> {
    let cert = config
        .params
        .get("client_certificate")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    let key = config
        .params
        .get("client_private_key")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    match (cert, key) {
        (None, None) => Ok(None),
        (Some(cert), Some(key)) => {
            validate_cert_path(cert)?;
            validate_cert_path(key)?;
            let mut pem = std::fs::read(cert)
                .map_err(|e| build_error(StatusCode::CommonSslContextInitFailed, e.to_string()))?;
            pem.push(b'\n');
            pem.extend(
                std::fs::read(key).map_err(|e| {
                    build_error(StatusCode::CommonSslContextInitFailed, e.to_string())
                })?,
            );
            Ok(Some(pem))
        }
        _ => Err(build_error(
            StatusCode::CommonSslContextInitFailed,
            "client certificate and private key must both be configured",
        )),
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
    if let Some(timeout) = configured_timeout(config) {
        builder = builder.timeout(timeout).connect_timeout(timeout);
    }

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
        if !config.verify_ssl {
            builder = builder
                .danger_accept_invalid_certs(true)
                .danger_accept_invalid_hostnames(true);
        }
        if let Some(timeout) = configured_timeout(config) {
            builder = builder.timeout(timeout).connect_timeout(timeout);
        }
    }

    if let Some(pem) = client_identity_pem(config)? {
        builder = builder.identity(
            reqwest::Identity::from_pem(&pem)
                .map_err(|e| build_error(StatusCode::CommonSslContextInitFailed, e.to_string()))?,
        );
    }

    Ok(builder)
}

/// Build a ready-to-use reqwest client (convenience wrapper over
/// [`build_client_builder`]).
pub fn build_http_client(config: &McpServerConfig) -> Result<reqwest::Client, BaseError> {
    build_client_builder(config)?.build().map_err(|e| {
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
/// On Android, `ssl_cert` must contain the trusted PEM CA bundle: reqwest's
/// default platform verifier requires a separately initialized Android runtime
/// that this JNI library does not provide. Explicit roots preserve certificate
/// chain and hostname verification without that platform-verifier dependency.
pub fn build_rmcp_http_client(config: &McpServerConfig) -> Result<SdkClient, BaseError> {
    McpTransportHttpClientSupport::build_client_builder(config).build()
}

/// 保留上层公开的 reqwest 0.12 工厂，SDK 的 0.13 客户端单独构造。
struct McpTransportHttpClientSupport;
impl McpTransportHttpClientSupport {
    fn build_client_builder(config: &McpServerConfig) -> Builder<'_> {
        let mut inner = reqwest_sdk::ClientBuilder::new().http1_only();
        if let Some(timeout) = configured_timeout(config) {
            inner = inner.timeout(timeout).connect_timeout(timeout);
        }
        Builder { config, inner }
    }
}

struct Builder<'a> {
    config: &'a McpServerConfig,
    inner: reqwest_sdk::ClientBuilder,
}
impl Builder<'_> {
    fn build(self) -> Result<SdkClient, BaseError> {
        let config = self.config;
        let mut builder = self.inner;
        let target_url = config
            .params
            .get("url")
            .and_then(|value| value.as_str())
            .unwrap_or(&config.server_path)
            .trim();
        if !target_url.is_empty() {
            let scheme = target_url
                .split("://")
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if scheme == "https" {
                if let Some(pem) = client_identity_pem(config)? {
                    builder =
                        builder.identity(reqwest_sdk::Identity::from_pem(&pem).map_err(|e| {
                            build_error(StatusCode::CommonSslContextInitFailed, e.to_string())
                        })?);
                }
                if !config.verify_ssl {
                    builder = builder
                        .danger_accept_invalid_certs(true)
                        .danger_accept_invalid_hostnames(true);
                } else if let Some(cert_path) =
                    config.ssl_cert.as_deref().filter(|s| !s.trim().is_empty())
                {
                    validate_cert_path(cert_path)?;
                    let pem = std::fs::read(std::fs::canonicalize(cert_path).map_err(|e| {
                        build_error(
                            StatusCode::CommonSslContextInitFailed,
                            format!("failed to resolve certificate path: {e}"),
                        )
                    })?)
                    .map_err(|e| {
                        build_error(
                            StatusCode::CommonSslContextInitFailed,
                            format!("failed to read CA certificate: {e}"),
                        )
                    })?;
                    let certs = parse_rmcp_ca_bundle(&pem)?;
                    #[cfg(target_os = "android")]
                    {
                        // Adding extra roots still invokes rustls-platform-verifier
                        // (unsupported without its Android JVM setup). Restricting
                        // trust to this explicit system-CA bundle uses WebPKI while
                        // retaining both chain and hostname verification.
                        builder = builder.tls_certs_only(certs);
                    }
                    #[cfg(not(target_os = "android"))]
                    for cert in certs {
                        builder = builder.add_root_certificate(cert);
                    }
                } else {
                    #[cfg(target_os = "android")]
                return Err(build_error(
                    StatusCode::CommonSslContextInitFailed,
                    "Android MCP HTTPS requires ssl_cert with a trusted PEM CA bundle inside SAFE_CERT_DIR",
                ));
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
}

fn parse_rmcp_ca_bundle(pem: &[u8]) -> Result<Vec<reqwest_sdk::Certificate>, BaseError> {
    let certs = reqwest_sdk::Certificate::from_pem_bundle(pem).map_err(|e| {
        build_error(
            StatusCode::CommonSslContextInitFailed,
            format!("failed to load CA certificate bundle: {e}"),
        )
    })?;
    if certs.is_empty() {
        return Err(build_error(
            StatusCode::CommonSslContextInitFailed,
            "CA certificate bundle must contain at least one PEM certificate",
        ));
    }
    Ok(certs)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Public Amazon Root CA 3. Repeated in a bundle to verify that every PEM
    // certificate is loaded rather than silently reading only the first one.
    const ROOT_CA: &[u8] = b"-----BEGIN CERTIFICATE-----\n\
MIIBtjCCAVugAwIBAgITBmyf1XSXNmY/Owua2eiedgPySjAKBggqhkjOPQQDAjA5\n\
MQswCQYDVQQGEwJVUzEPMA0GA1UEChMGQW1hem9uMRkwFwYDVQQDExBBbWF6b24g\n\
Um9vdCBDQSAzMB4XDTE1MDUyNjAwMDAwMFoXDTQwMDUyNjAwMDAwMFowOTELMAkG\n\
A1UEBhMCVVMxDzANBgNVBAoTBkFtYXpvbjEZMBcGA1UEAxMQQW1hem9uIFJvb3Qg\n\
Q0EgMzBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABCmXp8ZBf8ANm+gBG1bG8lKl\n\
ui2yEujSLtf6ycXYqm0fc4E7O5hrOXwzpcVOho6AF2hiRVd9RFgdszflZwjrZt6j\n\
QjBAMA8GA1UdEwEB/wQFMAMBAf8wDgYDVR0PAQH/BAQDAgGGMB0GA1UdDgQWBBSr\n\
ttvXBp43rDCGB5Fwx5zEGbF4wDAKBggqhkjOPQQDAgNJADBGAiEA4IWSoxe3jfkr\n\
BqWTrBqYaGFy+uGh0PsceGCmQ5nFuMQCIQCcAu/xlJyzlvnrxir4tiz+OpAUFteM\n\
YyRIHN8wfdVoOw==\n-----END CERTIFICATE-----\n";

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
        #[cfg(not(target_os = "android"))]
        assert!(build_rmcp_http_client(&cfg("https://host/mcp", true, None)).is_ok());
        #[cfg(target_os = "android")]
        assert!(build_rmcp_http_client(&cfg("https://host/mcp", true, None)).is_err());
    }

    #[test]
    fn rmcp_ca_bundle_loads_all_certificates() {
        let bundle = [ROOT_CA, b"\n", ROOT_CA].concat();
        let certs = parse_rmcp_ca_bundle(&bundle).unwrap();
        assert_eq!(certs.len(), 2);
        assert!(reqwest_sdk::ClientBuilder::new()
            .tls_certs_only(certs)
            .build()
            .is_ok());
    }

    #[test]
    fn rmcp_ca_bundle_rejects_empty_and_malformed_pem() {
        for input in [
            b"".as_slice(),
            b"No PEM certificates here",
            b"-----BEGIN CERTIFICATE-----\n!invalid!\n-----END CERTIFICATE-----",
        ] {
            assert!(parse_rmcp_ca_bundle(input).is_err());
        }
    }

    #[test]
    fn rmcp_ca_bundle_rejects_invalid_certificate_path() {
        let config = cfg(
            "https://host/mcp",
            true,
            Some("/nonexistent/mcp-ca-bundle.pem".into()),
        );
        assert!(build_rmcp_http_client(&config).is_err());
    }

    #[test]
    fn rmcp_params_url_applies_certificate_validation_without_server_path() {
        let mut config = cfg("", true, Some("/nonexistent/mcp-ca-bundle.pem".into()));
        config
            .params
            .insert("url".into(), serde_json::json!("https://host/mcp"));
        assert!(build_rmcp_http_client(&config).is_err());
    }

    #[test]
    fn insecure_https_is_ok() {
        assert!(build_client_builder(&cfg("https://host/mcp", false, None)).is_ok());
    }

    #[test]
    fn client_identity_requires_both_files_even_without_server_verification() {
        let mut config = cfg("https://host/mcp", false, None);
        config.params.insert(
            "client_private_key".into(),
            serde_json::json!("private.pem"),
        );
        assert!(build_client_builder(&config).is_err());
        assert!(build_rmcp_http_client(&config).is_err());
    }

    #[tokio::test]
    async fn configured_timeout_bounds_http_wait() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut config = cfg(
            &format!("http://{}/mcp", listener.local_addr().unwrap()),
            true,
            None,
        );
        config
            .params
            .insert("request_timeout_seconds".into(), serde_json::json!(0.05));
        let server = tokio::spawn(async move {
            let (_stream, _) = listener.accept().await.unwrap();
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        });
        let start = std::time::Instant::now();
        let response = build_http_client(&config)
            .unwrap()
            .get(&config.server_path)
            .send()
            .await;
        server.abort();
        assert!(response.unwrap_err().is_timeout());
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }
}
