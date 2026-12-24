use crate::common::exception::{build_error_with_cause, BaseError, StatusCode};
use crate::models::model_clients::client::{
    api_base_is_loopback, build_or_get_llm_http_client, precise_http_timeout,
    use_shared_http_client,
};
use crate::models::ModelClientConfig;
use std::time::Duration;

/// 回环地址始终直连。默认超时按毫秒取整且至少为 1 秒，可显式保留更短的小数秒。
///
/// # Errors
/// HTTP 客户端构造失败时返回模型服务配置错误。
pub(crate) fn build_client(config: &ModelClientConfig) -> Result<reqwest::Client, BaseError> {
    let seconds = if config.timeout.is_finite() && config.timeout > 0.0 {
        config.timeout
    } else {
        60.0
    };
    let timeout = precise_http_timeout(config).unwrap_or_else(|| {
        Duration::from_millis(((seconds * 1000.0).round() as u64).clamp(1000, i64::MAX as u64))
    });
    let result = if use_shared_http_client(config) {
        build_or_get_llm_http_client(config, timeout)
    } else {
        build_private_client(config, timeout)
    };
    result.map_err(|e| {
        build_error_with_cause(
            StatusCode::ModelServiceConfigError,
            format!("Failed to create HTTP client for OpenAIModelClient: {e}"),
            e,
        )
    })
}

fn build_private_client(
    config: &ModelClientConfig,
    timeout: Duration,
) -> Result<reqwest::Client, reqwest::Error> {
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout)
        .pool_idle_timeout(Duration::from_secs(50))
        .pool_max_idle_per_host(20)
        .tcp_keepalive(Duration::from_secs(15));
    if api_base_is_loopback(&config.api_base) {
        builder = builder.no_proxy();
    }
    super::relaxed_model_trust_manager::configure(builder, config).build()
}
