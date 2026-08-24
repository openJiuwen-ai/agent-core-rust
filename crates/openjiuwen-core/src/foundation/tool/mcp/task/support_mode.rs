//! Tool-level task support mode declared by MCP servers via `execution.taskSupport`.
//!
//! Mirrors Java `com.openjiuwen.core.foundation.tool.mcp.task.McpTaskSupportMode`.

/// Task support mode - mirrors Java `McpTaskSupportMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum McpTaskSupportMode {
    Required,
    Optional,
    Forbidden,
}

impl McpTaskSupportMode {
    /// Parse from a wire string - mirrors Java `fromValue`: blank -> Forbidden.
    pub fn from_value(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::Forbidden;
        }
        match trimmed.to_ascii_lowercase().as_str() {
            "required" => Self::Required,
            "optional" => Self::Optional,
            _ => Self::Forbidden,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Required => "required",
            Self::Optional => "optional",
            Self::Forbidden => "forbidden",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_modes() {
        assert_eq!(
            McpTaskSupportMode::from_value("required"),
            McpTaskSupportMode::Required
        );
        assert_eq!(
            McpTaskSupportMode::from_value("OPTIONAL"),
            McpTaskSupportMode::Optional
        );
        assert_eq!(
            McpTaskSupportMode::from_value(""),
            McpTaskSupportMode::Forbidden
        );
        assert_eq!(
            McpTaskSupportMode::from_value("nonsense"),
            McpTaskSupportMode::Forbidden
        );
    }
}
