//! 会话工具和远程委派的协议边界。实现只依赖公开会话端口。
#[path = "common/duplexagent/sessionadapter/protocol_attempt.rs"]
mod protocol_attempt;
#[path = "common/duplexagent/sessionadapter/rpc_body.rs"]
mod rpc_body;
#[path = "common/duplexagent/sessionadapter/rpc_callbacks.rs"]
mod rpc_callbacks;
#[path = "common/duplexagent/sessionadapter/rpc_frames.rs"]
mod rpc_frames;
#[path = "common/duplexagent/sessionadapter/rpc_http_response.rs"]
mod rpc_http_response;
#[path = "common/duplexagent/sessionadapter/rpc_response_stream.rs"]
mod rpc_response_stream;
#[path = "common/duplexagent/sessionadapter/rpc_transport.rs"]
mod rpc_transport;

pub use rpc_callbacks::{RpcCallbacks, RpcCancel};
pub use rpc_frames::RpcFrames;
pub use rpc_http_response::RpcHttpResponse;
pub use rpc_transport::{
    check_status, HttpRpcTransport, RpcFailure, RpcFailureKind, RpcKind, RpcRequest, RpcResult,
    RpcTransport,
};

#[cfg(feature = "tools-mcp")]
#[path = "mcp/duplexagent/sessionadapter/mod.rs"]
mod mcp;
#[cfg(feature = "tools-mcp")]
pub use mcp::{
    McpCallAdapter, McpCatalog, McpControlAuth, McpDiscovery, McpHttp, McpPayload, McpResult,
    McpRoute, McpStop, McpTaskStatusMessagePolicy, McpToolDescriptor,
};

#[cfg(feature = "a2a_remote")]
#[path = "a2a/duplexagent/sessionadapter/mod.rs"]
mod a2a;
#[cfg(feature = "a2a_remote")]
pub use a2a::{
    A2aCallAdapter, A2aHttp, A2aHttpRequest, A2aIngressAdapter, A2aRoute, A2aRpcHandler,
    A2aRpcPublisher, A2aRpcRequest, A2aRpcSend, RemoteAgent, RemoteCall, RemoteMessage,
    RemoteResult,
};
