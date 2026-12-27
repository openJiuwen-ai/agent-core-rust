use super::{
    super::{
        codec::{mcp_object_map_type_reference, mcp_protocol_map_type_reference},
        sse_client::SseSession,
        McpServerConfig,
    },
    incremental_mcp_sse_assembler::IncrementalMcpSseAssembler as Sse,
    jdk_mcp_http_wire::JdkMcpHttpWire as Wire,
    mcp_dynamic_auth_request_customizer::McpDynamicAuthRequestCustomizer,
    mcp_http_wire::{McpHttpWire, StreamException},
    sdk_transport_support::with_auth_query,
};
use crate::common::exception::{build_error, build_error_with_cause, BaseError, StatusCode};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
static CUSTOM_REQUEST_IDS: AtomicU64 = AtomicU64::new(1);
const DEFAULT_IDLE: Duration = Duration::from_secs(120);

fn stream_idle_timeout(raw: Option<&str>) -> Duration {
    raw.and_then(|v| v.parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .map(Duration::from_secs)
        .filter(|duration| std::time::Instant::now().checked_add(*duration).is_some())
        .unwrap_or(DEFAULT_IDLE)
}

#[derive(Clone)]
enum Mode {
    Streamable,
    AwaitEndpoint,
    EventStream(Arc<SseSession>),
}

/// 已完成握手后可按调用克隆。客户端连接池和会话标识相同，响应缓冲各自独立。
#[derive(Clone)]
pub struct WireBackedMcpClientTransport {
    config: McpServerConfig,
    wire: Arc<dyn McpHttpWire>,
    stream_read_timeout: Duration,
    mode: Mode,
    session_id: Option<String>,
    version: String,
    closed: bool,
}
impl WireBackedMcpClientTransport {
    /// 创建流式 HTTP 传输。流读取空闲时间默认为 120 秒。
    ///
    /// # Errors
    /// HTTP 客户端或 TLS 配置非法时返回错误。
    pub fn new(config: McpServerConfig) -> Result<Self, BaseError> {
        let raw = std::env::var("openjiuwen.mcp.http.stream-read-timeout-seconds").ok();
        let idle = stream_idle_timeout(raw.as_deref());
        Ok(Self::with_wire(Wire::new(&config)?, idle, config))
    }

    /// 复用宿主的 HTTP 客户端，指定两次读取之间的最长空闲时间。
    pub fn with_wire(
        wire: impl McpHttpWire + 'static,
        stream_read_timeout: Duration,
        config: McpServerConfig,
    ) -> Self {
        Self {
            wire: Arc::new(wire),
            stream_read_timeout,
            config,
            session_id: None,
            version: "2025-06-18".into(),
            closed: false,
            mode: Mode::Streamable,
        }
    }

    pub(super) fn enable_sse(&mut self) {
        self.mode = Mode::AwaitEndpoint;
    }

    /// 返回握手时可接受的 MCP 协议版本。
    pub fn protocol_versions() -> [&'static str; 4] {
        ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"]
    }
    fn request(
        &self,
        method: reqwest::Method,
        timeout: Option<Duration>,
    ) -> Result<reqwest::Request, BaseError> {
        use reqwest::header::HeaderValue;

        let url = with_auth_query(&self.config.server_path, &self.config.auth_query_params);
        let mut request =
            McpDynamicAuthRequestCustomizer::new(&self.config).request(method, &url)?;
        *request.timeout_mut() = timeout;
        let headers = request.headers_mut();
        headers.insert(
            "MCP-Protocol-Version",
            HeaderValue::from_str(&self.version)
                .map_err(|_| protocol_error("invalid MCP protocol version"))?,
        );
        if let Some(id) = &self.session_id {
            let mut header =
                HeaderValue::from_str(id).map_err(|_| protocol_error("invalid MCP session ID"))?;
            header.set_sensitive(true);
            headers.insert("Mcp-Session-Id", header);
        }
        Ok(request)
    }

    fn build_post_request(
        &self,
        message: &Value,
        timeout: Option<Duration>,
    ) -> Result<reqwest::Request, BaseError> {
        use reqwest::header::HeaderValue;

        let mut request = self.request(reqwest::Method::POST, timeout)?;
        let headers = request.headers_mut();
        headers.insert(
            "Accept",
            HeaderValue::from_static("application/json, text/event-stream"),
        );
        headers.insert("Cache-Control", HeaderValue::from_static("no-cache"));
        headers.insert("Content-Type", HeaderValue::from_static("application/json"));
        *request.body_mut() = Some(message.to_string().into());
        Ok(request)
    }

    /// 完成协商并保存服务端的会话标识，后续调用沿用该标识。
    pub(crate) async fn initialize(&mut self, timeout: Option<Duration>) -> Result<(), BaseError> {
        if matches!(self.mode, Mode::AwaitEndpoint) {
            let stream = SseSession::open(
                self.wire.as_ref(),
                &self.config,
                timeout.unwrap_or(self.stream_read_timeout),
                self.stream_read_timeout,
            )
            .await?;
            self.mode = match stream {
                Some(session) => Mode::EventStream(Arc::new(session)),
                None => Mode::Streamable,
            };
        }
        let response = self
            .send_custom_request(
                "initialize",
                json!({
                    "protocolVersion":"2025-06-18",
                    "capabilities":{"tasks":{"requests":{"tools":{"call":{}}}}},
                    "clientInfo":{"name":"OpenJiuwen","version":"1"}
                }),
                timeout,
            )
            .await?;
        if let Some(version) = response["protocolVersion"].as_str() {
            if !Self::protocol_versions().contains(&version) {
                return Err(protocol_error("unsupported MCP protocol version"));
            }
            self.version = version.to_string();
        }
        self.send_message(
            &json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}}),
            timeout,
            |_| {},
        )
        .await
    }

    /// 只在所有调用已退出之后关闭服务器会话。无状态服务无需 DELETE。
    pub(crate) async fn close_gracefully(&mut self) {
        self.closed = true;
        self.mode = Mode::Streamable;
        if self.session_id.is_some() {
            let limit = Duration::from_secs(3);
            if let Ok(request) = self.request(reqwest::Method::DELETE, Some(limit)) {
                let _ = tokio::time::timeout(limit, self.wire.execute(request)).await;
            }
            self.session_id = None;
        }
    }

    /// 发送一条 JSON-RPC 消息，按到达顺序向回调交付数据帧，通知可以没有响应。
    ///
    /// # Errors
    /// 已关闭的连接、请求构造失败、传输错误或解码错误会中断交付。
    pub async fn send_message(
        &mut self,
        message: &Value,
        timeout: Option<Duration>,
        mut deliver: impl FnMut(Value),
    ) -> Result<(), BaseError> {
        self.send_message_until(message, timeout, |msg| {
            deliver(msg);
            false
        })
        .await
    }

    async fn send_message_until(
        &mut self,
        message: &Value,
        timeout: Option<Duration>,
        deliver: impl FnMut(Value) -> bool,
    ) -> Result<(), BaseError> {
        let operation = self.exchange(message, timeout, deliver);
        if let Some(limit) = timeout {
            tokio::time::timeout(limit, operation)
                .await
                .map_err(|_| connection_failure("MCP request timeout".into()))?
        } else {
            operation.await
        }
    }

    async fn exchange(
        &mut self,
        message: &Value,
        timeout: Option<Duration>,
        mut deliver: impl FnMut(Value) -> bool,
    ) -> Result<(), BaseError> {
        if self.closed {
            return Err(protocol_error("MCP transport session closed"));
        }
        if let Mode::EventStream(session) = &self.mode {
            let response = session
                .send(
                    self.wire.as_ref(),
                    &self.config,
                    message,
                    timeout.unwrap_or(self.stream_read_timeout),
                )
                .await?;
            if let Some(value) = response {
                deliver(value);
            }
            return Ok(());
        }
        let request = self.build_post_request(message, timeout)?;
        let response = self
            .wire
            .execute(request)
            .await
            .map_err(connection_failure)?;
        let status = response.status.as_u16();
        if let Err(error) = StreamException::check_response(status) {
            if matches!(error.status(), 400 | 404) {
                self.session_id = None;
                return Err(protocol_error("MCP session with server terminated"));
            }
            return Err(protocol_error(error.to_string()));
        }
        if let Some(id) = response
            .headers
            .get("Mcp-Session-Id")
            .and_then(|v| v.to_str().ok())
            .filter(|s| !s.trim().is_empty())
        {
            self.session_id = Some(id.to_string());
        }
        if status == 202 || status == 204 {
            return Ok(());
        }
        let sse = response
            .headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.to_ascii_lowercase().contains("text/event-stream"));
        let mut assembler = Sse::default();
        let mut buf = Vec::new();
        let mut mode = sse.then_some(true);
        let mut inbound = |raw: &str| -> Result<bool, String> {
            if raw.trim().is_empty() {
                return Ok(false);
            }
            Ok(deliver(Value::Object(
                mcp_object_map_type_reference::decode(raw).map_err(|e| e.to_string())?,
            )))
        };
        let done = response
            .execute_until(self.stream_read_timeout, |chunk| {
                if buf.len() + assembler.pending() + chunk.len() > 4 * 1024 * 1024 {
                    return Err("MCP response exceeds limit".to_owned());
                }
                buf.extend_from_slice(chunk);
                if mode.is_none() {
                    mode = detect_sse_or_json(&buf)
                }
                if mode == Some(true) {
                    for frame in assembler.append(&buf).map_err(|e| e.to_string())? {
                        if inbound(&frame)? {
                            return Ok(true);
                        }
                    }
                    buf.clear();
                }
                Ok(false)
            })
            .await
            .map_err(|e| {
                if std::error::Error::source(&e).is_some() {
                    connection_failure(e.to_string())
                } else {
                    protocol_error(e.to_string())
                }
            })?;
        if done {
            return Ok(());
        }
        if mode == Some(true) {
            for frame in assembler
                .finish()
                .map_err(|e| protocol_error(e.to_string()))?
            {
                if inbound(&frame).map_err(protocol_error)? {
                    break;
                }
            }
        } else {
            inbound(std::str::from_utf8(&buf).map_err(|e| protocol_error(e.to_string()))?)
                .map_err(protocol_error)?;
        }
        Ok(())
    }
    /// 发送自定义 RPC 并在收到匹配的结果时结束。空结果按空对象处理。
    ///
    /// # Errors
    /// 服务器报告错误、缺少匹配响应或结果并非对象时返回协议错误，网络错误保留连接失败原因。
    pub async fn send_custom_request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Option<Duration>,
    ) -> Result<Value, BaseError> {
        let id = format!(
            "custom-{}",
            CUSTOM_REQUEST_IDS.fetch_add(1, Ordering::Relaxed)
        );
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let mut matched = None;
        self.send_message_until(&request, timeout, |msg| {
            if msg["id"] != id || (msg.get("result").is_none() && msg.get("error").is_none()) {
                return false;
            }
            matched = Some(msg);
            true
        })
        .await?;
        let Some(msg) = matched else {
            return Err(protocol_error(format!(
                "No matching MCP response for method={method}"
            )));
        };
        if !msg["error"].is_null() {
            return Err(protocol_error(format!(
                "MCP {method} error {}: {}",
                msg["error"]["code"], msg["error"]["message"]
            )));
        }
        if msg["result"].is_null() {
            return Ok(json!({}));
        }
        mcp_protocol_map_type_reference::convert(msg["result"].clone())
            .map(Value::Object)
            .map_err(|e| protocol_error(e.to_string()))
    }
}

