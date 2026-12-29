use super::{
    protocol_attempt::{AttemptInfo, ProtocolAttempt, RpcObserver},
    rpc_transport::{header, set_header},
    RpcCallbacks, RpcCancel, RpcFailure, RpcFrames, RpcHttpResponse, RpcRequest, RpcResult,
    RpcTransport,
};
use crate::duplexagent::session::{
    Attributes, BoundCall, Execution, Handle, Input, Policy, PortError, PortResult, Receipt,
    Replies, Reply, ReportKind, RequestReceipt, Scope, SendEvidence, Session, Target, Tools,
};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::Instant;
use url::Url;

mod a2a_artifacts;
mod a2a_call_adapter;
mod a2a_http;
mod a2a_http_request;
mod a2a_ingress_adapter;
mod a2a_remote_client;
mod a2a_rpc_handler;
mod a2a_rpc_publisher;
mod a2a_rpc_request;
mod a2a_rpc_send;
mod a2a_task_stream;
mod remote_agent;
mod remote_call;
mod remote_message;
mod remote_result;
mod task_snapshots;

pub use a2a_call_adapter::A2aCallAdapter;
pub use a2a_http::A2aHttp;
pub use a2a_http_request::A2aHttpRequest;
pub use a2a_ingress_adapter::A2aIngressAdapter;
pub use a2a_rpc_handler::A2aRpcHandler;
pub use a2a_rpc_publisher::A2aRpcPublisher;
pub use a2a_rpc_request::A2aRpcRequest;
pub use a2a_rpc_send::A2aRpcSend;
pub use remote_agent::RemoteAgent;
pub use remote_call::RemoteCall;
pub use remote_message::{A2aRoute, RemoteMessage};
pub use remote_result::RemoteResult;

const AFFINITY: &str = "x-jiuwen-a2a-affinity-key";
type Observer = Arc<dyn Fn(&Value) + Send + Sync>;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}
fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|e| e.into_inner())
}
