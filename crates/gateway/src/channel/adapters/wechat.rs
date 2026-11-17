//! Personal WeChat iLink adapter. Host supplies storage, owner, model and lifecycle.
mod client;
mod login;
mod pairing;
mod receiver;
mod sender;
mod state;
use crate::{
    channel::{
        ChannelAdapter, ChannelCapabilities, DeliveryOutcome, InboundSink, ScheduledDelivery,
        SendFailure,
    },
    model::{Clock, Delivery},
    Error, Result,
};
use async_trait::async_trait;
pub use login::{WechatAccountInfo, WechatLoginQr};
use crate::types::Cancellation;
pub use pairing::WechatPairing;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::{oneshot, watch};

#[derive(Clone, Debug)]
pub struct WechatConfig {
    pub instance_id: String,
    pub state_dir: PathBuf,
    pub api_base: String,
    pub poll_timeout_secs: u64,
    /// Local conservative policy, not a guarantee of the platform token lifetime.
    pub context_max_age_secs: u64,
    pub delivery_ttl_secs: u64,
    pub messages_per_inbound: u32,
}
impl WechatConfig {
    /// Paths are supplied by the Host (desktop, service or device); no env reads.
    pub fn new(state_dir: impl Into<PathBuf>) -> Self {
        Self {
            instance_id: "wechat".into(),
            state_dir: state_dir.into(),
            api_base: "https://ilinkai.weixin.qq.com".into(),
            poll_timeout_secs: 45,
            context_max_age_secs: 86400,
            delivery_ttl_secs: 86400,
            messages_per_inbound: 10,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WechatStatus {
    LoggedOut,
    AwaitingAuthorization,
    Connecting,
    Ready,
    Reconnecting,
    LoginRequired,
    Stopped,
}
pub struct WechatAdapter {
    config: WechatConfig,
    client: client::Client,
    state: state::Store,
    clock: Arc<dyn Clock>,
    status: watch::Sender<WechatStatus>,
    receiving: AtomicBool,
    send_lock: tokio::sync::Mutex<()>,
}
pub(super) struct ReceiveGuard<'a>(&'a WechatAdapter);
impl Drop for ReceiveGuard<'_> {
    fn drop(&mut self) {
        self.0.receiving.store(false, Ordering::Release);
        if matches!(
            *self.0.status.borrow(),
            WechatStatus::Connecting | WechatStatus::Ready | WechatStatus::Reconnecting
        ) {
            self.0.status.send_replace(WechatStatus::Stopped);
        }
    }
}
impl WechatAdapter {
    pub fn new(config: WechatConfig, clock: Arc<dyn Clock>) -> Result<Self> {
        if config.instance_id.trim().is_empty()
            || config.instance_id.len() > 128
            || !config.state_dir.is_absolute()
            || !(1..=120).contains(&config.poll_timeout_secs)
            || !(1..=10).contains(&config.messages_per_inbound)
            || !(1..=604800).contains(&config.context_max_age_secs)
            || !(1..=604800).contains(&config.delivery_ttl_secs)
        {
            return Err(Error::Invalid(
                "invalid WeChat config; supply an absolute private state directory".into(),
            ));
        }
        client::validate_base(&config.api_base)?;
        let state = state::Store::open(&config.state_dir, &config.instance_id)?;
        let initial = state.read(|s| {
            if s.login_required {
                WechatStatus::LoginRequired
            } else if s.account.is_none() {
                WechatStatus::LoggedOut
            } else if s.bindings.is_empty() {
                WechatStatus::AwaitingAuthorization
            } else {
                WechatStatus::Stopped
            }
        })?;
        if let Some(account) = state.read(|s| s.account.clone())? {
            client::validate_discovery(&config.api_base, &account.base_url)?;
        }
        let (status, _) = watch::channel(initial);
        Ok(Self {
            config,
            client: client::Client::new()?,
            state,
            clock,
            status,
            receiving: AtomicBool::new(false),
            send_lock: tokio::sync::Mutex::new(()),
        })
    }
    /// UI can subscribe without platform tokens or depending on a particular UI runtime.
    pub fn subscribe_status(&self) -> watch::Receiver<WechatStatus> {
        self.status.subscribe()
    }
    pub fn bindings(&self) -> Result<std::collections::BTreeMap<String, String>> {
        self.state.read(|s| s.bindings.clone())
    }
    fn receive_guard(&self) -> Result<ReceiveGuard<'_>> {
        if self.receiving.swap(true, Ordering::AcqRel) {
            return Err(Error::Conflict(
                "WeChat receive/login already active".into(),
            ));
        }
        Ok(ReceiveGuard(self))
    }
    fn account(&self) -> Result<state::Account> {
        self.state
            .read(|s| {
                if s.login_required {
                    None
                } else {
                    s.account.clone()
                }
            })?
            .ok_or_else(|| Error::Denied("WeChat login required; use setup QR flow".into()))
    }
    fn require_login(&self) -> Result<()> {
        self.state.update(|s| {
            s.login_required = true;
            Ok(())
        })?;
        self.status.send_replace(WechatStatus::LoginRequired);
        Ok(())
    }
    /// Sign out: drop the stored account plus every authorization binding so the
    /// device falls back to the one-time setup flow (QR login, then private-chat
    /// pairing) and a different WeChat user can be bound.
    ///
    /// Mutual exclusion: takes `receive_guard`, exactly like login and pairing, so
    /// the channel must be stopped first — Running returns `Conflict`.
    ///
    /// Local-only: nothing is sent to the platform; the old bot token simply stays
    /// unused until it expires server-side. Session-scoped state (cursor, context
    /// credentials, dedup history, delivery progress) is cleared too, otherwise a
    /// newly bound account would inherit the previous account's offsets and quota.
    pub fn logout(&self) -> Result<()> {
        let _guard = self.receive_guard()?;
        self.state.update(|s| {
            s.account = None;
            s.login_required = false;
            s.bindings.clear();
            s.cursor.clear();
            s.contexts.clear();
            s.seen.clear();
            s.controls.clear();
            s.deliveries.clear();
            Ok(())
        })?;
        self.status.send_replace(WechatStatus::LoggedOut);
        Ok(())
    }
}
#[async_trait]
impl ChannelAdapter for WechatAdapter {
    fn capabilities(&self) -> ChannelCapabilities {
        ChannelCapabilities {
            proactive_text: true,
            idempotent_send: false,
        }
    }
    fn scheduled_delivery(&self) -> ScheduledDelivery {
        ScheduledDelivery::RequiresConversationContext
    }
    fn startup_timeout(&self) -> Duration {
        Duration::from_secs(self.config.poll_timeout_secs + 10)
    }
    async fn run(
        &self,
        sink: InboundSink,
        stop: Cancellation,
        ready: oneshot::Sender<()>,
    ) -> Result<()> {
        let _guard = self.receive_guard()?;
        self.account()?;
        if self.bindings()?.is_empty() {
            return Err(Error::Denied(
                "WeChat authorization required; use setup pairing".into(),
            ));
        }
        self.receive(Some(sink), None, stop, Some(ready)).await
    }
    async fn send(&self, delivery: &Delivery) -> std::result::Result<String, SendFailure> {
        match self.deliver(delivery).await {
            DeliveryOutcome::Sent(receipt) => Ok(receipt),
            DeliveryOutcome::Failed(e) => Err(e),
            DeliveryOutcome::Deferred {
                reason,
                retry_after_secs,
            } => Err(SendFailure {
                message: reason,
                retryable: true,
                uncertain: false,
                retry_after_secs: Some(retry_after_secs),
            }),
        }
    }
    async fn deliver(&self, delivery: &Delivery) -> DeliveryOutcome {
        self.send_delivery(delivery).await
    }
}
pub(super) fn hash(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub(super) fn field<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    v.get(key)?
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 4096)
}
