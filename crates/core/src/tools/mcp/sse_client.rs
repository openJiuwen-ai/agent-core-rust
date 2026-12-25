//! MCP SSE 使用一个长期 GET 通道接收响应，POST 地址由服务端的 endpoint 事件给出。
//! 同一连接内按 JSON-RPC id 投递，取消请求只移除对应的等待者。
use super::client::mcp_http_wire::{McpHttpResponse as Response, McpHttpWire};
use reqwest::{header::HeaderValue, Method, StatusCode as HttpStatus};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::oneshot, task::JoinHandle, time::timeout};
use url::Url;

use super::{
    client::{
        mcp_dynamic_auth_request_customizer::McpDynamicAuthRequestCustomizer,
        sdk_transport_support::{parse_http_target, with_auth_query},
    },
    McpServerConfig,
};
use crate::common::{
    exception::{build_error, build_error_with_cause, BaseError, StatusCode},
    sse_decoder::SseDecoder,
};

// Playwright 的 HTTP 适配器保留历史的单请求传输。
pub(super) type SseClient = super::abstract_http_client::AbstractHttpMcpClient;

const MAX_EVENT_BYTES: usize = 4 * 1024 * 1024;
type Pending = HashMap<String, oneshot::Sender<Value>>;
type Inbox = Mutex<Option<Pending>>;

pub(super) struct SseSession {
    endpoint: Url,
    inbox: Arc<Inbox>,
    reader: JoinHandle<()>,
}

impl Drop for SseSession {
    fn drop(&mut self) {
        self.reader.abort();
        self.inbox.lock().unwrap().take();
    }
}

struct PendingRequest<'a> {
    inbox: &'a Inbox,
    id: String,
}

impl Drop for PendingRequest<'_> {
    fn drop(&mut self) {
        if let Some(pending) = self.inbox.lock().unwrap().as_mut() {
            pending.remove(&self.id);
        }
    }
}

fn failure(reason: &str) -> BaseError {
    build_error(StatusCode::ToolMcpExecutionError, reason)
}

fn lost() -> BaseError {
    const REASON: &str = "MCP SSE connection closed";
    build_error_with_cause(
        StatusCode::ToolMcpExecutionError,
        REASON,
        std::io::Error::other(REASON),
    )
}

fn same_origin_endpoint(origin: &Url, route: &str) -> Result<Url, BaseError> {
    let route = route.trim();
    if route.is_empty() {
        return Err(failure("MCP SSE endpoint missing"));
    }
    let url = origin
        .join(route)
        .map_err(|_| failure("Invalid MCP SSE endpoint"))?;
    if url.origin() != origin.origin()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(failure("MCP SSE endpoint must use the server origin"));
    }
    Ok(url)
}

impl SseSession {
    /// GET 明确不受支持时，保留历史仅支持 HTTP POST 的服务器接入方式。
    pub(super) async fn open(
        client: &dyn McpHttpWire,
        config: &McpServerConfig,
        handshake: Duration,
        idle: Duration,
    ) -> Result<Option<Self>, BaseError> {
        timeout(handshake, Self::negotiate(client, config, idle))
            .await
            .map_err(|_| lost())?
    }

    async fn negotiate(
        client: &dyn McpHttpWire,
        config: &McpServerConfig,
        idle: Duration,
    ) -> Result<Option<Self>, BaseError> {
        let target = parse_http_target(&config.server_path).map_err(|e| failure(&e))?;
        let base = Url::parse(&target.base_uri).map_err(|_| failure("Invalid MCP SSE origin"))?;
        let url = same_origin_endpoint(&base, &format!("./{}", target.endpoint))?;
        let url = with_auth_query(url.as_str(), &config.auth_query_params);
        let mut get = McpDynamicAuthRequestCustomizer::new(config).request(Method::GET, &url)?;
        get.headers_mut()
            .insert("Accept", HeaderValue::from_static("text/event-stream"));
        get.headers_mut()
            .insert("Cache-Control", HeaderValue::from_static("no-cache"));
        let origin = get.url().clone();
        let mut response = client.execute(get).await.map_err(|_| lost())?;
        if matches!(
            response.status,
            HttpStatus::METHOD_NOT_ALLOWED | HttpStatus::NOT_IMPLEMENTED
        ) {
            return Ok(None);
        }
        if !response.status.is_success() {
            return Err(failure(&format!("MCP SSE GET status {}", response.status)));
        }
        let mut decoder = SseDecoder::default();
        let endpoint = loop {
            let chunk = response
                .chunk()
                .await
                .map_err(|_| lost())?
                .ok_or_else(lost)?;
            if decoder.pending() + chunk.len() > MAX_EVENT_BYTES {
                return Err(failure("MCP SSE handshake exceeds limit"));
            }
            let events = decoder
                .append_events(&chunk)
                .map_err(|_| failure("Invalid MCP SSE event"))?;
            if let Some((_, route)) = events.into_iter().find(|(name, _)| name == "endpoint") {
                break same_origin_endpoint(&origin, &route)?;
            }
        };
        let inbox = Arc::new(Mutex::new(Some(Pending::new())));
        let queue = inbox.clone();
        let reader = tokio::spawn(async move {
            Self::read(response, idle, decoder, &queue).await;
            queue.lock().unwrap().take();
        });
        Ok(Some(Self {
            endpoint,
            inbox,
            reader,
        }))
    }

