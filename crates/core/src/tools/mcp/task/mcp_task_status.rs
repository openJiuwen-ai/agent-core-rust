//! MCP task lifecycle status values (Tasks extension).
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskStatus`.
//! File name mirrors Java `McpTaskStatus.java` (snake_case).

use std::fmt;

use serde::{Deserialize, Serialize};

/// MCP task lifecycle status - mirrors Java `McpTaskStatus`.
///
/// Wire values are lowercase snake_case (`working`, `input_required`, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpTaskStatus {
    Working,
    InputRequired,
    Completed,
    Failed,
    Cancelled,
}

impl McpTaskStatus {
    /// Wire value (lowercase, snake_case) - mirrors Java `value()`.
    pub fn value(&self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::InputRequired => "input_required",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Terminal = completed / failed / cancelled - mirrors Java `isTerminal()`.
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }

    /// Parse from a wire string - mirrors Java `fromValue`: lowercases,
    /// maps `-` -> `_`, accepts both the wire value and the enum name.
    pub fn from_value(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Task status is required".to_string());
        }
        let normalized = trimmed.to_ascii_lowercase().replace('-', "_");
        match normalized.as_str() {
            "working" => Ok(Self::Working),
            "input_required" => Ok(Self::InputRequired),
            "completed" => Ok(Self::Completed),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(format!("Unknown MCP task status: {}", raw)),
        }
    }
}

impl fmt::Display for McpTaskStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_wire_and_enum_name() {
        assert_eq!(
            McpTaskStatus::from_value("working").unwrap(),
            McpTaskStatus::Working
        );
        assert_eq!(
            McpTaskStatus::from_value("INPUT_REQUIRED").unwrap(),
            McpTaskStatus::InputRequired
        );
        assert_eq!(
            McpTaskStatus::from_value("input-required").unwrap(),
            McpTaskStatus::InputRequired
        );
        assert_eq!(
            McpTaskStatus::from_value("Completed").unwrap(),
            McpTaskStatus::Completed
        );
    }

    #[test]
    fn terminal_set() {
        assert!(McpTaskStatus::Completed.is_terminal());
        assert!(McpTaskStatus::Failed.is_terminal());
        assert!(McpTaskStatus::Cancelled.is_terminal());
        assert!(!McpTaskStatus::Working.is_terminal());
        assert!(!McpTaskStatus::InputRequired.is_terminal());
    }

    #[test]
    fn rejects_blank_and_unknown() {
        assert!(McpTaskStatus::from_value("").is_err());
        assert!(McpTaskStatus::from_value("   ").is_err());
        assert!(McpTaskStatus::from_value("bogus").is_err());
    }
}
