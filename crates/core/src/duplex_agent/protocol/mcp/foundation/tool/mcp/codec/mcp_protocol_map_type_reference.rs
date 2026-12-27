//! Typed JSON boundary corresponding to the SDK type token.
/// 以字符串作为字段名的 MCP 协议对象。
pub type Target = serde_json::Map<String, serde_json::Value>;
/// 将 RPC 结果转换成字段映射。
///
/// # Errors
/// 传入值并非对象时返回反序列化错误。
pub fn convert(value: serde_json::Value) -> serde_json::Result<Target> {
    serde_json::from_value(value)
}
