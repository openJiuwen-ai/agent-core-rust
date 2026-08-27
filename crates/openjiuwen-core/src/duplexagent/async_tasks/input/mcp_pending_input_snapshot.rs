//! Internal read-only view of an open MCP pending input request, built by
//! `McpInputRespRail` for delegate-session resume hints. Mirrors Java
//! `McpPendingInputSnapshot` record.

/// `mcp_task_id`, `correlation_id`, example JSON, elicit message, and schema JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPendingInputSnapshot {
    pub mcp_task_id: String,
    pub correlation_id: String,
    pub example_content_json: String,
    pub elicit_message: String,
    pub requested_schema_json: String,
}

impl McpPendingInputSnapshot {
    pub fn new(
        mcp_task_id: impl Into<String>,
        correlation_id: impl Into<String>,
        example_content_json: impl Into<String>,
        elicit_message: impl Into<String>,
        requested_schema_json: impl Into<String>,
    ) -> Self {
        Self {
            mcp_task_id: mcp_task_id.into(),
            correlation_id: correlation_id.into(),
            example_content_json: example_content_json.into(),
            elicit_message: elicit_message.into(),
            requested_schema_json: requested_schema_json.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_populates_fields() {
        let s = McpPendingInputSnapshot::new(
            "mcp-1",
            "corr-1",
            "{\"text\":\"<填写>\"}",
            "请选择",
            "{\"type\":\"object\"}",
        );
        assert_eq!(s.mcp_task_id, "mcp-1");
        assert_eq!(s.correlation_id, "corr-1");
        assert_eq!(s.example_content_json, "{\"text\":\"<填写>\"}");
        assert_eq!(s.elicit_message, "请选择");
        assert_eq!(s.requested_schema_json, "{\"type\":\"object\"}");
    }
}
