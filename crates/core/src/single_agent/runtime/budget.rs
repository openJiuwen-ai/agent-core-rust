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
/// Real BPE tokenization for a configured OpenAI tokenizer. Text counts are
/// exact for this encoding; request framing is an explicit conservative reserve,
/// not a claim to reproduce a provider's private billed prompt representation.
///
/// Gated by `tokenizer-tiktoken`（§4.4）：本类型是全 crate 唯一的 `tiktoken-rs`
/// 使用面，且只经 `ReactRuntimeConfig::for_model` 暴露——关掉刀即整块出图，
/// 默认走 `EstimateTokenCounter` 的启发式估算。
#[cfg(feature = "tokenizer-tiktoken")]
pub struct BpeTokenCounter {
    model: String,
    bpe: Arc<tiktoken_rs::CoreBPE>,
}

/// Process-wide share of the BPE tables, keyed by the tokenizer **name** passed
/// to `get_bpe_from_model`. That function builds a fresh `CoreBPE` on every call
/// — i.e. **one table per `BpeTokenCounter`** — and a table is the single largest
/// resident item in the process: measured **+28.6 MB** (cl100k) / **+52.5 MB**
/// (o200k) each. Keying by name (rather than hard-coding a cl100k/o200k list)
/// keeps `get_bpe_from_model`'s arbitrary-model-name semantics, so a provider
/// swap needs no change here; N counters then cost one table instead of N.
#[cfg(feature = "tokenizer-tiktoken")]
static BPE_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, Arc<tiktoken_rs::CoreBPE>>>,
> = std::sync::OnceLock::new();

#[cfg(feature = "tokenizer-tiktoken")]
fn shared_bpe(model: &str) -> Option<Arc<tiktoken_rs::CoreBPE>> {
    let cache = BPE_CACHE.get_or_init(Default::default);
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(bpe) = cache.get(model) {
        return Some(bpe.clone());
    }
    let bpe = Arc::new(tiktoken_rs::get_bpe_from_model(model).ok()?);
    cache.insert(model.to_owned(), bpe.clone());
    Some(bpe)
}

#[cfg(feature = "tokenizer-tiktoken")]
impl BpeTokenCounter {
    pub fn for_model(model: &str) -> Result<Self> {
        let bpe = shared_bpe(model).ok_or_else(|| {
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
#[cfg(feature = "tokenizer-tiktoken")]
impl TokenCounter for BpeTokenCounter {
    fn count(&self, text: &str, model: &str) -> u32 {
        if !model.is_empty() && model != self.model {
            return u32::MAX;
        }
        u32::try_from(self.bpe.encode_ordinary(text).len()).unwrap_or(u32::MAX)
    }
    fn count_messages(&self, messages: &[BaseMessage], model: &str) -> u32 {
        let wire = crate::models::client::convert_messages_to_dict(messages);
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

#[cfg(test)]
mod tests {
    use super::*;
    /// The resident-cost invariant behind `BPE_CACHE`: a second counter for the
    /// same tokenizer name must reuse the first one's table, not build another
    /// (+28.6 MB each for cl100k). Asserted on the `Arc` identity, which is the
    /// deterministic proxy for "one table" — an RSS delta would be flaky.
    #[cfg(feature = "tokenizer-tiktoken")]
    #[test]
    fn bpe_table_is_shared_per_tokenizer_name() {
        let first = BpeTokenCounter::for_model("gpt-4").unwrap();
        let second = BpeTokenCounter::for_model("gpt-4").unwrap();
        assert!(Arc::ptr_eq(&first.bpe, &second.bpe));
        // Keyed by name, not by encoding: `gpt-3.5-turbo` is also cl100k, but
        // `get_bpe_from_model` is the only public entry point that maps a name to
        // a table, and it does not report which encoding it picked — so distinct
        // names stay distinct entries (a deliberate trade, see above).
        let other_name = BpeTokenCounter::for_model("gpt-3.5-turbo").unwrap();
        assert!(!Arc::ptr_eq(&first.bpe, &other_name.bpe));
    }

    #[cfg(feature = "tokenizer-tiktoken")]
    #[test]
    fn bpe_counts_real_tokens_and_all_wire_fields() {
        let counter = BpeTokenCounter::for_model("gpt-4").unwrap();
        assert_eq!(counter.count("hello world", "gpt-4"), 2);
        assert!(counter.count("你好，Rust 编程", "gpt-4") > 2);
        assert!(BpeTokenCounter::for_model("unknown-provider-model").is_err());
        assert_eq!(counter.count("hello", "wrong-model"), u32::MAX);
        let mut message = super::super::react::message("assistant", "".into());
        let baseline = counter.count_messages(&[message.clone()], "gpt-4");
        message.tool_calls = Some(vec![crate::models::tool_call::ToolCall::new(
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
