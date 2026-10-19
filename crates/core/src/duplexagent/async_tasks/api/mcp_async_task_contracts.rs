//! Shared constants for async MCP task invocation and input-response handling.
//! Mirrors Java `McpAsyncTaskContracts`.

pub struct McpAsyncTaskContracts {
    _private: (),
}

impl McpAsyncTaskContracts {
    pub const REQUEST_META_KWARG: &'static str = "mcp_request_meta";
    pub const RESPONSE_META_SINK_KWARG: &'static str = "mcp_response_meta_sink";
    pub const MCP_ASYNC_TASK_CONTROLLER_KWARG: &'static str = "_mcp_async_task_controller";
    pub const MCP_ASYNC_TASK_SINK_KWARG: &'static str = "_mcp_async_task_sink";
    pub const MCP_ASYNC_TASK_PROMPTS_KWARG: &'static str = "_mcp_async_task_prompts";
    pub const ASYNC_TASK_ID_KEY: &'static str = "async_task_id";
    pub const SUBMIT_MCP_INPUT_RESP_TOOL: &'static str = "submit_mcp_input_resp";
    pub const RESULT_TYPE_HANDOFF: &'static str = "background_delegation_handoff";
    pub const MCP_RESUME_HINT_INJECTED: &'static str = "_mcp_resume_hint_injected";
    pub const TASK_LOST_MESSAGE: &'static str = "MCP 服务重启导致任务丢失，请重新发起";
    pub const CONNECTION_LOST_MESSAGE: &'static str =
        "MCP 服务连接中断，请检查服务是否正常运行后重试";
    /// Shown when resume targets a terminal or unreachable MCP task.
    pub const TASK_UNAVAILABLE_MESSAGE: &'static str = "MCP 任务已结束或不可用，请重新发起";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_java() {
        assert_eq!(
            McpAsyncTaskContracts::REQUEST_META_KWARG,
            "mcp_request_meta"
        );
        assert_eq!(
            McpAsyncTaskContracts::RESPONSE_META_SINK_KWARG,
            "mcp_response_meta_sink"
        );
        assert_eq!(McpAsyncTaskContracts::ASYNC_TASK_ID_KEY, "async_task_id");
        assert_eq!(
            McpAsyncTaskContracts::SUBMIT_MCP_INPUT_RESP_TOOL,
            "submit_mcp_input_resp"
        );
        assert_eq!(
            McpAsyncTaskContracts::RESULT_TYPE_HANDOFF,
            "background_delegation_handoff"
        );
        assert_eq!(
            McpAsyncTaskContracts::TASK_LOST_MESSAGE,
            "MCP 服务重启导致任务丢失，请重新发起"
        );
        assert_eq!(
            McpAsyncTaskContracts::CONNECTION_LOST_MESSAGE,
            "MCP 服务连接中断，请检查服务是否正常运行后重试"
        );
        assert_eq!(
            McpAsyncTaskContracts::TASK_UNAVAILABLE_MESSAGE,
            "MCP 任务已结束或不可用，请重新发起"
        );
    }
}
