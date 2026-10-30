use super::*;
use axum::{
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::post,
    Json, Router,
};
use openjiuwen_gateway::feishu::{FeishuAdapter, FeishuConfig};
use std::collections::VecDeque;

struct Peer {
    cfg: FeishuConfig,
    tokens: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<(String, String)>>>,
    replies: Arc<Mutex<VecDeque<(u16, Value)>>>,
    task: tokio::task::JoinHandle<()>,
}
impl Peer {
    async fn new() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let tokens = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let replies = Arc::new(Mutex::new(VecDeque::<(u16, Value)>::new()));
        let t = tokens.clone();
        let r = requests.clone();
        let q = replies.clone();
        let router=Router::new()
            .route("/open-apis/auth/v3/tenant_access_token/internal",post(move || {
                let t=t.clone();async move {
                    let n=t.fetch_add(1,Ordering::SeqCst)+1;
                    Json(json!({"code":0,"tenant_access_token":format!("token-{n}"),"expire":120}))
                }
            }))
            .route("/open-apis/im/v1/messages",post(move |headers:HeaderMap,Json(body):Json<Value>| {
                let r=r.clone();let q=q.clone();async move {
                    r.lock().unwrap().push((body["uuid"].as_str().unwrap().to_owned(),headers["authorization"].to_str().unwrap().to_owned()));
                    let (status,value)=q.lock().unwrap().pop_front().unwrap_or((200,json!({"code":0,"data":{"message_id":"peer-receipt"}})));
                    if status==299 {return (StatusCode::OK,"not-json").into_response();}
                    let mut response=(StatusCode::from_u16(status).unwrap(),Json(value)).into_response();
                    if status==429 {response.headers_mut().insert("retry-after","3".parse().unwrap());}
                    response
                }
            }));
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let mut cfg = FeishuConfig::new("app", "secret");
        cfg.instance_id = "bot-A".into();
        cfg.tenant_id = "tenant-A".into();
        cfg.api_base = format!("http://{addr}");
        Self {
            cfg,
            tokens,
            requests,
            replies,
            task,
        }
    }
    fn reply(&self, status: u16, value: Value) {
        self.replies.lock().unwrap().push_back((status, value));
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[tokio::test]
async fn token_invalid_and_safety_window_refresh_reuse_same_delivery_uuid() {
    let f = Fixture::new();
    let peer = Peer::new().await;
    let adapter = Arc::new(FeishuAdapter::new(peer.cfg.clone(), f.clock.clone()).unwrap());
    let mut channel = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
    channel.register("bot-A", adapter).unwrap();
    let out = channel.outbox();
    let now = f.clock.now();
    peer.reply(200, json!({"code":99991663}));
    let id = out
        .enqueue("token-test".into(), binding(), "hello".into(), now)
        .unwrap();
    assert!(out.send_one(now).await.unwrap());
    assert_eq!(
        f.store.snapshot().unwrap().deliveries[&id].status,
        DeliveryStatus::Pending
    );
    assert!(!out.send_one(now + 1).await.unwrap());
    assert!(out.send_one(now + 2).await.unwrap());
    assert_eq!(
        f.store.snapshot().unwrap().deliveries[&id].status,
        DeliveryStatus::Delivered
    );
    assert_eq!(peer.tokens.load(Ordering::SeqCst), 2);
    f.clock.0.store(now + 61, Ordering::SeqCst);
    out.enqueue(
        "expiry-test".into(),
        binding(),
        "hello again".into(),
        now + 61,
    )
    .unwrap();
    out.send_one(now + 61).await.unwrap();
    assert_eq!(
        peer.tokens.load(Ordering::SeqCst),
        3,
        "refresh before 60-second safety margin"
    );
    let requests = peer.requests.lock().unwrap();
    assert_eq!(
        requests[0].0, requests[1].0,
        "retry must retain Feishu UUID"
    );
    assert_eq!(requests[0].1, "Bearer token-1");
    assert_eq!(requests[1].1, "Bearer token-2");
    assert_eq!(requests[2].1, "Bearer token-3");
}

#[tokio::test]
async fn rate_limit_retry_after_and_platform_retry_do_not_rerun_core() {
    let f = Fixture::new();
    let peer = Peer::new().await;
    let mut channel = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
    channel
        .register(
            "bot-A",
            Arc::new(FeishuAdapter::new(peer.cfg.clone(), f.clock.clone()).unwrap()),
        )
        .unwrap();
    channel
        .register_run_tool(ScheduleCreateTool::registered(f.jobs.clone()))
        .unwrap();
    channel.inbound("bot-A").unwrap().accept(event()).unwrap();
    channel.run_one().await.unwrap();
    let model_calls = f.history.lock().unwrap().len();
    let out = channel.outbox();
    let now = f.clock.now();
    peer.reply(429, json!({"code":99991400}));
    peer.reply(200, json!({"code":99991401}));
    out.send_one(now).await.unwrap();
    let d = f
        .store
        .snapshot()
        .unwrap()
        .deliveries
        .values()
        .next()
        .unwrap()
        .clone();
    assert_eq!(d.next_retry, now + 3);
    assert_eq!(d.status, DeliveryStatus::Pending);
    assert!(!out.send_one(now + 2).await.unwrap());
    out.send_one(now + 3).await.unwrap();
    out.send_one(now + 7).await.unwrap();
    let d = f
        .store
        .snapshot()
        .unwrap()
        .deliveries
        .values()
        .next()
        .unwrap()
        .clone();
    assert_eq!(d.status, DeliveryStatus::Delivered);
    assert_eq!(d.attempts, 3);
    assert_eq!(f.history.lock().unwrap().len(), model_calls);
    assert_eq!(f.store.snapshot().unwrap().jobs.len(), 1);
    assert_eq!(
        peer.requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| &r.0)
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        1
    );
}

