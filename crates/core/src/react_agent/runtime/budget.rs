//! Complete request budgeting after callback edits. A caller supplies the model's
//! tokenizer; the default byte counter is a conservative text estimate, not usage.
use super::*;
use crate::{context::token::TokenCounter, tools::tool_info::ToolInfo};

// T0002：`ByteTokenCounter` 保持字节口径（A 系列按此标定）。
// team 补丁把它改成「码点数 / 3」，量级缩小约 3 倍，A 系列的压缩阈值全部失效
// ——`enabled_chain_runs_between_offload_and_full_compact` 与
// `fallback_summary_over_budget_is_rejected_and_history_is_kept` 两例当场红。
// 除以 3 的估算器 A 系列已有（`context::token::EstimateTokenCounter` / A0001），
// 需要时由调用方选，不在这里改默认。
pub struct ByteTokenCounter;
impl TokenCounter for ByteTokenCounter {
    fn count(&self, text: &str, _: &str) -> u32 {
        u32::try_from(text.len()).unwrap_or(u32::MAX)
    }
    fn count_messages(&self, messages: &[BaseMessage], model: &str) -> u32 {
        self.count(&serde_json::to_string(messages).unwrap_or_default(), model)
    }
    fn count_tools(&self, tools: &[ToolInfo], model: &str) -> u32 {
        self.count(
            &serde_json::to_string(
                &tools
                    .iter()
                    .map(ToolInfo::to_openai_tool)
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_default(),
            model,
        )
    }
}
/// ÷3 estimate counter — the production default. Measurement scope mirrors
/// `ByteTokenCounter` (full JSON serialization of messages/tools); only the
/// divisor changes (1 → 3), delegating to
/// [`crate::context::context_utils::estimate_str`] so the whole crate shares
/// one formula definition point.
pub struct EstimateTokenCounter;
impl TokenCounter for EstimateTokenCounter {
    fn count(&self, text: &str, _: &str) -> u32 {
        crate::context::context_utils::estimate_str(text)
    }
    fn count_messages(&self, messages: &[BaseMessage], model: &str) -> u32 {
        self.count(&serde_json::to_string(messages).unwrap_or_default(), model)
    }
    fn count_tools(&self, tools: &[ToolInfo], model: &str) -> u32 {
        self.count(
            &serde_json::to_string(
                &tools
                    .iter()
                    .map(ToolInfo::to_openai_tool)
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_default(),
            model,
        )
    }
}

#[derive(Clone)]
pub struct RequestBudget {
    pub context_tokens: u32,
    pub output_tokens: u32,
    pub counter: Arc<dyn TokenCounter>,
}
impl RequestBudget {
    pub fn measure(&self, messages: &[BaseMessage], tools: &[ToolInfo], model: &str) -> u64 {
        self.counter.count_messages(messages, model) as u64
            + self.counter.count_tools(tools, model) as u64
            + self.output_tokens as u64
    }
    /// Discard only completed, old tool exchanges or old conversational turns.
    /// System/state/rule messages, memory attachments, latest user input and latest
    /// assistant/tool exchange stay intact. Never truncate a tool pair or schema.
    pub fn fit(
        &self,
        messages: &mut Vec<BaseMessage>,
        tools: &[ToolInfo],
        model: &str,
    ) -> Result<usize> {
        if self.output_tokens == 0 || self.output_tokens >= self.context_tokens {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "invalid request token budget",
            ));
        }
        let mut removed = 0;
        while self.measure(messages, tools, model) > self.context_tokens as u64 {
            let last_user = messages
                .iter()
                .rposition(|m| m.role == "user" && m.metadata.is_none());
            let last_assistant = messages.iter().rposition(|m| m.role == "assistant");
            let candidate = messages
                .iter()
                .enumerate()
                .find(|(i, m)| {
                    (m.metadata.is_none() || m.role == "assistant")
                        && m.role != "system"
                        && m.role != "tool"
                        && Some(*i) != last_user
                        && Some(*i) != last_assistant
                })
                .map(|(i, _)| i);
            let Some(index) = candidate else {
                // 走到这里说明「能丢的都丢完了还是超」——受保护的是 system、
                // 最新一问一答，以及**全部** tool 消息（tool 消息从不是候选）。
                // 只报一句 120004 分不清是单条工具输出太大、工具太多还是历史
                // 太长，把当时的规模记下来。
                let measured = self.measure(messages, tools, model);
                // 总数说不出是谁超的：可能是一条工具输出、也可能是一整套工具
                // schema。把每条消息与工具面的规模一并记下，下次直接指认。
                let per_message: Vec<String> = messages
                    .iter()
                    .map(|m| {
                        format!(
                            "{}={}",
                            m.role,
                            self.counter.count_messages(std::slice::from_ref(m), model)
                        )
                    })
                    .collect();
                log::warn!(
                    target: "openjiuwen.budget",
                    "context cannot fit: measured_tokens={measured} context_tokens={} \
                     output_reserve={} messages={} tool_messages={} removed={removed} \
                     tools={} tool_tokens={} per_message=[{}]",
                    self.context_tokens,
                    self.output_tokens,
                    messages.len(),
                    messages.iter().filter(|m| m.role == "tool").count(),
                    tools.len(),
                    self.counter.count_tools(tools, model),
                    per_message.join(",")
                );
                return Err(RuntimeError::new(
                    ErrorKind::InvalidInput,
                    "protected context and output reserve exceed token budget",
                ));
            };
            let ids: Vec<_> = messages[index]
                .tool_calls
                .as_deref()
                .unwrap_or_default()
                .iter()
                .filter_map(|c| c.id.clone())
                .collect();
            if ids
                .iter()
                .any(|id| !messages.iter().any(|m| m.tool_call_id.as_ref() == Some(id)))
            {
                // 同一族失败的另一个出口：工具调用与结果配不成对，连丢都不能丢。
                let measured = self.measure(messages, tools, model);
                log::warn!(
                    target: "openjiuwen.budget",
                    "context cannot compact incomplete tool exchange: measured_tokens={measured} \
                     context_tokens={} messages={} removed={removed}",
                    self.context_tokens,
                    messages.len()
                );
                return Err(RuntimeError::new(
                    ErrorKind::InvalidInput,
                    "cannot compact incomplete tool exchange",
                ));
            }
            messages.remove(index);
            removed += 1;
            let before = messages.len();
            messages.retain(|m| !m.tool_call_id.as_ref().is_some_and(|id| ids.contains(id)));
            removed += before - messages.len();
        }
        Ok(removed)
    }
}
