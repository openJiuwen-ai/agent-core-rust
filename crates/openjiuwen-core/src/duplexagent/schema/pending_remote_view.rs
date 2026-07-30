//! Pending remote (A2A) delegation view DTO.
//!
//! Mirrors Java `record PendingRemoteView` - a read-only application view of a
//! pending remote delegation. All string components are nullable (Java record
//! permits nulls); `async_mcp_in_flight` is a primitive boolean.

use serde::{Deserialize, Serialize};

/// Read-only view of a pending remote delegation - mirrors Java
/// `PendingRemoteView`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRemoteView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a2a_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_prompt: Option<String>,
    #[serde(default)]
    pub async_mcp_in_flight: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camel_case_round_trip() {
        let v = PendingRemoteView {
            remote_agent_id: Some("agent-1".into()),
            child_conversation_id: Some("child".into()),
            async_mcp_in_flight: true,
            ..Default::default()
        };
        let json = serde_json::to_string(&v).unwrap();
        assert!(json.contains("\"remoteAgentId\":\"agent-1\""));
        assert!(json.contains("\"asyncMcpInFlight\":true"));
        // absent optional fields are skipped
        assert!(!json.contains("remoteBaseUrl"));
        let back: PendingRemoteView = serde_json::from_str(&json).unwrap();
        assert_eq!(back, v);
    }
}
