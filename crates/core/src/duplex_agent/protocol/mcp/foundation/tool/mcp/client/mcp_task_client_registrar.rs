//! 与 Java 的 McpTaskClientRegistrar 一致，HTTP 和 SSE 在首次访问时使用支持长任务的 SDK 客户端。
use super::super::{provider, McpClientProvider, MCP_PROVIDER_MAP};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// 一次发布完整的提供方表。宿主随后注册的覆盖项不会被并发初始化重置。
pub fn ensure_registered() {
    MCP_PROVIDER_MAP.get_or_init(|| {
        let mut map: HashMap<String, Arc<dyn McpClientProvider>> = HashMap::new();
        map.insert(
            "stdio".to_string(),
            Arc::new(provider::StdioMcpClientProvider),
        );
        let sdk: Arc<dyn McpClientProvider> =
            Arc::new(super::duplex_sdk_mcp_client_provider::DuplexSdkMcpClientProvider);
        map.insert("streamable_http".into(), sdk.clone());
        map.insert("sse".into(), sdk);
        map.insert(
            "openapi".to_string(),
            Arc::new(provider::OpenApiMcpClientProvider),
        );
        map.insert(
            "playwright".to_string(),
            Arc::new(provider::PlaywrightMcpClientProvider),
        );
        Mutex::new(map)
    });
}

#[test]
fn repeated_initialization_keeps_the_same_transport_providers() {
    use super::super::provider_map;
    let current = || {
        let providers = provider_map().lock().unwrap();
        (
            providers["streamable_http"].clone(),
            providers["sse"].clone(),
        )
    };
    let before = current();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(ensure_registered);
        }
    });
    let after = current();
    assert!(Arc::ptr_eq(&before.0, &before.1));
    assert!(Arc::ptr_eq(&before.0, &after.0));
    assert!(Arc::ptr_eq(&before.1, &after.1));
}
