//! `HandoffTool` — `HandoffTeam` 注入给每个 agent 的转手工具（M16）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.handoff.handoff_tool`
//! （`handoff_tool.py`，81 行）：`HandoffTeam` 自动往每个 agent 的 AbilityManager
//! 里塞一把 `transfer_to_{target_id}` 工具，agent 调它即表示"把活交给
//! `target_id`"；调用结果就是 [`handoff_signal`](super::handoff_signal) 认的
//! 三键载荷。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HandoffTool(target_id, target_description="")` | [`HandoffTool::new`] | 两个 `&str` |
//! | `Tool` 基类 | [`Tool`] trait（`card()` / `invoke`） | 见差异 1 |
//! | `invoke(inputs, **kwargs)` | `Tool::invoke(Value)` | 见差异 2 |
//! | `stream(inputs, **kwargs)` | `Tool::invoke_as_stream(Value)` 的**默认实现** | 见差异 3 |
//!
//! # 与 Python 的差异
//!
//! 1. **`isinstance(tool, Tool)` → trait 实现**：Python 用例断言 `HandoffTool`
//!    是 `Tool` 子类；Rust 里 [`HandoffTool`] `impl Tool`，由编译期绑定见证
//!    （用例 `handoff_tool_implements_the_tool_trait` 用泛型约束钉住）。
//! 2. **入参已是 JSON 值，但字符串分支照留**：Rust `Tool::invoke` 收
//!    `serde_json::Value`，字符串形态在 LLM 工具调用里仍会到达（arguments 是
//!    一段 JSON 文本），故 Python 的三段判定逐条保留：字符串先 `json.loads`、
//!    失败则整串当 `reason`、非对象落空字典。
//! 3. **`stream` 不覆写**：Python 显式写了个"yield 一次 invoke 结果"的
//!    `stream`，这正是 Rust [`Tool::invoke_as_stream`] 的默认形态
//!    （`vec![self.invoke(inputs).await]`），故不覆写、直接吃默认。
//! 4. **可选字段收窄为字符串**：Python 的 `inputs.get("message") or ""` 只挡假值，
//!    塞进一个整数会原样带出；Rust 取 `as_str()`，非字符串落回 `""`
//!    （`None` / 缺键 / `""` 三者与 Python 一致，用例覆盖了这三种）。
//! 5. **卡面构造**：Python `ToolCard(id=…, name=…, description=…, input_params=…)`
//!    → Rust `ToolCard::new(id, name, description).with_params(input_params)`，
//!    `id` 与 `name` 同为 `transfer_to_{target_id}`；schema 逐字照抄。
//!
//! 层位：第 4 层（随 `multi_agent.teams.handoff`）；只依赖 `tools`（第 1 层）
//! 与同模块的 `handoff_signal` 常量。

use async_trait::async_trait;
use serde_json::{json, Map, Value};

use crate::common::exception::BaseError;
use crate::multi_agent::teams::handoff::handoff_signal::{
    HANDOFF_MESSAGE_KEY, HANDOFF_REASON_KEY, HANDOFF_TARGET_KEY,
};
use crate::tools::tool_card::{Tool, ToolCard};

/// 工具名前缀（Python 内联字面量 `f"transfer_to_{target_id}"`）。
const TOOL_NAME_PREFIX: &str = "transfer_to_";

/// 转手工具：调用它即向 `target_id` 交出控制权（Python `HandoffTool`）。
pub struct HandoffTool {
    card: ToolCard,
    target_id: String,
}

impl HandoffTool {
    /// Python `HandoffTool(target_id, target_description="")`。
    pub fn new(target_id: &str, target_description: &str) -> Self {
        let tool_name = format!("{TOOL_NAME_PREFIX}{target_id}");
        let mut description = format!("Transfer the current task to {target_id} for processing.");
        if !target_description.is_empty() {
            description.push(' ');
            description.push_str(target_description);
        }
        let input_params = json!({
            "type": "object",
            "properties": {
                "reason": {
                    "type": "string",
                    "description": "Reason for handoff: briefly explain why the task is being transferred.",
                },
                "message": {
                    "type": "string",
                    "description": "Context information passed to the next agent (optional).",
                },
            },
            "required": ["reason"],
        });
        Self {
            card: ToolCard::new(&tool_name, &tool_name, &description).with_params(input_params),
            target_id: target_id.to_string(),
        }
    }

