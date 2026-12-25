use super::{super::McpServerConfig, mcp_client_transport_provider::McpClientTransportProvider};
/// 将宿主回调适配为具名的 MCP 传输工厂。
pub struct CallbackMcpClientTransportProvider<F> {
    pub name: String,
    pub create: F,
}
impl<T, F: Fn(&McpServerConfig) -> Option<T> + Send + Sync> McpClientTransportProvider
    for CallbackMcpClientTransportProvider<F>
{
    type Transport = T;
    fn create(&self, config: &McpServerConfig) -> Option<T> {
        (self.create)(config)
    }
    fn name(&self) -> &str {
        &self.name
    }
}
