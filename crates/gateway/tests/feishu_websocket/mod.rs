//! Local Feishu protocol peer; verifies real socket IO and real durable Channel/Core.
use super::*;
use axum::{routing::post, Json, Router};
use futures::{SinkExt, StreamExt};
use openjiuwen_gateway::feishu::{
    FeishuAdapter, FeishuConfig, FeishuPairing, FeishuPairingRecord, FeishuReceiveMode,
};
use prost::Message;
use tokio::{
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};
use tokio_tungstenite::{accept_async, tungstenite::Message as WsMessage, WebSocketStream};

// Protocol fixture independently models the documented pbbp2 fields.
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
    #[prost(bytes = "vec", optional, tag = "8")]
    payload: Option<Vec<u8>>,
}
type Peer = WebSocketStream<TcpStream>;
#[test]
fn websocket_is_default_and_webhook_requires_explicit_authentication() {
    let mut cfg = FeishuConfig::new("app", "secret");
    assert_eq!(cfg.receive_mode, FeishuReceiveMode::WebSocket);
    assert!(FeishuAdapter::new(cfg.clone(), Arc::new(SystemClock)).is_ok());
    cfg.receive_mode = FeishuReceiveMode::Webhook;
    assert!(FeishuAdapter::new(cfg.clone(), Arc::new(SystemClock)).is_err());
    cfg.verification_token = "token".into();
    assert!(FeishuAdapter::new(cfg, Arc::new(SystemClock)).is_ok());
}
fn header(key: &str, value: &str) -> Header {
    Header {
        key: key.into(),
        value: value.into(),
    }
}
fn event(id: &str) -> Value {
    json!({
        "header": {"app_id":"app-A","tenant_key":"tenant-A","event_id":id,"event_type":"im.message.receive_v1"},
        "event":{"sender":{"sender_type":"user","sender_id":{"open_id":"ou-42"}},
        "message":{"chat_type":"p2p","message_type":"text","chat_id":"group-7","content":"{\"text\":\"create task\"}"}}
    })
}
fn data(value: &Value) -> Frame {
    Frame {
        seq_id: 7,
        log_id: 99,
        service: 1,
        method: 1,
        headers: vec![
            header("type", "event"),
            header("message_id", "wire-message"),
        ],
        payload: Some(serde_json::to_vec(value).unwrap()),
    }
}
async fn frame(peer: &mut Peer) -> Frame {
    loop {
        match tokio::time::timeout(Duration::from_secs(6), peer.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
        {
            WsMessage::Binary(raw) => return Frame::decode(raw).unwrap(),
            WsMessage::Ping(raw) => peer.send(WsMessage::Pong(raw)).await.unwrap(),
            other => panic!("unexpected frame {other:?}"),
        }
    }
}
async fn acknowledge_ping(peer: &mut Peer, mut ping: Frame) {
    assert_eq!(ping.method, 0);
    assert!(ping
        .headers
        .iter()
        .any(|h| h.key == "type" && h.value == "ping"));
    ping.headers = vec![header("type", "pong")];
    ping.payload = Some(br#"{"PingInterval":1}"#.to_vec());
    peer.send(WsMessage::Binary(ping.encode_to_vec().into()))
        .await
        .unwrap();
}
async fn ack(peer: &mut Peer) -> u64 {
    loop {
        let reply = frame(peer).await;
        if reply.method == 0 {
            acknowledge_ping(peer, reply).await;
            continue;
        }
        return serde_json::from_slice::<Value>(&reply.payload.unwrap()).unwrap()["code"]
            .as_u64()
            .unwrap();
    }
}
async fn push(peer: &mut Peer, value: &Value) -> u64 {
    peer.send(WsMessage::Binary(data(value).encode_to_vec().into()))
        .await
        .unwrap();
    ack(peer).await
}
struct Platform {
    listener: TcpListener,
    http: JoinHandle<()>,
    cfg: FeishuConfig,
    discoveries: Arc<AtomicUsize>,
    sends: Arc<AtomicUsize>,
}
impl Platform {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_url = format!("ws://{}/?service_id=1", listener.local_addr().unwrap());
        let http_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http_addr = http_listener.local_addr().unwrap();
        let discoveries = Arc::new(AtomicUsize::new(0));
        let d = discoveries.clone();
        let sends = Arc::new(AtomicUsize::new(0));
        let sent = sends.clone();
        let routes = Router::new()
            .route("/callback/ws/endpoint", post(move |Json(body): Json<Value>| {
                let url = ws_url.clone(); let d = d.clone();
                async move {
                    assert_eq!(body["AppID"], "app-A");
                    assert_eq!(body["AppSecret"], "fixture-secret");
                    d.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"code":0,"data":{"URL":url,"ClientConfig":{"PingInterval":1,"ReconnectInterval":1}}}))
                }
            }))
            .route("/open-apis/auth/v3/tenant_access_token/internal", post(|| async {
                Json(json!({"code":0,"tenant_access_token":"fixture-token","expire":7200}))
            }))
            .route("/open-apis/im/v1/messages", post(move |Json(body): Json<Value>| {
                let sent = sent.clone();
                async move {
                    assert_eq!(body["receive_id"], "group-7");
                    let n = sent.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"code":0,"data":{"message_id":format!("receipt-{n}")}}))
                }
            }));
        let http = tokio::spawn(async move {
            axum::serve(http_listener, routes).await.unwrap();
        });
        let mut cfg = FeishuConfig::new("app-A", "fixture-secret");
        cfg.instance_id = "bot-A".into();
        cfg.tenant_id = "tenant-A".into();
        cfg.owners.insert("ou-42".into(), "owner".into());
        cfg.api_base = format!("http://{http_addr}");
        Self {
            listener,
            http,
            cfg,
            discoveries,
            sends,
        }
    }
    async fn peer(&self) -> Peer {
        let (stream, _) = tokio::time::timeout(Duration::from_secs(8), self.listener.accept())
            .await
            .unwrap()
            .unwrap();
        let mut peer = accept_async(stream).await.unwrap();
        let ping = frame(&mut peer).await;
        acknowledge_ping(&mut peer, ping).await;
        peer
    }
}
impl Drop for Platform {
    fn drop(&mut self) {
        self.http.abort();
    }
}

