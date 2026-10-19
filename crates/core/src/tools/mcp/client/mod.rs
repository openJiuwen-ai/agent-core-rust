//! MCP client facade — mirrors Java `com.openjiuwen.core.foundation.tool.mcp.client`
//! (`SdkMcpClient` / `McpTaskClientRegistrar` / `SdkTransportSupport` /
//! `McpDynamicAuthRequestCustomizer` / `McpTransportHttpClientSupport` /
//! `SdkMcpToolResultMapper`).

pub mod mcp_dynamic_auth_request_customizer;
pub mod mcp_task_client_registrar;
pub mod mcp_transport_http_client_support;
pub mod sdk_mcp_client;
pub mod sdk_mcp_tool_result_mapper;
pub mod sdk_transport_support;
