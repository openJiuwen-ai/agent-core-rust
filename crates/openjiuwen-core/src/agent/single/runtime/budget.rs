//! Complete request budgeting after callback edits. A caller supplies the model's
//! tokenizer; the default byte counter is a conservative text estimate, not usage.
use super::*;
use crate::{context_engine::token::TokenCounter, foundation::tool::tool_info::ToolInfo};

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
/// Real BPE tokenization for a configured OpenAI tokenizer. Text counts are
/// exact for this encoding; request framing is an explicit conservative reserve,
/// not a claim to reproduce a provider's private billed prompt representation.
pub struct BpeTokenCounter {
    model: String,
    bpe: tiktoken_rs::CoreBPE,
}
impl BpeTokenCounter {
    pub fn for_model(model: &str) -> Result<Self> {
        let bpe = tiktoken_rs::get_bpe_from_model(model).map_err(|_| {
            RuntimeError::new(
                ErrorKind::Unsupported,
                "model tokenizer is not available; install a provider TokenCounter",
            )
        })?;
        Ok(Self {
            model: model.into(),
            bpe,
        })
    }
}
impl TokenCounter for BpeTokenCounter {
    fn count(&self, text: &str, model: &str) -> u32 {
        if !model.is_empty() && model != self.model {
            return u32::MAX;
        }
        u32::try_from(self.bpe.encode_ordinary(text).len()).unwrap_or(u32::MAX)
    }
    fn count_messages(&self, messages: &[BaseMessage], model: &str) -> u32 {
        let wire = crate::foundation::llm::client::convert_messages_to_dict(messages);
        self.count(&serde_json::to_string(&wire).unwrap(), model)
            .saturating_add(
                u32::try_from(messages.len())
                    .unwrap_or(u32::MAX)
                    .saturating_mul(16),
            )
            .saturating_add(16)
    }
    fn count_tools(&self, tools: &[ToolInfo], model: &str) -> u32 {
        if tools.is_empty() {
            return 0;
        }
        let wire: Vec<_> = tools.iter().map(ToolInfo::to_openai_tool).collect();
        self.count(&serde_json::to_string(&wire).unwrap(), model)
            .saturating_add(
                u32::try_from(tools.len())
                    .unwrap_or(u32::MAX)
                    .saturating_mul(32),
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bpe_counts_real_tokens_and_all_wire_fields() {
        let counter = BpeTokenCounter::for_model("gpt-4").unwrap();
        assert_eq!(counter.count("hello world", "gpt-4"), 2);
        assert!(counter.count("你好，Rust 编程", "gpt-4") > 2);
        assert!(BpeTokenCounter::for_model("unknown-provider-model").is_err());
        assert_eq!(counter.count("hello", "wrong-model"), u32::MAX);
        let mut message = super::super::react::message("assistant", "".into());
        let baseline = counter.count_messages(&[message.clone()], "gpt-4");
        message.tool_calls = Some(vec![crate::foundation::llm::tool_call::ToolCall::new(
            "call",
            "write",
            r#"{"text":"hello world"}"#,
        )]);
        assert!(counter.count_messages(&[message], "gpt-4") > baseline);
        let tool = ToolInfo::new(
            "write",
            "write text",
            serde_json::json!({"type":"object","properties":{"text":{"type":"string"}}}),
        );
        assert!(counter.count_tools(&[tool], "gpt-4") > 32);
    }
}