#[tokio::test]
async fn websocket_reconnect_fragments_share_webhook_dedup_and_core_execution() {
    let f = Fixture::new();
    let mut platform = Platform::new().await;
    // An occupied HTTP address proves WebSocket mode does not bind it.
    let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
    platform.cfg.listen = occupied.local_addr().unwrap();
    let adapter = Arc::new(FeishuAdapter::new(platform.cfg.clone(), f.clock.clone()).unwrap());
    let mut channel = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
    channel.register("bot-A", adapter.clone()).unwrap();
    let jobs = Arc::new(JobService::new(
        f.store.clone(),
        channel.capabilities(),
        f.core.clone(),
        f.clock.clone(),
    ));
    channel
        .register_run_tool(ScheduleCreateTool::registered(jobs))
        .unwrap();
    let sink = channel.inbound("bot-A").unwrap();
    let stop = Cancellation::default();
    let (ready, rx) = oneshot::channel();
    let cancel = stop.clone();
    let run = tokio::spawn(async move { adapter.run(sink, cancel, ready).await });
    let mut peer = platform.peer().await;
    rx.await.unwrap();
    let value = event("shared-event");
    let mut chunk = data(&value);
    let raw = chunk.payload.take().unwrap();
    let mid = raw.len() / 2;
    chunk
        .headers
        .extend([header("sum", "2"), header("seq", "1")]);
    chunk.payload = Some(raw[mid..].to_vec());
    peer.send(WsMessage::Binary(chunk.encode_to_vec().into()))
        .await
        .unwrap();
    // Incomplete messages cannot be ACKed or persisted.
    assert!(tokio::time::timeout(Duration::from_millis(80), peer.next())
        .await
        .is_err());
    assert!(f.store.snapshot().unwrap().work.is_empty());
    chunk.headers.retain(|h| h.key != "seq");
    chunk.headers.push(header("seq", "0"));
    chunk.payload = Some(raw[..mid].to_vec());
    peer.send(WsMessage::Binary(chunk.encode_to_vec().into()))
        .await
        .unwrap();
    assert_eq!(ack(&mut peer).await, 200);
    let disk: State = serde_json::from_slice(&std::fs::read(f.store.path()).unwrap()).unwrap();
    assert_eq!(disk.work.len(), 1, "success ACK must follow persistence");
    drop(peer); // abrupt disconnect: rediscover and reconnect
    let mut peer = platform.peer().await;
    assert!(platform.discoveries.load(Ordering::SeqCst) >= 2);
    assert_eq!(push(&mut peer, &value).await, 200);
    assert_eq!(f.store.snapshot().unwrap().work.len(), 1);
    let mut changed = value.clone();
    changed["event"]["message"]["content"] = json!("{\"text\":\"different\"}");
    assert_eq!(push(&mut peer, &changed).await, 400);
    for path in [
        "/header/app_id",
        "/header/tenant_key",
        "/event/sender/sender_id/open_id",
    ] {
        let mut bad = event("denied");
        *bad.pointer_mut(path).unwrap() = json!("other");
        // Transport success consumes this permanently rejected delivery; it
        // must not authorize the sender or persist a Run/Job for later execution.
        assert_eq!(push(&mut peer, &bad).await, 200);
    }
    let mut malformed = event("malformed");
    malformed["event"]["message"]["content"] = json!("not json");
    assert_eq!(push(&mut peer, &malformed).await, 400);
    let rejected = f.store.snapshot().unwrap();
    assert_eq!(
        rejected.work.len(),
        1,
        "only the earlier valid event exists"
    );
    assert!(rejected.jobs.is_empty());
    assert!(rejected.deliveries.is_empty());
    assert_eq!(f.business.load(Ordering::SeqCst), 0);
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(2), run)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    drop(peer);
    // Same event via HTTP after switching transports must still be a duplicate.
    let address = TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let mut hook_cfg = platform.cfg.clone();
    hook_cfg.receive_mode = FeishuReceiveMode::Webhook;
    hook_cfg.listen = address;
    hook_cfg.verification_token = "hook-token".into();
    let hook = FeishuAdapter::new(hook_cfg, f.clock.clone()).unwrap();
    let cancel = Cancellation::default();
    let stop_hook = cancel.clone();
    let sink = channel.inbound("bot-A").unwrap();
    let (ready, rx) = oneshot::channel();
    let task = tokio::spawn(async move { hook.run(sink, stop_hook, ready).await });
    rx.await.unwrap();
    let mut value = value;
    value["header"]["token"] = json!("hook-token");
    let response = reqwest::Client::new()
        .post(format!("http://{address}/feishu/events"))
        .json(&value)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(f.store.snapshot().unwrap().work.len(), 1);
    cancel.cancel();
    task.await.unwrap().unwrap();
    // Existing real Core path + same Feishu outbound sender: create then Cron.
    assert!(channel.run_one().await.unwrap());
    assert!(channel.outbox().send_one(FIRE).await.unwrap());
    let cron = CronService::new(
        f.store.clone(),
        f.core.clone(),
        channel.outbox(),
        f.clock.clone(),
        CronConfig::default(),
    )
    .unwrap();
    f.clock.0.store(FIRE, Ordering::SeqCst);
    assert_eq!(cron.tick(FIRE).unwrap().len(), 1);
    assert!(cron.run_one().await.unwrap());
    assert!(channel.outbox().send_one(FIRE).await.unwrap());
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    assert_eq!(platform.sends.load(Ordering::SeqCst), 2);
    assert_eq!(f.store.snapshot().unwrap().work.len(), 2);
}

