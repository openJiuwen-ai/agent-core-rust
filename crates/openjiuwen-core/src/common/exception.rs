use serde::{Deserialize, Serialize};
use std::fmt;

/// Unified StatusCode enum — the primary semantic identifier for errors.
///
/// StatusCode identifies *which module, which failure*. Exception class
/// encodes *control-flow semantics* (retry / abort / terminate). The two
/// are orthogonal and bound through the error hierarchy.
///
/// Code ranges follow the Python convention:
/// - AGENT: 120000–129999
/// - MODEL: 181000–181999
/// - TOOL: 182000–182999
/// - COMMON: 188000–188999
/// - SESSION: 190000–198999
/// - SYS_OPERATION: 199000–199999
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusCode {
    Success = 0,
    Error = -1,

    // Agent 120000–129999
    AgentControllerRuntimeError = 120100,
    AgentControllerTaskExecutionError = 120110,
    AgentControllerEventQueueError = 120120,
    AgentControllerEventHandlerError = 120130,
    AgentControllerTaskParamError = 120140,
    AgentToolNotFound = 120200,

    // Runner 130000–139999
    RunnerError = 130000,
    RunnerRunAgentError = 130100,
    ResourceProviderInvalid = 130200,
    RemoteAgentExecutionError = 130300,
    // MCP server resource errors - numeric values mirror Java StatusCode
    // (110510-110515) so errors surfacing across the JNI boundary match.
    ResourceMcpServerParamInvalid = 110510,
    ResourceMcpServerConnectionError = 110511,
    ResourceMcpServerAddError = 110512,
    ResourceMcpServerRefreshError = 110513,
    ResourceMcpServerRemoveError = 110514,
    ResourceMcpToolGetError = 110515,

    // Context 140000–149999
    ContextEngineError = 140000,

    // Model 181000–181999
    ModelServiceConfigError = 181000,
    ModelProviderInvalid = 181001,
    ModelCallFailed = 181002,

    // Tool 182000–182999
    ToolCardInvalid = 182000,
    ToolExecutionError = 182100,
    // MCP tool errors - numeric values mirror Java StatusCode.
    ToolStreamNotSupported = 182010,
    ToolMcpClientNotSupported = 182300,
    ToolMcpExecutionError = 182301,

    // Common 188000–188999
    ConfigError = 188000,
    ParamError = 188001,

    // Session 190000–198999
    SessionError = 190000,
    SessionNotFoundError = 190001,

    // SysOperation 199000–199999
    SysOperationError = 199000,
    SysOperationCardParamError = 199002,
}

impl StatusCode {
    pub fn code(&self) -> i32 {
        *self as i32
    }

