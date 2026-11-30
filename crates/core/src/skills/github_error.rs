//! `GitHubError`：GitHub API 失败异常，附 `From<&GitHubError> for BaseError` 桥接。

use thiserror::Error;

use crate::common::exception::{build_error, BaseError, StatusCode};

// ---------------------------------------------------------------------------
// GitHubError
// ---------------------------------------------------------------------------

/// Exception thrown when GitHub API operations fail.
///
/// Java `com.openjiuwen.core.singleagent.skills.GitHubError extends
/// RuntimeException`.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct GitHubError {
    message: String,
    #[source]
    source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl GitHubError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: None,
        }
    }

    pub fn with_cause(
        message: impl Into<String>,
        cause: Box<dyn std::error::Error + Send + Sync>,
    ) -> Self {
        Self {
            message: message.into(),
            source: Some(cause),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl From<&GitHubError> for BaseError {
    /// Bridge to `BaseError` (parity with how java runtime exceptions surface
    /// through the agent's `Result` boundary).
    fn from(err: &GitHubError) -> Self {
        build_error(StatusCode::AgentToolExecutionError, err.message.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_error_message_and_bridge() {
        let e = GitHubError::new("boom");
        assert_eq!(e.message(), "boom");
        assert_eq!(e.to_string(), "boom");
        let base: BaseError = (&e).into();
        assert_eq!(base.status(), StatusCode::AgentToolExecutionError);
        assert_eq!(base.message(), "boom");
    }
}
