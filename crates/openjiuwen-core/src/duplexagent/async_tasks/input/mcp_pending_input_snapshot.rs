//! Internal read-only view of an open MCP pending input request, built by
//! `McpInputRespRail` for delegate-session resume hints. Mirrors Java
//! `McpPendingInputSnapshot` record.

/// `mcp_task_id`, `correlation_id`, and a JSON example string for the elicited
/// content. All fields are owned and may be empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPendingInputSnapshot {
    pub mcp_task_id: String,
    pub correlation_id: String,
    pub example_content_json: String,
}

impl McpPendingInputSnapshot {
    pub fn new(
        mcp_task_id: impl Into<String>,
        correlation_id: impl Into<String>,
        example_content_json: impl Into<String>,
    ) -> Self {
        Self {
            mcp_task_id: mcp_task_id.into(),
            correlation_id: correlation_id.into(),
            example_content_json: example_content_json.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_populates_fields() {
        let s = McpPendingInputSnapshot::new("mcp-1", "corr-1", "{\"text\":\"<填写>\"}");
        assert_eq!(s.mcp_task_id, "mcp-1");
        assert_eq!(s.correlation_id, "corr-1");
        assert_eq!(s.example_content_json, "{\"text\":\"<填写>\"}");
    }
}