#[tokio::test]
async fn unknown_send_outcome_is_reviewed_and_permanent_rejection_is_not_retried() {
    for (status, body, expected) in [
        (299, json!({}), DeliveryStatus::NeedsReview),
        (
            503,
            json!({"error":"temporary"}),
            DeliveryStatus::NeedsReview,
        ),
        (
            200,
            json!({"code":0,"data":{}}),
            DeliveryStatus::NeedsReview,
        ),
        (403, json!({"code":99999999}), DeliveryStatus::Failed),
        (200, json!({"code":99999999}), DeliveryStatus::Failed),
    ] {
        let f = Fixture::new();
        let peer = Peer::new().await;
        peer.reply(status, body);
        let mut channel = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
        channel
            .register(
                "bot-A",
                Arc::new(FeishuAdapter::new(peer.cfg.clone(), f.clock.clone()).unwrap()),
            )
            .unwrap();
        let out = channel.outbox();
        let id = out
            .enqueue("failure-test".into(), binding(), "hello".into(), FIRE)
            .unwrap();
        out.send_one(FIRE).await.unwrap();
        assert_eq!(f.store.snapshot().unwrap().deliveries[&id].status, expected);
        assert!(!out.send_one(FIRE + 86400).await.unwrap());
        assert_eq!(peer.requests.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn exhausted_uncertain_retries_on_idempotent_transport_remain_reviewable() {
    let f = Fixture::new();
    let peer = Peer::new().await;
    for _ in 0..8 {
        peer.reply(503, json!({"error":"unavailable"}));
    }
    let mut channel = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
    channel
        .register(
            "bot-A",
            Arc::new(IdempotentPeer(
                FeishuAdapter::new(peer.cfg.clone(), f.clock.clone()).unwrap(),
            )),
        )
        .unwrap();
    let out = channel.outbox();
    let id = out
        .enqueue("exhaustion".into(), binding(), "hello".into(), FIRE)
        .unwrap();
    let mut now = FIRE;
    for _ in 0..8 {
        assert!(out.send_one(now).await.unwrap());
        now = f.store.snapshot().unwrap().deliveries[&id].next_retry;
    }
    let state = f.store.snapshot().unwrap();
    assert_eq!(state.deliveries[&id].status, DeliveryStatus::NeedsReview);
    assert_eq!(state.deliveries[&id].attempts, 8);
    assert!(!out.send_one(now + 86400).await.unwrap());
}

// Only this synthetic transport claims unbounded idempotency. Real Feishu remains
// conservative: HTTP 5xx / missing receipts are reviewed instead of blindly retried.
struct IdempotentPeer(FeishuAdapter);
#[async_trait]
impl ChannelAdapter for IdempotentPeer {
    fn capabilities(&self) -> ChannelCapabilities {
        ChannelCapabilities {
            proactive_text: true,
            idempotent_send: true,
        }
    }
    async fn run(
        &self,
        sink: InboundSink,
        stop: Cancellation,
        ready: oneshot::Sender<()>,
    ) -> Result<()> {
        self.0.run(sink, stop, ready).await
    }
    async fn send(&self, d: &Delivery) -> std::result::Result<String, SendFailure> {
        self.0.send(d).await
    }
}
