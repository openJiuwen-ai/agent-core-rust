//! MQ-side remote client — mirrors
//! `com.openjiuwen.core.runner.drunner.remoteclient`.
//!
//! The A2A-side remote client + the shared `RemoteClient` /
//! `RemoteClientFactory` abstractions live in [`crate::runner::remoteclient`]
//! (`mod.rs`, [`crate::runner::remoteclient::a2a_capable_remote_agent`],
//! [`crate::runner::remoteclient::streaming_remote_agent`]). This module hosts
//! the MQ-side pieces only ([`MqRemoteClient`] + [`MqRemoteClientProvider`]), added in Step 2
//! task #169.

pub mod mq_remote_client;

pub use mq_remote_client::{MqRemoteClient, MqRemoteClientProvider};
