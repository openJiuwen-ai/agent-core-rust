//! 双向 RPC 边界。Rust 管理请求语义、时限和帧解析；宿主可以注入 HTTP 引擎或完整的 RPC 传输。

use super::callbacks::Events;
use super::*;
use async_trait::async_trait;
use openjiuwen_core::duplexagent::protocol::*;
use std::time::Duration;
use tokio::sync::mpsc;

pub(super) struct Wire(pub(super) Arc<dyn RpcTransport>);

pub(super) fn transport(id: i64) -> BridgeResult<Arc<dyn RpcTransport>> {
    Ok(get::<Wire>(id)?.0.clone())
}

pub(super) fn invalid(message: impl ToString) -> RpcFailure {
    RpcFailure::new(message.to_string(), SendEvidence::NotSent, false)
}

fn response_error(_message: impl ToString) -> RpcFailure {
    RpcFailure::classified(RpcFailureKind::Unknown, SendEvidence::Unknown)
}

fn failure(error: RpcFailure) -> Value {
    json!({"message":error.message, "evidence":error.evidence, "retryable":error.retryable,
        "payloadJson":error.payload.map(|s| s.to_string()), "httpStatus":error.http_status, "peerResponded":error.peer_responded,"kind":error.kind})
}

pub(super) fn parse_error(data: &Value) -> BridgeResult<RpcFailure> {
    Ok(RpcFailure {
        message: field(data, "message")?,
        evidence: field(data, "evidence")?,
        retryable: field(data, "retryable")?,
        payload: data["payloadJson"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok()),
        http_status: field(data, "httpStatus")?,
        peer_responded: field(data, "peerResponded")?,
        kind: field::<Option<RpcFailureKind>>(data, "kind")?.unwrap_or(RpcFailureKind::Unknown),
    })
}

fn request(value: Value) -> BridgeResult<RpcRequest> {
    let address: String = field(&value, "address")?;
    let params: String = field(&value, "paramsJson")?;
    Ok(RpcRequest {
        address: address.parse().map_err(|_| "invalid RPC endpoint")?,
        headers: field(&value, "headers")?,
        method: field(&value, "method")?,
        params: serde_json::from_str(&params).map_err(|e| e.to_string())?,
        remaining: field(&value, "remaining")?,
        kind: match value["kind"].as_str() {
            Some("RPC") => RpcKind::Rpc,
            Some("GET") => RpcKind::Get,
            Some("NOTIFICATION") => RpcKind::Notification,
            _ => return Err("invalid RPC kind".into()),
        },
        response_header: field(&value, "responseHeader")?,
    })
}

pub(super) fn sync(op: &str, args: Value) -> BridgeResult<Value> {
    match op {
        "rpcBody" => encode(request(args)?.body()),
        "rpcStatus" => {
            let status = u16::try_from(args.as_i64().unwrap_or(0)).unwrap_or(0);
            encode(check_status(status).err().map(failure))
        }
        "rpcDecode" => {
            let mut decoded = Vec::new();
            let mut collect = |value: Value| {
                decoded.push(value.to_string());
                Ok(false)
            };
            let body: String = decode(args)?;
            let error = RpcFrames::new(&mut || {}, &mut collect)
                .decode(body.as_bytes())
                .err()
                .map(failure);
            Ok(json!({"frames":decoded,"error":error}))
        }
        _ => Err(format!("unknown wire operation {op}")),
    }
}

pub(super) async fn exchange(wire: Arc<Wire>, args: Value, host: Host) -> BridgeResult<Value> {
    let mut sent = || {
        let _ = host.now::<()>("sent", json!({}));
    };
    let mut deliver = |value: Value| {
        host.now::<()>("result", json!({"frame":value.to_string()}))
            .map_err(response_error)?;
        Ok(false)
    };
    let mut frames = RpcFrames::new(&mut sent, &mut deliver);
    match wire.0.exchange(request(args)?, &mut frames).await {
        Ok(header) => Ok(json!({"header":header})),
        Err(error) => Ok(json!({"error":failure(error)})),
    }
}

pub(super) enum FrameEvent {
    Sent,
    Result(Value),
}

struct Custom(Host);

#[async_trait]
impl RpcTransport for Custom {
    fn requires_physical_completion(&self) -> bool {
        true
    }

