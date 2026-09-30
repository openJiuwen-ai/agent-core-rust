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

use std::error::Error;
use std::io;

use rmcp::ServiceError;

/// Returns true when the failure is likely due to a broken transport connection.
///
/// Walks the full cause chain via [`Error::source()`], mirroring Java
/// `McpTransportFailures.isConnectionFailure(Throwable)`.
pub fn is_connection_failure(error: Option<&(dyn Error + 'static)>) -> bool {
    let Some(error) = error else {
        return false;
    };
    let mut current: &(dyn Error + 'static) = error;
    loop {
        if is_connection_failure_type(current) {
            return true;
        }
        match current.source() {
            Some(next) => current = next,
            None => return false,
        }
    }
}

fn is_connection_failure_type(error: &(dyn Error + 'static)) -> bool {
    if error.is::<io::Error>() {
        return true;
    }
    matches!(
        error.downcast_ref::<ServiceError>(),
        Some(
            ServiceError::TransportClosed
                | ServiceError::TransportSend(_)
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use crate::common::exception::{build_error_with_cause, StatusCode};

    #[test]
    fn io_error_in_chain_is_connection_failure() {
        let io_err = io::Error::new(io::ErrorKind::ConnectionReset, "connection reset");
        let wrapped = build_error_with_cause(
            StatusCode::ToolMcpExecutionError,
            "transport error",
            io_err,
        );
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
