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
/// Additive capability description; existing adapters need no changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduledDelivery {
    Unsupported,
    Unconditional,
    RequiresConversationContext,
}
/// Deferred delivery is waiting for an external condition (possibly following
/// an explicit platform rejection). It does not consume the network retry budget.
/// Persisted using existing Pending/next_retry/error fields.
pub enum DeliveryOutcome {
    Sent(String),
    Deferred {
        reason: String,
        retry_after_secs: u64,
    },
    Failed(SendFailure),
}
#[async_trait]
pub trait ChannelAdapter: Send + Sync {
    fn capabilities(&self) -> ChannelCapabilities;
    fn startup_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(15)
    }
    fn scheduled_delivery(&self) -> ScheduledDelivery {
        if self.capabilities().proactive_text {
            ScheduledDelivery::Unconditional
        } else {
            ScheduledDelivery::Unsupported
        }
    }
    /// Send ready only when the listener/connection is usable. Never ACK an
    /// event before sink.accept has committed it. Return on cancellation.
    async fn run(
        &self,
        sink: InboundSink,
        stop: Cancellation,
        ready: oneshot::Sender<()>,
    ) -> Result<()>;
    async fn send(&self, delivery: &Delivery) -> std::result::Result<String, SendFailure>;
    async fn deliver(&self, delivery: &Delivery) -> DeliveryOutcome {
        match self.send(delivery).await {
            Ok(receipt) => DeliveryOutcome::Sent(receipt),
            Err(error) => DeliveryOutcome::Failed(error),
        }
    }
}
