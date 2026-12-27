//! McpTaskSupportMode - tool-level task support declared by MCP servers via
//! `execution.taskSupport`.
//!
//! File name mirrors Java `McpTaskSupportMode.java` (snake_case).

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
        // Java: null/`isBlank()` -> FORBIDDEN, then `trim()` removes only
        // chars <= U+0020, then `toLowerCase(Locale.ROOT)`.
        if raw.is_empty() || raw.chars().all(char::is_whitespace) {
            return Self::Forbidden;
        }
        let trimmed = raw.trim_matches(|c| c <= '\u{0020}');
        match trimmed.to_lowercase().as_str() {
            "required" => Self::Required,
            "optional" => Self::Optional,
            _ => Self::Forbidden,
        }
    }

    /// 返回 MCP 工具任务能力在协议中的小写取值。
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
        // Java trim() does not strip Unicode whitespace, so an em-space
        // prefixed value must NOT parse as "required" (parity check).
        assert_eq!(
            McpTaskSupportMode::from_value("\u{2003}required"),
            McpTaskSupportMode::Forbidden
        );
    }
}
