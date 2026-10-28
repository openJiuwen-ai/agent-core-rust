//! Complete request budgeting after callback edits. A caller supplies the model's
//! tokenizer; the default byte counter is a conservative text estimate, not usage.
use super::*;
use crate::{context::token::TokenCounter, tools::tool_info::ToolInfo};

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
