use super::super::McpServerConfig;
/// 依据已解析认证信息的服务配置选择传输，返回空值即使用内建实现。
pub trait McpClientTransportProvider: Send + Sync {
    type Transport;
    fn create(&self, config: &McpServerConfig) -> Option<Self::Transport>;
    fn name(&self) -> &str {
        std::any::type_name::<Self>()
            .rsplit("::")
            .next()
            .unwrap_or_default()
    }
}
