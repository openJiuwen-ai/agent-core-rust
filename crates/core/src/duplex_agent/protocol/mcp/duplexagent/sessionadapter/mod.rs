use super::{
    protocol_attempt::{ProtocolAttempt, RpcObserver},
    rpc_transport::{header, set_header},
    RpcCallbacks, RpcCancel, RpcFailure, RpcFrames, RpcHttpResponse, RpcKind, RpcRequest,
    RpcResult, RpcTransport,
};
use crate::duplexagent::session::{
    Attributes, BoundCall, Execution, Handle, Policy, PortResult, ReportKind, SendEvidence, Tools,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::time::Instant;
use url::Url;
mod mcp_authentication;
mod mcp_call_adapter;
mod mcp_catalog;
mod mcp_http;
mod mcp_payload;
mod mcp_result;
mod mcp_task_poller;
mod mcp_task_read;
mod mcp_task_status_message_policy;
mod mcp_tool_descriptor;

pub use mcp_authentication::McpControlAuth;
pub use mcp_call_adapter::{McpCallAdapter, McpDiscovery, McpRoute, McpStop};
pub use mcp_catalog::McpCatalog;
pub use mcp_http::McpHttp;
pub use mcp_payload::McpPayload;
pub use mcp_result::McpResult;
pub use mcp_task_status_message_policy::McpTaskStatusMessagePolicy;
pub use mcp_tool_descriptor::McpToolDescriptor;

fn text<'a>(object: &'a Value, key: &str) -> &'a str {
    object.get(key).and_then(Value::as_str).unwrap_or_default()
}
fn left(until: Instant) -> RpcResult<Duration> {
    until
        .checked_duration_since(Instant::now())
        .filter(|v| !v.is_zero())
        .ok_or_else(|| RpcFailure::timeout(SendEvidence::Unknown))
}
fn request(
    address: &Url,
    headers: &Attributes,
    method: &str,
    params: Value,
    remaining: Duration,
) -> RpcRequest {
    let mut request = RpcRequest::new(address.clone(), headers.clone(), method, params, remaining);
    if method.starts_with("notifications/") {
        request.kind = RpcKind::Notification;
    }
    if method == "initialize" {
        request.response_header = Some("Mcp-Session-Id".into());
    }
    request
}
