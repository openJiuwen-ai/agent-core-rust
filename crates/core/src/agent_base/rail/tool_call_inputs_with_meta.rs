//! 双工工具回调使用的 MCP 请求和响应元数据。通过展平基础字段兼容其他工具回调。

use serde::{Deserialize, Serialize};

use super::{EventInputs, ToolCallInputs};

/// 保留基础工具调用字段，另携带请求和响应各自的 MCP `_meta`。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCallInputsWithMeta {
    #[serde(flatten)]
    pub base: ToolCallInputs,
    /// 发往 MCP 服务的请求元数据。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_request_meta: Option<serde_json::Map<String, serde_json::Value>>,
    /// MCP 服务返回的响应元数据。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_response_meta: Option<serde_json::Map<String, serde_json::Value>>,
}

impl EventInputs for ToolCallInputsWithMeta {}

impl ToolCallInputsWithMeta {
    /// 保留调用前回调改写的参数和请求元数据，再写入执行结果供调用后回调读取。
    #[cfg(feature = "duplex_core")]
    pub(crate) fn with_response(
        self,
        result: serde_json::Value,
        message: Option<&crate::models::ToolMessage>,
        response: Option<serde_json::Map<String, serde_json::Value>>,
    ) -> Self {
        let mut builder =
            super::tool_call_inputs_with_meta_builder::ToolCallInputsWithMetaBuilder::from_inputs(
                self.base,
            )
            .tool_result(result);
        if let Some(msg) = message {
            builder = builder.tool_msg(msg);
        }
        if let Some(meta) = self.tool_request_meta {
            builder = builder.tool_request_meta(meta);
        }
        if let Some(meta) = response
            .filter(|m| !m.is_empty())
            .or(self.tool_response_meta)
        {
            builder = builder.tool_response_meta(meta);
        }
        builder.build()
    }

    /// 使用当前工具调用初始化回调输入，请求和响应元数据默认为空。
    pub fn from_tool_call(tool_call: &crate::models::tool_call::ToolCall) -> Self {
        Self::from(tool_call)
    }
}

impl From<&crate::models::tool_call::ToolCall> for ToolCallInputsWithMeta {
    fn from(tool_call: &crate::models::tool_call::ToolCall) -> Self {
        super::tool_call_inputs_with_meta_builder::ToolCallInputsWithMetaBuilder::default()
            .tool_call(tool_call)
            .tool_name(tool_call.name.clone())
            .tool_args(serde_json::Value::String(tool_call.arguments.clone()))
            .build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::tool_call::ToolCall;

    /// `ToolCallInputsWithMeta::from_tool_call` seeds the base fields and leaves
    /// both `_meta` maps unset (java `from` leaves them null).
    #[test]
    fn tool_call_inputs_with_meta_from_tool_call() {
        let tc = ToolCall::new("tc-1", "search", r#"{"q": "rust"}"#);
        let inputs = ToolCallInputsWithMeta::from_tool_call(&tc);
        let direct = ToolCallInputsWithMeta::from(&tc);
        assert_eq!(
            serde_json::to_value(&direct).unwrap(),
            serde_json::to_value(&inputs).unwrap()
        );
        assert_eq!(
            direct.base.tool_call,
            Some(serde_json::to_value(&tc).unwrap())
        );
        assert_eq!(inputs.base.tool_name, "search");
        assert_eq!(
            inputs.base.tool_args,
            serde_json::Value::String(r#"{"q": "rust"}"#.to_string())
        );
        assert!(inputs.base.tool_result.is_none());
        assert!(inputs.tool_request_meta.is_none());
        assert!(inputs.tool_response_meta.is_none());
    }

    /// The struct round-trips through JSON with the same shape the java
    /// subclass produces, so `ctx.inputs` (`Value`) can be deserialized back.
    #[test]
    fn tool_call_inputs_with_meta_json_roundtrip() {
        let tc = ToolCall::new("tc-2", "echo", "{}");
        let mut inputs = ToolCallInputsWithMeta::from_tool_call(&tc);
        let mut req = serde_json::Map::new();
        req.insert("session".to_string(), serde_json::json!({"id": "s1"}));
        inputs.tool_request_meta = Some(req);
        let json = serde_json::to_value(&inputs).expect("serialize");
        // Flattened base fields are top-level, meta maps are siblings.
        assert_eq!(json["tool_name"], "echo");
        assert_eq!(json["tool_request_meta"]["session"]["id"], "s1");
        let back: ToolCallInputsWithMeta = serde_json::from_value(json).expect("deserialize");
        assert_eq!(back.base.tool_name, "echo");
        assert_eq!(back.tool_request_meta.unwrap()["session"]["id"], "s1");
    }
}
