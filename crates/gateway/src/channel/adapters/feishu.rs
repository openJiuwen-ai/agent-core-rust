//! Feishu text messages over WebSocket (default) or authenticated Webhook.
//! Both transports share parsing, authorization and the durable Channel sink.
mod pairing;
mod websocket;
use crate::{
    channel::{Accepted, ChannelAdapter, ChannelCapabilities, InboundSink, SendFailure},
    model::*,
    Error, Result,
};
use async_trait::async_trait;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use base64::Engine;
use cbc::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use openjiuwen_core::agents::runtime::Cancellation;
pub use pairing::{FeishuPairing, FeishuPairingRecord};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, net::SocketAddr, sync::Arc, time::Duration};
use tokio::sync::{oneshot, Mutex};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FeishuReceiveMode {
    #[default]
    WebSocket,
    Webhook,
}

#[derive(Clone)]
pub struct FeishuConfig {
    pub receive_mode: FeishuReceiveMode,
    pub instance_id: String,
    pub tenant_id: String,
    pub app_id: String,
    pub app_secret: String,
    /// Required only in Webhook mode. WebSocket authenticates using app credentials.
    pub verification_token: String,
    pub encrypt_key: Option<String>,
    /// Used only in Webhook mode. WebSocket never binds this address.
    pub listen: SocketAddr,
    /// https://open.feishu.cn by default; local mock servers may use HTTP loopback.
    pub api_base: String,
    /// Feishu open_id -> trusted application owner. Unknown users are rejected.
    pub owners: BTreeMap<String, String>,
}
impl FeishuConfig {
    /// Application connection settings only. Host supplies the trusted tenant
    /// and owners after pairing before starting ordinary Channel execution.
    pub fn new(app_id: impl Into<String>, app_secret: impl Into<String>) -> Self {
        Self {
            receive_mode: FeishuReceiveMode::default(),
            instance_id: "feishu".into(),
            tenant_id: String::new(),
            app_id: app_id.into(),
            app_secret: app_secret.into(),
            verification_token: String::new(),
            encrypt_key: None,
            listen: "127.0.0.1:8088".parse().expect("literal address"),
            api_base: "https://open.feishu.cn".into(),
            owners: BTreeMap::new(),
        }
    }
}
pub struct FeishuAdapter {
    config: FeishuConfig,
    client: reqwest::Client,
    token: Mutex<Option<(String, i64)>>,
    clock: Arc<dyn Clock>,
}
#[derive(Clone)]
struct EventReceiver {
    config: FeishuConfig,
    target: EventTarget,
    clock: Arc<dyn Clock>,
}
#[derive(Clone)]
enum EventTarget {
    Channel(Arc<InboundSink>),
    Pairing(Arc<FeishuPairing>),
}
impl FeishuAdapter {
    pub fn new(config: FeishuConfig, clock: Arc<dyn Clock>) -> Result<Self> {
        if [&config.instance_id, &config.app_id, &config.app_secret]
            .iter()
            .any(|x| x.trim().is_empty())
            || (config.receive_mode == FeishuReceiveMode::Webhook
                && (config.verification_token.trim().is_empty()
                    || config.encrypt_key.as_ref().is_some_and(|k| k.is_empty())))
        {
            return Err(Error::Invalid(
                "Feishu configuration has empty required credentials/identity".into(),
            ));
        }
        let url = reqwest::Url::parse(&config.api_base)
            .map_err(|_| Error::Invalid("invalid Feishu API URL".into()))?;
        let loopback = url
            .host_str()
            .is_some_and(|h| h == "127.0.0.1" || h == "localhost" || h == "[::1]");
        if (url.scheme() != "https" && !(url.scheme() == "http" && loopback))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Error::Invalid(
                "API endpoint must be HTTPS (HTTP loopback permitted for tests)".into(),
            ));
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| Error::Service("HTTP client initialization".into()))?;
        Ok(Self {
            config,
            client,
            token: Mutex::new(None),
            clock,
        })
    }
    pub fn decode_webhook(&self, headers: &HeaderMap, body: &[u8]) -> Result<Value> {
        if self.config.verification_token.trim().is_empty() {
            return Err(Error::Denied("webhook token not configured".into()));
        }
        decode(&self.config, headers, body, self.clock.now())
    }
    /// Explicit bootstrap only: authenticate the app and a one-time private-chat
    /// code, then write an identity record. Never runs Core or sends a message.
    pub async fn run_pairing(
        &self,
        pairing: Arc<FeishuPairing>,
        stop: Cancellation,
        ready: oneshot::Sender<()>,
    ) -> Result<()> {
        self.run_receiver(EventTarget::Pairing(pairing), stop, ready)
            .await
    }
    async fn run_receiver(
        &self,
        target: EventTarget,
        stop: Cancellation,
        ready: oneshot::Sender<()>,
    ) -> Result<()> {
        let receiver = EventReceiver {
            config: self.config.clone(),
            target,
            clock: self.clock.clone(),
        };
        match self.config.receive_mode {
            FeishuReceiveMode::WebSocket => self.run_websocket(receiver, stop, ready).await,
            FeishuReceiveMode::Webhook => {
                let listener = tokio::net::TcpListener::bind(self.config.listen).await?;
                let app = Router::new()
                    .route("/feishu/events", post(webhook))
                    .route("/healthz", get(health))
                    .layer(DefaultBodyLimit::max(1024 * 1024))
                    .with_state(receiver);
                let _ = ready.send(());
                axum::serve(listener, app)
                    .with_graceful_shutdown(async move { stop.cancelled().await })
                    .await?;
                Ok(())
            }
        }
    }
    /// Verify application credentials without sending a message or exposing the token.
    pub async fn check_credentials(&self) -> std::result::Result<(), SendFailure> {
        self.access_token().await.map(|_| ())
    }
    async fn access_token(&self) -> std::result::Result<String, SendFailure> {
        let mut cache = self.token.lock().await;
        if let Some((token, expiry)) = &*cache {
            if *expiry > self.clock.now() + 60 {
                return Ok(token.clone());
            }
        }
        let response = self
            .client
            .post(format!(
                "{}/open-apis/auth/v3/tenant_access_token/internal",
                self.config.api_base.trim_end_matches('/')
            ))
            .json(&json!({"app_id":self.config.app_id,"app_secret":self.config.app_secret}))
            .send()
            .await
            .map_err(|_| failure("token transport failure", true, false))?;
        if !response.status().is_success() {
            return Err(failure(
                "token HTTP failure",
                response.status().is_server_error() || response.status().as_u16() == 429,
                false,
            ));
        }
        let value: Value = response
            .json()
            .await
            .map_err(|_| failure("invalid token response", true, false))?;
        if value["code"].as_i64() != Some(0) {
            return Err(failure("Feishu rejected token credentials", false, false));
        }
        let token = value["tenant_access_token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| failure("missing access token", false, false))?
            .to_owned();
        *cache = Some((
            token.clone(),
            self.clock.now() + value["expire"].as_i64().unwrap_or(60).clamp(0, 86400),
        ));
        Ok(token)
    }
}
fn failure(message: &str, retryable: bool, uncertain: bool) -> SendFailure {
    SendFailure {
        message: message.into(),
        retryable,
        uncertain,
        retry_after_secs: None,
    }
}
#[allow(deprecated)]
fn equal(a: &[u8], b: &[u8]) -> bool {
    ring::constant_time::verify_slices_are_equal(a, b).is_ok()
}
fn decode(cfg: &FeishuConfig, headers: &HeaderMap, body: &[u8], now: i64) -> Result<Value> {
    let mut value: Value = serde_json::from_slice(body)?;
    let encrypted = value.get("encrypt").is_some();
    if encrypted && cfg.encrypt_key.is_none() {
        return Err(Error::Denied("encryption key unavailable".into()));
    }
    // Match the official Feishu SDK: Encrypt Key configuration controls signing.
    // Plaintext events may carry request metadata even when no key is configured;
    // those requests must still pass the Verification Token check below.
    if let Some(key) = &cfg.encrypt_key {
        let header = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .filter(|v| !v.is_empty())
                .ok_or_else(|| Error::Denied("missing webhook signature header".into()))
        };
        let timestamp = header("x-lark-request-timestamp")?;
        let nonce = header("x-lark-request-nonce")?;
        let signature = header("x-lark-signature")?;
        let time: i64 = timestamp
            .parse()
            .map_err(|_| Error::Denied("invalid timestamp".into()))?;
        if now.abs_diff(time) > 300 {
            return Err(Error::Denied("stale webhook".into()));
        }
        let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
        for bytes in [timestamp.as_bytes(), nonce.as_bytes(), key.as_bytes(), body] {
            digest.update(bytes);
        }
        let expected = digest
            .finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        if !equal(expected.as_bytes(), signature.as_bytes()) {
            return Err(Error::Denied("invalid webhook signature".into()));
        }
        if encrypted {
            let encoded = value["encrypt"]
                .as_str()
                .ok_or_else(|| Error::Invalid("invalid encrypted envelope".into()))?;
            let data = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| Error::Invalid("invalid ciphertext".into()))?;
            if data.len() < 32 || (data.len() - 16) % 16 != 0 {
                return Err(Error::Invalid("invalid ciphertext length".into()));
            }
            let key = ring::digest::digest(&ring::digest::SHA256, key.as_bytes());
            let clear = cbc::Decryptor::<aes::Aes256>::new_from_slices(key.as_ref(), &data[..16])
                .map_err(|_| Error::Invalid("invalid encryption key".into()))?
                .decrypt_padded_vec_mut::<Pkcs7>(&data[16..])
                .map_err(|_| Error::Denied("cannot decrypt webhook".into()))?;
            value = serde_json::from_slice(&clear)?;
        }
    }
    let token = value
        .pointer("/header/token")
        .or_else(|| value.get("token"))
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Denied("verification token missing".into()))?;
    if !equal(token.as_bytes(), cfg.verification_token.as_bytes()) {
        return Err(Error::Denied("invalid verification token".into()));
    }
    Ok(value)
}
struct InboundText {
    tenant: String,
    sender: String,
    event_id: String,
    chat_id: String,
    chat_type: String,
    text: String,
}
fn parse_event(cfg: &FeishuConfig, value: &Value) -> Result<Option<InboundText>> {
    let tenant = value
        .pointer("/header/tenant_key")
        .and_then(Value::as_str)
        .unwrap_or("");
    if value.pointer("/header/app_id").and_then(Value::as_str) != Some(&cfg.app_id)
        || tenant.trim().is_empty()
        || (!cfg.tenant_id.is_empty() && tenant != cfg.tenant_id)
    {
        return Err(Error::Denied("tenant or app mismatch".into()));
    }
    if value.pointer("/header/event_type").and_then(Value::as_str) != Some("im.message.receive_v1")
    {
        return Ok(None);
    }
    let event = &value["event"];
    if event["sender"]["sender_type"] != "user" || event["message"]["message_type"] != "text" {
        return Ok(None);
    }
    let field = |v: &Value| -> Result<String> {
        v.as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 512)
            .map(str::to_owned)
            .ok_or_else(|| Error::Invalid("missing or oversized event identity".into()))
    };
    let content: Value = serde_json::from_str(event["message"]["content"].as_str().unwrap_or(""))?;
    let text = content["text"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 32768)
        .ok_or_else(|| Error::Invalid("empty or oversized text message".into()))?
        .to_owned();
    Ok(Some(InboundText {
        tenant: field(&value["header"]["tenant_key"])?,
        sender: field(&event["sender"]["sender_id"]["open_id"])?,
        event_id: field(&value["header"]["event_id"])?,
        chat_id: field(&event["message"]["chat_id"])?,
        chat_type: field(&event["message"]["chat_type"])?,
        text,
    }))
}
impl EventReceiver {
    async fn accept(&self, value: Value) -> Result<()> {
        let Some(event) = parse_event(&self.config, &value)? else {
            return Ok(());
        };
        match &self.target {
            EventTarget::Channel(sink) => {
                let owner = self
                    .config
                    .owners
                    .get(&event.sender)
                    .ok_or_else(|| Error::Denied("sender is not mapped".into()))?;
                let message = VerifiedMessage {
                    event_id: event.event_id,
                    binding: Binding {
                        owner: owner.clone(),
                        target: Target {
                            instance_id: self.config.instance_id.clone(),
                            tenant_id: event.tenant,
                            conversation_id: event.chat_id,
                            thread_id: None,
                        },
                    },
                    text: event.text,
                };
                let sink = sink.clone();
                // The awaited commit is the same for BOTH transports; never ACK first.
                let accepted = tokio::task::spawn_blocking(move || sink.accept(message))
                    .await
                    .map_err(|_| Error::Service("inbound commit worker failed".into()))??;
                match accepted {
                    Accepted::New(id) => println!("Feishu event committed; work_id={id}"),
                    Accepted::Duplicate(id) => println!("Feishu duplicate event; work_id={id}"),
                }
                Ok(())
            }
            EventTarget::Pairing(pairing) => {
                let pairing = pairing.clone();
                let app = self.config.app_id.clone();
                let now = self.clock.now();
                tokio::task::spawn_blocking(move || pairing.accept(app, event, now))
                    .await
                    .map_err(|_| Error::Service("pairing commit worker failed".into()))?
            }
        }
    }
}
async fn health(State(state): State<EventReceiver>) -> Json<Value> {
    let paired = match &state.target {
        EventTarget::Pairing(p) => p.is_paired(),
        EventTarget::Channel(_) => true,
    };
    Json(json!({"ready":true,"paired":paired}))
}
async fn webhook(
    State(state): State<EventReceiver>,
    headers: HeaderMap,
    body: Bytes,
) -> (StatusCode, Json<Value>) {
    let value = match decode(&state.config, &headers, &body, state.clock.now()) {
        Ok(v) => v,
        Err(_) => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error":"webhook authentication failed"})),
            )
        }
    };
    if value["type"] == "url_verification" {
        return match value["challenge"].as_str() {
            Some(c) => (StatusCode::OK, Json(json!({"challenge":c}))),
            None => (
                StatusCode::BAD_REQUEST,
                Json(json!({"error":"missing challenge"})),
            ),
        };
    }
    match state.accept(value).await {
        Ok(()) => (StatusCode::OK, Json(json!({"code":0}))),
        Err(Error::Invalid(_) | Error::Conflict(_) | Error::Json(_)) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"invalid event"})),
        ),
        Err(Error::Denied(_)) => (
            StatusCode::FORBIDDEN,
            Json(json!({"error":"not authorized"})),
        ),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"event not committed; retry"})),
        ),
    }
}
#[async_trait]
impl ChannelAdapter for FeishuAdapter {
    fn capabilities(&self) -> ChannelCapabilities {
        ChannelCapabilities {
            proactive_text: true,
            idempotent_send: false,
        }
    }
    async fn run(
        &self,
        sink: InboundSink,
        stop: Cancellation,
        ready: oneshot::Sender<()>,
    ) -> Result<()> {
        if self.config.tenant_id.trim().is_empty() || self.config.owners.is_empty() {
            return Err(Error::Denied(
                "pairing/authorized identity is required before Channel startup".into(),
            ));
        }
        self.run_receiver(EventTarget::Channel(Arc::new(sink)), stop, ready)
            .await
    }
    async fn send(&self, d: &Delivery) -> std::result::Result<String, SendFailure> {
        if d.binding.target.instance_id != self.config.instance_id
            || d.binding.target.tenant_id != self.config.tenant_id
            || d.binding.target.thread_id.is_some()
        {
            return Err(failure(
                "target does not match Feishu instance or unsupported thread",
                false,
                false,
            ));
        }
        let token = self.access_token().await?;
        let payload = json!({
            "receive_id": d.binding.target.conversation_id,
            "msg_type": "text",
            "content": json!({"text": d.text}).to_string(),
            "uuid": d.id
        });
        let response = self
            .client
            .post(format!(
                "{}/open-apis/im/v1/messages",
                self.config.api_base.trim_end_matches('/')
            ))
            .query(&[("receive_id_type", "chat_id")])
            .bearer_auth(token)
            .json(&payload)
            .send()
            .await
            .map_err(|_| failure("send transport outcome unknown", true, true))?;
        if !response.status().is_success() {
            let retry_after_secs = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .map(|seconds| seconds.min(86400));
            let mut error = failure(
                "message HTTP failure",
                response.status().is_server_error() || response.status().as_u16() == 429,
                response.status().is_server_error(),
            );
            error.retry_after_secs = retry_after_secs;
            return Err(error);
        }
        let value: Value = response
            .json()
            .await
            .map_err(|_| failure("invalid message response; outcome unknown", false, true))?;
        match value["code"].as_i64() {
            Some(0) => value
                .pointer("/data/message_id")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| failure("success without receipt", false, true)),
            Some(99991663 | 99991661 | 99991668) => {
                *self.token.lock().await = None;
                Err(failure("token expired; refresh on retry", true, false))
            }
            Some(99991400 | 99991401) => Err(failure("platform rate limit", true, false)),
            _ => Err(failure("platform rejected message", false, false)),
        }
    }
}
