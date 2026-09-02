//! Mirrors Java `com.openjiuwen.extensions.a2a.client.JiuwenA2aRemoteClientFactory`.
//!
//! Java is a static装配 factory: `createA2a(config, card)` picks between two
//! `A2ARemoteClient` modes by kwargs — discovery (per-invoke card fetch) when
//! `kwargs["agentCardResolver"]` is set, else fixed card. It also wraps
//! construction failures in `REMOTE_AGENT_EXECUTION_ERROR`.
//!
//! Rust has the same assembly intent expressed directly: [`LfA2aClient::new`]
//! (`a2a_remote_client.rs`) takes an [`A2aClientConfig`] and is always
//! direct-connect (builds a LOCAL `AgentCard` from the config — Java's
//! fixed-card mode). Network card fetch — Java's discovery mode — lives in
//! `discovery/agent_card_resolver.rs` / `discovery/card/` and is not wired into
//! the create chain (report: java-only / sink deferred).
//!
//! This file is the name-mirror documenting that mapping
//! (report: JiuwenA2aRemoteClientFactory card, java-only/done).

pub use crate::extension::a2a::A2aClientConfig;
pub use crate::extension::a2a::client::a2a_remote_client::LfA2aClient;

/// Mirror of Java `createA2a(config, card)`.
///
/// Rust: direct-connect client from a config carrying an optional
/// `card`/`endpoint` (Java fixed-card branch). The discovery branch has no
/// rust create-chain wiring (see module doc).
pub fn create_a2a(config: A2aClientConfig) -> LfA2aClient {
    LfA2aClient::new(config)
}