    async fn read(mut response: Response, idle: Duration, mut decoder: SseDecoder, inbox: &Inbox) {
        while let Ok(Ok(Some(chunk))) = timeout(idle, response.chunk()).await {
            if decoder.pending() + chunk.len() > MAX_EVENT_BYTES {
                return;
            }
            let Ok(frames) = decoder.append(&chunk) else {
                return;
            };
            for frame in frames {
                if !Self::deliver(inbox, &frame) {
                    return;
                }
            }
        }
        if let Ok(frames) = decoder.finish() {
            for frame in frames {
                Self::deliver(inbox, &frame);
            }
        }
    }

    fn deliver(inbox: &Inbox, frame: &str) -> bool {
        if frame.trim().is_empty() {
            return true;
        }
        let Ok(msg) = serde_json::from_str::<Value>(frame) else {
            return false;
        };
        let Some(id) = msg.get("id") else {
            return true;
        };
        if msg.get("result").is_none() && msg.get("error").is_none() {
            return true;
        }
        let Some(waiter) = inbox
            .lock()
            .unwrap()
            .as_mut()
            .and_then(|m| m.remove(&id.to_string()))
        else {
            return true;
        };
        let _ = waiter.send(msg);
        true
    }

    pub(super) async fn send(
        &self,
        client: &dyn McpHttpWire,
        config: &McpServerConfig,
        message: &Value,
        deadline: Duration,
    ) -> Result<Option<Value>, BaseError> {
        timeout(deadline, self.send_and_wait(client, config, message))
            .await
            .map_err(|_| lost())?
    }

    async fn send_and_wait(
        &self,
        client: &dyn McpHttpWire,
        config: &McpServerConfig,
        message: &Value,
    ) -> Result<Option<Value>, BaseError> {
        // 先登记再发出 POST，响应可能先于 HTTP 202 到达。
        let wait = {
            let mut inbox = self.inbox.lock().unwrap();
            let pending = inbox.as_mut().ok_or_else(lost)?;
            if let Some(id) = message.get("id") {
                let id = id.to_string();
                if pending.contains_key(&id) {
                    return Err(failure("duplicate MCP SSE request id"));
                }
                let (tx, rx) = oneshot::channel();
                pending.insert(id.clone(), tx);
                Some((
                    PendingRequest {
                        inbox: &self.inbox,
                        id,
                    },
                    rx,
                ))
            } else {
                None
            }
        };
        let url = with_auth_query(self.endpoint.as_str(), &config.auth_query_params);
        let mut post = McpDynamicAuthRequestCustomizer::new(config).request(Method::POST, &url)?;
        post.headers_mut()
            .insert("Content-Type", HeaderValue::from_static("application/json"));
        *post.body_mut() = Some(message.to_string().into());
        let response = client.execute(post).await.map_err(|_| lost())?;
        if matches!(response.status, HttpStatus::NOT_FOUND | HttpStatus::GONE) {
            return Err(lost());
        }
        if !response.status.is_success() {
            return Err(failure(&format!("MCP SSE POST status {}", response.status)));
        }
        drop(response);
        match wait {
            Some((_registration, rx)) => rx.await.map(Some).map_err(|_| lost()),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::McpClient;
    use super::*;

    #[test]
    fn endpoint_must_not_forward_auth_to_a_different_origin() {
        let origin = Url::parse("https://host.test/a/sse?token=test").unwrap();
        for invalid in [
            "",
            "//other.test/b",
            "https://host.test:8443/b",
            "http://host.test",
            "https://user@host.test/b",
            "post#x",
        ] {
            assert!(same_origin_endpoint(&origin, invalid).is_err());
        }
        let target = same_origin_endpoint(&origin, "message?sid=7").unwrap();
        assert_eq!(target.as_str(), "https://host.test/a/message?sid=7");
    }

    fn sample_cfg(path: &str) -> McpServerConfig {
        McpServerConfig {
            server_id: "s".into(),
            server_name: "n".into(),
            server_path: path.into(),
            client_type: "sse".into(),
            params: Default::default(),
            auth_headers: Default::default(),
            auth_query_params: Default::default(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    #[test]
    fn sse_client_constructs_and_reports_server_path() {
        let c = SseClient::new(sample_cfg("http://x/mcp"));
        assert_eq!(c.server_path(), "http://x/mcp");
    }

    #[tokio::test]
    async fn sse_client_disconnect_without_connect_returns_true() {
        // Base disconnect just flips the connected flag — must succeed even
        // without a prior connect (mirrors java's lenient disconnect).
        let c = SseClient::new(sample_cfg("http://x/mcp"));
        let r = c.disconnect(-1.0).await;
        assert!(r.is_ok());
        assert!(r.unwrap());
    }
}
