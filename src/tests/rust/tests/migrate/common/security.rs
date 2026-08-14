//! 迁移自 `security/SslUtilsTest.java`。
//!
//! Rust 侧对应 `openjiuwen_core::common::security`。Java 用 `HttpClient.newBuilder()` +
//! `SslUtils.configureHttpClientSsl(builder, url, verify=false, null)` 关闭端到端
//! 校验；Rust 用 `reqwest::ClientBuilder` + `configure_http_client_ssl`。Rust/rustls
//! 不暴露 Java `SSLContext`/`sslParameters` 字段，因此只迁移「verify=false 时
//! https 目标可正常构建 client」这一有效契约；协议/端点校验细节见 `mod.rs`。

use openjiuwen_core::common::security::configure_http_client_ssl;
use reqwest::ClientBuilder;

#[test]
fn configure_http_client_ssl_verify_false_builds_for_https() {
    let builder = configure_http_client_ssl(
        ClientBuilder::new(),
        "https://example.com/v1",
        false,
        None,
    );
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