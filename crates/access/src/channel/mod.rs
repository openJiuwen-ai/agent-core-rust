//! Platform-independent messaging, delivery and Host-owned service lifecycle.
mod adapter;
pub mod adapters;
mod handle;
mod inbound;
mod outbox;
mod registry;
mod service;
mod worker;

pub use adapter::{ChannelAdapter, ChannelCapabilities, SendFailure};
pub use handle::ChannelHandle;
pub use inbound::{Accepted, InboundSink};
pub use outbox::ChannelOutbox;
pub use registry::ChannelRegistry;
pub use service::ChannelService;
