use serde_json::Value;

/// 结构化输出优先。多段或混合结果由调用者使用完整原文处理。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct McpResult {
    pub structured: Option<Value>,
    pub single_text: Option<String>,
}
impl McpResult {
    /// 提取结构化值或唯一文本，不合并混合内容。
    pub fn parse(result: &Value) -> Self {
        if let Some(structured) = result.get("structuredContent") {
            return Self {
                structured: Some(structured.clone()),
                single_text: None,
            };
        }
        let single_text = result["content"]
            .as_array()
            .filter(|a| a.len() == 1)
            .and_then(|a| a[0]["text"].as_str())
            .map(str::to_owned);
        Self {
            structured: None,
            single_text,
        }
    }
}
