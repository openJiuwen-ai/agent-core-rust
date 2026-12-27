//! 根据宿主注册和覆盖选项选择 HTTP 传输，在每次建连时解析一次鉴权。
use super::{
    super::McpServerConfig,
    callback_mcp_client_transport_provider::CallbackMcpClientTransportProvider,
    mcp_client_transport_provider::McpClientTransportProvider,
    mcp_client_transport_registry::McpClientTransportRegistry,
    mcp_dynamic_auth_headers::McpDynamicAuthHeaders,
    mcp_server_version_check::McpServerVersionCheck,
    sdk_transport_support::{normalize_client_type, CLIENT_TYPE_SSE},
    wire_backed_mcp_client_transport::WireBackedMcpClientTransport as Transport,
};
use crate::common::exception::BaseError;
use std::sync::Weak;

type Factory = Box<dyn Fn(&McpServerConfig) -> Option<Transport> + Send + Sync>;
type Callback = CallbackMcpClientTransportProvider<Factory>;
static REGISTERED: McpClientTransportRegistry<Callback> = McpClientTransportRegistry::new();

/// 一次外部传输工厂注册的凭据。丢弃凭据不会自动注销工厂。
pub struct McpTransportRegistration(Weak<Callback>);

impl McpTransportRegistration {
    /// 仅当本次注册仍在生效时注销它，返回是否成功移除。
    pub fn clear_if_current(&self) -> bool {
        REGISTERED.clear_if_current(&self.0)
    }
}

/// 为新建或重连的客户端设置传输工厂。回调返回空值或发生 panic 时使用内建传输。
/// 工厂接收已合并动态认证头的配置，可以从多个线程并发调用。
pub fn register_mcp_transport(
    name: String,
    factory: impl Fn(&McpServerConfig) -> Option<Transport> + Send + Sync + 'static,
) -> McpTransportRegistration {
    McpTransportRegistration(REGISTERED.register(Callback {
        name,
        create: Box::new(factory),
    }))
}

/// 注销当前外部工厂，已建立的会话可继续使用。
pub fn clear_mcp_transport() {
    REGISTERED.clear();
}

pub(crate) fn configured(
    config: &McpServerConfig,
    versions: Option<&McpServerVersionCheck>,
) -> Result<Transport, BaseError> {
    let mode = std::env::var("openjiuwen.mcp.http.provider").unwrap_or_default();
    let config = McpDynamicAuthHeaders::apply(config)?;
    if let Some(versions) = versions {
        versions.adopt_transport_headers(&config);
    }
    create(REGISTERED.external(&mode).as_deref(), config)
}

fn create(provider: Option<&Callback>, config: McpServerConfig) -> Result<Transport, BaseError> {
    if let Some(provider) = provider {
        let created =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| provider.create(&config)));
        if let Ok(Some(transport)) = created {
            log::debug!(
                "MCP transport provider={} server={}",
                provider.name(),
                config.server_id
            );
            return Ok(transport);
        }
        log::warn!(
            "MCP transport provider={} unavailable, using built-in HTTP",
            provider.name()
        );
    }
    let use_sse = normalize_client_type(Some(&config.client_type)) == CLIENT_TYPE_SSE;
    let mut transport = Transport::new(config)?;
    if use_sse {
        transport.enable_sse();
    }
    Ok(transport)
}

#[test]
fn missing_or_panicking_factory_falls_back_to_the_builtin_transport() {
    let config: McpServerConfig = serde_json::from_value(serde_json::json!({
        "server_id":"x", "server_name":"n", "client_type":"streamable_http",
        "server_path":"http://127.0.0.1/mcp"
    }))
    .unwrap();
    for fail in [false, true] {
        let provider = Callback {
            name: "sample".into(),
            create: Box::new(move |_| {
                if fail {
                    panic!("factory unavailable");
                }
                None
            }),
        };
        assert!(create(Some(&provider), config.clone()).is_ok());
    }
}
