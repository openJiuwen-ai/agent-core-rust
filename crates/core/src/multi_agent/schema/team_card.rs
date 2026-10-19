//! Team identity cards.
//!
//! Mirrors Python `openjiuwen.core.multi_agent.schema.team_card`:
//!
//! - [`TeamCard`] extends `BaseCard` (`id` / `name` / `description`) with the
//!   team's member cards, topic, version and tags. Python inherits `BaseCard`;
//!   Rust flattens it, so the wire shape stays the flat
//!   `{id, name, description, agent_cards, topic, version, tags}`.
//! - [`EventDrivenTeamCard`] adds the `agent_id -> [topic, ...]` subscription
//!   map used by event-driven routing. Python subclasses `TeamCard`; Rust
//!   nests it (same flatten trick, one level deeper).
//!
//! Python declares both as pydantic models; neither sets
//! `extra="allow"`, so an unknown key is rejected there and here (no flattened
//! `extra` map - unlike [`crate::multi_agent::config::TeamConfig`]).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::common::schema::BaseCard;
use crate::single_agent::agent_card::AgentCard;

/// Python `TeamCard.version` default (`schema/team_card.py:41`).
const DEFAULT_VERSION: &str = "1.0.0";

fn default_version() -> String {
    DEFAULT_VERSION.to_string()
}

/// Team identity card (Python `TeamCard`).
///
/// `agent_cards` carries **metadata only** - the live agent instances live in
/// the team's runtime, not on the card (Python's docstring says as much).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamCard {
    /// `id` / `name` / `description` (Python's `BaseCard` superclass).
    #[serde(flatten)]
    pub base: BaseCard,
    /// Cards of the agents in this team (metadata only, not instances).
    #[serde(default)]
    pub agent_cards: Vec<AgentCard>,
    /// The team's primary topic / domain.
    #[serde(default)]
    pub topic: String,
    /// Team version string.
    #[serde(default = "default_version")]
    pub version: String,
    /// Free-form tags for categorization.
    #[serde(default)]
    pub tags: Vec<String>,
}

impl TeamCard {
    /// Build a card from the three `BaseCard` fields, leaving the team-specific
    /// fields at their Python defaults (mirrors `TeamCard(id=…, name=…,
    /// description=…)`).
    pub fn new(id: &str, name: &str, description: &str) -> Self {
        Self {
            base: BaseCard::with_id(id, name, description),
            agent_cards: Vec::new(),
            topic: String::new(),
            version: DEFAULT_VERSION.to_string(),
            tags: Vec::new(),
        }
    }

    pub fn id(&self) -> &str {
        &self.base.id
    }

    pub fn name(&self) -> &str {
        &self.base.name
    }

    pub fn description(&self) -> &str {
        &self.base.description
    }
}

/// Event-driven team card (Python `EventDrivenTeamCard`): a [`TeamCard`] plus
/// the subscription map `agent_id -> [topic, ...]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventDrivenTeamCard {
    /// The inherited `TeamCard` (Python `class EventDrivenTeamCard(TeamCard)`).
    #[serde(flatten)]
    pub team: TeamCard,
    /// `{agent_id: [topic1, topic2, ...]}` - the topics each agent reacts to.
    #[serde(default)]
    pub subscriptions: HashMap<String, Vec<String>>,
}

impl EventDrivenTeamCard {
    /// Wrap a [`TeamCard`] with an empty subscription map.
    pub fn new(team: TeamCard) -> Self {
        Self {
            team,
            subscriptions: HashMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn team_card_defaults_match_python() {
        let card = TeamCard::new("t1", "team-one", "desc");
        assert_eq!(card.id(), "t1");
        assert_eq!(card.name(), "team-one");
        assert_eq!(card.description(), "desc");
        assert!(card.agent_cards.is_empty());
        assert_eq!(card.topic, "");
        assert_eq!(card.version, "1.0.0");
        assert!(card.tags.is_empty());
    }

    #[test]
    fn team_card_wire_shape_is_flat() {
        let mut card = TeamCard::new("t1", "team-one", "desc");
        card.topic = "research".to_string();
        card.agent_cards
            .push(AgentCard::new("a1", "worker", "the worker"));
        card.tags.push("demo".to_string());
        let v = serde_json::to_value(&card).unwrap();
        // BaseCard is flattened, not nested under `base`.
        assert_eq!(v["id"], "t1");
        assert_eq!(v["name"], "team-one");
        assert_eq!(v["topic"], "research");
        assert_eq!(v["version"], "1.0.0");
        assert_eq!(v["agent_cards"][0]["id"], "a1");
        assert_eq!(v["tags"][0], "demo");
        assert!(v.get("base").is_none());
        // Round trip.
        let back: TeamCard = serde_json::from_value(v).unwrap();
        assert_eq!(back, card);
    }

    /// Absent team-specific keys fall back to the Python field defaults rather
    /// than erroring - the `{"id": …, "name": …}` shape a caller hand-writes.
    #[test]
    fn team_card_absent_fields_default() {
        let card: TeamCard = serde_json::from_value(json!({"id": "t1", "name": "n"})).unwrap();
        assert_eq!(card.version, "1.0.0");
        assert_eq!(card.topic, "");
        assert!(card.agent_cards.is_empty());
        assert!(card.tags.is_empty());
    }

    #[test]
    fn event_driven_card_nests_team_fields_flat() {
        let card = EventDrivenTeamCard::new(TeamCard::new("t1", "n", "d"));
        let v = serde_json::to_value(&card).unwrap();
        assert_eq!(v["id"], "t1");
        assert_eq!(v["version"], "1.0.0");
        assert_eq!(v["subscriptions"], json!({}));
        assert!(v.get("team").is_none());

        let with_subs: EventDrivenTeamCard = serde_json::from_value(json!({
            "id": "t1",
            "name": "n",
            "subscriptions": {"a1": ["topic.x"]},
        }))
        .unwrap();
        assert_eq!(with_subs.team.id(), "t1");
        assert_eq!(with_subs.subscriptions["a1"], vec!["topic.x".to_string()]);
    }
}
