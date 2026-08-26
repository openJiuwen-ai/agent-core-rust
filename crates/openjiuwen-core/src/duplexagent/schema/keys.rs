//! Metadata / state key constants for the duplex-agent delegation flow.
//!
//! Mirrors Java `InFlightDelegationKeys`, `MessageMetadataKeys`,
//! `PendingRemoteDelegationKeys`, and `ResultTypeKeys` - final classes holding
//! only `public static final String` constants. Each is ported as a unit struct
//! exposing associated `&str` constants, so call sites read
//! `InFlightDelegationKeys::STATE_KEY` exactly as in Java.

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

/// Key constants stamped onto chat messages by [`super::message_stamper`].
/// Mirrors Java `MessageMetadataKeys`.
pub struct MessageMetadataKeys;
impl MessageMetadataKeys {
    pub const TASK_REF_KEY: &str = "task_ref";
    pub const UATA_TAG_KEY: &str = "uata_tag";
    pub const UA_TURN_SEQ_KEY: &str = "ua_turn_seq";
    pub const MODEL_CALL_EPHEMERAL_KEY: &str = "model_call_ephemeral";
    pub const METADATA_BACKGROUND_COMPLETION: &str = "background_completion";
    pub const METADATA_EVENT_ID: &str = "event_id";
}

/// Key constants for pending remote (A2A) delegation state.
/// Mirrors Java `PendingRemoteDelegationKeys`.
pub struct PendingRemoteDelegationKeys;
impl PendingRemoteDelegationKeys {
    pub const STATE_KEY: &str = "openjiuwen.pending_remote_delegation";
    pub const PROMPT_INJECTED_EXTRA: &str = "pending_delegation_prompt_injected";
    /// Delimiter inside a delegate session id: `<saSessionId>:delegate:<child>`.
    pub const DELEGATE_SESSION_INFIX: &str = ":delegate:";
    pub const REMOTE_BASE_URL: &str = "remote_base_url";
    pub const RESUME_ARG: &str = "resume";
    pub const ACTIVE_CHILD_CONVERSATION_KEY: &str = "active_child_conversation_id";
    pub const RESUME_CALL_EXTRA: &str = "pending_delegation_resume_call";
}

/// Common `result_type` wire values on tool / A2A settle maps
/// (`MergedA2aResult`, host rails). Handoff / gated / progress use their own
/// keys. Mirrors Java `ResultTypeKeys`.
pub struct ResultTypeKeys;
impl ResultTypeKeys {
    pub const INPUT_REQUIRED: &str = "input_required";
    pub const ANSWER: &str = "answer";
    pub const COMPLETED: &str = "completed";
    pub const ERROR: &str = "error";

    /// True when `result_type` is an explicit terminal settle type.
    /// Missing / blank is not terminal (do not clear sticky pending on unknown).
    /// Mirrors Java `ResultTypeKeys.isTerminal`.
    pub fn is_terminal(result_type: Option<&str>) -> bool {
        let Some(rt) = result_type.map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            return false;
        };
        rt.eq_ignore_ascii_case(Self::ANSWER)
            || rt.eq_ignore_ascii_case(Self::COMPLETED)
            || rt.eq_ignore_ascii_case(Self::ERROR)
    }

    /// Mirrors Java `ResultTypeKeys.isInputRequired`.
    pub fn is_input_required(result_type: Option<&str>) -> bool {
        result_type
            .map(|s| s.trim())
            .is_some_and(|s| s.eq_ignore_ascii_case(Self::INPUT_REQUIRED))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delegate_infix_is_stable() {
        assert_eq!(
            PendingRemoteDelegationKeys::DELEGATE_SESSION_INFIX,
            ":delegate:"
        );
    }

    #[test]
    fn background_completion_key_consistent_across_holders() {
        assert_eq!(
            InFlightDelegationKeys::METADATA_BACKGROUND_COMPLETION,
            MessageMetadataKeys::METADATA_BACKGROUND_COMPLETION
        );
    }

    #[test]
    fn result_type_keys_terminal_detection() {
        assert!(ResultTypeKeys::is_terminal(Some("answer")));
        assert!(ResultTypeKeys::is_terminal(Some("COMPLETED")));
        assert!(ResultTypeKeys::is_terminal(Some("error")));
        assert!(!ResultTypeKeys::is_terminal(Some("input_required")));
        assert!(!ResultTypeKeys::is_terminal(Some("unknown")));
        assert!(!ResultTypeKeys::is_terminal(Some("")));
        assert!(!ResultTypeKeys::is_terminal(Some("   ")));
        assert!(!ResultTypeKeys::is_terminal(None));
    }

    #[test]
    fn result_type_keys_input_required_detection() {
        assert!(ResultTypeKeys::is_input_required(Some("input_required")));
        assert!(ResultTypeKeys::is_input_required(Some("INPUT_REQUIRED")));
        assert!(!ResultTypeKeys::is_input_required(Some("answer")));
        assert!(!ResultTypeKeys::is_input_required(None));
    }
}
