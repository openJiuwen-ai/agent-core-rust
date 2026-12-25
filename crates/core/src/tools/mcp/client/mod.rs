//! MCP client facade — mirrors Java `com.openjiuwen.core.foundation.tool.mcp.client`
//! (`SdkMcpClient` / `McpTaskClientRegistrar` / `SdkTransportSupport` /
//! `McpDynamicAuthRequestCustomizer` / `McpTransportHttpClientSupport` /
//! `SdkMcpToolResultMapper`).

#[path = "../../../protocol/mcp/foundation/tool/mcp/client/callback_mcp_client_transport_provider.rs"]
pub mod callback_mcp_client_transport_provider;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/duplex_sdk_mcp_client_provider.rs"]
pub mod duplex_sdk_mcp_client_provider;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/incremental_mcp_sse_assembler.rs"]
pub mod incremental_mcp_sse_assembler;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/jdk_mcp_http_wire.rs"]
pub mod jdk_mcp_http_wire;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_auth_headers_provider.rs"]
pub(crate) mod mcp_auth_headers_provider;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_client_call.rs"]
pub mod mcp_client_call;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_client_transport_provider.rs"]
pub mod mcp_client_transport_provider;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_client_transport_registry.rs"]
pub mod mcp_client_transport_registry;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_client_transports.rs"]
pub mod mcp_client_transports;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_dynamic_auth_headers.rs"]
pub(crate) mod mcp_dynamic_auth_headers;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_dynamic_auth_request_customizer.rs"]
pub mod mcp_dynamic_auth_request_customizer;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_http_wire.rs"]
pub mod mcp_http_wire;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_list_tools_meta.rs"]
pub mod mcp_list_tools_meta;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_server_version_check.rs"]
pub(crate) mod mcp_server_version_check;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_task_client_registrar.rs"]
pub mod mcp_task_client_registrar;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/mcp_transport_http_client_support.rs"]
pub mod mcp_transport_http_client_support;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/parsed_mcp_http_target.rs"]
pub mod parsed_mcp_http_target;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/sdk_mcp_client.rs"]
pub mod sdk_mcp_client;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/sdk_mcp_tool_result_mapper.rs"]
pub mod sdk_mcp_tool_result_mapper;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/sdk_transport_support.rs"]
pub mod sdk_transport_support;
#[path = "../../../protocol/mcp/foundation/tool/mcp/client/wire_backed_mcp_client_transport.rs"]
pub mod wire_backed_mcp_client_transport;
