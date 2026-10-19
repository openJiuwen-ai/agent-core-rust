//! Fine-grained agent stream event types aligned with the AgentScope
//! `AgentEvent` model. Mirrors Java `AgentStreamEventType`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AgentStreamEventType {
    AgentStart,
    AgentEnd,
    AgentResult,
    ModelCallStart,
    ModelCallEnd,
    TextBlockStart,
    TextBlockDelta,
    TextBlockEnd,
    ToolCallStart,
    ToolCallEnd,
    ToolResultStart,
    ToolResultTextDelta,
    ToolResultEnd,
}

impl AgentStreamEventType {
    /// Parse the wire name back to a variant (inverse of serde
    /// `SCREAMING_SNAKE_CASE`). Mirrors Java `AgentStreamEventType.valueOf` —
    /// exact match, no trim / case folding (Java `valueOf` throws on
    /// non-exact input).
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "AGENT_START" => Some(Self::AgentStart),
            "AGENT_END" => Some(Self::AgentEnd),
            "AGENT_RESULT" => Some(Self::AgentResult),
            "MODEL_CALL_START" => Some(Self::ModelCallStart),
            "MODEL_CALL_END" => Some(Self::ModelCallEnd),
            "TEXT_BLOCK_START" => Some(Self::TextBlockStart),
            "TEXT_BLOCK_DELTA" => Some(Self::TextBlockDelta),
            "TEXT_BLOCK_END" => Some(Self::TextBlockEnd),
            "TOOL_CALL_START" => Some(Self::ToolCallStart),
            "TOOL_CALL_END" => Some(Self::ToolCallEnd),
            "TOOL_RESULT_START" => Some(Self::ToolResultStart),
            "TOOL_RESULT_TEXT_DELTA" => Some(Self::ToolResultTextDelta),
            "TOOL_RESULT_END" => Some(Self::ToolResultEnd),
            _ => None,
        }
    }

    /// The wire name (Java `name()`).
    pub fn name(self) -> &'static str {
        match self {
            Self::AgentStart => "AGENT_START",
            Self::AgentEnd => "AGENT_END",
            Self::AgentResult => "AGENT_RESULT",
            Self::ModelCallStart => "MODEL_CALL_START",
            Self::ModelCallEnd => "MODEL_CALL_END",
            Self::TextBlockStart => "TEXT_BLOCK_START",
            Self::TextBlockDelta => "TEXT_BLOCK_DELTA",
            Self::TextBlockEnd => "TEXT_BLOCK_END",
            Self::ToolCallStart => "TOOL_CALL_START",
            Self::ToolCallEnd => "TOOL_CALL_END",
            Self::ToolResultStart => "TOOL_RESULT_START",
            Self::ToolResultTextDelta => "TOOL_RESULT_TEXT_DELTA",
            Self::ToolResultEnd => "TOOL_RESULT_END",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_round_trip() {
        for v in [
            AgentStreamEventType::AgentStart,
            AgentStreamEventType::ModelCallEnd,
            AgentStreamEventType::TextBlockDelta,
            AgentStreamEventType::ToolResultTextDelta,
        ] {
            assert_eq!(AgentStreamEventType::from_name(v.name()), Some(v));
        }
        assert!(AgentStreamEventType::from_name("nope").is_none());
    }
}
