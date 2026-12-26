//! 复用公共 TLS 配置，单次请求不能改变客户端证书校验策略。
use crate::common::security::configure_http_client_ssl;
use crate::models::model_request_config::ModelClientConfig;
/// 证书位置和是否校验均由宿主配置决定。
pub(super) fn configure(
    builder: reqwest::ClientBuilder,
    config: &ModelClientConfig,
) -> reqwest::ClientBuilder {
    configure_http_client_ssl(
        builder,
        &config.api_base,
        config.verify_ssl,
        config.ssl_cert.as_deref(),
    )
}
