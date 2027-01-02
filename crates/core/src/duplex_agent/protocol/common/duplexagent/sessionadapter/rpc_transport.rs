//! 有限时的 JSON-RPC 交换。HTTP 动作、通知和允许读取的响应头均由类型明确指定。

use super::{rpc_body::RpcBody, rpc_frames::RpcFrames, rpc_http_response::RpcHttpResponse};
use crate::duplexagent::session::{Attributes, SendEvidence};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::time::Duration;
use url::Url;

/// 远程调用的返回值或带有发送状态的错误。
pub type RpcResult<T> = Result<T, RpcFailure>;

/// 业务方法名不会改变 HTTP 动作，也不能授权读取额外的响应头。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RpcKind {
    Rpc,
    Notification,
    Get,
}

/// 单次交换的地址、剩余时间和协议参数。请求中可能含凭证，不实现 Debug。
#[derive(Clone)]
pub struct RpcRequest {
    pub address: Url,
    pub headers: Attributes,
    pub method: String,
    pub params: Value,
    pub remaining: Duration,
    pub kind: RpcKind,
    /// 显式允许传回一个响应头，例如 MCP 握手令牌。
    pub response_header: Option<String>,
}
impl RpcRequest {
    /// 创建普通 POST 请求，默认不返回任何响应头。
    pub fn new(
        address: Url,
        headers: Attributes,
        method: impl Into<String>,
        params: Value,
        remaining: Duration,
    ) -> Self {
        Self {
            address,
            headers,
            method: method.into(),
            params,
            remaining,
            kind: RpcKind::Rpc,
            response_header: None,
        }
    }
    /// 为普通 RPC 生成唯一请求 ID，通知省略 ID，GET 不生成正文。
    pub fn body(&self) -> Option<String> {
        if self.kind == RpcKind::Get {
            return None;
        }
        let mut body = json!({"jsonrpc":"2.0","method":self.method,"params":self.params});
        if self.kind == RpcKind::Rpc {
            body["id"] = json!(uuid::Uuid::new_v4().to_string());
        }
        Some(body.to_string())
    }
    /// 增加默认 Accept 头，调用方显式指定的同名首部优先。
    pub fn http_headers(&self) -> Attributes {
        let mut headers = self.headers.clone();
        if header(&headers, "accept").is_none() {
            headers.insert(
                "Accept".into(),
                if self.kind == RpcKind::Get {
                    "application/json"
                } else {
                    "text/event-stream, application/json"
                }
                .into(),
            );
        }
        headers
    }
}

/// 协议失败类别。仅明确的传输 I/O 中断允许对已绑定的 A2A 任务补查。
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RpcFailureKind {
    TransportIo,
    PeerRejection,
    Timeout,
    Cancelled,
    Interrupted,
    ProtocolError,
    Unknown,
    DeliveryFailed,
}

/// 可供重试决策使用的传输证据。公开负载仅包含状态、错误码及对端消息。
#[derive(Clone, Debug, thiserror::Error)]
#[error("{message}")]
pub struct RpcFailure {
    pub message: String,
    pub evidence: SendEvidence,
    pub retryable: bool,
    pub payload: Option<Value>,
    pub http_status: u16,
    pub peer_responded: bool,
    /// 不从错误文案或重试标志推断是否断流。
    pub kind: RpcFailureKind,
}
impl RpcFailure {
    /// 根据发送进度和幂等性线索构造错误。
    pub fn new(message: impl Into<String>, evidence: SendEvidence, retryable: bool) -> Self {
        Self {
            message: message.into(),
            evidence,
            retryable,
            payload: None,
            http_status: 0,
            peer_responded: false,
            kind: RpcFailureKind::Unknown,
        }
    }
    /// 为本地失败构造不含异常详情的公开错误。未知异常、取消、协议和交付错误均不可重试。
    pub fn classified(kind: RpcFailureKind, evidence: SendEvidence) -> Self {
        let reason = match kind {
            RpcFailureKind::TransportIo => "TRANSPORT_IO",
            RpcFailureKind::Timeout => "Request timed out",
            RpcFailureKind::Interrupted => "TRANSPORT_INTERRUPTED",
            RpcFailureKind::Cancelled => "TRANSPORT_CANCELLED",
            RpcFailureKind::ProtocolError => "PROTOCOL_ERROR",
            RpcFailureKind::DeliveryFailed => "DELIVERY_FAILED",
            RpcFailureKind::PeerRejection => "PEER_REJECTION",
            RpcFailureKind::Unknown => "UNKNOWN",
        };
        Self {
            kind,
            payload: Some(json!({"error":reason})),
            peer_responded: kind == RpcFailureKind::PeerRejection,
            ..Self::new(
                reason,
                evidence,
                matches!(kind, RpcFailureKind::Timeout | RpcFailureKind::TransportIo),
            )
        }
    }

