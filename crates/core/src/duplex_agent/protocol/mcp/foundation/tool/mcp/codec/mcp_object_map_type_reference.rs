//! Typed JSON boundary corresponding to the SDK type token.
/// MCP JSON 对象及其任意类型的字段。
pub type Target = serde_json::Map<String, serde_json::Value>;
/// 解码一条 JSON 对象。
///
/// # Errors
/// 根节点不是对象或 JSON 无效时返回反序列化错误。
pub fn decode(input: &str) -> serde_json::Result<Target> {
    serde_json::from_str(input)
}
