//! 步骤级短路（step shortcut）：三个生命周期点共用的"rail 是否已给出答案"判定。
//!
//! 契约（与 duplex 既有实现同构，不新增事件、不新增 ctx 字段）：
//!
//! - `BeforeModelCall` 写 `inputs.response` → 跳过真实 LLM，响应继续走循环；
//! - `BeforeToolCall` 写 `inputs.tool_result` → 跳过工具执行，结果回灌给模型
//!   （要"空结果跳过"就显式写 `{}`）；
//! - `OnModelException` 写 `inputs.response` → 吞掉异常，当作本轮模型回复。
//!
//! 三者共用同一套判定模型：**事件 fire 完，看 `ctx` 里有没有答案——有就用答案
//! 继续循环，没有才真正执行**。这也是 ADK 三个回调共享的底层模型。
//!
//! `_skip_tool` 是 duplex 的内部约定，不作为对外契约，本模块不读取。
//! 三个判定都只读 `ctx`；JNI / 外部 rail 的写入经
//! [`apply_pending_inputs`](crate::agent_base::rail_writeback::apply_pending_inputs)
//! 自动落到同一个 ctx。

use serde_json::Value;

use super::agent_callback_context::AgentCallbackContext;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::models::{AssistantMessage, ToolMessage};

/// rail 是否在本次事件里"交了模型回复"。`None` = 没交，走正常调用。
///
/// 读到非 null 的 `inputs.response` 就反序列化成 [`AssistantMessage`]，并补齐
/// rail 手写响应里最容易缺的两处（`role`、空 `tool_call.id`），保证 transcript
/// 里的 call/result 严格配对。
///
/// # Errors
///
/// `inputs.response` 存在但无法反序列化成 [`AssistantMessage`] 时返回
/// `AgentToolExecutionError`。静默丢弃会让引擎以为 rail 没交答案、转而真实调
/// 用模型，把 rail 的意图变成一次静默的额外调用。
pub fn supplied_model_response(
    ctx: &AgentCallbackContext<'_>,
) -> Result<Option<AssistantMessage>, BaseError> {
    let Some(value) = ctx.inputs.get("response").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let message: AssistantMessage = serde_json::from_value(value.clone()).map_err(|_| {
        build_error(
            StatusCode::AgentToolExecutionError,
            "Invalid rail-supplied model response",
        )
    })?;
    Ok(Some(normalize_model_response(message)))
}

/// 补齐 rail 手写响应里最容易缺的两处，保证 transcript 的 call/result 严格配对。
///
/// `tool_call.id` 为空时下一轮 assistant 消息里的 tool_call 与 tool 消息配不上，
/// provider 会按"未应答的 tool_call"拒绝整次请求。
///
/// 引擎在**每次**从 `ctx.inputs.response` 反序列化回复时都要调用它：rail 手写的
/// JSON 会被 `stash_model_response` 原样写回，若只在读到响应时归一化一次，写回后
/// 再读（`AfterModelCall` 改写路径）拿到的是未归一化的原始值，补齐结果会丢。
pub(crate) fn normalize_model_response(mut message: AssistantMessage) -> AssistantMessage {
    if message.role.trim().is_empty() {
        message.role = "assistant".to_string();
    }
    if let Some(calls) = message.tool_calls.as_mut() {
        for call in calls.iter_mut() {
            if call.id.as_deref().map_or(true, |id| id.trim().is_empty()) {
                call.id = Some(format!("rail_call_{}", uuid::Uuid::new_v4()));
            }
        }
    }
    message
}

/// 工具短路的产物：rail 给的结果 +（可选）它自己写的 `tool_msg`。
#[derive(Debug, Clone)]
pub struct ToolShortcut {
    /// rail 注入的工具结果，直接当作本次工具调用的返回值。
    pub result: Value,
    /// rail 自己写的 ToolMessage；`None` 时由 [`tool_message_for`] 按
    /// AbilityManager 的同一格式合成。
    pub tool_msg: Option<ToolMessage>,
}

/// 读取一次工具短路信号：只有 `tool_result` 非 null 才算"跳过"。
///
/// 想要"跳过且空结果"就显式写 `{}`——不再引入 `_skip_tool` 这种带内味的开关。
/// `call_id` 用于补全 rail 手写 `tool_msg` 里缺失的配对 id。
///
/// # Errors
///
/// 目前不会失败；保留 `Result` 是为了与 [`supplied_model_response`] 同形，且
/// 未来补校验（例如 `tool_result` 必须是可序列化对象）时不必改调用点。
pub fn take_tool_shortcut(
    ctx: &AgentCallbackContext<'_>,
    call_id: &str,
) -> Result<Option<ToolShortcut>, BaseError> {
    let Some(result) = ctx
        .inputs
        .get("tool_result")
        .filter(|v| !v.is_null())
        .cloned()
    else {
        return Ok(None);
    };
    Ok(Some(shortcut(result, ctx, call_id)?))
}

/// 优先用 rail 写的 `tool_msg`（保留 metadata / 引用键），否则由
/// [`tool_message_for`] 按 AbilityManager 的同一格式合成。
fn shortcut(
    result: Value,
    ctx: &AgentCallbackContext<'_>,
    call_id: &str,
) -> Result<ToolShortcut, BaseError> {
    let offered = ctx
        .inputs
        .get("tool_msg")
        .filter(|v| !v.is_null())
        .and_then(|v| tool_message_from_rail_json(v, call_id));
    Ok(ToolShortcut {
        result,
        tool_msg: offered,
    })
}