fn protocol_error(message: impl Into<String>) -> BaseError {
    build_error(StatusCode::ToolMcpExecutionError, message.into())
}
fn connection_failure(message: String) -> BaseError {
    build_error_with_cause(
        StatusCode::ToolMcpExecutionError,
        message.clone(),
        std::io::Error::other(message),
    )
}

fn detect_sse_or_json(bytes: &[u8]) -> Option<bool> {
    let b = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|i| &bytes[i..])?;
    if matches!(b[0], b'{' | b'[') {
        return Some(false);
    }
    for prefix in ["data:", "event:", "id:", "retry:", ":"] {
        if b.get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix.as_bytes()))
        {
            return Some(true);
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sniff_partial_prefix() {
        assert_eq!(detect_sse_or_json(b" da"), None);
        assert_eq!(detect_sse_or_json(b" data:"), Some(true));
        assert_eq!(detect_sse_or_json(b" \n {"), Some(false));
    }

    #[tokio::test]
    async fn custom_response_does_not_wait_for_stream_eof() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = serde_json::from_value(json!({"server_id":"s","server_name":"loopback",
            "server_path":format!("http://{}/rpc",listener.local_addr().unwrap())}))
        .unwrap();
        let mut transport = WireBackedMcpClientTransport::new(config).unwrap();
        let (finish, hold) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let req = loop {
                assert_ne!(socket.read_buf(&mut buf).await.unwrap(), 0);
                if let Some(i) = buf.windows(4).position(|x| x == b"\r\n\r\n") {
                    if let Ok(v) = serde_json::from_slice::<Value>(&buf[i + 4..]) {
                        break v;
                    }
                }
            };
            let reply = json!({"jsonrpc":"2.0","id":req["id"],"result":{"ok":true}});
            let frames=format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nMcp-Session-Id: abc\r\n\r\ndata: {{\"id\":\"other\",\"result\":{{}}}}\n\ndata: {reply}\n\n");
            socket.write_all(frames.as_bytes()).await.unwrap();
            let _ = hold.await;
        });
        let result = transport
            .send_custom_request("info", json!({}), Some(Duration::from_secs(3)))
            .await;
        let _ = finish.send(());
        server.await.unwrap();
        assert_eq!(result.unwrap(), json!({"ok":true}));
        assert_eq!(transport.session_id.as_deref(), Some("abc"));
    }
}
#[cfg(test)]
#[tokio::test]
async fn sdk_transport_enforces_configured_read_idle_while_request_is_live() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config: McpServerConfig =
        serde_json::from_value(json!({"server_id":"s","server_name":"idle",
        "server_path":format!("http://{}/rpc",listener.local_addr().unwrap())}))
        .unwrap();
    let wire = Wire::new(&config).unwrap();
    let mut transport =
        WireBackedMcpClientTransport::with_wire(wire, Duration::from_millis(30), config);
    let (finish, hold) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 4096];
        socket.read(&mut buf).await.unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n: keepalive\n\n")
            .await
            .unwrap();
        let _ = hold.await;
    });
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        transport.send_custom_request("info", json!({}), Some(Duration::from_secs(10))),
    )
    .await;
    let _ = finish.send(());
    server.await.unwrap();
    assert_eq!(
        result.unwrap().unwrap_err().message(),
        "MCP stream idle timeout"
    );
}

#[test]
fn stream_idle_respects_the_configured_positive_seconds() {
    assert_eq!(stream_idle_timeout(Some("13")), Duration::from_secs(13));
    for invalid in [None, Some("0"), Some("-1"), Some("invalid")] {
        assert_eq!(stream_idle_timeout(invalid), DEFAULT_IDLE);
    }
}
