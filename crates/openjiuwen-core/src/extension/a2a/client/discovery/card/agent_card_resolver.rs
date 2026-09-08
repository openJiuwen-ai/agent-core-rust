//! Resolves an agent card for a remote A2A agent — mirrors Java
//! `com.openjiuwen.extensions.a2a.client.discovery.card.AgentCardResolver`.

use async_trait::async_trait;

use crate::common::exception::BaseError;

/// Mirrors Java `AgentCardResolver`.
///
/// Rust adaptations over the Java signature surface:
/// - `getAgentCard` is async and returns the raw card JSON (`String`) — rust
///   owns the HTTP fetch and the host binding hydrates the SDK `AgentCard`
///   (the transport wire boundary), so the SDK type is not rehydrated in core
/// - the Java static `AgentCardResolver.wellKnown(baseUrl)` factory lives as
///   `WellKnownAgentCardResolver::well_known(base_url)` (a trait static method
///   would break object safety — the well-known resolver is the canonical
///   implementor, same as Java's static delegating to its builder)
#[async_trait]
pub trait AgentCardResolver: Send + Sync {
    /// Resolves the agent card for the given agent name.
    async fn get_agent_card(&self, agent_name: &str) -> Result<String, BaseError>;
}
