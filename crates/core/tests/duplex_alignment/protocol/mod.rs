#![cfg(any(feature = "tools-mcp", feature = "a2a_remote"))]
use async_trait::async_trait;
use openjiuwen_core::duplexagent::{protocol::*, session::*};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{sync::Notify, time::timeout};
use url::Url;
fn address() -> Url {
    Url::parse("https://example.invalid/rpc").unwrap()
}
fn execution(id: &str) -> Execution {
    Execution {
        scope: Scope {
            tenant_id: "tenant".into(),
            agent_id: "agent".into(),
            device_id: "device".into(),
            session_id: "session".into(),
        },
        group_id: "group".into(),
        call: Call {
            call_id: id.into(),
            name: "nav".into(),
            arguments_json: "{}".into(),
        },
        attempt: 1,
        operation_key: format!("op-{id}"),
        catalog_revision: 1,
        remaining: Duration::from_secs(3),
        reply_to: None,
        from_matcher: false,
        plan_source: "model".into(),
        generation: 1,
        policy: ExecutionClass::Long,
    }
}
type Reports = Arc<Mutex<Vec<Report>>>;
fn sink() -> (Reports, BoundCall) {
    let facts = Reports::default();
    let tx = facts.clone();
    (
        facts,
        BoundCall::new(move |r| {
            let receipt = Receipt::applied(r.delivery_id.clone(), r.version as u64);
            tx.lock().unwrap().push(r);
            receipt
        }),
    )
}
fn kinds(facts: &Reports) -> Vec<ReportKind> {
    facts.lock().unwrap().iter().map(|f| f.kind).collect()
}
fn last(facts: &Reports) -> Report {
    facts.lock().unwrap().last().unwrap().clone()
}
async fn done(handle: Handle) -> Receipt {
    let r = timeout(Duration::from_secs(5), handle.stopped())
        .await
        .expect("stop");
    assert_eq!(r.status, "STOPPED");
    r
}

#[derive(Default)]
struct Script {
    requests: Mutex<Vec<RpcRequest>>,
    replies: Mutex<VecDeque<RpcResult<Vec<Value>>>>,
    token: Option<String>,
}
impl Script {
    fn new(steps: impl IntoIterator<Item = RpcResult<Vec<Value>>>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(steps.into_iter().collect()),
            token: Some("server-1".into()),
            ..Default::default()
        })
    }
    fn methods(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.method.clone())
            .collect()
    }
}
fn frame(v: Value) -> RpcResult<Vec<Value>> {
    Ok(vec![v])
}
fn lost() -> RpcResult<Vec<Value>> {
    Err(RpcFailure::classified(
        RpcFailureKind::TransportIo,
        SendEvidence::Unknown,
    ))
}

#[async_trait]
impl RpcTransport for Script {
    async fn exchange(
        &self,
        req: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        let handshake = req.method == "initialize";
        self.requests.lock().unwrap().push(req);
        frames.sent();
        let step = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected request")?;
        for reply in step {
            if frames.accept(reply)? {
                break;
            }
        }
        Ok(if handshake { self.token.clone() } else { None })
    }
}

#[cfg(feature = "tools-mcp")]
fn mcp(wire: Arc<dyn RpcTransport>) -> McpCallAdapter {
    McpCallAdapter::new(
        HashMap::new(),
        |_| {
            let mut r = McpRoute::new(address(), "nav", json!({"id":"s1"}));
            r.task = true;
            r.working_text = "执行中".into();
            r.stateless_version = "2025-11-25".into();
            Ok(r)
        },
        wire,
    )
}
#[cfg(feature = "tools-mcp")]
mod mcp_task_ttl_configuration_test;
#[cfg(feature = "tools-mcp")]
mod sdk_mcp_client_http_integration_test;
#[cfg(feature = "tools-mcp")]
mod sdk_mcp_client_reconnect_test;

#[cfg(feature = "tools-mcp")]
fn config(id: &str, endpoint: &str) -> openjiuwen_core::tools::McpServerConfig {
    serde_json::from_value(serde_json::json!({
        "client_type":"streamable_http", "server_id":id, "server_name":id,
        "server_path":endpoint,"params":{"request_timeout_seconds":4}
    }))
    .unwrap()
}
#[cfg(feature = "a2a_remote")]
mod a2a_rpc_handler_test;
#[cfg(feature = "a2a_remote")]
mod delegation_lifetime_test;
#[cfg(feature = "a2a_remote")]
mod ingress_test;
#[cfg(feature = "tools-mcp")]
mod mcp_payload_test;
#[cfg(feature = "tools-mcp")]
mod mcp_protocol_test;
#[cfg(feature = "a2a_remote")]
mod protocol_adapter_test;
#[cfg(feature = "a2a_remote")]
mod remote_agent_test;
#[cfg(feature = "tools-mcp")]
mod rpc_stream_test;
#[cfg(feature = "tools-mcp")]
mod rpc_transport_test;
#[cfg(feature = "tools-mcp")]
mod task_lifecycle_test;
#[cfg(feature = "a2a_remote")]
mod task_recovery_test;

#[cfg(feature = "tools-mcp")]
mod mcp_client_transport_registry_test;
#[cfg(feature = "tools-mcp")]
mod mcp_server_version_check_test;
#[cfg(feature = "tools-mcp")]
mod sdk_mcp_sse_test;

#[cfg(feature = "tools-mcp")]
async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Option<(String, Value)> {
    use tokio::io::AsyncReadExt;
    let mut buf = Vec::new();
    let (head, body) = loop {
        if socket.read_buf(&mut buf).await.unwrap() == 0 {
            return None;
        }
        if let Some(end) = buf.windows(4).position(|s| s == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
            let len: usize = head
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap_or("0")
                .parse()
                .unwrap();
            if buf.len() >= end + 4 + len {
                break (
                    head,
                    serde_json::from_slice::<Value>(&buf[end + 4..end + 4 + len])
                        .unwrap_or(Value::Null),
                );
            }
        }
    };
    Some((head, body))
}
