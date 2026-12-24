//! 显式启用的 ReAct 执行策略和单轮工具状态。
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use crate::context::model_context::ModelContext;
use crate::models::message::{BaseMessage, ToolMessage};
use serde_json::Value;

/// What to do when the agent exhausts its configured iteration budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum IterationLimitAction {
    /// Return an error result without further model calls.
    #[default]
    Error,
    /// Return an error with the completed tool messages as partial evidence.
    ReturnObservations,
    /// Make one final model call without tools and report whether it succeeded.
    FinalAnswer,
}

/// Opt-in execution contract for hosts that need explicit tool outcomes.
/// Unlike the basic configuration, this type can grow without breaking callers.
#[derive(Clone, Copy, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ReActExecutionOptions {
    /// Schedule independent calls concurrently, observing each tool's resource policy.
    pub parallel_tool_calls: bool,
    /// Controls the result returned when the iteration budget is exhausted.
    pub on_max_iterations: IterationLimitAction,
    /// Keep incomplete tool groups on interruption for a host that reconciles them.
    pub retain_tool_facts_on_abort: bool,
}

pub(super) fn observations(context: &ModelContext) -> Value {
    let mut names = HashMap::new();
    let mut results = Vec::new();
    for message in &context.get_messages()[context.turn_start()..] {
        if let Some(calls) = &message.tool_calls {
            for call in calls {
                if let Some(id) = &call.id {
                    names.insert(id, &call.name);
                }
            }
        }
        if message.role == "tool" {
            let name = message
                .name
                .as_ref()
                .filter(|n| !n.is_empty())
                .or_else(|| names.get(message.tool_call_id.as_ref()?).copied());
            results.push(serde_json::json!({
                "role": "tool", "name": name, "tool_call_id": message.tool_call_id,
                "content": message.content, "metadata": message.metadata,
            }));
        }
    }
    Value::Array(results)
}

pub(super) const TOOL_FACTS: &str = "openjiuwen.react.tool_facts";

/// 只保存当前批次。回调完成前只能写占位说明，防止把未经处理的内容带入下一轮。
#[derive(Default)]
pub(super) struct ToolFacts(Mutex<HashMap<String, ToolMessage>>);

impl ToolFacts {
    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, ToolMessage>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn clear(&self) {
        self.entries().clear();
    }

    pub(super) fn started(&self, id: &str) {
        self.entries().remove(id);
    }

    pub(super) fn returned(&self, id: &str, name: &str, raised: bool) {
        let note = if raised {
            format!("[Error not included] Tool '{name}' raised an exception, but processing of the error did not finish; the error content is not included in the context. Verify the actual effect.")
        } else {
            format!("[Result not included] Tool '{name}' returned, but processing of its result did not finish; the content is not included in the context. Verify the actual effect.")
        };
        self.processed(id, &ToolMessage::new(id, &note));
    }

    pub(super) fn processed(&self, id: &str, message: &ToolMessage) {
        if !id.is_empty() {
            self.entries().insert(id.to_owned(), message.clone());
        }
    }

    pub(super) fn retain(
        &self,
        messages: &[BaseMessage],
        start: usize,
        marker: &str,
    ) -> Vec<BaseMessage> {
        let mut kept = messages[..start].to_vec();
        let current = &messages[start..];
        let last = current
            .iter()
            .rposition(|m| m.role == "assistant" && m.tool_calls.is_some());
        let mut pending = self.entries();
        let mut turn = current.iter().enumerate().peekable();
        while let Some((i, message)) = turn.next() {
            if message.role == "tool" {
                continue;
            }
            kept.push(message.clone());
            let Some(calls) = message.tool_calls.as_ref() else {
                continue;
            };
            let mut ids: HashSet<_> = calls.iter().filter_map(|c| c.id.as_deref()).collect();
            while let Some((_, result)) = turn.next_if(|(_, item)| item.role == "tool") {
                if result
                    .tool_call_id
                    .as_deref()
                    .is_some_and(|id| ids.remove(id))
                {
                    kept.push(result.clone());
                }
            }
            if Some(i) != last {
                continue;
            }
            for id in calls
                .iter()
                .filter_map(|c| c.id.as_deref())
                .filter(|id| ids.remove(id))
            {
                if let Some(message) = pending.remove(id) {
                    kept.push(BaseMessage {
                        role: "tool".into(),
                        name: message.name,
                        content: message.content,
                        tool_call_id: Some(id.to_owned()),
                        tool_calls: None,
                        reasoning_content: None,
                        metadata: message.metadata,
                    });
                }
            }
        }
        kept.push(super::runtime::react::message("assistant", marker.into()));
        kept
    }
}
