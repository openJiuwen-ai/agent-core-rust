//! Clear stale tool results while keeping recent ones per tool.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.processor.compressor.MicroCompactProcessor`.

use std::collections::HashMap;

use async_trait::async_trait;

use crate::context_engine::context_utils::resolve_tool_name_from_message;
use crate::context_engine::processor::base::{ProcessResult, ProcessorContext};
use crate::context_engine::processor::{ContextEvent, ContextProcessor};
use crate::context_engine::session_memory::group_completed_api_rounds;
use crate::foundation::llm::message::BaseMessage;
use serde_json::Value;

/// Configuration for [`MicroCompactProcessor`]. Mirrors Java `MicroCompactProcessorConfig`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct MicroCompactProcessorConfig {
    pub trigger_threshold: u32,
    pub compactable_tool_names: Vec<String>,
    pub keep_recent_per_tool: u32,
    pub cleared_marker: String,
}

impl Default for MicroCompactProcessorConfig {
    fn default() -> Self {
        Self {
            trigger_threshold: 5,
            compactable_tool_names: vec![
                "grep".into(),
                "glob".into(),
                "read_file".into(),
                "web_search".into(),
                "web_fetch".into(),
            ],
            keep_recent_per_tool: 15,
            cleared_marker: "[Old tool result content cleared]".into(),
        }
    }
}

impl MicroCompactProcessorConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.trigger_threshold == 0 {
            return Err(format!(
                "triggerThreshold must be > 0, got {}",
                self.trigger_threshold
            ));
        }
        // keep_recent_per_tool is u32 — always >= 0; Java's negative check is impossible here.
        Ok(())
    }
}

/// Clear stale tool results while keeping recent ones per tool.
pub struct MicroCompactProcessor {
    config: MicroCompactProcessorConfig,
}

impl MicroCompactProcessor {
    pub fn new(mut config: MicroCompactProcessorConfig) -> Result<Self, String> {
        config.validate()?;
        Ok(Self { config })
    }

    fn is_tool_message(msg: &BaseMessage) -> bool {
        msg.role == "tool" || msg.tool_call_id.is_some()
    }

    /// True when the message list ends with a completed API round.
    fn api_round(all_messages: &[BaseMessage]) -> bool {
        if all_messages.is_empty() {
            return false;
        }
        let rounds = group_completed_api_rounds(all_messages);
        if rounds.is_empty() {
            return false;
        }
        let last = rounds[rounds.len() - 1];
        // Java: last.length > 1 && last[1] == messages.size()
        last.len() > 1 && last[1] == all_messages.len()
    }

    fn has_any_tool_exceed_threshold(&self, messages: &[BaseMessage]) -> bool {
        let grouped = self.collect_compactable_indices_by_tool(messages);
        for indices in grouped.values() {
            if indices.len() as u32
                > self.config.trigger_threshold + self.config.keep_recent_per_tool
            {
                return true;
            }
        }
        false
    }

    fn collect_flat_indices_for_compact(
        &self,
        messages: &[BaseMessage],
        is_force: bool,
    ) -> Vec<usize> {
        let grouped = self.collect_compactable_indices_by_tool(messages);
        let mut result = Vec::new();
        for indices in grouped.values() {
            let threshold = if is_force {
                self.config.keep_recent_per_tool
            } else {
                self.config.trigger_threshold + self.config.keep_recent_per_tool
            };
            if indices.len() as u32 > threshold {
                if self.config.keep_recent_per_tool > 0 {
                    // keep the last keep_recent_per_tool, clear the rest
                    let cutoff = indices.len() - self.config.keep_recent_per_tool as usize;
                    result.extend_from_slice(&indices[..cutoff]);
                } else {
                    result.extend_from_slice(indices);
                }
            }
        }
        result
    }

    fn collect_compactable_indices_by_tool(
        &self,
        messages: &[BaseMessage],
    ) -> HashMap<String, Vec<usize>> {
        let mut result: HashMap<String, Vec<usize>> = HashMap::new();
        for index in 0..messages.len() {
            let message = &messages[index];
            if !Self::is_tool_message(message) {
                continue;
            }
            if message.content_str() == self.config.cleared_marker {
                continue;
            }
            if let Some(tool_name) = resolve_tool_name_from_message(index, messages) {
                if self.config.compactable_tool_names.contains(&tool_name) {
                    result.entry(tool_name).or_default().push(index);
                }
            }
        }
        result
    }
}