/// 把 `ToolShortcut` 落成一条可与 assistant 的 tool_call 配对的 [`ToolMessage`]。
///
/// rail 没写 `tool_msg` 时按 [`ToolExecutionEntry`](crate::agent_base::ability::ToolExecutionEntry)
/// 的既有格式序列化 `result`。**必须调用**：跳过执行却不写 tool 消息，下一轮
/// 请求会因"未应答的 tool_call"被 provider 拒绝（400）。
pub fn tool_message_for(shortcut: &ToolShortcut, call_id: &str, call_name: &str) -> ToolMessage {
    let mut msg = match shortcut.tool_msg.clone() {
        Some(msg) => msg,
        None => {
            let content =
                serde_json::to_string(&shortcut.result).unwrap_or_else(|_| "null".to_string());
            ToolMessage::new(call_id, &content)
        }
    };
    if msg.tool_call_id.trim().is_empty() {
        msg.tool_call_id = call_id.to_string();
    }
    if msg.name.as_deref().map_or(true, |name| name.trim().is_empty()) {
        msg.name = Some(call_name.to_string());
    }
    msg
}

/// 从 rail 边界的 JSON 重建 [`ToolMessage`]，保留 `metadata`。
///
/// 不能直接 `serde_json::from_value`：`ToolMessage::tool_call_id` 是必填字段，
/// 而 rail 手写的消息常常省略它（只想表达"结果是什么"）。缺省时用
/// `fallback_call_id` 补齐；非对象输入返回 `None`。
pub(crate) fn tool_message_from_rail_json(
    value: &Value,
    fallback_call_id: &str,
) -> Option<ToolMessage> {
    let map = value.as_object()?;
    let call_id = map
        .get("tool_call_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_call_id);
    let mut msg = ToolMessage::new(call_id, "");
    if let Some(content) = map.get("content") {
        msg.content = content.clone();
    }
    if let Some(name) = map.get("name").and_then(|v| v.as_str()) {
        msg.name = Some(name.to_string());
    }
    if let Some(metadata) = map.get("metadata").filter(|v| !v.is_null()) {
        msg.metadata = Some(metadata.clone());
    }
    Some(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_base::rail::AgentCallbackContext;
    use serde_json::json;

    fn ctx_with_inputs(inputs: serde_json::Value) -> AgentCallbackContext<'static> {
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = inputs;
        ctx
    }

    #[test]
    fn no_response_yields_none() {
        let ctx = ctx_with_inputs(json!({}));
        assert!(supplied_model_response(&ctx).unwrap().is_none());
    }

    #[test]
    fn null_response_yields_none() {
        let ctx = ctx_with_inputs(json!({"response": null}));
        assert!(supplied_model_response(&ctx).unwrap().is_none());
    }

    #[test]
    fn text_response_is_returned_with_default_role() {
        let ctx = ctx_with_inputs(json!({"response": {"content": "hi"}}));
        let message = supplied_model_response(&ctx).unwrap().unwrap();
        assert_eq!(message.role, "assistant");
        assert_eq!(message.content_str(), "hi");
    }

    #[test]
    fn tool_call_without_id_gets_one() {
        let ctx = ctx_with_inputs(json!({
            "response": {"tool_calls": [{"name": "search", "arguments": "{}"}]}
        }));
        let message = supplied_model_response(&ctx).unwrap().unwrap();
        let calls = message.tool_calls.unwrap();
        let id = calls[0].id.as_deref().unwrap();
        assert!(id.starts_with("rail_call_"), "unexpected id: {id}");
    }

    #[test]
    fn invalid_response_is_an_error() {
        let ctx = ctx_with_inputs(json!({"response": "not-an-object"}));
        assert!(supplied_model_response(&ctx).is_err());
    }

    #[test]
    fn missing_tool_result_yields_none() {
        let ctx = ctx_with_inputs(json!({}));
        assert!(take_tool_shortcut(&ctx, "call-1")
            .unwrap()
            .is_none());
    }

    #[test]
    fn null_tool_result_yields_none() {
        let ctx = ctx_with_inputs(json!({"tool_result": null}));
        assert!(take_tool_shortcut(&ctx, "call-1")
            .unwrap()
            .is_none());
    }

    #[test]
    fn empty_object_is_a_valid_skip() {
        let ctx = ctx_with_inputs(json!({"tool_result": {}}));
        let shortcut = take_tool_shortcut(&ctx, "call-1")
            .unwrap()
            .unwrap();
        assert_eq!(shortcut.result, json!({}));
        let msg = tool_message_for(&shortcut, "call-1", "search");
        assert_eq!(msg.tool_call_id, "call-1");
        assert_eq!(msg.content, json!({}).to_string());
        assert_eq!(msg.name.as_deref(), Some("search"));
    }

    #[test]
    fn rail_written_tool_msg_is_preferred() {
        let ctx = ctx_with_inputs(json!({
            "tool_result": {"ok": true},
            "tool_msg": {"content": "rail says hi", "metadata": {"ref": "r-1"}}
        }));
        let shortcut = take_tool_shortcut(&ctx, "call-1")
            .unwrap()
            .unwrap();
        let msg = tool_message_for(&shortcut, "call-1", "search");
        assert_eq!(msg.content, json!("rail says hi"));
        // 空 tool_call_id 由 helper 补成调用 id，保证配对。
        assert_eq!(msg.tool_call_id, "call-1");
        assert_eq!(msg.metadata, Some(json!({"ref": "r-1"})));
    }

    #[test]
    fn synthesized_message_keeps_call_id_pairing() {
        let ctx = ctx_with_inputs(json!({"tool_result": {"blocked": true}}));
        let shortcut = take_tool_shortcut(&ctx, "call-42")
            .unwrap()
            .unwrap();
        let msg = tool_message_for(&shortcut, "call-42", "shell");
        assert_eq!(msg.tool_call_id, "call-42");
        assert_eq!(msg.name.as_deref(), Some("shell"));
    }
}