#[tokio::test]
async fn websocket_pairs_only_nonce_private_chat_and_never_authorizes_unknown_users() {
    let f = Fixture::new();
    let mut platform = Platform::new().await;
    platform.cfg.tenant_id.clear();
    platform.cfg.owners.clear();
    let adapter = Arc::new(FeishuAdapter::new(platform.cfg.clone(), f.clock.clone()).unwrap());
    let stop = Cancellation::default();
    let (ready, _) = oneshot::channel();
    assert!(adapter
        .run(f.channel.inbound("bot-A").unwrap(), stop, ready)
        .await
        .is_err());
    let result = f.dir.path().join("pairing.json");
    let code = "JIUWEN-a-long-one-time-pairing-nonce";
    let pairing = Arc::new(FeishuPairing::new(code.into(), result.clone()).unwrap());
    let check = pairing.clone();
    let stop = Cancellation::default();
    let cancel = stop.clone();
    let (ready, rx) = oneshot::channel();
    let task = tokio::spawn(async move { adapter.run_pairing(pairing, cancel, ready).await });
    let mut peer = platform.peer().await;
    rx.await.unwrap();
    let mut value = event("pairing");
    assert_eq!(push(&mut peer, &value).await, 200); // wrong nonce is ignored
    assert!(!result.exists());
    value["event"]["message"]["content"] = json!(json!({"text":code}).to_string());
    value["event"]["message"]["chat_type"] = json!("group");
    assert_eq!(push(&mut peer, &value).await, 200);
    assert!(!result.exists());
    value["event"]["message"]["chat_type"] = json!("p2p");
    assert_eq!(push(&mut peer, &value).await, 200);
    let record = FeishuPairingRecord::load(&result, "app-A").unwrap();
    assert_eq!(record.open_id, "ou-42");
    assert_eq!(record.tenant_key, "tenant-A");
    assert!(check.is_paired());
    let bytes = std::fs::read(&result).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains(code));
    assert!(FeishuPairingRecord::load(&result, "other-app").is_err());
    assert!(FeishuPairing::new(code.into(), result.clone()).is_err());
    assert_eq!(push(&mut peer, &value).await, 200);
    assert_eq!(std::fs::read(&result).unwrap(), bytes);
    assert!(f.store.snapshot().unwrap().work.is_empty());
    assert_eq!(platform.sends.load(Ordering::SeqCst), 0);
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn websocket_storage_failure_is_nacked_and_shutdown_stops_reconnection() {
    let f = Fixture::new();
    let platform = Platform::new().await;
    let adapter = FeishuAdapter::new(platform.cfg.clone(), f.clock.clone()).unwrap();
    let sink = f.channel.inbound("bot-A").unwrap();
    let cancel = Cancellation::default();
    let stop = cancel.clone();
    let (ready, rx) = oneshot::channel();
    let task = tokio::spawn(async move { adapter.run(sink, stop, ready).await });
    let mut peer = platform.peer().await;
    rx.await.unwrap();
    // Block atomic replacement using a directory at the destination path.
    let before = std::fs::read(f.store.path()).unwrap();
    std::fs::remove_file(f.store.path()).unwrap();
    std::fs::create_dir(f.store.path()).unwrap();
    assert_eq!(push(&mut peer, &event("storage-failure")).await, 500);
    assert!(f.store.snapshot().unwrap().work.is_empty());
    std::fs::remove_dir(f.store.path()).unwrap();
    std::fs::write(f.store.path(), before).unwrap();
    assert_eq!(push(&mut peer, &event("storage-failure")).await, 200);
    assert_eq!(f.store.snapshot().unwrap().work.len(), 1);
    drop(peer);
    // Cancel while disconnected; a dropped socket must not leave reconnect tasks.
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let count = platform.discoveries.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(platform.discoveries.load(Ordering::SeqCst), count);
}