    async fn exchange(
        &self,
        req: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        let kind = match req.kind {
            RpcKind::Rpc => "RPC",
            RpcKind::Get => "GET",
            RpcKind::Notification => "NOTIFICATION",
        };
        let args = json!({"request":{"address":req.address.as_str(),"headers":req.headers,"method":req.method,
            "paramsJson":req.params.to_string(),"remaining":req.remaining,"kind":kind,"responseHeader":req.response_header}});
        let (sender, mut incoming) = mpsc::channel(4096);
        let mut pending = self.0.begin("exchange", args, None, Events::Rpc(sender));
        let wait = pending.result::<Value>();
        tokio::pin!(wait);
        // Java 先回传有序帧再完成本次交换。完成与帧同时就绪时先消费帧。
        loop {
            tokio::select! {
                biased;
                Some(event) = incoming.recv() => match event {
                    FrameEvent::Sent => frames.sent(),
                    FrameEvent::Result(reply) => {
                        if reply.is_null() {
                            return Err(RpcFailure::classified(RpcFailureKind::ProtocolError, SendEvidence::Unknown));
                        }
                        frames.accept(reply)?;
                    },
                },
                result = &mut wait => {
                    let response = result.map_err(response_error)?;
                    if !response["error"].is_null() {
                        return Err(parse_error(&response["error"]).map_err(response_error)?);
                    }
                    return field(&response, "header").map_err(response_error);
                }
            }
        }
    }
}

async fn execute(host: Host, request: Value) -> RpcResult<RpcHttpResponse> {
    let response: Value = host
        .call("httpExecute", json!({"request":request}), None)
        .await
        .map_err(response_error)?;
    if let Some(error) = response.get("error").filter(|v| !v.is_null()) {
        return Err(parse_error(error).map_err(response_error)?);
    }
    let status = response["status"]
        .as_u64()
        .and_then(|s| s.try_into().ok())
        .unwrap_or(0);
    Ok(RpcHttpResponse {
        status,
        headers: field::<Option<Attributes>>(&response, "headers")
            .map_err(response_error)?
            .unwrap_or_default(),
        body: response["body"]
            .as_str()
            .unwrap_or_default()
            .as_bytes()
            .to_vec(),
    })
}

fn open(host: &Host, request: Value, callbacks: RpcCallbacks) -> RpcResult<RpcCancel> {
    let stream = host.begin(
        "httpOpen",
        json!({"request":request}),
        None,
        Events::Http(callbacks),
    );
    Ok(Box::new(move || stream.cancel("terminal".into())))
}

fn mcp_request(request: RpcRequest) -> Value {
    let get = request.kind == RpcKind::Get;
    json!({"method":if get {"GET"} else {"POST"}, "url":request.address.as_str(),
        "headers":request.headers, "body":request.body(), "timeout":request.remaining,
        "contentType":(!get).then_some("application/json"),"insecureTls":false})
}

fn a2a_request(request: A2aHttpRequest) -> Value {
    json!({"url":request.url.as_str(),"headers":request.headers,"body":request.body,
        "group":request.group,"timeout":request.timeout})
}

pub(super) fn create(kind: &str, host: Option<Host>, args: Value) -> BridgeResult<i64> {
    let wire: Arc<dyn RpcTransport> = match kind {
        "http" => Arc::new(HttpRpcTransport::new().map_err(|e| e.to_string())?),
        "customWire" => Arc::new(Custom(Host::required(host)?)),
        "mcpHttp" => {
            let stream = Host::required(host)?;
            let sync = stream.clone();
            McpHttp::bind(
                move |req| Box::pin(execute(sync.clone(), mcp_request(req))),
                move |req, cb| open(&stream, mcp_request(req), cb),
            )
        }
        "a2aHttp" => {
            let stream = Host::required(host)?;
            let sync = stream.clone();
            A2aHttp::bind(
                move |req| Box::pin(execute(sync.clone(), a2a_request(req))),
                move |req, cb| open(&stream, a2a_request(req), cb),
            )
        }
        "bounded" => McpCallAdapter::bounded(
            transport(field(&args, "wire")?)?,
            field::<Duration>(&args, "limit")?,
        ),
        "auth" => {
            let host = Host::required(host)?;
            let address: String = field(&args, "address")?;
            McpCallAdapter::authenticated(
                transport(field(&args, "wire")?)?,
                address
                    .parse()
                    .map_err(|_| "invalid authentication endpoint")?,
                move |headers| {
                    host.now("renew", json!({"headers":headers}))
                        .unwrap_or_default()
                },
            )
        }
        _ => return Err(format!("unknown transport {kind}")),
    };
    Ok(store(Wire(wire)))
}
