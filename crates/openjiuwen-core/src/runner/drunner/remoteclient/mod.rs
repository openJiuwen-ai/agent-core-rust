//! MQ-side remote client — mirrors
//! `com.openjiuwen.core.runner.drunner.remoteclient`.
//!
//! The A2A-side remote client + the shared `RemoteClient` /
//! `RemoteClientFactory` abstractions already live in
//! [`crate::runner::remoteclient`]. This module hosts the MQ-side pieces only
//! ([`MqRemoteClient`] + [`MqRemoteClientProvider`]), added in Step 2
//! task #169.

pub mod mq_remote_client;

pub use mq_remote_client::{MqRemoteClient, MqRemoteClientProvider};
