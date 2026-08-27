//! Normalizes poll-time `getTask` failures into user-facing messages for
//! delegated MCP async task terminal `failed` progress. Mirrors Java
//! `McpAsyncTaskPollFailures` (final class with static methods -> unit struct
//! with associated functions, matching `McpAsyncTaskProgressHolder`).

use std::error::Error;

use rmcp::ServiceError;

use crate::common::exception::BaseError;
use crate::duplexagent::async_tasks::api::mcp_async_task_contracts::McpAsyncTaskContracts;
use crate::foundation::tool::mcp::mcp_transport_failures;

/// Mirrors Java `TASK_LOST_MESSAGE` (= `McpAsyncTaskContracts.TASK_LOST_MESSAGE`).
pub const TASK_LOST_MESSAGE: &str = McpAsyncTaskContracts::TASK_LOST_MESSAGE;

/// Mirrors Java `CONNECTION_LOST_MESSAGE`.
pub const CONNECTION_LOST_MESSAGE: &str = McpAsyncTaskContracts::CONNECTION_LOST_MESSAGE;

/// Generic failure message used when the error is absent or carries no usable
/// message. Mirrors the java fallback literal.
pub const GENERIC_FAILURE_MESSAGE: &str = "MCP 异步任务执行失败";

/// Mirrors Java `resolveMessage(Throwable)`. A `None` error (java `null`)
/// yields the generic failure message. Rust errors form a chain via
/// [`Error::source()`] (java `getCause()`).
pub fn resolve_message(error: Option<&(dyn Error + 'static)>) -> String {
    let Some(error) = error else {
        return GENERIC_FAILURE_MESSAGE.to_string();
    };
    if is_task_lost(error) {
        return TASK_LOST_MESSAGE.to_string();
    }
    if is_connection_lost(error) {
        return CONNECTION_LOST_MESSAGE.to_string();
    }
    match first_non_blank_message(error) {
        Some(msg) => msg,
        None => GENERIC_FAILURE_MESSAGE.to_string(),
    }
}

/// Mirrors Java `isTaskLost(Throwable)`: walks the cause chain looking for a
/// timeout or a task-lost signal in the message.
pub fn is_task_lost(error: &(dyn Error + 'static)) -> bool {
    let mut current: &(dyn Error + 'static) = error;
    loop {
        if is_timeout_error(current) {
            return true;
        }
        if let Some(lower) = error_message_lower(current) {
            if lower.contains("unknown taskid")
                || lower.contains("unknown task id")
                || lower.contains("task not found")
                || lower.contains("does not recognize session")
                || lower.contains("session with server terminated")
                || lower.contains("timed out")
                || lower.contains("timeout")
            {
                return true;
            }
        }
        match current.source() {
            Some(next) => current = next,
            None => return false,
        }
    }
}

/// Mirrors Java `isConnectionLost(Throwable)`.
pub fn is_connection_lost(error: &(dyn Error + 'static)) -> bool {
    if mcp_transport_failures::is_connection_failure(Some(error)) {
        return true;
    }
    let mut current: &(dyn Error + 'static) = error;
    loop {
        if let Some(lower) = error_message_lower(current) {
            if lower.contains("client failed to initialize") {
                return true;
            }
        }
        match current.source() {
            Some(next) => current = next,
            None => return false,
        }
    }
}

/// Mirrors Java `TimeoutException` (`instanceof`) and rmcp `getTask` timeouts.
fn is_timeout_error(error: &(dyn Error + 'static)) -> bool {
    if matches!(
        error.downcast_ref::<ServiceError>(),
        Some(ServiceError::Timeout { .. })
    ) {
        return true;
    }
    is_tokio_elapsed(error)
}

/// `tokio::time::error::Elapsed` is not publicly constructible/re-exported and
/// `dyn Error` cannot be cast to `dyn Any`. Match tokio's stable `Display`
/// string instead (equivalent to `instanceof TimeoutException` when the
/// exception message is empty).
fn is_tokio_elapsed(error: &(dyn Error + 'static)) -> bool {
    error_message(error).as_deref() == Some("deadline has elapsed")
}

/// Mirrors Java `Throwable.getMessage()` for the first non-blank layer.
fn error_message(error: &(dyn Error + 'static)) -> Option<String> {
    if let Some(base) = error.downcast_ref::<BaseError>() {
        let trimmed = base.message().trim();
        if trimmed.is_empty() {
            return None;
        }
        return Some(trimmed.to_string());
    }
    let trimmed = error.to_string().trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn error_message_lower(error: &(dyn Error + 'static)) -> Option<String> {
    error_message(error).map(|m| m.to_lowercase())
}

/// Mirrors Java `firstNonBlankMessage(Throwable)`: the first non-blank message
/// in the cause chain (trimmed), else `None`.
fn first_non_blank_message(error: &(dyn Error + 'static)) -> Option<String> {
    let mut current: &(dyn Error + 'static) = error;
    loop {
        if let Some(msg) = error_message(current) {
            return Some(msg);
        }
        match current.source() {
            Some(next) => current = next,
            None => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt;
    use std::io;
    use std::time::Duration;

    use crate::common::exception::{build_error_with_cause, StatusCode};

    #[derive(Debug)]
    struct TestError {
        message: String,
        cause: Option<Box<dyn Error + Send + Sync>>,
    }

    impl fmt::Display for TestError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.message)
        }
    }

    impl Error for TestError {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            self.cause
                .as_ref()
                .map(|c| c.as_ref() as &(dyn Error + 'static))
        }
    }

    fn err(message: &str, cause: Option<Box<dyn Error + Send + Sync>>) -> TestError {
        TestError {
            message: message.to_string(),
            cause,
        }
    }

    #[test]
    fn resolve_message_none_yields_generic() {
        assert_eq!(resolve_message(None), GENERIC_FAILURE_MESSAGE);
    }

    #[test]
    fn resolve_message_task_lost_yields_task_lost_message() {
        let e = err("task not found: abc", None);
        assert_eq!(resolve_message(Some(&e)), TASK_LOST_MESSAGE);
    }

    #[test]
    fn resolve_message_plain_error_yields_trimmed_message() {
        let e = err("  boom  ", None);
        assert_eq!(resolve_message(Some(&e)), "boom");
    }

    #[test]
    fn resolve_message_blank_falls_through_to_generic() {
        let e = err("   ", None);
        assert_eq!(resolve_message(Some(&e)), GENERIC_FAILURE_MESSAGE);
    }

    #[test]
    fn is_task_lost_walks_cause_chain() {
        let root = err("Timed Out waiting for task", None);
        let wrapper = err("poll failed", Some(Box::new(root)));
        assert!(is_task_lost(&wrapper));
    }

    #[test]
    fn is_task_lost_service_timeout_is_task_lost() {
        let timeout = ServiceError::Timeout {
            timeout: Duration::from_secs(20),
        };
        assert!(is_task_lost(&timeout));
        assert_eq!(resolve_message(Some(&timeout)), TASK_LOST_MESSAGE);
    }

    #[tokio::test]
    async fn is_task_lost_tokio_elapsed_is_task_lost() {
        let result = tokio::time::timeout(Duration::from_millis(1), async {
            tokio::time::sleep(Duration::from_secs(10)).await;
        })
        .await;
        let Err(elapsed) = result else {
            panic!("expected timeout");
        };
        assert!(is_task_lost(&elapsed));
        assert_eq!(resolve_message(Some(&elapsed)), TASK_LOST_MESSAGE);
    }

    #[test]
    fn is_task_lost_unknown_taskid_in_message() {
        let e = err("unknown taskId xyz", None);
        assert!(is_task_lost(&e));
    }

    #[test]
    fn resolve_message_connection_lost_yields_connection_message() {
        let io_err = io::Error::new(io::ErrorKind::ConnectionReset, "connection reset");
        let wrapped = build_error_with_cause(
            StatusCode::ToolMcpExecutionError,
            "transport error",
            io_err,
        );
        assert!(is_connection_lost(&wrapped));
        assert_eq!(resolve_message(Some(&wrapped)), CONNECTION_LOST_MESSAGE);
    }

    #[test]
    fn resolve_message_initialize_failure_is_connection_lost() {
        let e = err("Client failed to initialize by explicit API call", None);
        assert!(is_connection_lost(&e));
        assert_eq!(resolve_message(Some(&e)), CONNECTION_LOST_MESSAGE);
    }

    #[test]
    fn is_task_lost_unrelated_error_is_false() {
        let e = err("connection reset", None);
        assert!(!is_task_lost(&e));
    }

    #[test]
    fn connect_exception_is_connection_lost_not_task_lost() {
        let io_err = io::Error::new(io::ErrorKind::ConnectionRefused, "connection refused");
        let wrapped = build_error_with_cause(
            StatusCode::ToolMcpExecutionError,
            "transport error",
            io_err,
        );
        assert!(!is_task_lost(&wrapped));
        assert!(is_connection_lost(&wrapped));
    }
}
