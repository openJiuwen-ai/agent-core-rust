//! Outcome of `mcp_input_resp_json_util::try_complete_pending`.
//! Mirrors Java `McpInputRespCompletion` record.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum McpInputRespCompletion {
    Success(Value),
    Rejected(String),
    NoMatch,
}

impl McpInputRespCompletion {
    pub fn no_match() -> Self {
        Self::NoMatch
    }

    pub fn rejected(reason: impl Into<String>) -> Self {
        Self::Rejected(reason.into())
    }

    pub fn success(content: Value) -> Self {
        Self::Success(content)
    }

    pub fn succeeded(&self) -> bool {
        matches!(self, Self::Success(_))
    }

    pub fn is_rejected(&self) -> bool {
        matches!(self, Self::Rejected(_))
    }

    pub fn reject_reason(&self) -> Option<&str> {
        match self {
            Self::Rejected(reason) => Some(reason.as_str()),
            _ => None,
        }
    }

    pub fn content(&self) -> Option<&Value> {
        match self {
            Self::Success(content) => Some(content),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn predicates_match_java_record() {
        let ok = McpInputRespCompletion::success(json!({"text": "x"}));
        assert!(ok.succeeded());
        assert!(!ok.is_rejected());
        assert_eq!(ok.content(), Some(&json!({"text": "x"})));

        let bad = McpInputRespCompletion::rejected("nope");
        assert!(bad.is_rejected());
        assert_eq!(bad.reject_reason(), Some("nope"));

        let miss = McpInputRespCompletion::no_match();
        assert!(!miss.succeeded());
        assert!(!miss.is_rejected());
    }
}
