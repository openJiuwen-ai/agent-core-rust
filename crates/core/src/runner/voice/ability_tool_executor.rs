//! 用现有 `AbilityManager` 执行语音 FC 的工具调用。
//!
//! 语音链路只依赖 [`VoiceToolExecutor`](crate::duplexagent::voice::VoiceToolExecutor)；
//! 本适配器把它接到 Agent 已注册的工具上，避免另起一套工具注册表。
//! 需要 `Session` 的工具应改由宿主提供自己的 `VoiceToolExecutor`。

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::agent_base::ability::AbilityManager;
use crate::duplexagent::voice::{VoiceResult, VoiceToolExecutor, VoiceToolResult};
use crate::models::tool_call::ToolCall;

/// 基于 `AbilityManager` 的工具执行适配器。
pub struct AbilityVoiceToolExecutor {
    manager: Arc<dyn AbilityManager>,
}

impl AbilityVoiceToolExecutor {
    /// 使用一个已注册工具的 `AbilityManager` 构造。
    pub fn new(manager: Arc<dyn AbilityManager>) -> Self {
        Self { manager }
    }
}

#[async_trait]
impl VoiceToolExecutor for AbilityVoiceToolExecutor {
    async fn execute_tools(
        &self,
        _session_id: &str,
        _turn_id: &str,
        calls: &[ToolCall],
    ) -> VoiceResult<Vec<VoiceToolResult>> {
        let mut results = Vec::with_capacity(calls.len());
        for call in calls {
            let output = match self
                .manager
                .execute_single_tool_call(call, None, None)
                .await
            {
                Ok(entry) => match entry.tool_message {
                    Some(message) => content_to_string(&message.content),
                    None => entry.result.to_string(),
                },
                // 工具失败也作为一条结果交给 FC 组织兜底回答，而不是让整个 turn
                // 失败；FC 第二轮仍能看到错误文本。
                Err(error) => json!({"error": error.to_string()}).to_string(),
            };
            results.push(VoiceToolResult {
                call_id: call.id.clone().unwrap_or_default(),
                name: call.name.clone(),
                output,
            });
        }
        Ok(results)
    }
}

fn content_to_string(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(all(test, feature = "tools-local"))]
mod tests {
    use super::*;
    use crate::agent_base::ability::BaseAbilityManager;
    use crate::tools::function::LocalFunction;
    use crate::tools::tool_card::ToolCard;

    fn manager() -> Arc<dyn AbilityManager> {
        let mut manager = BaseAbilityManager::new();
        manager.add_tool(Arc::new(LocalFunction::new(
            ToolCard::new("brightness", "setBrightness", "set brightness"),
            |inputs| Ok(json!({"success": true, "inputs": inputs})),
        )));
        Arc::new(manager)
    }

    #[tokio::test]
    async fn executes_registered_tool_and_returns_output() {
        let executor = AbilityVoiceToolExecutor::new(manager());
        let results = executor
            .execute_tools(
                "s1",
                "t1",
                &[ToolCall::new("c1", "setBrightness", "{\"value\":50}")],
            )
            .await
            .expect("execute");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].call_id, "c1");
        assert_eq!(results[0].name, "setBrightness");
        assert!(results[0].output.contains("\"success\":true"));
    }

    #[tokio::test]
    async fn unknown_tool_becomes_error_result_not_turn_failure() {
        let executor = AbilityVoiceToolExecutor::new(manager());
        let results = executor
            .execute_tools("s1", "t1", &[ToolCall::new("c1", "unknown", "{}")])
            .await
            .expect("execute");
        assert_eq!(results.len(), 1);
        assert!(results[0].output.contains("\"error\""));
    }
}
