//! Mirrors Java `com.openjiuwen.extensions.a2a.client.JiuwenA2aRemoteClientFactory`.
//!
//! Java is a static装配 factory: `createA2a(config, card)` picks between two
//! `A2ARemoteClient` modes by kwargs — discovery (per-invoke card fetch) when
//! `kwargs["agentCardResolver"]` is set, else fixed card. It also wraps
//! construction failures in `REMOTE_AGENT_EXECUTION_ERROR`.
//!
//! Rust has the same assembly intent expressed directly: [`LfA2aClient::new`]
//! (`a2a_remote_client.rs`) takes an [`A2aClientConfig`] and is
//! direct-connect (builds a LOCAL `AgentCard` from the config — Java's
//! fixed-card mode). Network card fetch — Java's discovery mode — is wired as
//! [`LfA2aClient::new_with_agent_card_resolver`] (resolver +
//! `agentName`, mirroring Java's `resolveDiscoveryRequest`; per-invoke card
//! resolution, see `a2a_remote_client.rs`).
//!
//! This file is the name-mirror documenting that mapping.

// —— 2026-10-11（C09 门面收窄）：`A2aClientConfig` 已随 client 面迁入本命名空间；
//    此处由重导出 crate 根（现为 `pub(crate) use`，重导出即 E0365）改为就地取本模块。 ——
pub use super::A2aClientConfig;
pub use crate::a2a::client::a2a_remote_client::LfA2aClient;

/// Mirror of Java `createA2a(config, card)` — the fixed-card branch.
///
/// Rust: direct-connect client from a config carrying an optional
/// `card`/`endpoint`. The discovery branch is
/// [`LfA2aClient::new_with_agent_card_resolver`]
/// (Java `hasAgentCardResolver(config)` → `A2ARemoteClient(config)` discovery
/// mode).
pub fn create_a2a(config: A2aClientConfig) -> LfA2aClient {
    LfA2aClient::new(config)
}