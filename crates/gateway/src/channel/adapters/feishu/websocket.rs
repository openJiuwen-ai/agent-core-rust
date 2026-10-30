//! Feishu's credential-discovered protobuf WebSocket transport (pbbp2).
//! No detached heartbeat/reconnect task: the Adapter's single run future owns all IO.
use super::{EventReceiver, FeishuAdapter};
use crate::{Error, Result};
use futures::{SinkExt, StreamExt};
use openjiuwen_core::agents::runtime::Cancellation;
use prost::Message;
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashMap, time::Duration};
use tokio::{net::TcpStream, sync::oneshot, time::Instant};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Message as WsMessage},
    MaybeTlsStream, WebSocketStream,
};

const MAX_PAYLOAD: usize = 1024 * 1024;
const MAX_ASSEMBLIES: usize = 64;
const MAX_FRAGMENTS: usize = 64;
const CACHE_BYTES: usize = 4 * MAX_PAYLOAD;
const FRAGMENT_TTL: Duration = Duration::from_secs(300);
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Clone, PartialEq, Message)]
struct Header {
    #[prost(string, required, tag = "1")]
    key: String,
    #[prost(string, required, tag = "2")]
    value: String,
}
#[derive(Clone, PartialEq, Message)]
struct Frame {
    #[prost(uint64, required, tag = "1")]
    seq_id: u64,
    #[prost(uint64, required, tag = "2")]
    log_id: u64,
    #[prost(int32, required, tag = "3")]
    service: i32,
    #[prost(int32, required, tag = "4")]
    method: i32,
    #[prost(message, repeated, tag = "5")]
    headers: Vec<Header>,
    #[prost(string, optional, tag = "6")]
    payload_encoding: Option<String>,
    #[prost(string, optional, tag = "7")]
    payload_type: Option<String>,
    #[prost(bytes = "vec", optional, tag = "8")]
    payload: Option<Vec<u8>>,
    #[prost(string, optional, tag = "9")]
    log_id_new: Option<String>,
}
impl Frame {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.key == name)
            .map(|h| h.value.as_str())
    }
    fn ping(service: i32, seq_id: u64) -> Self {
        Self {
            seq_id,
            service,
            method: 0,
            headers: vec![Header {
                key: "type".into(),
                value: "ping".into(),
            }],
            ..Default::default()
        }
    }
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ClientConfig {
    ping_interval: Option<u64>,
    reconnect_interval: Option<u64>,
}
impl ClientConfig {
    fn ping_seconds(&self) -> u64 {
        self.ping_interval.unwrap_or(120).clamp(1, 300)
    }
}
#[derive(Deserialize)]
struct EndpointResponse {
    code: i64,
    data: Option<Endpoint>,
}
#[derive(Deserialize)]
struct Endpoint {
    #[serde(rename = "URL")]
    url: String,
    #[serde(rename = "ClientConfig", default)]
    config: ClientConfig,
}
struct Assembly {
    parts: Vec<Option<Vec<u8>>>,
    bytes: usize,
    started: Instant,
    kind: String,
    service: i32,
}
#[derive(Default)]
struct Fragments(HashMap<String, Assembly>);
impl Fragments {
    fn collect(&mut self, frame: &Frame) -> Result<Option<Vec<u8>>> {
        self.0.retain(|_, a| a.started.elapsed() < FRAGMENT_TTL);
        let number = |name: &str, default: usize| -> Result<usize> {
            frame
                .header(name)
                .map(|s| {
                    s.parse::<usize>()
                        .map_err(|_| Error::Invalid("invalid WebSocket fragment number".into()))
                })
                .unwrap_or(Ok(default))
        };
        let count = number("sum", 1)?;
        let index = number("seq", 0)?;
        let payload = frame.payload.as_deref().unwrap_or_default();
        if count == 0 || count > MAX_FRAGMENTS || index >= count || payload.len() > MAX_PAYLOAD {
            return Err(Error::Invalid("WebSocket fragment bounds exceeded".into()));
        }
        if count == 1 {
            return Ok(Some(payload.to_vec()));
        }
        let id = frame
            .header("message_id")
            .filter(|s| !s.is_empty() && s.len() <= 512)
            .ok_or_else(|| Error::Invalid("fragment message_id missing".into()))?;
        if !self.0.contains_key(id) && self.0.len() >= MAX_ASSEMBLIES {
            return Err(Error::Service("WebSocket fragment cache full".into()));
        }
        let total: usize = self.0.values().map(|a| a.bytes).sum();
        let assembly = self.0.entry(id.to_owned()).or_insert_with(|| Assembly {
            parts: vec![None; count],
            bytes: 0,
            started: Instant::now(),
            kind: frame.header("type").unwrap_or("").into(),
            service: frame.service,
        });
        if assembly.parts.len() != count
            || assembly.kind != frame.header("type").unwrap_or("")
            || assembly.service != frame.service
        {
            return Err(Error::Invalid("conflicting WebSocket fragments".into()));
        }
        if let Some(old) = &assembly.parts[index] {
            if old != payload {
                return Err(Error::Invalid("fragment replay changed payload".into()));
            }
        } else {
            if assembly.bytes + payload.len() > MAX_PAYLOAD || total + payload.len() > CACHE_BYTES {
                return Err(Error::Invalid(
                    "WebSocket assembled payload too large".into(),
                ));
            }
            assembly.bytes += payload.len();
            assembly.parts[index] = Some(payload.to_vec());
        }
        if assembly.parts.iter().any(Option::is_none) {
            return Ok(None);
        }
        let result = assembly
            .parts
            .iter()
            .flat_map(|p| p.as_deref().unwrap_or_default())
            .copied()
            .collect();
        self.0.remove(id);
        Ok(Some(result))
    }
}

