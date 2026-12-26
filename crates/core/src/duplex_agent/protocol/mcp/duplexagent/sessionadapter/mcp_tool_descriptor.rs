use super::*;
use serde_json::Map;

/// 一条目录记录。保留供应商扩展，工具名必须是非空字符串。
#[derive(Clone, Debug)]
pub struct McpToolDescriptor {
    raw: Map<String, Value>,
}
impl McpToolDescriptor {
    /// 从目录记录构造描述，保留整数、空值及扩展字段。
    ///
    /// # Errors
    /// 非对象或缺少工具名时返回协议错误。
    pub fn parse(raw: Value) -> RpcResult<Self> {
        let Value::Object(raw) = raw else {
            return Err(RpcFailure::invalid("expected MCP descriptor"));
        };
        if raw
            .get("name")
            .and_then(Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
        {
            return Err(RpcFailure::invalid("missing tool name"));
        }
        Ok(Self { raw })
    }
    /// 返回只读的完整目录记录。
    pub fn raw(&self) -> &Map<String, Value> {
        &self.raw
    }
    /// 返回目录中的工具名。
    pub fn name(&self) -> &str {
        self.raw["name"].as_str().unwrap_or_default()
    }
    /// 返回工具描述，缺失时为空文本。
    pub fn description(&self) -> &str {
        self.raw
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
    /// 缺失输入约束时返回空对象。
    pub fn input_schema(&self) -> Value {
        self.raw
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| json!({}))
    }
    /// 同时声明幂等行为和操作键支持时才能安全去重。
    pub fn supports_deduplication(&self) -> bool {
        self.raw
            .get("annotations")
            .and_then(|v| v["idempotentHint"].as_bool())
            == Some(true)
            && self
                .raw
                .get("_meta")
                .and_then(|v| v["openjiuwen/idempotencyKey"].as_bool())
                == Some(true)
    }
}
