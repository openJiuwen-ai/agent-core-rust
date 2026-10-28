//! Contract implemented by each messaging platform.
use super::InboundSink;
use crate::{model::Delivery, Result};
use async_trait::async_trait;
use openjiuwen_core::agents::runtime::Cancellation;
use tokio::sync::oneshot;

#[derive(Clone, Debug)]
pub struct ChannelCapabilities {
    pub proactive_text: bool,
    pub idempotent_send: bool,
}
#[derive(Clone, Debug)]
pub struct SendFailure {
    pub message: String,
    pub retryable: bool,
    pub uncertain: bool,
    pub retry_after_secs: Option<u64>,
}
#[async_trait]
pub trait ChannelAdapter: Send + Sync {
    fn capabilities(&self) -> ChannelCapabilities;
    /// Send ready only when the listener/connection is usable. Never ACK an
    /// event before sink.accept has committed it. Return on cancellation.
    async fn run(
        &self,
        sink: InboundSink,
        stop: Cancellation,
        ready: oneshot::Sender<()>,
    ) -> Result<()>;
    async fn send(&self, delivery: &Delivery) -> std::result::Result<String, SendFailure>;
}