    /// 请求预算耗尽。不能从超时推断远端没有执行。
    pub fn timeout(evidence: SendEvidence) -> Self {
        Self::classified(RpcFailureKind::Timeout, evidence)
    }
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::classified(RpcFailureKind::ProtocolError, SendEvidence::Unknown)
        }
    }
    pub(crate) fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(message, SendEvidence::NotSent, false)
    }
    pub(crate) fn response(message: &str) -> Self {
        Self {
            peer_responded: true,
            ..Self::invalid(message)
        }
    }
}

/// 解析协议状态。只把明确拒绝的请求标为没有执行。
///
/// # Errors
/// 未收到 HTTP 响应或状态码不在 2xx 范围时返回失败证据。
pub fn check_status(status: u16) -> RpcResult<()> {
    if status == 0 {
        return Err(RpcFailure::classified(
            RpcFailureKind::TransportIo,
            SendEvidence::Unknown,
        ));
    }
    if (200..300).contains(&status) {
        return Ok(());
    }
    let denied = matches!(status, 400 | 401 | 403 | 404 | 405 | 415 | 429);
    Err(RpcFailure {
        payload: Some(json!({"httpStatus":status})),
        http_status: status,
        kind: RpcFailureKind::PeerRejection,
        peer_responded: true,
        ..RpcFailure::new(
            format!("HTTP {status}"),
            if denied {
                SendEvidence::NotExecuted
            } else {
                SendEvidence::Unknown
            },
            status == 429 || status >= 500,
        )
    })
}

pub(super) fn decode_frame(wire: &[u8], frames: &mut RpcFrames<'_>) -> RpcResult<()> {
    if frames.complete() || wire.trim_ascii().is_empty() {
        return Ok(());
    }
    let envelope: Value = serde_json::from_slice(wire)
        .map_err(|_| RpcFailure::invalid("invalid JSON-RPC envelope"))?;
    if !envelope.is_object() {
        return Err(RpcFailure::invalid("expected JSON-RPC object"));
    }
    if let Some(error) = envelope.get("error").filter(|value| !value.is_null()) {
        if !error.is_object() {
            return Err(RpcFailure::invalid("invalid JSON-RPC error"));
        }
        let code = error["code"].as_i64().unwrap_or_default();
        let denied = matches!(code, -32602..=-32600);
        let mut payload = json!({"code":code});
        if let Some(message) = error["message"].as_str() {
            payload["message"] = json!(message);
        }
        return Err(RpcFailure {
            payload: Some(payload),
            kind: RpcFailureKind::PeerRejection,
            peer_responded: true,
            ..RpcFailure::new(
                format!("RPC {code}"),
                if denied {
                    SendEvidence::NotExecuted
                } else {
                    SendEvidence::Unknown
                },
                !denied,
            )
        });
    }
    if let Some(value) = envelope.get("result") {
        frames.accept(value.clone())?;
    } else if envelope.get("method").is_some() {
        frames.accept(envelope)?;
    }
    Ok(())
}

pub(super) fn header<'a>(headers: &'a Attributes, key: &str) -> Option<&'a str> {
    headers
        .iter()
        .find_map(|(k, v)| k.eq_ignore_ascii_case(key).then_some(v.as_str()))
}
pub(super) fn set_header(headers: &mut Attributes, key: &str, value: impl Into<String>) {
    headers.retain(|k, _| !k.eq_ignore_ascii_case(key));
    headers.insert(key.into(), value.into());
}

