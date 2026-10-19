//! Gated tool-call value object.
//! Mirrors Java `GatedToolCall` (1:1 file mirror) - a parked tool call
//! awaiting host approval; the registry tracks these per session.

use serde::{Deserialize, Serialize};

use super::gated_tool_call_status::GatedToolCallStatus;

/// A parked tool call awaiting host approval - mirrors Java `GatedToolCall`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatedToolCall {
    pub call_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments_json: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_user_query: Option<String>,
    #[serde(default = "GatedToolCallStatus::default")]
    pub status: GatedToolCallStatus,
}

impl GatedToolCall {
    /// Construct with the given call id and default `Waiting` status.
    ///
    /// Mirrors the Java builder's `callId` requirement; callers must ensure
    /// `call_id` is non-blank (the registry enforces this on `park`).
    pub fn new(call_id: impl Into<String>) -> Self {
        Self {
            call_id: call_id.into(),
            ..Default::default()
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.status == GatedToolCallStatus::Waiting
    }
    pub fn is_approved(&self) -> bool {
        self.status == GatedToolCallStatus::Approved
    }
    pub fn is_background(&self) -> bool {
        self.status == GatedToolCallStatus::Background
    }
    /// Resumable for sticky resume: `Waiting` or `Background` (NOT `Approved` -
    /// approved is considered in-flight, not resumable).
    pub fn is_resumable(&self) -> bool {
        self.is_waiting() || self.is_background()
    }

    /// Return a copy with an updated status - mirrors Java `withStatus`.
    pub fn with_status(&self, next: GatedToolCallStatus) -> Self {
        Self {
            status: next,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumable_excludes_approved() {
        let mut g = GatedToolCall::new("c1");
        assert!(g.is_resumable()); // Waiting
        g.status = GatedToolCallStatus::Approved;
        assert!(!g.is_resumable());
        g.status = GatedToolCallStatus::Background;
        assert!(g.is_resumable());
    }

    #[test]
    fn with_status_preserves_other_fields() {
        let g = GatedToolCall {
            call_id: "c1".into(),
            tool_name: Some("t".into()),
            ..Default::default()
        };
        let g2 = g.with_status(GatedToolCallStatus::Approved);
        assert_eq!(g2.tool_name, Some("t".into()));
        assert_eq!(g2.status, GatedToolCallStatus::Approved);
    }
}
