//! Local iLink protocol peer: real HTTP, durable stores, actual Core runtime.
use super::*;
use axum::{
    extract::State as AxumState,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use openjiuwen_gateway::channel::adapters::wechat::{
    WechatAdapter, WechatConfig, WechatPairing, WechatStatus,
};
use std::collections::VecDeque;
#[derive(Default)]
struct PeerState {
    base: Mutex<String>,
    batches: Mutex<VecDeque<Value>>,
    sends: Mutex<Vec<Value>>,
    replies: Mutex<VecDeque<(u16, Value)>>,
    cursors: Mutex<Vec<String>>,
    poll_delay: AtomicUsize,
    poll_login_expired: AtomicUsize,
    login_bot: Mutex<String>,
}
struct Peer {
    state: Arc<PeerState>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.task.abort();
    }
}
async fn poll(
    AxumState(s): AxumState<Arc<PeerState>>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> (StatusCode, Json<Value>) {
    assert_eq!(h.get("authorization").unwrap(), "Bearer fixture-token");
    assert_eq!(h.get("authorizationtype").unwrap(), "ilink_bot_token");
    s.cursors
        .lock()
        .unwrap()
        .push(v["get_updates_buf"].as_str().unwrap().into());
    let delay = s.poll_delay.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(delay as u64)).await;
    if s.poll_login_expired.load(Ordering::SeqCst) != 0 {
        return (StatusCode::OK, Json(json!({"ret":-14})));
    }
    let response = s
        .batches
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or_else(|| json!({"ret":0,"msgs":[],"get_updates_buf":v["get_updates_buf"]}));
    (StatusCode::OK, Json(response))
}
async fn send(
    AxumState(s): AxumState<Arc<PeerState>>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> (StatusCode, Json<Value>) {
    assert_eq!(h.get("authorization").unwrap(), "Bearer fixture-token");
    s.sends.lock().unwrap().push(v);
    let (status, reply) = s
        .replies
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or((200, json!({})));
    (StatusCode::from_u16(status).unwrap(), Json(reply))
}
impl Peer {
    async fn new() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let state = Arc::new(PeerState::default());
        *state.base.lock().unwrap() = format!("http://{}", listener.local_addr().unwrap());
        *state.login_bot.lock().unwrap() = "tenant-A".into();
        let app=Router::new()
            .route("/ilink/bot/get_bot_qrcode",get(||async{Json(json!({"qrcode":"qr","qrcode_img_content":"https://example.invalid/scan"}))}))
            .route("/ilink/bot/get_qrcode_status",get(|AxumState(s):AxumState<Arc<PeerState>>|async move{Json(json!({"status":"confirmed","bot_token":"fixture-token","ilink_bot_id":s.login_bot.lock().unwrap().clone(),"baseurl":s.base.lock().unwrap().clone()}))}))
            .route("/ilink/bot/getupdates",post(poll)).route("/ilink/bot/sendmessage",post(send)).with_state(state.clone());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { state, task }
    }
    fn config(&self, dir: &std::path::Path) -> WechatConfig {
        let mut cfg = WechatConfig::new(dir.join("wechat"));
        cfg.instance_id = "bot-A".into();
        cfg.api_base = self.state.base.lock().unwrap().clone();
        cfg
    }
    fn batch(&self, cursor: &str, msgs: Vec<Value>) {
        self.state
            .batches
            .lock()
            .unwrap()
            .push_back(json!({"ret":0,"get_updates_buf":cursor,"msgs":msgs}));
    }
    async fn login(&self, adapter: &WechatAdapter) {
        let stop = Cancellation::default();
        let qr = adapter.request_login(&stop).await.unwrap();
        let info = adapter.finish_login(&qr, &stop).await.unwrap();
        assert_eq!(info.bot_id, "tenant-A");
    }
    async fn pair(&self, adapter: &WechatAdapter) {
        let p = WechatPairing::new("owner").unwrap();
        self.batch("paired", vec![event("pair", p.code(), "ctx-0")]);
        adapter.pair(&p, Cancellation::default()).await.unwrap();
    }
}
fn event(id: &str, text: &str, token: &str) -> Value {
    json!({"message_id":id,"message_type":1,"message_state":2,"from_user_id":"group-7","to_user_id":"tenant-A","context_token":token,"item_list":[{"type":1,"text_item":{"text":text}}]})
}
fn stored(cfg: &WechatConfig) -> Value {
    serde_json::from_slice(&std::fs::read(cfg.state_dir.join("session.json")).unwrap()).unwrap()
}
async fn wait_for(mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}
fn channel(f: &Fixture, adapter: Arc<WechatAdapter>) -> ChannelService {
    let mut channel = ChannelService::new(f.store.clone(), f.core.clone(), f.clock.clone());
    channel.register("bot-A", adapter).unwrap();
    let jobs = Arc::new(JobService::new(
        f.store.clone(),
        channel.capabilities(),
        f.core.clone(),
        f.clock.clone(),
    ));
    channel
        .register_run_tool(ScheduleCreateTool::registered(jobs))
        .unwrap();
    channel
}
async fn start(
    adapter: Arc<WechatAdapter>,
    sink: InboundSink,
) -> (Cancellation, tokio::task::JoinHandle<Result<()>>) {
    let stop = Cancellation::default();
    let cancel = stop.clone();
    let (tx, rx) = oneshot::channel();
    let run = tokio::spawn(async move { adapter.run(sink, cancel, tx).await });
    tokio::time::timeout(Duration::from_secs(5), rx)
        .await
        .unwrap()
        .unwrap();
    (stop, run)
}
async fn stop(cancel: Cancellation, task: tokio::task::JoinHandle<Result<()>>) {
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}
#[tokio::test]
async fn qr_pairing_is_explicit_private_and_account_scoped() {
    let f = Fixture::new();
    let p = Peer::new().await;
    let cfg = p.config(f.dir.path());
    let a = WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap();
    assert!(
        WechatAdapter::new(cfg.clone(), f.clock.clone()).is_err(),
        "one account owner"
    );
    p.login(&a).await;
    let pairing = WechatPairing::new("owner").unwrap();
    let mut group = event("group", pairing.code(), "ctx");
    group["group_id"] = json!("group");
    let mut wrong_app = event("wrong-bot", pairing.code(), "ctx");
    wrong_app["to_user_id"] = json!("other-bot");
    p.batch(
        "ignored",
        vec![group, wrong_app, event("wrong-code", "incorrect", "ctx")],
    );
    let stop_signal = Cancellation::default();
    let cancel = stop_signal.clone();
    let a = Arc::new(a);
    let a2 = a.clone();
    let task = tokio::spawn(async move { a2.pair(&pairing, cancel).await });
    wait_for(|| stored(&cfg)["cursor"] == "ignored").await;
    assert!(a.bindings().unwrap().is_empty());
    stop_signal.cancel();
    assert!(task.await.unwrap().is_err());
    p.pair(&a).await;
    assert_eq!(a.bindings().unwrap().get("group-7").unwrap(), "owner");
    assert!(f.store.snapshot().unwrap().work.is_empty());
    assert!(p.state.sends.lock().unwrap().is_empty());
    *p.state.login_bot.lock().unwrap() = "different-account".into();
    let qr = a.request_login(&Cancellation::default()).await.unwrap();
    assert!(a.finish_login(&qr, &Cancellation::default()).await.is_err());
    assert_eq!(a.account_info().unwrap().unwrap().bot_id, "tenant-A");
    drop(a);
    let reopened = WechatAdapter::new(cfg, f.clock).unwrap();
    assert_eq!(reopened.bindings().unwrap().len(), 1);
}
#[tokio::test]
async fn polling_replay_executes_core_and_cron_then_uses_same_sender() {
    let f = Fixture::new();
    let p = Peer::new().await;
    let cfg = p.config(f.dir.path());
    let a = Arc::new(WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap());
    p.login(&a).await;
    p.pair(&a).await;
    assert_eq!(
        a.scheduled_delivery(),
        ScheduledDelivery::RequiresConversationContext
    );
    let c = channel(&f, a.clone());
    let mut stranger = event("stranger", "bad", "evil");
    stranger["from_user_id"] = json!("unknown");
    let message = event("create", "create schedule", "ctx-1");
    p.batch("batch-1", vec![stranger, message.clone()]);
    p.batch("batch-2", vec![message]);
    let (cancel, run) = start(a.clone(), c.inbound("bot-A").unwrap()).await;
    wait_for(|| stored(&cfg)["cursor"] == "batch-2").await;
    assert_eq!(f.store.snapshot().unwrap().work.len(), 1);
    assert!(c.run_one().await.unwrap());
    assert_eq!(f.business.load(Ordering::SeqCst), 0);
    assert!(c.outbox().send_one(FIRE - 60).await.unwrap());
    let cron = CronService::new(
        f.store.clone(),
        f.core.clone(),
        c.outbox(),
        f.clock.clone(),
        CronConfig::default(),
    )
    .unwrap();
    f.clock.0.store(FIRE, Ordering::SeqCst);
    assert_eq!(cron.tick(FIRE).unwrap().len(), 1);
    assert!(cron.run_one().await.unwrap());
    assert!(c.outbox().send_one(FIRE).await.unwrap());
    assert_eq!(f.business.load(Ordering::SeqCst), 1);
    assert!(f
        .store
        .snapshot()
        .unwrap()
        .deliveries
        .values()
        .all(|d| d.status == DeliveryStatus::Delivered));
    {
        let sends = p.state.sends.lock().unwrap();
        assert_eq!(sends.len(), 2);
        assert!(sends
            .iter()
            .all(|v| v["msg"]["to_user_id"] == "group-7" && v["msg"]["context_token"] == "ctx-1"));
    }
    stop(cancel, run).await;
    drop(cron);
    drop(c);
    drop(a);
    let a = Arc::new(WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap());
    let c = channel(&f, a.clone());
    let before = p.state.cursors.lock().unwrap().len();
    let (cancel, run) = start(a, c.inbound("bot-A").unwrap()).await;
    assert_eq!(p.state.cursors.lock().unwrap()[before], "batch-2");
    stop(cancel, run).await;
}
#[tokio::test]
async fn deferred_outbox_survives_restart_without_retry_budget_or_agent_rerun() {
    let f = Fixture::new();
    let p = Peer::new().await;
    let cfg = p.config(f.dir.path());
    let a = Arc::new(WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap());
    p.login(&a).await;
    p.pair(&a).await;
    let c = channel(&f, a.clone());
    let out = c.outbox();
    let id = out
        .enqueue("manual".into(), binding(), "result".into(), FIRE - 60)
        .unwrap();
    p.state
        .replies
        .lock()
        .unwrap()
        .push_back((200, json!({"ret":-2})));
    assert!(out.send_one(FIRE - 60).await.unwrap());
    for n in 1..12 {
        out.send_one(FIRE - 60 + n * 31).await.unwrap();
    }
    let d = f.store.snapshot().unwrap().deliveries[&id].clone();
    assert_eq!(d.status, DeliveryStatus::Pending);
    assert_eq!(d.attempts, 0);
    assert!(d.error.unwrap().starts_with("WaitingForContext:"));
    assert_eq!(p.state.sends.lock().unwrap().len(), 1);
    drop(out);
    drop(c);
    drop(a);
    let a = Arc::new(WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap());
    let c = channel(&f, a.clone());
    p.batch("fresh", vec![event("fresh", "hello", "ctx-new")]);
    let (cancel, run) = start(a, c.inbound("bot-A").unwrap()).await;
    c.outbox().send_one(FIRE + 400).await.unwrap();
    assert_eq!(
        f.store.snapshot().unwrap().deliveries[&id].status,
        DeliveryStatus::Delivered
    );
    assert_eq!(p.state.sends.lock().unwrap().len(), 2);
    assert_eq!(f.business.load(Ordering::SeqCst), 0);
    stop(cancel, run).await;
}
#[tokio::test]
async fn uncertain_send_requires_review_and_partial_text_does_not_repeat() {
    let f = Fixture::new();
    let p = Peer::new().await;
    let mut cfg = p.config(f.dir.path());
    cfg.messages_per_inbound = 1;
    let a = Arc::new(WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap());
    p.login(&a).await;
    p.pair(&a).await;
    let c = channel(&f, a.clone());
    let id = c
        .outbox()
        .enqueue("long".into(), binding(), "中".repeat(2001), FIRE - 60)
        .unwrap();
    c.outbox().send_one(FIRE - 60).await.unwrap();
    assert_eq!(p.state.sends.lock().unwrap().len(), 1);
    assert_eq!(stored(&cfg)["deliveries"][&id]["offset"], 1);
    p.batch("fresh", vec![event("fresh", "hello", "ctx-new")]);
    let (cancel, run) = start(a.clone(), c.inbound("bot-A").unwrap()).await;
    c.outbox().send_one(FIRE).await.unwrap();
    assert_eq!(p.state.sends.lock().unwrap().len(), 2);
    assert_eq!(
        p.state.sends.lock().unwrap()[1]["msg"]["item_list"][0]["text_item"]["text"],
        "中"
    );
    assert_eq!(
        f.store.snapshot().unwrap().deliveries[&id].status,
        DeliveryStatus::Delivered
    );
    stop(cancel, run).await;
    // A new authorized event refreshes quota before the next case.
    p.batch("refresh2", vec![event("refresh2", "hello", "ctx-2")]);
    let (cancel, run) = start(a.clone(), c.inbound("bot-A").unwrap()).await;
    let id = c
        .outbox()
        .enqueue("uncertain".into(), binding(), "result".into(), FIRE)
        .unwrap();
    p.state.replies.lock().unwrap().push_back((503, json!({})));
    c.outbox().send_one(FIRE).await.unwrap();
    assert_eq!(
        f.store.snapshot().unwrap().deliveries[&id].status,
        DeliveryStatus::NeedsReview
    );
    let before = p.state.sends.lock().unwrap().len();
    c.outbox().send_one(FIRE + 100).await.unwrap();
    assert_eq!(p.state.sends.lock().unwrap().len(), before);
    stop(cancel, run).await;
}
#[tokio::test]
async fn storage_failure_holds_cursor_and_long_poll_can_be_cancelled() {
    let f = Fixture::new();
    let p = Peer::new().await;
    let cfg = p.config(f.dir.path());
    let a = Arc::new(WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap());
    p.login(&a).await;
    p.pair(&a).await;
    let c = channel(&f, a.clone());
    // Make atomic replacement fail without changing the existing stored data.
    let saved = f.store.path().with_extension("saved");
    std::fs::rename(f.store.path(), &saved).unwrap();
    std::fs::create_dir(f.store.path()).unwrap();
    p.batch("not-committed", vec![event("storage", "hello", "ctx")]);
    let (tx, _) = oneshot::channel();
    let result = a
        .run(c.inbound("bot-A").unwrap(), Cancellation::default(), tx)
        .await;
    assert!(result.is_err());
    assert_eq!(stored(&cfg)["cursor"], "paired");
    std::fs::remove_dir(f.store.path()).unwrap();
    std::fs::rename(saved, f.store.path()).unwrap();
    p.batch("retry", vec![event("storage", "hello", "ctx")]);
    let (cancel, run) = start(a.clone(), c.inbound("bot-A").unwrap()).await;
    assert_eq!(f.store.snapshot().unwrap().work.len(), 1);
    p.state.poll_delay.store(30000, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(250)).await;
    let before = p.state.cursors.lock().unwrap().len();
    stop(cancel, run).await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(p.state.cursors.lock().unwrap().len(), before);
    assert_eq!(*a.subscribe_status().borrow(), WechatStatus::Stopped);
}
#[tokio::test]
async fn login_expiry_is_observable_and_queued_results_expire() {
    let f = Fixture::new();
    let p = Peer::new().await;
    let mut cfg = p.config(f.dir.path());
    cfg.delivery_ttl_secs = 1;
    let a = Arc::new(WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap());
    p.login(&a).await;
    p.pair(&a).await;
    let c = channel(&f, a.clone());
    p.state.poll_login_expired.store(1, Ordering::SeqCst);
    let (tx, rx) = oneshot::channel();
    assert!(a
        .run(c.inbound("bot-A").unwrap(), Cancellation::default(), tx)
        .await
        .is_err());
    assert!(rx.await.is_err());
    assert_eq!(*a.subscribe_status().borrow(), WechatStatus::LoginRequired);
    let id = c
        .outbox()
        .enqueue("expired".into(), binding(), "late".into(), FIRE - 60)
        .unwrap();
    c.outbox().send_one(FIRE - 60).await.unwrap();
    f.clock.0.store(FIRE + 1, Ordering::SeqCst);
    c.outbox().send_one(FIRE + 1).await.unwrap();
    assert_eq!(
        f.store.snapshot().unwrap().deliveries[&id].status,
        DeliveryStatus::Failed
    );
    assert!(p.state.sends.lock().unwrap().is_empty());
}
#[tokio::test]
async fn discovery_origin_and_owner_validation_prevent_cross_account_delivery() {
    let f = Fixture::new();
    let p = Peer::new().await;
    let cfg = p.config(f.dir.path());
    let a = Arc::new(WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap());
    *p.state.base.lock().unwrap() = "https://untrusted.example".into();
    let qr = a.request_login(&Cancellation::default()).await.unwrap();
    assert!(a.finish_login(&qr, &Cancellation::default()).await.is_err());
    assert!(a.account_info().unwrap().is_none());
    *p.state.base.lock().unwrap() = cfg.api_base.clone();
    p.login(&a).await;
    p.pair(&a).await;
    let c = channel(&f, a.clone());
    let id = c
        .outbox()
        .enqueue("owner-test".into(), binding(), "result".into(), FIRE)
        .unwrap();
    let mut d = f.store.snapshot().unwrap().deliveries[&id].clone();
    d.binding.owner = "other".into();
    assert!(matches!(a.deliver(&d).await, DeliveryOutcome::Failed(_)));
    assert!(p.state.sends.lock().unwrap().is_empty());
    // Legacy adapter implementations, struct literals and serialized state retain their contract.
    assert_eq!(f.adapter.startup_timeout(), Duration::from_secs(15));
    assert_eq!(
        f.adapter.scheduled_delivery(),
        ScheduledDelivery::Unconditional
    );
    let before = f.store.snapshot().unwrap();
    let bytes = serde_json::to_vec(&before).unwrap();
    let reopened: openjiuwen_gateway::model::State = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(reopened.schema_version, 1);
}
#[tokio::test]
async fn replay_cannot_reset_quota_or_execute_a_consumed_pairing_command() {
    let f = Fixture::new();
    let p = Peer::new().await;
    let mut cfg = p.config(f.dir.path());
    cfg.messages_per_inbound = 1;
    let a = Arc::new(WechatAdapter::new(cfg.clone(), f.clock.clone()).unwrap());
    p.login(&a).await;
    let pairing = WechatPairing::new("owner").unwrap();
    let pair_message = event("pairing", pairing.code(), "ctx-pair");
    p.batch("paired", vec![pair_message.clone()]);
    a.pair(&pairing, Cancellation::default()).await.unwrap();
    let c = channel(&f, a.clone());
    let id = c
        .outbox()
        .enqueue("one".into(), binding(), "one".into(), FIRE - 60)
        .unwrap();
    c.outbox().send_one(FIRE - 60).await.unwrap();
    assert_eq!(
        f.store.snapshot().unwrap().deliveries[&id].status,
        DeliveryStatus::Delivered
    );
    p.batch("replayed-pair", vec![pair_message]);
    let (cancel, run) = start(a.clone(), c.inbound("bot-A").unwrap()).await;
    assert!(f.store.snapshot().unwrap().work.is_empty());
    let id = c
        .outbox()
        .enqueue("two".into(), binding(), "two".into(), FIRE - 60)
        .unwrap();
    c.outbox().send_one(FIRE - 60).await.unwrap();
    assert_eq!(
        f.store.snapshot().unwrap().deliveries[&id].status,
        DeliveryStatus::Pending
    );
    assert_eq!(p.state.sends.lock().unwrap().len(), 1);
    stop(cancel, run).await;
    // Refreshing login must discard the session cursor/context, retain authorization,
    // and retain the control-event suppression across restart.
    p.login(&a).await;
    let disk = stored(&cfg);
    assert_eq!(disk["cursor"], "");
    assert_eq!(disk["contexts"].as_object().unwrap().len(), 0);
    assert_eq!(a.bindings().unwrap().len(), 1);
}