/// 可替换的单次传输。实现不能在未获授权时回退到其他后端或重放业务请求。
#[async_trait]
pub trait RpcTransport: Send + Sync {
    /// 发送请求并向处理器提供已解包响应。返回显式请求的响应头。
    ///
    /// # Errors
    /// 返回实际观察到的发送证据、HTTP 拒绝、协议错误或超时。
    async fn exchange(
        &self,
        request: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>>;
    /// 同步宿主自行按 remaining 限时，丢弃 future 无法证明物理 I/O 已停止时返回 true。
    /// 此时即使业务过期，执行句柄也应保留独立的停止通道，直至宿主返回。
    fn requires_physical_completion(&self) -> bool {
        false
    }

    /// 包装传输可为单次 MCP 取消提供独立的凭证与刷新预算。缺省由适配器直接绑定。
    #[cfg(feature = "tools-mcp")]
    fn mcp_control(
        &self,
        _endpoint: &Url,
        _stop_key: Option<&str>,
        _auth: Option<&super::McpControlAuth>,
    ) -> Option<std::sync::Arc<dyn RpcTransport>> {
        None
    }

    /// 标识本次拒绝后能否使用新凭证重试，默认没有更新。
    fn renewed_rejection(&self) -> bool {
        false
    }
    /// 标识此传输是否代管凭证更新。
    fn authenticated(&self) -> bool {
        false
    }
}

/// 禁用重定向和隐式重试的原生 HTTP 传输。
#[derive(Clone)]
pub struct HttpRpcTransport(reqwest::Client);
impl HttpRpcTransport {
    /// 创建可在协议之间共享的 HTTP 连接池。
    ///
    /// # Errors
    /// 原生客户端不可用时返回尚未发送的错误。
    pub fn new() -> RpcResult<Self> {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map(Self)
            .map_err(|_| RpcFailure::invalid_input("cannot initialize HTTP client"))
    }

    async fn send(
        &self,
        req: &RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        let mut builder = if req.kind == RpcKind::Get {
            self.0.get(req.address.clone())
        } else {
            self.0.post(req.address.clone())
        };
        for (key, value) in req.http_headers() {
            if matches!(
                key.to_ascii_lowercase().as_str(),
                "content-length" | "transfer-encoding"
            ) {
                continue;
            }
            builder = builder.header(key, value);
        }
        let (sent, mut sending) = tokio::sync::oneshot::channel();
        if let Some(body) = req.body() {
            if header(&req.headers, "content-type").is_none() {
                builder = builder.header("Content-Type", "application/json");
            }
            // HTTP 层首次取出请求体时即可能产生副作用，不能等到响应头才登记发送。
            builder =
                builder
                    .header("Content-Length", body.len())
                    .body(reqwest::Body::wrap_stream(futures::stream::once(
                        async move {
                            let _ = sent.send(());
                            Ok::<_, std::io::Error>(body)
                        },
                    )));
        }
        let request = builder
            .timeout(req.remaining)
            .build()
            .map_err(|_| RpcFailure::invalid_input("invalid HTTP request"))?;
        let send = self.0.execute(request);
        tokio::pin!(send);
        let mut response = tokio::select! {
            biased;
            signal = &mut sending, if req.kind != RpcKind::Get => {
                if signal.is_ok() {
                    frames.sent();
                }
                send.await
            }
            response = &mut send => response,
        }
        .map_err(transport_failure)?;
        frames.sent();
        let status = response.status().as_u16();
        if req.kind == RpcKind::Get && matches!(status, 404 | 405) {
            return Ok(None);
        }
        check_status(status)?;
        let mut headers = Attributes::new();
        if let Some(key) = &req.response_header {
            if let Some(value) = response.headers().get(key).and_then(|v| v.to_str().ok()) {
                headers.insert(key.clone(), value.into());
            }
        }
        if req.kind == RpcKind::Get {
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(transport_failure)? {
                if bytes.len() + chunk.len() > 16_384 {
                    return Err(RpcFailure::invalid("oversized GET response"));
                }
                bytes.extend_from_slice(&chunk);
            }
            return RpcHttpResponse {
                status,
                headers,
                body: bytes,
            }
            .dispatch(req, frames);
        }
        if !matches!(status, 202 | 204) {
            let mut body = RpcBody::default();
            while let Some(bytes) = response.chunk().await.map_err(transport_failure)? {
                body.append(&bytes, frames)?;
                if frames.complete() {
                    break;
                }
            }
            body.finish(frames)?;
        }
        Ok(headers.into_values().next())
    }
}

fn transport_failure(error: reqwest::Error) -> RpcFailure {
    let evidence = if error.is_connect() || error.is_builder() {
        SendEvidence::NotSent
    } else {
        SendEvidence::Unknown
    };
    if error.is_timeout() {
        RpcFailure::timeout(evidence)
    } else {
        RpcFailure::classified(RpcFailureKind::TransportIo, evidence)
    }
}

#[async_trait]
impl RpcTransport for HttpRpcTransport {
    async fn exchange(
        &self,
        req: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        if req.remaining.is_zero() {
            return Err(RpcFailure::timeout(SendEvidence::NotSent));
        }
        tokio::time::timeout(req.remaining, self.send(&req, frames))
            .await
            .map_err(|_| RpcFailure::timeout(SendEvidence::Unknown))?
    }
}
