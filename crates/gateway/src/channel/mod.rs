//! Platform-independent messaging, delivery and Host-owned service lifecycle.
mod adapter;
pub mod adapters;
mod context;
mod handle;
mod inbound;
mod outbox;
mod registry;
mod service;

pub use adapter::{
    ChannelAdapter, ChannelCapabilities, DeliveryOutcome, ScheduledDelivery, SendFailure,
};
pub use context::{build_channel_system_prompt, build_channel_turn_context_preamble};
pub use handle::ChannelHandle;
pub use inbound::{Accepted, InboundSink, InboundWork};
pub use outbox::ChannelOutbox;
pub use registry::ChannelRegistry;
pub use service::ChannelService;