#[async_trait]
impl ContextProcessor for MicroCompactProcessor {
    fn processor_type(&self) -> &str {
        "MicroCompactProcessor"
    }

    fn trigger_add_messages(
        &mut self,
        context: &dyn ProcessorContext,
        messages_to_add: &[BaseMessage],
    ) -> bool {
        let mut all_messages: Vec<BaseMessage> = context.messages().to_vec();
        all_messages.extend_from_slice(messages_to_add);
        if !Self::api_round(&all_messages) {
            return false;
        }
        self.has_any_tool_exceed_threshold(&all_messages)
    }

    async fn on_add_messages(
        &mut self,
        context: &mut dyn ProcessorContext,
        messages_to_add: Vec<BaseMessage>,
    ) -> ProcessResult {
        let mut all_messages: Vec<BaseMessage> = context.messages().to_vec();
        all_messages.extend_from_slice(&messages_to_add);

        let indices_to_clear = self.collect_flat_indices_for_compact(&all_messages, false);
        if indices_to_clear.is_empty() {
            return ProcessResult::of_messages(None, messages_to_add);
        }

        let mut updated_messages = all_messages.clone();
        let mut modified_indices: Vec<i32> = Vec::new();
        let cleared_marker = self.config.cleared_marker.clone();
        for &index in &indices_to_clear {
            let message = &updated_messages[index];
            if !Self::is_tool_message(message) {
                continue;
            }
            if message.content_str() == cleared_marker {
                continue;
            }
            // Build a cleared ToolMessage: same role/name/tool_call_id/metadata, content = marker.
            let cleared = BaseMessage {
                role: message.role.clone(),
                content: Value::String(cleared_marker.clone()),
                name: message.name.clone(),
                tool_call_id: message.tool_call_id.clone(),
                tool_calls: message.tool_calls.clone(),
                reasoning_content: message.reasoning_content.clone(),
                metadata: message.metadata.clone(),
            };
            updated_messages[index] = cleared;
            modified_indices.push(index as i32);
        }

        context.set_messages(updated_messages);
        ProcessResult::of_messages(
            Some(ContextEvent {
                event_type: Some(self.processor_type().to_string()),
                messages_to_modify: modified_indices,
            }),
            Vec::new(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::processor::base::ProcessorContext;
    use crate::foundation::llm::message::BaseMessage;
    use crate::foundation::llm::tool_call::ToolCall;
    use std::cell::RefCell;
    use std::collections::HashMap;

    fn user_msg(content: &str) -> BaseMessage {
        BaseMessage {
            role: "user".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn assistant_final(content: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    fn assistant_call(call_id: &str, tool: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".into(),
            content: Value::String(String::new()),
            name: None,
            tool_call_id: None,
            tool_calls: Some(vec![ToolCall::new(call_id, tool, "{}")]),
            reasoning_content: None,
            metadata: None,
        }
    }

    fn tool_result(call_id: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: Some(call_id.into()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    struct MockCtx {
        messages: Vec<BaseMessage>,
    }
    impl ProcessorContext for MockCtx {
        fn messages(&self) -> &[BaseMessage] {
            &self.messages
        }
        fn set_messages(&mut self, messages: Vec<BaseMessage>) {
            self.messages = messages;
        }
        fn session_id(&self) -> &str {
            "s1"
        }
        fn workspace_dir(&self) -> &str {
            ""
        }
        fn as_offload_capable(
            &mut self,
        ) -> Option<&mut dyn crate::context_engine::schema::OffloadCapableContext> {
            None
        }
    }

    fn build_round_with_tool_results(count: usize) -> Vec<BaseMessage> {
        // user -> assistant(call_N) -> N tool results -> assistant(final)
        let mut msgs = vec![user_msg("q")];
        let call_id = "call_1";
        msgs.push(assistant_call(call_id, "grep"));
        for i in 0..count {
            msgs.push(tool_result(call_id, &format!("result {}", i)));
        }
        msgs.push(assistant_final("done"));
        msgs
    }

    #[test]
    fn trigger_false_below_threshold() {
        let mut p = MicroCompactProcessor::new(MicroCompactProcessorConfig {
            trigger_threshold: 5,
            keep_recent_per_tool: 2,
            ..Default::default()
        })
        .unwrap();
        // 3 grep results → threshold(5)+keep(2)=7, 3 < 7 → no trigger
        let msgs = build_round_with_tool_results(3);
        let ctx = MockCtx {
            messages: msgs.clone(),
        };
        assert!(!p.trigger_add_messages(&ctx, &[]));
    }

    #[test]
    fn trigger_true_above_threshold() {
        let mut p = MicroCompactProcessor::new(MicroCompactProcessorConfig {
            trigger_threshold: 2,
            keep_recent_per_tool: 1,
            ..Default::default()
        })
        .unwrap();
        // 5 grep results → threshold(2)+keep(1)=3, 5 > 3 → trigger
        let msgs = build_round_with_tool_results(5);
        let ctx = MockCtx {
            messages: msgs.clone(),
        };
        assert!(p.trigger_add_messages(&ctx, &[]));
    }

    #[tokio::test]
    async fn on_add_clears_all_but_recent_per_tool() {
        let mut p = MicroCompactProcessor::new(MicroCompactProcessorConfig {
            trigger_threshold: 2,
            keep_recent_per_tool: 1,
            ..Default::default()
        })
        .unwrap();
        let msgs = build_round_with_tool_results(5);
        let mut ctx = MockCtx { messages: msgs };
        let result = p.on_add_messages(&mut ctx, Vec::new()).await;
        // context now mutated: all but the last grep result cleared
        let cleared = ctx
            .messages
            .iter()
            .filter(|m| m.role == "tool" && m.content_str() == p.config.cleared_marker)
            .count();
        assert_eq!(cleared, 4); // 5 results - 1 kept = 4 cleared
                                // event records the modified indices
        assert!(result.event.is_some());
        let ev = result.event.unwrap();
        assert_eq!(ev.event_type.as_deref(), Some("MicroCompactProcessor"));
        assert_eq!(ev.messages_to_modify.len(), 4);
    }

    #[tokio::test]
    async fn does_not_clear_non_compactable_tool() {
        let mut p = MicroCompactProcessor::new(MicroCompactProcessorConfig {
            trigger_threshold: 1,
            keep_recent_per_tool: 1,
            compactable_tool_names: vec!["grep".into()], // only grep
            ..Default::default()
        })
        .unwrap();
        // build a round with a non-grep tool ("bash")
        let call_id = "call_bash";
        let mut msgs = vec![user_msg("q"), assistant_call(call_id, "bash")];
        for _ in 0..5 {
            msgs.push(tool_result(call_id, "bash out"));
        }
        msgs.push(assistant_final("done"));
        let mut ctx = MockCtx { messages: msgs };
        let _ = p.on_add_messages(&mut ctx, Vec::new()).await;
        // bash is not compactable → nothing cleared
        let cleared = ctx
            .messages
            .iter()
            .filter(|m| m.role == "tool" && m.content_str() == p.config.cleared_marker)
            .count();
        assert_eq!(cleared, 0);
    }
    #[test]
    fn navi_profile_seven_rounds_clears_old_results() {
        // Mirrors demo WorkerContextPolicy NAVI: threshold=1, keep=5, poi_search.
        // 7 rounds of U/A(call)/T/A(final); 7 results > 1+5=6 -> clear the first 2.
        let mut p = MicroCompactProcessor::new(MicroCompactProcessorConfig {
            trigger_threshold: 1,
            keep_recent_per_tool: 5,
            compactable_tool_names: vec!["poi_search".into()],
            cleared_marker: "[cleared]".into(),
        })
        .unwrap();
        let mut msgs: Vec<BaseMessage> = Vec::new();
        for round in 1..=7 {
            let call_id = format!("call-{}", round);
            msgs.push(user_msg(&format!("user-{}", round)));
            msgs.push(assistant_call(&call_id, "poi_search"));
            msgs.push(tool_result(&call_id, &format!("result-{}", round)));
            msgs.push(assistant_final(&format!("assistant-{}", round)));
        }
        let mut ctx = MockCtx { messages: msgs };
        let _ = futures::executor::block_on(
            p.on_add_messages(&mut ctx as &mut dyn ProcessorContext, Vec::new()),
        );
        let messages = ctx.messages();
        assert_eq!(28, messages.len());
        assert_eq!("[cleared]", messages[2].content_str());
        assert_eq!("[cleared]", messages[6].content_str());
        assert_eq!("result-3", messages[10].content_str());
    }

}
