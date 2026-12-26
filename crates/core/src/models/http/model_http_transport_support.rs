use crate::common::exception::{build_error_with_cause, BaseError, StatusCode};
use crate::models::ModelClientConfig;
use std::time::Duration;

/// 延续模型客户端连接复用设置。回环地址始终直连，超时按毫秒计算。
///
/// # Errors
/// HTTP 客户端构造失败时返回模型服务配置错误。
pub(crate) fn build_client(config: &ModelClientConfig) -> Result<reqwest::Client, BaseError> {
    let seconds = if config.timeout.is_finite() && config.timeout > 0.0 {
        config.timeout
    } else {
        60.0
    };
    let timeout =
        Duration::from_millis(((seconds * 1000.0).round() as u64).clamp(1000, i64::MAX as u64));
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout)
        .pool_idle_timeout(Duration::from_secs(50))
        .pool_max_idle_per_host(20)
        .tcp_keepalive(Duration::from_secs(15));
    if api_base_is_loopback(&config.api_base) {
        builder = builder.no_proxy();
    }
    super::relaxed_model_trust_manager::configure(builder, config)
        .build()
        .map_err(|e| {
            build_error_with_cause(
                StatusCode::ModelServiceConfigError,
                format!("Failed to create HTTP client for OpenAIModelClient: {e}"),
                e,
            )
        })
}

fn api_base_is_loopback(base: &str) -> bool {
    let Ok(url) = url::Url::parse(base) else {
        return false;
    };
    match url.host() {
        Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}