    /// 转手目标 agent 的 id（Python 的 `self._target_id`；M18 注入时需要）。
    pub fn target_id(&self) -> &str {
        &self.target_id
    }
}

/// Python `invoke` 的三段入参归一：字符串先当 JSON 解，解不开则整串作
/// `reason`；最终非对象一律落空字典（差异 2 / 4）。
fn normalize_inputs(inputs: Value) -> Map<String, Value> {
    let parsed = match inputs {
        Value::String(text) => {
            serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({ "reason": text }))
        }
        other => other,
    };
    parsed.as_object().cloned().unwrap_or_default()
}

#[async_trait]
impl Tool for HandoffTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    /// 返回 `extract_handoff_signal` 认的三键载荷（Python `invoke`）。
    async fn invoke_inner(&self, inputs: Value) -> Result<Value, BaseError> {
        let args = normalize_inputs(inputs);
        Ok(json!({
            HANDOFF_TARGET_KEY: self.target_id,
            HANDOFF_MESSAGE_KEY: args.get("message").and_then(Value::as_str).unwrap_or(""),
            HANDOFF_REASON_KEY: args.get("reason").and_then(Value::as_str).unwrap_or(""),
        }))
    }

    // 差异 3：Python 的 `stream`（yield 一次 invoke 结果）就是本 trait 的
    // `invoke_as_stream` 默认实现，不覆写。
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(target_id: &str) -> HandoffTool {
        HandoffTool::new(target_id, "")
    }

    fn required_params(card: &ToolCard) -> Vec<String> {
        card.input_params
            .get("required")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn property_type<'a>(card: &'a ToolCard, name: &str) -> Option<&'a str> {
        card.input_params
            .get("properties")?
            .get(name)?
            .get("type")?
            .as_str()
    }

    // ---- 1. 构造（Python `TestHandoffToolConstruction`）----

    /// Python `test_is_tool_subclass`：Rust 侧由 trait 绑定见证（差异 1）。
    #[test]
    fn handoff_tool_implements_the_tool_trait() {
        fn assert_tool<T: Tool>(_: &T) {}
        assert_tool(&tool("b"));
    }

    /// Python `test_card_name_prefixed_with_transfer_to`.
    #[test]
    fn card_name_is_prefixed_with_transfer_to() {
        assert_eq!(tool("agent_b").card().name(), "transfer_to_agent_b");
    }

    /// Python `test_card_id_matches_name`.
    #[test]
    fn card_id_matches_the_name() {
        assert_eq!(tool("agent_b").card().id(), "transfer_to_agent_b");
    }

    /// Python `test_description_contains_target_id`.
    #[test]
    fn description_names_the_target() {
        assert!(tool("billing_agent")
            .card()
            .description()
            .contains("billing_agent"));
    }

    /// Python `test_description_appends_target_description`.
    #[test]
    fn description_appends_the_target_description() {
        let tool = HandoffTool::new("b", "handles billing");
        assert!(tool.card().description().contains("handles billing"));
    }

    /// Python `test_description_without_target_description_non_empty`.
    #[test]
    fn description_is_non_empty_without_a_target_description() {
        assert!(!tool("b").card().description().is_empty());
    }

    /// Python `test_input_params_schema_type_object`.
    #[test]
    fn schema_type_is_object() {
        assert_eq!(
            tool("b")
                .card()
                .input_params
                .get("type")
                .and_then(Value::as_str),
            Some("object")
        );
    }

    /// Python `test_input_params_reason_is_required`.
    #[test]
    fn reason_is_required() {
        assert!(required_params(tool("b").card()).contains(&"reason".to_string()));
    }

    /// Python `test_input_params_message_not_required`.
    #[test]
    fn message_is_not_required() {
        assert!(!required_params(tool("b").card()).contains(&"message".to_string()));
    }

    /// Python `test_input_params_reason_property_type`.
    #[test]
    fn reason_property_is_a_string() {
        assert_eq!(property_type(tool("b").card(), "reason"), Some("string"));
    }

    /// Python `test_input_params_message_property_type`.
    #[test]
    fn message_property_is_a_string() {
        assert_eq!(property_type(tool("b").card(), "message"), Some("string"));
    }

    // ---- 2. invoke（Python `TestHandoffToolInvoke`）----

    /// Python `test_dict_input_target_key`.
    #[tokio::test]
    async fn dict_input_carries_the_target() {
        let result = tool("b")
            .invoke(json!({ "reason": "go", "message": "ctx" }))
            .await
            .expect("invoke");
        assert_eq!(result[HANDOFF_TARGET_KEY], json!("b"));
    }

    /// Python `test_dict_input_reason_key`.
    #[tokio::test]
    async fn dict_input_carries_the_reason() {
        let result = tool("b")
            .invoke(json!({ "reason": "need billing", "message": "" }))
            .await
            .expect("invoke");
        assert_eq!(result[HANDOFF_REASON_KEY], json!("need billing"));
    }

    /// Python `test_dict_input_message_key`.
    #[tokio::test]
    async fn dict_input_carries_the_message() {
        let result = tool("b")
            .invoke(json!({ "reason": "r", "message": "carry this" }))
            .await
            .expect("invoke");
        assert_eq!(result[HANDOFF_MESSAGE_KEY], json!("carry this"));
    }

    /// Python `test_json_string_input_target`.
    #[tokio::test]
    async fn json_string_input_carries_the_target() {
        let raw = serde_json::to_string(&json!({ "reason": "go", "message": "hi" })).unwrap();
        let result = tool("b").invoke(Value::String(raw)).await.expect("invoke");
        assert_eq!(result[HANDOFF_TARGET_KEY], json!("b"));
    }

    /// Python `test_json_string_input_reason`.
    #[tokio::test]
    async fn json_string_input_carries_the_reason() {
        let raw = serde_json::to_string(&json!({ "reason": "json reason" })).unwrap();
        let result = tool("b").invoke(Value::String(raw)).await.expect("invoke");
        assert_eq!(result[HANDOFF_REASON_KEY], json!("json reason"));
    }

    /// Python `test_plain_string_fallback_target`.
    #[tokio::test]
    async fn plain_string_fallback_carries_the_target() {
        let result = tool("b")
            .invoke(json!("plain fallback reason"))
            .await
            .expect("invoke");
        assert_eq!(result[HANDOFF_TARGET_KEY], json!("b"));
    }

    /// Python `test_plain_string_fallback_reason`.
    #[tokio::test]
    async fn plain_string_fallback_becomes_the_reason() {
        let result = tool("b")
            .invoke(json!("plain fallback reason"))
            .await
            .expect("invoke");
        assert_eq!(result[HANDOFF_REASON_KEY], json!("plain fallback reason"));
    }

    /// Python `test_empty_dict_input_reason_empty`.
    #[tokio::test]
    async fn empty_dict_yields_an_empty_reason() {
        let result = tool("b").invoke(json!({})).await.expect("invoke");
        assert_eq!(result[HANDOFF_REASON_KEY], json!(""));
    }

    /// Python `test_empty_dict_input_message_empty`.
    #[tokio::test]
    async fn empty_dict_yields_an_empty_message() {
        let result = tool("b").invoke(json!({})).await.expect("invoke");
        assert_eq!(result[HANDOFF_MESSAGE_KEY], json!(""));
    }

    /// Python `test_none_input_treated_as_empty_dict`（Python `None` → `Value::Null`）。
    #[tokio::test]
    async fn null_input_is_treated_as_an_empty_dict() {
        let result = tool("b").invoke(Value::Null).await.expect("invoke");
        assert_eq!(result[HANDOFF_TARGET_KEY], json!("b"));
        assert_eq!(result[HANDOFF_REASON_KEY], json!(""));
    }

    /// Python `test_list_input_treated_as_empty_dict`.
    #[tokio::test]
    async fn list_input_is_treated_as_an_empty_dict() {
        let result = tool("b")
            .invoke(json!(["not", "a", "dict"]))
            .await
            .expect("invoke");
        assert_eq!(result[HANDOFF_TARGET_KEY], json!("b"));
    }

    /// Python `test_missing_message_defaults_to_empty_string`.
    #[tokio::test]
    async fn a_missing_message_defaults_to_empty() {
        let result = tool("b")
            .invoke(json!({ "reason": "only reason" }))
            .await
            .expect("invoke");
        assert_eq!(result[HANDOFF_MESSAGE_KEY], json!(""));
    }

    /// Python `test_none_message_defaults_to_empty_string`.
    #[tokio::test]
    async fn a_null_message_defaults_to_empty() {
        let result = tool("b")
            .invoke(json!({ "reason": "r", "message": null }))
            .await
            .expect("invoke");
        assert_eq!(result[HANDOFF_MESSAGE_KEY], json!(""));
    }

    /// Python `test_none_reason_defaults_to_empty_string`.
    #[tokio::test]
    async fn a_null_reason_defaults_to_empty() {
        let result = tool("b")
            .invoke(json!({ "reason": null }))
            .await
            .expect("invoke");
        assert_eq!(result[HANDOFF_REASON_KEY], json!(""));
    }

    /// Python `test_result_has_all_three_keys`.
    #[tokio::test]
    async fn the_result_has_all_three_keys() {
        let result = tool("b")
            .invoke(json!({ "reason": "r" }))
            .await
            .expect("invoke");
        assert!(result.get(HANDOFF_TARGET_KEY).is_some());
        assert!(result.get(HANDOFF_MESSAGE_KEY).is_some());
        assert!(result.get(HANDOFF_REASON_KEY).is_some());
    }

    /// Python `test_different_target_ids_produce_correct_target`.
    #[tokio::test]
    async fn different_target_ids_produce_the_right_target() {
        for target_id in ["agent_x", "billing", "support_123"] {
            let result = tool(target_id)
                .invoke(json!({ "reason": "go" }))
                .await
                .expect("invoke");
            assert_eq!(result[HANDOFF_TARGET_KEY], json!(target_id));
        }
    }

    // ---- 3. stream（Python `TestHandoffToolStream`）----

    /// Python `test_stream_yields_exactly_one_chunk`（差异 3：走 trait 默认实现）。
    #[tokio::test]
    async fn stream_yields_exactly_one_chunk() {
        let chunks = tool("b").invoke_as_stream(json!({ "reason": "r" })).await;
        assert_eq!(chunks.len(), 1);
    }

    /// Python `test_stream_chunk_has_target_key`.
    #[tokio::test]
    async fn stream_chunk_carries_the_target() {
        let chunks = tool("b").invoke_as_stream(json!({ "reason": "r" })).await;
        assert_eq!(
            chunks[0].as_ref().expect("chunk")[HANDOFF_TARGET_KEY],
            json!("b")
        );
    }

    /// Python `test_stream_chunk_matches_invoke_result`.
    #[tokio::test]
    async fn stream_chunk_matches_the_invoke_result() {
        let tool = tool("b");
        let input = json!({ "reason": "test", "message": "msg" });
        let invoke_result = tool.invoke(input.clone()).await.expect("invoke");
        let chunks = tool.invoke_as_stream(input).await;
        assert_eq!(chunks[0].as_ref().expect("chunk"), &invoke_result);
    }

    /// Python `test_stream_with_empty_input`.
    #[tokio::test]
    async fn stream_with_empty_input_yields_the_target() {
        let chunks = tool("b").invoke_as_stream(json!({})).await;
        assert_eq!(chunks.len(), 1);
        assert_eq!(
            chunks[0].as_ref().expect("chunk")[HANDOFF_TARGET_KEY],
            json!("b")
        );
    }
}
