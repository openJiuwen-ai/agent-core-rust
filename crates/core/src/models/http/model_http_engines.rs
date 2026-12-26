//! 根据宿主注册和客户端配置选择传输，选择完成后不再查询全局状态。
use super::{
    jdk_model_http_engine::JdkModelHttpEngine, model_http_engine::ModelHttpEngine,
    model_http_engine_registry as registry, model_http_transport_support,
};
use crate::{common::exception::BaseError, models::ModelClientConfig};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::Arc,
};

pub(crate) fn external(config: &ModelClientConfig) -> Option<Arc<dyn ModelHttpEngine>> {
    let forced_default = std::env::var(registry::PROVIDER_PROPERTY)
        .is_ok_and(|mode| mode.eq_ignore_ascii_case(registry::PROVIDER_DEFAULT));
    let mode = config
        .extra_fields
        .as_ref()
        .and_then(|m| m.get(registry::PROVIDER_PROPERTY))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if forced_default || mode.eq_ignore_ascii_case(registry::PROVIDER_DEFAULT) {
        return None;
    }
    let provider = registry::current()?;
    match catch_unwind(AssertUnwindSafe(|| provider.create(config))) {
        Ok(Some(engine)) => Some(engine),
        Ok(None) | Err(_) => {
            log::warn!("[model-http] external provider unavailable, using default transport");
            None
        }
    }
}

/// 取得外部传输。未注册、返回空值或创建失败时使用内建实现。
///
/// # Errors
/// 内建传输无法按指定证书及网络配置初始化时返回模型配置错误。
pub fn create(config: &ModelClientConfig) -> Result<Arc<dyn ModelHttpEngine>, BaseError> {
    if let Some(engine) = external(config) {
        return Ok(engine);
    }
    create_jdk(config)
}

/// 使用原生 HTTP 客户端实现 JDK 引擎的接口，不访问全局注册表。
///
/// # Errors
/// 无法初始化客户端时返回模型配置错误。
pub fn create_jdk(config: &ModelClientConfig) -> Result<Arc<dyn ModelHttpEngine>, BaseError> {
    Ok(Arc::new(JdkModelHttpEngine(
        model_http_transport_support::build_client(config)?,
    )))
}
