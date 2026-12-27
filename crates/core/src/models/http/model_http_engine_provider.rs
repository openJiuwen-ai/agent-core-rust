use super::model_http_engine::ModelHttpEngine;
use crate::models::model_request_config::ModelClientConfig;
use std::sync::Arc;
/// 宿主注册的引擎工厂。多线程并发创建时不得依赖线程局部状态。
pub trait ModelHttpEngineProvider: Send + Sync {
    /// 返回空值时由框架回退到内建传输。
    fn create(&self, config: &ModelClientConfig) -> Option<Arc<dyn ModelHttpEngine>>;
    /// 返回用于诊断的提供商名称。
    fn name(&self) -> &str {
        std::any::type_name::<Self>()
            .rsplit("::")
            .next()
            .unwrap_or_default()
    }
}
