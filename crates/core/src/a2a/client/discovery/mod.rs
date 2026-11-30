//! Agent-card discovery — mirrors Java `extensions.a2a.client.discovery`.

pub mod card;

// 折叠进 `a2a_remote`（见 card/mod.rs 注释）。
#[cfg(feature = "a2a_remote")]
pub use card::well_known_agent_card_resolver::*;
