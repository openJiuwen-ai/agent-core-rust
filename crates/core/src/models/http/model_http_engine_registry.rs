//! 同一进程的模型 HTTP 引擎注册表。已有客户端保留构造时取得的引擎。
use super::model_http_engine_provider::ModelHttpEngineProvider;
use std::sync::{Arc, RwLock};

type Provider = Arc<dyn ModelHttpEngineProvider>;
static PROVIDER: RwLock<Option<Provider>> = RwLock::new(None);
/// 客户端配置或环境中可指定的提供商覆盖键。
pub const PROVIDER_PROPERTY: &str = "openjiuwen.model.http.provider";
/// 强制使用框架的 HTTP 传输。
pub const PROVIDER_DEFAULT: &str = "default";

/// 替换提供商，旧实例在锁外释放，避免析构回调重入注册表。
pub fn register(provider: Provider) {
    let old = PROVIDER
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .replace(provider);
    drop(old);
}

/// 移除当前提供商，不影响已有请求。
pub fn clear() {
    let old = PROVIDER.write().unwrap_or_else(|e| e.into_inner()).take();
    drop(old);
}

/// 仅当注册实例与调用方持有的实例相同时注销，返回是否移除。
pub fn clear_if_current(token: &Provider) -> bool {
    let mut guard = PROVIDER.write().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().is_some_and(|p| Arc::ptr_eq(p, token)) {
        guard.take();
        true
    } else {
        false
    }
}

/// 返回当前注册实例的快照。
pub fn current() -> Option<Provider> {
    PROVIDER.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// 检查是否允许使用已注册的外部实现，模式名 default 忽略大小写。
pub fn has_external(mode: &str) -> bool {
    !mode.eq_ignore_ascii_case(PROVIDER_DEFAULT) && current().is_some()
}
