//! Resolves an agent card for a remote A2A agent — mirrors Java
//! `com.openjiuwen.extensions.a2a.client.discovery.card.AgentCardResolver`.

use async_trait::async_trait;

use crate::common::exception::BaseError;
use crate::extension::a2a::client::discovery::card::well_known_agent_card_resolver::WellKnownAgentCardResolver;

/// Mirrors Java `AgentCardResolver`.
///
/// Rust adaptations over the Java signature surface:
/// - `getAgentCard` is async and returns the raw card JSON (`String`) — rust
///   owns the HTTP fetch and the host binding hydrates the SDK `AgentCard`
///   (the transport wire boundary), so the SDK type is not rehydrated in core
/// - the Java static `wellKnown(baseUrl)` factory becomes the trait static
///   [`AgentCardResolver::well_known`]
#[async_trait]
pub trait AgentCardResolver: Send + Sync {
    /// Resolves the agent card for the given agent name.
    async fn get_agent_card(&self, agent_name: &str) -> Result<String, BaseError>;

    /// Resolve agent cards via the A2A Well-Known URI at `base_url`.
    fn well_known(base_url: impl Into<String>) -> WellKnownAgentCardResolver {
        WellKnownAgentCardResolver::builder().base_url(base_url).build()
    }
}