#[tokio::test]
async fn websocket_heartbeat_timeout_reconnects_and_initial_discovery_is_cancellable() {
    let f = Fixture::new();
    let platform = Platform::new().await;
    let adapter = FeishuAdapter::new(platform.cfg.clone(), f.clock.clone()).unwrap();
    let sink = f.channel.inbound("bot-A").unwrap();
    let cancel = Cancellation::default();
    let stop = cancel.clone();
    let (ready, mut rx) = oneshot::channel();
    let task = tokio::spawn(async move { adapter.run(sink, stop, ready).await });
    let (stream, _) = platform.listener.accept().await.unwrap();
    let mut peer = accept_async(stream).await.unwrap();
    let initial_ping = frame(&mut peer).await;
    assert!(
        matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Empty)),
        "handshake and initial ping alone must not report readiness"
    );
    acknowledge_ping(&mut peer, initial_ping).await;
    rx.await.unwrap();
    let ping = frame(&mut peer).await;
    assert_eq!(ping.method, 0, "periodic heartbeat is required");
    // Keep the first TCP connection open without more pongs.
    let _next_peer = platform.peer().await;
    assert!(platform.discoveries.load(Ordering::SeqCst) >= 2);
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    // An unresponsive discovery server must not pin Adapter shutdown.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut cfg = platform.cfg.clone();
    cfg.api_base = format!("http://{}", listener.local_addr().unwrap());
    let adapter = FeishuAdapter::new(cfg, f.clock.clone()).unwrap();
    let sink = f.channel.inbound("bot-A").unwrap();
    let cancel = Cancellation::default();
    let stop = cancel.clone();
    let (ready, rx) = oneshot::channel();
    let task = tokio::spawn(async move { adapter.run(sink, stop, ready).await });
    let _held_connection = listener.accept().await.unwrap();
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(rx.await.is_err(), "discovery alone must never report ready");
}