    pub fn name(&self) -> &'static str {
        match self {
            StatusCode::Success => "SUCCESS",
            StatusCode::Error => "ERROR",
            StatusCode::AgentControllerRuntimeError => "AGENT_CONTROLLER_RUNTIME_ERROR",
            StatusCode::AgentControllerTaskExecutionError => "AGENT_CONTROLLER_TASK_EXECUTION_ERROR",
            StatusCode::AgentControllerEventQueueError => "AGENT_CONTROLLER_EVENT_QUEUE_ERROR",
            StatusCode::AgentControllerEventHandlerError => "AGENT_CONTROLLER_EVENT_HANDLER_ERROR",
            StatusCode::AgentControllerTaskParamError => "AGENT_CONTROLLER_TASK_PARAM_ERROR",
            StatusCode::AgentToolNotFound => "AGENT_TOOL_NOT_FOUND",
            StatusCode::RunnerError => "RUNNER_ERROR",
            StatusCode::RunnerRunAgentError => "RUNNER_RUN_AGENT_ERROR",
            StatusCode::ResourceProviderInvalid => "RESOURCE_PROVIDER_INVALID",
            StatusCode::RemoteAgentExecutionError => "REMOTE_AGENT_EXECUTION_ERROR",
            StatusCode::ResourceMcpServerParamInvalid => "RESOURCE_MCP_SERVER_PARAM_INVALID",
            StatusCode::ResourceMcpServerConnectionError => "RESOURCE_MCP_SERVER_CONNECTION_ERROR",
            StatusCode::ResourceMcpServerAddError => "RESOURCE_MCP_SERVER_ADD_ERROR",
            StatusCode::ResourceMcpServerRefreshError => "RESOURCE_MCP_SERVER_REFRESH_ERROR",
            StatusCode::ResourceMcpServerRemoveError => "RESOURCE_MCP_SERVER_REMOVE_ERROR",
            StatusCode::ResourceMcpToolGetError => "RESOURCE_MCP_TOOL_GET_ERROR",
            StatusCode::ContextEngineError => "CONTEXT_ENGINE_ERROR",
            StatusCode::ModelServiceConfigError => "MODEL_SERVICE_CONFIG_ERROR",
            StatusCode::ModelProviderInvalid => "MODEL_PROVIDER_INVALID",
            StatusCode::ModelCallFailed => "MODEL_CALL_FAILED",
            StatusCode::ToolCardInvalid => "TOOL_CARD_INVALID",
            StatusCode::ToolExecutionError => "TOOL_EXECUTION_ERROR",
            StatusCode::ToolStreamNotSupported => "TOOL_STREAM_NOT_SUPPORTED",
            StatusCode::ToolMcpClientNotSupported => "TOOL_MCP_CLIENT_NOT_SUPPORTED",
            StatusCode::ToolMcpExecutionError => "TOOL_MCP_EXECUTION_ERROR",
            StatusCode::ConfigError => "CONFIG_ERROR",
            StatusCode::ParamError => "PARAM_ERROR",
            StatusCode::SessionError => "SESSION_ERROR",
            StatusCode::SessionNotFoundError => "SESSION_NOT_FOUND_ERROR",
            StatusCode::SysOperationError => "SYS_OPERATION_ERROR",
            StatusCode::SysOperationCardParamError => "SYS_OPERATION_CARD_PARAM_ERROR",
        }
    }

    /// Is this a validation-type error (input/constraint wrong, retry pointless)?
    pub fn is_validation(&self) -> bool {
        matches!(
            self,
            StatusCode::ToolCardInvalid
                | StatusCode::ModelProviderInvalid
                | StatusCode::ConfigError
                | StatusCode::ParamError
                | StatusCode::AgentControllerTaskParamError
                | StatusCode::ResourceProviderInvalid
                | StatusCode::ContextEngineError
                | StatusCode::ResourceMcpServerParamInvalid
                | StatusCode::ToolStreamNotSupported
                | StatusCode::ToolMcpClientNotSupported
        )
    }

    /// Is this an execution-type error (runtime failure, potentially recoverable)?
    pub fn is_execution(&self) -> bool {
        matches!(
            self,
            StatusCode::AgentControllerRuntimeError
                | StatusCode::AgentControllerTaskExecutionError
                | StatusCode::AgentControllerEventQueueError
                | StatusCode::AgentControllerEventHandlerError
                | StatusCode::ModelCallFailed
                | StatusCode::ToolExecutionError
                | StatusCode::SysOperationError
                | StatusCode::RunnerRunAgentError
                | StatusCode::RemoteAgentExecutionError
                | StatusCode::ResourceMcpServerConnectionError
                | StatusCode::ResourceMcpServerAddError
                | StatusCode::ResourceMcpServerRefreshError
                | StatusCode::ResourceMcpServerRemoveError
                | StatusCode::ResourceMcpToolGetError
                | StatusCode::ToolMcpExecutionError
        )
    }
}

impl fmt::Display for StatusCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", self.name(), self.code())
    }
}

/// Framework unified exception base.
///
/// StatusCode is the primary semantic identifier.
/// The error class hierarchy encodes control semantics:
/// - FrameworkError: fatal, not recoverable (infrastructure broken)
/// - ValidationError: not fatal, not recoverable (input wrong)
/// - ExecutionError: not fatal, recoverable (runtime, can retry)
#[derive(Debug, thiserror::Error)]
pub enum BaseError {
    #[error("Framework error [{status}]: {message}")]
    Framework {
        status: StatusCode,
        message: String,
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
    },

    #[error("Validation error [{status}]: {message}")]
    Validation {
        status: StatusCode,
        message: String,
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
    },

    #[error("Execution error [{status}]: {message}")]
    Execution {
        status: StatusCode,
        message: String,
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
    },
}

