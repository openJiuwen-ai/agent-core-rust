/// Parsed HTTP transport target: the SDK transport base URI and the endpoint
/// path/query. Mirrors Java `record ParsedMcpHttpTarget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMcpHttpTarget {
    pub base_uri: String,
    pub endpoint: String,
}
