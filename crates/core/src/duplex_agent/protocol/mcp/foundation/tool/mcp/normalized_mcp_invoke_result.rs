use serde_json::Value;
/// NormalizedMcpInvokeResult MCP tool output - mirrors Java `record NormalizedMcpInvokeResult`.
#[derive(Debug, Clone)]
pub struct NormalizedMcpInvokeResult {
    pub content: Value,
    pub response_meta: Value,
    pub error: bool,
}
