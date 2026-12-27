//! Detects transport-layer MCP failures that warrant reconnect / user-facing
//! connection-lost messaging. Mirrors Java `McpTransportFailures`.
//!
//! Java type mapping (MCP Java SDK → rmcp):
//! - `IOException` → [`io::Error`]
//! - `McpTransportException` → [`ServiceError::TransportSend`]
//! - `McpTransportSessionClosedException` → [`ServiceError::TransportClosed`]
//! - `McpTransportSessionNotFoundException` → typically surfaces as
//!   [`ServiceError::TransportClosed`] or [`ServiceError::TransportSend`] on the
//!   client; there is no dedicated rmcp session-not-found type on the wire.

use crate::common::exception::{BaseError, StatusCode};
use std::error::Error;

/// 宿主和 SDK 可能以不同错误类型携带同一个传输异常。
pub type Throwable = dyn Error + 'static;
/// 识别应当重连的传输错误，保留普通业务错误的原始语义。
pub struct McpTransportFailures;
use std::io;

use rmcp::ServiceError;

/// Returns true when the failure is likely due to a broken transport connection.
///
/// Walks the full cause chain via [`Error::source()`], mirroring Java
/// `McpTransportFailures.isConnectionFailure(Throwable)`.
pub fn is_connection_failure(error: Option<&Throwable>) -> bool {
    error.is_some_and(McpTransportFailures::is_connection_failure)
}

impl McpTransportFailures {
    /// 检查完整异常链，区分可重连的传输失败和正常的业务错误。
    pub fn is_connection_failure(throwable: &Throwable) -> bool {
        let mut cursor = Some(throwable);
        while let Some(error) = cursor {
            if is_connection_failure_type(error) || Self::is_sdk_session_terminated(error) {
                return true;
            }
            cursor = error.source();
        }
        false
    }

    /// SDK 未携带具体传输异常时，仅匹配 MCP 执行错误中的原始会话终止消息。
    pub fn is_sdk_session_terminated(throwable: &Throwable) -> bool {
        throwable.downcast_ref::<BaseError>().is_some_and(|error| {
            error.status() == StatusCode::ToolMcpExecutionError
                && error.source().is_none()
                && error.message() == "MCP session with server terminated"
        })
    }
}

fn is_connection_failure_type(error: &(dyn Error + 'static)) -> bool {
    if error.is::<io::Error>() {
        return true;
    }
    matches!(
        error.downcast_ref::<ServiceError>(),
        Some(ServiceError::TransportClosed | ServiceError::TransportSend(_))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use crate::common::exception::{build_error_with_cause, StatusCode};

    #[test]
    fn sdk_termination_requires_an_exact_mcp_error_and_follows_causes() {
        use crate::common::exception::build_error;
        const TEXT: &str = "MCP session with server terminated";
        let exact = build_error(StatusCode::ToolMcpExecutionError, TEXT);
        assert!(McpTransportFailures::is_sdk_session_terminated(&exact));
        let outer = build_error_with_cause(StatusCode::ToolMcpExecutionError, "outer", exact);
        assert!(is_connection_failure(Some(&outer)));
        assert!(!is_connection_failure(None));
        for message in [
            TEXT.to_lowercase(),
            format!("{TEXT} "),
            format!("remote: {TEXT}"),
        ] {
            let error = build_error(StatusCode::ToolMcpExecutionError, message);
            assert!(!is_connection_failure(Some(&error)));
        }
        let unrelated = build_error(StatusCode::ModelCallFailed, TEXT);
        assert!(!is_connection_failure(Some(&unrelated)));
        let rpc_error = build_error_with_cause(
            StatusCode::ToolMcpExecutionError,
            TEXT,
            ServiceError::McpError(rmcp::ErrorData::invalid_params("bad", None)),
        );
        assert!(!is_connection_failure(Some(&rpc_error)));
    }

    #[test]
    fn io_error_in_chain_is_connection_failure() {
        let io_err = io::Error::new(io::ErrorKind::ConnectionReset, "connection reset");
        let wrapped =
            build_error_with_cause(StatusCode::ToolMcpExecutionError, "transport error", io_err);
        assert!(is_connection_failure(Some(&wrapped)));
    }

    #[test]
    fn service_transport_closed_is_connection_failure() {
        let wrapped = build_error_with_cause(
            StatusCode::ToolMcpExecutionError,
            "mcp send failed",
            ServiceError::TransportClosed,
        );
        assert!(is_connection_failure(Some(&wrapped)));
    }

    #[test]
    fn service_transport_send_is_connection_failure() {
        use rmcp::transport::DynamicTransportError;
        let inner = io::Error::new(io::ErrorKind::ConnectionRefused, "connection refused");
        let transport = DynamicTransportError::from_parts(
            "test",
            std::any::TypeId::of::<()>(),
            Box::new(inner),
        );
        let wrapped = build_error_with_cause(
            StatusCode::ToolMcpExecutionError,
            "transport send failed",
            ServiceError::TransportSend(transport),
        );
        assert!(is_connection_failure(Some(&wrapped)));
    }

    #[test]
    fn mcp_error_is_not_connection_failure() {
        use rmcp::ErrorData;
        let wrapped = build_error_with_cause(
            StatusCode::ToolMcpExecutionError,
            "rpc failed",
            ServiceError::McpError(ErrorData::invalid_params("bad", None)),
        );
        assert!(!is_connection_failure(Some(&wrapped)));
    }

    #[test]
    fn service_timeout_is_not_connection_failure() {
        let wrapped = build_error_with_cause(
            StatusCode::ToolMcpExecutionError,
            "timed out",
            ServiceError::Timeout {
                timeout: Duration::from_secs(20),
            },
        );
        assert!(!is_connection_failure(Some(&wrapped)));
    }
}