fn io_error() -> Error {
    Error::Service("Feishu WebSocket transport unavailable".into())
}
async fn send(socket: &mut Socket, message: WsMessage, stop: &Cancellation) -> Result<()> {
    tokio::select! {
        biased;
        _ = stop.cancelled() => Err(io_error()),
        result = tokio::time::timeout(Duration::from_secs(5), socket.send(message)) =>
            result.map_err(|_| io_error())?.map_err(|_| io_error()),
    }
}
impl FeishuAdapter {
    async fn connect_websocket(&self) -> Result<(Socket, i32, ClientConfig)> {
        let response = self
            .client
            .post(format!(
                "{}/callback/ws/endpoint",
                self.config.api_base.trim_end_matches('/')
            ))
            .header("locale", "zh")
            .json(&json!({"AppID":self.config.app_id, "AppSecret":self.config.app_secret}))
            .send()
            .await
            .map_err(|_| io_error())?;
        if matches!(response.status().as_u16(), 401 | 403) {
            return Err(Error::Denied(
                "Feishu WebSocket credentials rejected".into(),
            ));
        }
        if !response.status().is_success() {
            return Err(io_error());
        }
        let endpoint: EndpointResponse = response.json().await.map_err(|_| io_error())?;
        if endpoint.code != 0 {
            return Err(Error::Denied(format!(
                "Feishu WebSocket endpoint rejected credentials/configuration (code {})",
                endpoint.code
            )));
        }
        let endpoint = endpoint.data.ok_or_else(io_error)?;
        let url = reqwest::Url::parse(&endpoint.url)
            .map_err(|_| Error::Invalid("invalid discovered WebSocket endpoint".into()))?;
        let api = reqwest::Url::parse(&self.config.api_base).map_err(|_| io_error())?;
        let loopback =
            |u: &reqwest::Url| matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if (url.scheme() != "wss" && !(url.scheme() == "ws" && loopback(&url) && loopback(&api)))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::Invalid(
                "discovered endpoint must be WSS (WS loopback only for local tests)".into(),
            ));
        }
        let service = url
            .query_pairs()
            .find(|(k, _)| k == "service_id")
            .and_then(|(_, v)| v.parse::<i32>().ok())
            .filter(|v| *v > 0)
            .ok_or_else(|| Error::Invalid("WebSocket endpoint missing service_id".into()))?;
        let limits = WebSocketConfig::default()
            .max_message_size(Some(MAX_PAYLOAD))
            .max_frame_size(Some(MAX_PAYLOAD));
        // Never log this URL: its query carries a temporary connection credential.
        let (socket, _) = connect_async_with_config(endpoint.url.as_str(), Some(limits), false)
            .await
            .map_err(|_| io_error())?;
        Ok((socket, service, endpoint.config))
    }
    pub(super) async fn run_websocket(
        &self,
        receiver: EventReceiver,
        stop: Cancellation,
        ready: oneshot::Sender<()>,
    ) -> Result<()> {
        let mut ready = Some(ready);
        let mut delay = 1;
        loop {
            let connected = tokio::select! {
                biased;
                _ = stop.cancelled() => return Ok(()),
                result = self.connect_websocket() => result,
            };
            match connected {
                Err(e @ (Error::Denied(_) | Error::Invalid(_))) => return Err(e),
                Err(_) => {}
                Ok((mut socket, service, config)) => {
                    let established = Instant::now();
                    let initial = send(
                        &mut socket,
                        WsMessage::Binary(Frame::ping(service, 1).encode_to_vec().into()),
                        &stop,
                    )
                    .await;
                    if initial.is_ok() {
                        println!("Feishu WebSocket connected; awaiting heartbeat confirmation.");
                        let result = run_socket(
                            &mut socket,
                            service,
                            config.ping_seconds(),
                            &receiver,
                            &stop,
                            &mut ready,
                        )
                        .await;
                        if let Err(error) = result {
                            // run_socket errors contain fixed diagnostics only, never URLs or payloads.
                            eprintln!("Feishu WebSocket session ended: {error}");
                        }
                    }
                    // Close is bounded even if the remote peer stops reading.
                    let _ = tokio::time::timeout(Duration::from_secs(1), socket.close(None)).await;
                    if established.elapsed() >= Duration::from_secs(30) {
                        delay = 1;
                    }
                    if let Some(seconds) = config.reconnect_interval {
                        delay = delay.max(seconds.clamp(1, 30));
                    }
                }
            }
            if stop.is_cancelled() {
                return Ok(());
            }
            eprintln!("Feishu WebSocket disconnected; reconnecting with backoff.");
            let jitter = u64::from(uuid::Uuid::new_v4().as_bytes()[0]);
            tokio::select! {
                biased;
                _ = stop.cancelled() => return Ok(()),
                _ = tokio::time::sleep(Duration::from_millis(delay * 1000 + jitter)) => {},
            }
            delay = (delay * 2).min(30);
        }
    }
}

