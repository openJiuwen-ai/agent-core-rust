//! Typed JSON boundary corresponding to the SDK type token.
/// 未指定具体结构的 MCP JSON 数据。
pub type Target = serde_json::Value;
/// 解码任意合法 JSON 值。
///
/// # Errors
/// 语法错误或输入中包含多余数据时返回反序列化错误。
pub fn decode(input: &str) -> serde_json::Result<Target> {
    serde_json::from_str(input)
}
