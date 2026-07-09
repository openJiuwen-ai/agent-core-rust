use serde::{Deserialize, Serialize};

use crate::common::schema::BaseCard;

/// Agent card — identity/metadata for an agent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentCard {
    #[serde(flatten)]
    pub base: BaseCard,
}

impl AgentCard {
    pub fn new(id: &str, name: &str, description: &str) -> Self {
        Self { base: BaseCard::with_id(id, name, description) }
    }

    pub fn id(&self) -> &str { &self.base.id }
    pub fn name(&self) -> &str { &self.base.name }
    pub fn description(&self) -> &str { &self.base.description }
}

/// Agent result — the result of an agent invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentResult {
    pub output: String,
    pub result_type: String,
    #[serde(default)]
    pub session_id: Option<String>,
}

impl AgentResult {
    pub fn answer(output: &str) -> Self {
        Self {
            output: output.to_string(),
            result_type: "answer".to_string(),
            session_id: None,
        }
    }

    pub fn error(output: &str) -> Self {
        Self {
            output: output.to_string(),
            result_type: "error".to_string(),
            session_id: None,
        }
    }
}

/// Artifact — a piece of content produced by the agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Artifact {
    pub name: String,
    pub description: String,
    pub parts: Vec<Part>,
}

/// Part — a single piece of content within an artifact.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Part {
    pub type_: String,
    pub content: serde_json::Value,
}