async fn run_socket(
    socket: &mut Socket,
    service: i32,
    mut ping_seconds: u64,
    receiver: &EventReceiver,
    stop: &Cancellation,
    ready: &mut Option<oneshot::Sender<()>>,
) -> Result<()> {
    let mut fragments = Fragments::default();
    let mut last_received = Instant::now();
    let mut next_ping = Instant::now() + Duration::from_secs(ping_seconds);
    let mut seq = 1_u64;
    loop {
        let deadline = last_received + Duration::from_secs(ping_seconds * 2 + 1);
        tokio::select! {
            biased;
            _ = stop.cancelled() => return Ok(()),
            _ = tokio::time::sleep_until(deadline) => return Err(Error::Service("Feishu WebSocket heartbeat timed out".into())),
            _ = tokio::time::sleep_until(next_ping) => {
                seq = seq.wrapping_add(1);
                send(socket, WsMessage::Binary(Frame::ping(service, seq).encode_to_vec().into()), stop).await?;
                next_ping = Instant::now() + Duration::from_secs(ping_seconds);
                fragments.0.retain(|_, a| a.started.elapsed() < FRAGMENT_TTL);
            },
            message = socket.next() => {
                let raw = match message {
                    Some(Ok(WsMessage::Binary(data))) => data,
                    Some(Ok(WsMessage::Ping(data))) => {
                        send(socket, WsMessage::Pong(data), stop).await?;
                        continue;
                    },
                    Some(Ok(WsMessage::Pong(_))) => continue,
                    _ => return Err(io_error()),
                };
                let mut frame = Frame::decode(raw.as_ref())
                    .map_err(|_| Error::Invalid("invalid WebSocket protobuf frame".into()))?;
                if frame.service != service { return Err(Error::Denied("WebSocket service mismatch".into())); }
                if frame.method == 0 {
                    if frame.header("type") == Some("pong") {
                        last_received = Instant::now();
                        println!("Feishu WebSocket heartbeat received.");
                        if let Some(ready) = ready.take() {
                            println!("Feishu WebSocket heartbeat confirmed.");
                            let _ = ready.send(());
                        }
                        if let Some(payload) = &frame.payload {
                            if let Ok(config) = serde_json::from_slice::<ClientConfig>(payload) {
                                if config.ping_interval.is_some() {
                                    ping_seconds = config.ping_seconds();
                                    next_ping = Instant::now() + Duration::from_secs(ping_seconds);
                                }
                            }
                        }
                    }
                    continue;
                }
                if frame.method != 1 { return Err(Error::Invalid("unknown WebSocket frame method".into())); }
                if frame.payload_encoding.as_deref().is_some_and(|s| !s.is_empty()) {
                    return Err(Error::Invalid("unsupported WebSocket payload encoding".into()));
                }
                last_received = Instant::now();
                let started = Instant::now();
                let Some(payload) = fragments.collect(&frame)? else { continue; };
                let result = if frame.header("type") == Some("event") {
                    match serde_json::from_slice(&payload) {
                        Ok(value) => receiver.accept(value).await,
                        Err(e) => Err(Error::Json(e)),
                    }
                } else { Ok(()) };
                if let Err(error) = &result {
                    // Parser / persistence errors contain no event body or transport credentials.
                    eprintln!("Feishu WebSocket event rejected: {error}");
                }
                let code = match result {
                    Ok(()) => 200,
                    Err(Error::Denied(_)) => {
                        // Feishu treats non-200 as a delivery failure and may retry
                        // much later, including after authorization has changed.
                        // A deliberate business rejection is terminal: consume the
                        // event without creating work, while retaining the log above.
                        println!("Feishu WebSocket permanent rejection acknowledged; no work accepted.");
                        200
                    },
                    // Invalid/Conflict may also originate from Store capacity
                    // or revision limits, so never consume them as success.
                    Err(Error::Invalid(_) | Error::Conflict(_) | Error::Json(_)) => 400,
                    Err(_) => 500,
                };
                // Successful work is ACKed only after durable accept. Permanent
                // rejections are consumed; transient commit failures still NACK.
                // Retried accepted work uses the persisted event key.
                frame.payload = Some(serde_json::to_vec(&json!({"code":code,"headers":{},"data":[]}))?);
                frame.headers.retain(|h| h.key != "biz_rt");
                frame.headers.push(Header { key: "biz_rt".into(), value: started.elapsed().as_millis().to_string() });
                send(socket, WsMessage::Binary(frame.encode_to_vec().into()), stop).await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ping_encodes_required_proto2_zero_fields() {
        // Official pbbp2 schema: LogID and CONTROL method are required, even zero.
        assert_eq!(
            Frame::ping(1, 1).encode_to_vec(),
            b"\x08\x01\x10\x00\x18\x01\x20\x00\x2a\x0c\x0a\x04type\x12\x04ping"
        );
    }
    fn fragment(id: &str, count: usize, index: usize, body: &[u8]) -> Frame {
        Frame {
            service: 1,
            method: 1,
            payload: Some(body.to_vec()),
            headers: vec![
                Header {
                    key: "message_id".into(),
                    value: id.into(),
                },
                Header {
                    key: "sum".into(),
                    value: count.to_string(),
                },
                Header {
                    key: "seq".into(),
                    value: index.to_string(),
                },
            ],
            ..Default::default()
        }
    }
    #[test]
    fn fragment_reassembly_is_bounded_and_rejects_conflicting_replays() {
        let mut cache = Fragments::default();
        assert_eq!(
            cache.collect(&fragment("one", 2, 1, b"world")).unwrap(),
            None
        );
        assert_eq!(
            cache.collect(&fragment("one", 2, 1, b"world")).unwrap(),
            None
        );
        assert!(cache.collect(&fragment("one", 2, 1, b"changed")).is_err());
        assert_eq!(
            cache.collect(&fragment("one", 2, 0, b"hello ")).unwrap(),
            Some(b"hello world".to_vec())
        );
        assert!(cache
            .collect(&fragment("huge", usize::MAX, 0, b"x"))
            .is_err());
        assert!(cache.collect(&fragment("bad", 2, 2, b"x")).is_err());
        assert!(cache.collect(&fragment("zero", 0, 0, b"x")).is_err());
        for i in 0..MAX_ASSEMBLIES {
            cache
                .collect(&fragment(&i.to_string(), 2, 0, b"x"))
                .unwrap();
        }
        assert!(cache.collect(&fragment("overflow", 2, 0, b"x")).is_err());
    }
}