impl BaseError {
    pub fn status(&self) -> StatusCode {
        match self {
            BaseError::Framework { status, .. } => *status,
            BaseError::Validation { status, .. } => *status,
            BaseError::Execution { status, .. } => *status,
        }
    }

    pub fn code(&self) -> i32 {
        self.status().code()
    }

    pub fn message(&self) -> &str {
        match self {
            BaseError::Framework { message, .. } => message,
            BaseError::Validation { message, .. } => message,
            BaseError::Execution { message, .. } => message,
        }
    }

    pub fn is_fatal(&self) -> bool {
        matches!(self, BaseError::Framework { .. })
    }

    pub fn is_recoverable(&self) -> bool {
        matches!(self, BaseError::Execution { .. })
    }

    pub fn to_dict(&self) -> serde_json::Value {
        serde_json::json!({
            "code": self.code(),
            "status": self.status().name(),
            "message": self.message(),
        })
    }
}

/// Build an error from StatusCode, auto-selecting the class based on code semantics.
pub fn build_error(status: StatusCode, message: impl Into<String>) -> BaseError {
    let msg = message.into();
    if status.is_validation() {
        BaseError::Validation {
            status,
            message: msg,
            source: None,
        }
    } else if status.is_execution() {
        BaseError::Execution {
            status,
            message: msg,
            source: None,
        }
    } else {
        BaseError::Framework {
            status,
            message: msg,
            source: None,
        }
    }
}

/// Build an error with an underlying cause.
pub fn build_error_with_cause(
    status: StatusCode,
    message: impl Into<String>,
    cause: impl std::error::Error + Send + Sync + 'static,
) -> BaseError {
    let msg = message.into();
    let source = Some(Box::new(cause) as Box<dyn std::error::Error + Send + Sync>);
    if status.is_validation() {
        BaseError::Validation { status, message: msg, source }
    } else if status.is_execution() {
        BaseError::Execution { status, message: msg, source }
    } else {
        BaseError::Framework { status, message: msg, source }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_code_values() {
        assert_eq!(StatusCode::Success.code(), 0);
        assert_eq!(StatusCode::Error.code(), -1);
        assert_eq!(StatusCode::ModelServiceConfigError.code(), 181000);
        assert_eq!(StatusCode::ToolExecutionError.code(), 182100);
    }

    #[test]
    fn status_code_name() {
        assert_eq!(StatusCode::Success.name(), "SUCCESS");
        assert_eq!(StatusCode::ModelProviderInvalid.name(), "MODEL_PROVIDER_INVALID");
    }

    #[test]
    fn status_code_display() {
        assert_eq!(format!("{}", StatusCode::Success), "SUCCESS(0)");
        assert_eq!(format!("{}", StatusCode::ModelCallFailed), "MODEL_CALL_FAILED(181002)");
    }

    #[test]
    fn status_code_classification() {
        assert!(StatusCode::ModelProviderInvalid.is_validation());
        assert!(StatusCode::ToolCardInvalid.is_validation());
        assert!(!StatusCode::Success.is_validation());
        assert!(StatusCode::ModelCallFailed.is_execution());
        assert!(StatusCode::AgentControllerRuntimeError.is_execution());
        assert!(!StatusCode::Success.is_execution());
    }

    #[test]
    fn build_error_auto_classifies() {
        let validation = build_error(StatusCode::ParamError, "bad param");
        assert!(matches!(validation, BaseError::Validation { .. }));

        let execution = build_error(StatusCode::ModelCallFailed, "call failed");
        assert!(matches!(execution, BaseError::Execution { .. }));

        let framework = build_error(StatusCode::Error, "generic error");
        assert!(matches!(framework, BaseError::Framework { .. }));
    }

    #[test]
    fn base_error_accessors() {
        let e = build_error(StatusCode::SessionNotFoundError, "not found");
        assert_eq!(e.code(), 190001);
        assert_eq!(e.message(), "not found");
        // SessionNotFoundError is neither validation nor execution → Framework (fatal)
        assert!(e.is_fatal());
        assert!(!e.is_recoverable());
    }

    #[test]
    fn base_error_to_dict() {
        let e = build_error(StatusCode::ConfigError, "config broke");
        let dict = e.to_dict();
        assert_eq!(dict["code"], 188000);
        assert_eq!(dict["status"], "CONFIG_ERROR");
    }
}
