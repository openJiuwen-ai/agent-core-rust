//! Key constants for in-flight + background delegation state/metadata.
//! Mirrors Java `InFlightDelegationKeys` (final class holding
//! `public static final String` constants), ported as a unit struct exposing
//! associated `&str` constants so call sites read
//! `InFlightDelegationKeys::STATE_KEY` exactly as in Java.
//!
//! 2026-10-10：自 `duplexagent::schema` 下沉至此（纯常量、零依赖）。原因是
//! `single_agent::rail_writeback` 要写 `SUPPRESS_TOOL_RESULT`，而它属第 4 层
//! 之下不该上行命名 `duplexagent`——downstream 是同层集群里**唯一**声称这条
//! 边的人，下沉后 duplexagent 侧走 `schema/mod.rs` 的同一行 `pub use` 薄壳，
//! 全 crate 19 个消费文件的路径零改动。与 `gated_tool_call_keys` /
//! `pending_remote_delegation_keys` / `result_type_keys` /
//! `remote_delegation_stage_keys` 同款处置。

/// Key constants for in-flight + background delegation state/metadata.
/// Mirrors Java `InFlightDelegationKeys`.
pub struct InFlightDelegationKeys;
impl InFlightDelegationKeys {
    pub const STATE_KEY: &str = "in_flight_delegations";
    pub const SUPERSEDED_HOST_STATE_KEY: &str = "superseded_host_tasks";
    pub const METADATA_SYNTHETIC: &str = "synthetic";
    pub const METADATA_IN_FLIGHT: &str = "in_flight";
    pub const METADATA_DELEGATION_STATUS: &str = "delegation_status";
    pub const METADATA_DELEGATION_STATUS_EXECUTING: &str = "executing";
    pub const METADATA_TOOL_NAME: &str = "tool_name";
    pub const SUPPRESS_TOOL_RESULT: &str = "_background_delegation_suppress_tool_result";
    pub const METADATA_BACKGROUND_COMPLETION: &str = "background_completion";
    pub const METADATA_EVENT_BACKGROUND_COMPLETION: &str = "background_delegation_complete";
    pub const METADATA_EVENT_CALL_ID: &str = "background_delegation_call_id";
    pub const METADATA_EVENT_HOST_TASK_ID: &str = "background_delegation_host_task_id";
    pub const METADATA_EVENT_TOOL_NAME: &str = "background_delegation_tool_name";
    pub const METADATA_EVENT_DEFERRED_A2A_TASK_ID: &str = "background_delegation_a2a_task_id";
    pub const STATE_HOST_A2A_TASK_MAP: &str = "host_a2a_task_map";
    pub const METADATA_EVENT_REMOTE_DELEGATION_PROGRESS: &str = "remote_delegation_progress";
    pub const METADATA_EVENT_PROGRESS_STAGE: &str = "remote_delegation_progress_stage";
    pub const METADATA_EVENT_MCP_TASK_ID: &str = "remote_delegation_mcp_task_id";
    pub const METADATA_EVENT_CORRELATION_ID: &str = "remote_delegation_correlation_id";
    pub const METADATA_EVENT_A2A_TASK_ID: &str = "remote_delegation_a2a_task_id";
    pub const METADATA_EVENT_REMOTE_DELEGATION_PAYLOAD: &str = "remote_delegation_payload";
    pub const METADATA_EVENT_MCP_ASYNC_TASK_PROGRESS: &str = "mcp_async_task_progress";
    pub const METADATA_EVENT_SA_SESSION_ID: &str = "mcp_async_task_sa_session_id";
    pub const METADATA_EVENT_MCP_ASYNC_TASK_PAYLOAD: &str = "mcp_async_task_payload";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_completion_key_consistent_across_holders() {
        assert_eq!(
            InFlightDelegationKeys::METADATA_BACKGROUND_COMPLETION,
            crate::common::message_metadata_keys::MessageMetadataKeys::METADATA_BACKGROUND_COMPLETION
        );
    }
}
