use super::{BaseModelClient, ModelClientConfig, ModelClientFactory, ModelRequestConfig};
use crate::common::exception::{build_error, BaseError, StatusCode};

type CreateClient = dyn Fn(ModelRequestConfig, ModelClientConfig) -> Result<Box<dyn BaseModelClient>, BaseError>
    + Send
    + Sync;

/// 允许宿主将构造回调注册为模型提供商。返回类型在编译期限定为框架客户端。
pub struct FrameworkModelClientFactory {
    name: String,
    create: Box<CreateClient>,
}

impl FrameworkModelClientFactory {
    /// 保存提供商名称和构造回调，支持并发创建客户端。
    ///
    /// # Errors
    /// 名称为空白时返回模型配置错误。
    pub fn new(
        name: impl Into<String>,
        create: impl Fn(ModelRequestConfig, ModelClientConfig) -> Result<Box<dyn BaseModelClient>, BaseError>
            + Send
            + Sync
            + 'static,
    ) -> Result<Self, BaseError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(build_error(
                StatusCode::ModelServiceConfigError,
                "providerName is required",
            ));
        }
        Ok(Self {
            name,
            create: Box::new(create),
        })
    }
}

impl ModelClientFactory for FrameworkModelClientFactory {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn create(
        &self,
        model_config: ModelRequestConfig,
        client_config: ModelClientConfig,
    ) -> Result<Box<dyn BaseModelClient>, BaseError> {
        (self.create)(model_config, client_config)
    }
}
