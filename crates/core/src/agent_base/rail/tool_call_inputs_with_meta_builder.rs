//! 将工具请求、消息和两侧元信息装配为一次 Rail 调用的独立快照。
use super::ToolCallInputsWithMeta;
use crate::models::{ToolCall, ToolMessage};
use serde_json::{Map, Value};

#[derive(Default)]
pub(super) struct ToolCallInputsWithMetaBuilder(ToolCallInputsWithMeta);
impl ToolCallInputsWithMetaBuilder {
    /// 保留调用标识和工具参数。
    pub(super) fn from_inputs(base: super::ToolCallInputs) -> Self {
        Self(ToolCallInputsWithMeta {
            base,
            ..Default::default()
        })
    }
    pub(super) fn tool_call(mut self, tool_call: &ToolCall) -> Self {
        self.0.base.tool_call = serde_json::to_value(tool_call).ok();
        self
    }
    /// 保存工具返回消息的完整结构。
    pub(super) fn tool_msg(mut self, tool_msg: &ToolMessage) -> Self {
        self.0.base.tool_msg = Some(serde_json::to_value(tool_msg).unwrap_or_else(|_| {
            serde_json::json!({
                "role": "tool",
                "content": tool_msg.content,
                "tool_call_id": tool_msg.tool_call_id,
                "name": tool_msg.name,
            })
        }));
        self
    }
    /// 指定工具名。
    pub(super) fn tool_name(mut self, tool_name: String) -> Self {
        self.0.base.tool_name = tool_name;
        self
    }
    /// 设置输入，支持原始字符串或已解析的参数。
    pub(super) fn tool_args(mut self, tool_args: Value) -> Self {
        self.0.base.tool_args = tool_args;
        self
    }
    /// 记录已执行的工具结果。
    pub(super) fn tool_result(mut self, tool_result: Value) -> Self {
        self.0.base.tool_result = Some(tool_result);
        self
    }
    /// 附加请求元信息。
    pub(super) fn tool_request_meta(mut self, tool_request_meta: Map<String, Value>) -> Self {
        self.0.tool_request_meta = Some(tool_request_meta);
        self
    }
    /// 附加响应元信息。
    pub(super) fn tool_response_meta(mut self, tool_response_meta: Map<String, Value>) -> Self {
        self.0.tool_response_meta = Some(tool_response_meta);
        self
    }
    /// 完成装配并转交快照所有权。
    pub(super) fn build(self) -> ToolCallInputsWithMeta {
        self.0
    }
}

#[test]
fn preserves_message_and_independent_metadata() {
    use serde_json::json;
    let call = ToolCall::new("c1", "fetch", "{}");
    let msg = ToolMessage::new("c1", "done");
    let input = ToolCallInputsWithMetaBuilder::default()
        .tool_call(&call)
        .tool_name("fetch".into())
        .tool_args(json!({"page": 1}))
        .tool_result(json!({"ok": true}))
        .tool_msg(&msg)
        .tool_request_meta(Map::from_iter([("stage".into(), json!("start"))]))
        .tool_response_meta(Map::from_iter([("stage".into(), json!("finish"))]))
        .build();
    assert_eq!(input.base.tool_msg.unwrap()["tool_call_id"], "c1");
    assert_eq!(input.tool_request_meta.unwrap()["stage"], "start");
    assert_eq!(input.tool_response_meta.unwrap()["stage"], "finish");
}
