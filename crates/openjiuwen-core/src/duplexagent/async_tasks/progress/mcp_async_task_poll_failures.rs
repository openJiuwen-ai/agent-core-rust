//! Normalizes poll-time `getTask` failures into user-facing messages for
//! delegated MCP async task terminal `failed` progress. Mirrors Java
//! `McpAsyncTaskPollFailures` (final class with static methods -> unit struct
//! with associated functions, matching `McpAsyncTaskProgressHolder`).

use std::error::Error;

use crate::duplexagent::async_tasks::api::mcp_async_task_contracts::McpAsyncTaskContracts;

/// Mirrors Java `TASK_LOST_MESSAGE` (= `McpAsyncTaskContracts.TASK_LOST_MESSAGE`).
pub const TASK_LOST_MESSAGE: &str = McpAsyncTaskContracts::TASK_LOST_MESSAGE;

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
    match first_non_blank_message(error) {
        Some(msg) => msg,
        None => GENERIC_FAILURE_MESSAGE.to_string(),
    }
}

/// Mirrors Java `isTaskLost(Throwable)`: walks the cause chain looking for a
/// timeout or a task-lost signal in the message.
///
/// Rust has no `TimeoutException` type; java checks `instanceof TimeoutException`
/// OR message substrings (`"timed out"`/`"timeout"`). The substring check already
/// covers timeouts, so the `instanceof` check collapses into it (documented
/// divergence - rust timeouts surface as message substrings). [`Error::source()`]
/// replaces `getCause()`. Java `getMessage()` -> rust [`Error`] `Display`
/// (`to_string()`); the substring check is robust to the Display differing from
/// the raw message.
pub fn is_task_lost(error: &(dyn Error + 'static)) -> bool {
    let mut current: &(dyn Error + 'static) = error;
    loop {
        let msg = current.to_string().to_lowercase();
        if msg.contains("unknown taskid")
            || msg.contains("unknown task id")
            || msg.contains("task not found")
            || msg.contains("does not recognize session")
            || msg.contains("session with server terminated")
            || msg.contains("timed out")
            || msg.contains("timeout")
        {
            return true;
        }
        match current.source() {
            Some(next) => current = next,
            None => return false,
        }
    }
}

/// Mirrors Java `firstNonBlankMessage(Throwable)`: the first non-blank message
/// in the cause chain (trimmed), else `None`.
fn first_non_blank_message(error: &(dyn Error + 'static)) -> Option<String> {
    let mut current: &(dyn Error + 'static) = error;
    loop {
        let msg = current.to_string();
        let trimmed = msg.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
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

    #[derive(Debug)]
    struct TestError {
        message: String,
        cause: Option<Box<TestError>>,
    }

    impl fmt::Display for TestError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.message)
        }
    }

    impl Error for TestError {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            self.cause.as_deref().map(|c| c as &(dyn Error + 'static))
        }
    }

    fn err(message: &str, cause: Option<TestError>) -> TestError {
        TestError {
            message: message.to_string(),
            cause: cause.map(Box::new),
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
        let wrapper = err("poll failed", Some(root));
        assert!(is_task_lost(&wrapper));
    }

    #[test]
    fn is_task_lost_unknown_taskid_in_message() {
        let e = err("unknown taskId xyz", None);
        assert!(is_task_lost(&e));
    }

    #[test]
    fn is_task_lost_unrelated_error_is_false() {
        let e = err("connection reset", None);
        assert!(!is_task_lost(&e));
    }
}
