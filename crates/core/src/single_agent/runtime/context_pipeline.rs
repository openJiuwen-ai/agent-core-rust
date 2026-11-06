//! Checkpointable adapter for the existing context compressor.
use super::budget::RequestBudget;
use super::compression_chain::is_coding_context_state_message;
use super::*;
use crate::context::processor::compressor::full_compact::{
    FULL_COMPACT_BOUNDARY_MARKER, FullCompactProcessor, FullCompactProcessorConfig, SummarySource,
};
use crate::context::processor::{base::ProcessorContext, ContextProcessor};
use crate::tools::tool_info::ToolInfo;
use std::collections::HashMap;

/// Processor view shared by the offloader, the terminal full compactor and the
/// pluggable compression chain. `pub(crate)` so [`super::compression_chain`]
/// reuses the exact same context/counter semantics instead of duplicating them.
pub(crate) struct Context<'a> {
    pub(crate) messages: Vec<BaseMessage>,
    pub(crate) snapshot: &'a ExecutionSnapshot,
    pub(crate) budget: &'a RequestBudget,
    pub(crate) model: &'a str,
    pub(crate) archives: HashMap<String, Vec<BaseMessage>>,
    /// C-11: processor-reported provider failures (bounded; first wins is used
    /// by the chain executor to distinguish "no work" from "provider failed").
    pub(crate) errors: Vec<String>,
}
impl ProcessorContext for Context<'_> {
    fn messages(&self) -> &[BaseMessage] {
        &self.messages
    }
    fn set_messages(&mut self, messages: Vec<BaseMessage>) {
        self.messages = messages;
    }
    fn session_id(&self) -> &str {
        &self.snapshot.identity.session_id
    }
    fn workspace_dir(&self) -> &str {
        ""
    }
    fn session_state(&self) -> HashMap<String, Value> {
        serde_json::from_value(self.snapshot.product_state.clone()).unwrap_or_default()
    }
    fn count_messages_tokens(&self, messages: &[BaseMessage]) -> Option<u32> {
        Some(self.budget.counter.count_messages(messages, self.model))
    }
    /// C-11: collect provider failures reported by a chain layer. The string is
    /// bounded to the error's own message (no prompts/headers).
    fn record_error(&mut self, error: &crate::common::exception::BaseError) {
        if self.errors.len() < 4 {
            self.errors.push(error.message().to_string());
        }
    }
    fn as_offload_capable(
        &mut self,
    ) -> Option<&mut dyn crate::context::schema::OffloadCapableContext> {
        Some(&mut self.archives)
    }
}

/// Archive contents are part of the same atomic checkpoint as the summary.
/// No filesystem path supplied by a model is opened by this API.
pub fn reload_archive(snapshot: &ExecutionSnapshot, handle: &str) -> Result<Vec<BaseMessage>> {
    let value = snapshot
        .compression
        .get("archives")
        .and_then(|a| a.get(handle))
        .ok_or_else(|| RuntimeError::new(ErrorKind::NotFound, "context archive not found"))?;
    serde_json::from_value(value.clone())
        .map_err(|_| RuntimeError::new(ErrorKind::Storage, "invalid context archive"))
}

/// 当前轮的用户输入位置：最后一条尚未被摘要替代的 user 消息。
///
/// 压缩会把「当前轮输入」原样保留在摘要之后。找不到时必须返回 `None`——若这
/// 一步兜底成下标 0，保留下来的就是 `messages[0]`，即系统提示词。`save()` 会给
/// 每条消息补 `timestamp`/`run_id`，所以用 `metadata.is_none()` 判「原始输入」
/// 的写法在第一次落盘后就再也命中不了，于是每压缩一次就复制一份系统提示词，
/// 直到请求预算装不下（`protected context and output reserve exceed token
/// budget`）。
fn current_user_index(messages: &[BaseMessage]) -> Option<usize> {
    messages.iter().rposition(|m| {
        m.role == "user"
            && !m
                .metadata
                .as_ref()
                .is_some_and(|v| v.get("context_summary") == Some(&Value::Bool(true)))
    })
}

/// 工具输出的滚动窗口：最多 `keep` 条原文留在上下文里，更早的压成一截预览 +
/// 归档句柄。
///
/// 一轮里读几十个文件、跑多次 shell 时，工具输出会原样累积在上下文里：
/// [`RequestBudget::fit`] 永不单独丢弃 tool 消息（丢 tool 必须连同它的 assistant
/// 调用一起丢），`offload` 又豁免 `file_read`/`read_file`。于是请求体随步数线性
/// 膨胀，长任务跑到中途就以 `protected context and output reserve exceed token
/// budget` 失败。
///
/// **保留窗口按估算 token 走，不按条数**：默认计数是 [`ByteTokenCounter`]，口径为
/// 码点数 / 3（见类型文档），所以 `context_tokens` 是请求体的 token 估算上限。
/// 固定保留「最近 6 条」时，六条大文件读取就足以独自撑爆预算——成员轮就是这么撞上
/// 120004 的。这里改成从最新往回逐条试放：放回一条原文后请求仍在水位内就保留，
/// 否则停手。
///
/// 这里只换 tool 消息的正文，不碰 assistant 的 `tool_calls` 与 `tool_call_id`——
/// 配对关系必须完整，否则下一次 `fit` 会报 `cannot compact incomplete tool
/// exchange`。原文按现有归档格式写进 `compression.archives`，可经 `context_reload`
/// 取回。
///
/// 小于这个量级的输出（tool 正文，或一次调用的整份参数）压缩收益抵不过丢失的信息。
const MIN_ELIDE_TOKENS: u32 = 512;

/// 参数里短于这个长度的字符串字段原样保留：`path` / `command` / `task_id` 这类
/// 目标信息是模型认路的锚点，压掉就等于让它重读一遍。
const ARG_FIELD_KEEP_CHARS: usize = 256;

/// 返回是否真的压缩了；压缩后不比原来小就整段回滚。
fn retain_recent_tool_outputs(
    snapshot: &mut ExecutionSnapshot,
    tools: &[ToolInfo],
    budget: &RequestBudget,
    model: &str,
    keep: usize,
) -> bool {
    /// 压缩后每条留下的预览长度：够模型判断「这条结果是否相关、要不要 reload」，
    /// 又不会在几十条累积后重新撑爆预算。
    const HEAD_CHARS: usize = 256;
    const TAIL_CHARS: usize = 64;
    /// 滚动后的目标水位，与 `prepare` 的自动压缩阈值保持一致。
    const TARGET_NUM: u64 = 4;
    const TARGET_DEN: u64 = 5;

    let mut candidates: Vec<(usize, BaseMessage)> = Vec::new();
    for (index, message) in snapshot.messages.iter().enumerate() {
        if message.role != "tool" {
            continue;
        }
        if message
            .metadata
            .as_ref()
            .is_some_and(|m| m.get("tool_output_elided") == Some(&Value::Bool(true)))
        {
            continue;
        }
        if budget.counter.count(&message.content_str(), model) < MIN_ELIDE_TOKENS {
            continue;
        }
        candidates.push((index, message.clone()));
    }
    if candidates.is_empty() {
        // tool 正文都不大，但 `file_write` 的参数可能很大，且它的 tool 回复往往只有
        // 一句「写入成功」，够不上上面这条门槛。写侧候选与 tool 正文无关，单独走一遍。
        return elide_tool_call_arguments_only(snapshot, budget, model, keep);
    }

    // 每条 tool 消息对应的是哪次调用：把工具名与目标（路径 / 命令）带上。
    // 不带的后果是实测过的：模型只看到一截预览，认不出这是哪个文件，于是
    // 重新读一遍——压缩反而制造了更多步数（工具输出的 `path` 在 assistant 的
    // `tool_calls` 里，不在 tool 消息自己身上）。
    let mut calls: HashMap<&str, (&str, String)> = HashMap::new();
    for message in &snapshot.messages {
        for call in message.tool_calls.iter().flatten() {
            if let Some(id) = call.id.as_deref() {
                calls.insert(id, (call.name.as_str(), tool_target(&call.arguments)));
            }
        }
    }

    // 先全部压成预览 + 句柄。
    let handle = uuid::Uuid::new_v4().to_string();
    let mut messages = snapshot.messages.clone();
    for (index, original) in &candidates {
        let text = original.content_str();
        let chars: Vec<char> = text.chars().collect();
        let head: String = chars.iter().take(HEAD_CHARS).collect();
        let tail: String = if chars.len() > HEAD_CHARS + TAIL_CHARS {
            chars[chars.len() - TAIL_CHARS..].iter().collect()
        } else {
            String::new()
        };
        let origin = original
            .tool_call_id
            .as_deref()
            .and_then(|id| calls.get(id))
            .map(|(name, target)| format!("tool={name} target={target}; "))
            .unwrap_or_default();
        // 标记文案与既有压缩器（FullCompact / MessageOffloader）一致用英文：模型对
        // 这套「省略 + 归档句柄 + context_reload」的写法已经有稳定的解读习惯。
        messages[*index].content = Value::String(format!(
            "{head}\n…[tool output compacted: {} bytes total; {origin}kept the first {HEAD_CHARS} and \
last {TAIL_CHARS} characters. Full text archived as {handle} — use context_reload to \
retrieve it]…\n{tail}",
            text.len(),
        ));
        let metadata = messages[*index]
            .metadata
            .get_or_insert_with(|| serde_json::json!({}));
        if metadata.is_object() {
            metadata["tool_output_elided"] = Value::Bool(true);
        }
    }

    // 再从最新往回把原文放回去：放回一条后请求仍在水位内就保留，否则回滚并停手。
    // 放回只会让请求变大，所以第一次超水位之后更旧的都不必再试。
    let target = u64::from(budget.context_tokens) * TARGET_NUM / TARGET_DEN;
    let mut restored = 0usize;
    for (index, original) in candidates.iter().rev() {
        if restored >= keep {
            break;
        }
        let compressed = std::mem::replace(&mut messages[*index], original.clone());
        if budget.measure(&messages, tools, model) > target {
            messages[*index] = compressed;
            break;
        }
        restored += 1;
    }

    let mut archived: Vec<BaseMessage> = candidates[..candidates.len() - restored]
        .iter()
        .map(|(_, original)| original.clone())
        .collect();
    // 写侧同一趟：`file_write` 的整份文件内容在参数里，不在 tool 消息上。
    let elided_arguments = elide_tool_call_arguments(&mut messages, budget, model, keep, &handle);
    let arguments_elided = elided_arguments.len();
    archived.extend(elided_arguments);
    commit_roll(
        snapshot,
        budget,
        model,
        messages,
        archived,
        &handle,
        keep,
        restored,
        arguments_elided,
    )
}

/// 只有写侧有得压时走这条路：tool 正文都没超门槛，但参数撑大了请求体。
fn elide_tool_call_arguments_only(
    snapshot: &mut ExecutionSnapshot,
    budget: &RequestBudget,
    model: &str,
    keep: usize,
) -> bool {
    let handle = uuid::Uuid::new_v4().to_string();
    let mut messages = snapshot.messages.clone();
    let archived = elide_tool_call_arguments(&mut messages, budget, model, keep, &handle);
    let arguments_elided = archived.len();
    commit_roll(
        snapshot,
        budget,
        model,
        messages,
        archived,
        &handle,
        keep,
        0,
        arguments_elided,
    )
}

/// 落定一轮滚动窗口的结果：压缩后不比原来小就整段回滚，否则写归档并把消息写回快照。
#[allow(clippy::too_many_arguments)]
fn commit_roll(
    snapshot: &mut ExecutionSnapshot,
    budget: &RequestBudget,
    model: &str,
    messages: Vec<BaseMessage>,
    archived: Vec<BaseMessage>,
    handle: &str,
    keep: usize,
    restored: usize,
    arguments_elided: usize,
) -> bool {
    if archived.is_empty()
        || budget.counter.count_messages(&messages, model)
            >= budget.counter.count_messages(&snapshot.messages, model)
    {
        return false;
    }
    if !snapshot.compression.is_object() {
        snapshot.compression = serde_json::json!({});
    }
    if !snapshot.compression["archives"].is_object() {
        snapshot.compression["archives"] = serde_json::json!({});
    }
    snapshot.compression["archives"][handle] = serde_json::to_value(&archived).unwrap();
    snapshot.messages = messages;
    snapshot.compression["tool_output_window"] = serde_json::json!({
        "keep_limit": keep,
        "kept": restored,
        "elided": archived.len() - arguments_elided,
        "arguments_elided": arguments_elided,
        "archive_handle": handle,
    });
    true
}

/// 写侧的滚动窗口：assistant 消息里 `tool_calls[].arguments` 的原文同样会累积。
///
/// `file_write` / `file_edit` 把整份文件内容放在参数里，而它们的 tool 回复只有一句
/// 「写入成功」——够不上 [`retain_recent_tool_outputs`] 那条按 tool 正文算的门槛。
/// 于是每写一次大文件，这份内容就一直留在上下文里，直到被整体压缩连摘要一起吞掉。
///
/// 压法只动参数里的大字段：`id` / `name` / `type` 与短字段（`path` / `command`）
/// 原样保留——配对关系靠前者，`round_contains_skill_read` 这类下游解析靠后者。
/// 输出仍是合法 JSON，`extract_tool_args` 之类的解析器不会因此失手。原文按同一套
/// 归档格式写进 `compression.archives`，可经 `context_reload` 取回。
///
/// 返回被压掉的 assistant 消息原文（用于归档）；空表示没有可压的。
fn elide_tool_call_arguments(
    messages: &mut [BaseMessage],
    budget: &RequestBudget,
    model: &str,
    keep: usize,
    handle: &str,
) -> Vec<BaseMessage> {
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    for (index, message) in messages.iter().enumerate() {
        if message.role != "assistant" {
            continue;
        }
        if message
            .metadata
            .as_ref()
            .is_some_and(|m| m.get("tool_args_elided") == Some(&Value::Bool(true)))
        {
            continue;
        }
        for (call_index, call) in message.tool_calls.iter().flatten().enumerate() {
            if budget.counter.count(&call.arguments, model) >= MIN_ELIDE_TOKENS {
                candidates.push((index, call_index));
            }
        }
    }
    // 与 tool 侧同口径：最近 `keep` 次调用保留原文。
    if candidates.len() <= keep {
        return Vec::new();
    }

    let mut touched: Vec<usize> = Vec::new();
    let mut originals: Vec<BaseMessage> = Vec::new();
    for (index, call_index) in &candidates[..candidates.len() - keep] {
        let Some(call) = messages[*index]
            .tool_calls
            .as_ref()
            .and_then(|calls| calls.get(*call_index))
        else {
            continue;
        };
        // 整份参数够大、但没有单个字段超过保留长度（例如几十个中等字段）时压不动，
        // 不能打标记——否则下一趟再也不会重试。
        let replacement = elide_argument_fields(&call.arguments, handle);
        if replacement == call.arguments {
            continue;
        }
        // 归档要的是改之前的原文，所以先留一份再动。
        if !touched.contains(index) {
            originals.push(messages[*index].clone());
            touched.push(*index);
        }
        if let Some(call) = messages[*index]
            .tool_calls
            .as_mut()
            .and_then(|calls| calls.get_mut(*call_index))
        {
            call.arguments = replacement;
        }
    }
    for index in touched {
        let metadata = messages[index]
            .metadata
            .get_or_insert_with(|| serde_json::json!({}));
        if metadata.is_object() {
            metadata["tool_args_elided"] = Value::Bool(true);
        }
    }
    originals
}

/// 把参数 JSON 里的大字符串字段换成「已省略 + 归档句柄」，其余原样保留。
///
/// 解析不成 JSON 对象时整体换成一个单键占位——参数原文仍然留得住（在归档里），
/// 只是不再占上下文。
fn elide_argument_fields(arguments: &str, handle: &str) -> String {
    const NOTE: &str = "full text archived as the handle below — use context_reload to retrieve it";
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(arguments) else {
        return serde_json::json!({
            "arguments_elided": format!(
                "{} chars total, {NOTE}: {handle}",
                arguments.chars().count()
            ),
        })
        .to_string();
    };
    // 全是短字段就没必要重排一遍 JSON，原样返回（`commit_roll` 会整段回滚）。
    if !map
        .values()
        .any(|value| matches!(value, Value::String(s) if s.chars().count() > ARG_FIELD_KEEP_CHARS))
    {
        return arguments.to_string();
    }
    let mut out = serde_json::Map::with_capacity(map.len());
    for (key, value) in map {
        let kept = match value {
            Value::String(text) if text.chars().count() > ARG_FIELD_KEEP_CHARS => {
                Value::String(format!(
                    "…[{} chars elided; {NOTE}: {handle}]…",
                    text.chars().count()
                ))
            }
            other => other,
        };
        out.insert(key, kept);
    }
    Value::Object(out).to_string()
}


/// Prepare the context for the next model step.
///
/// `deadline` is the caller-owned run deadline (A0004 C-05): when it expires
/// while compression is still running, preparation returns
/// [`ErrorKind::Deadline`] instead of running past the run's wall clock. The
/// pipeline never invents its own deadline; `None` keeps the previous
/// unbounded behaviour for callers without one.
pub async fn prepare(
    snapshot: &mut ExecutionSnapshot,
    tools: &[ToolInfo],
    budget: &RequestBudget,
    model: &str,
    config: FullCompactProcessorConfig,
    chain: &CompressionChainConfig,
    tool_retention: Option<usize>,
    deadline: Option<tokio::time::Instant>,
) -> Result<bool> {
    prepare_inner(snapshot, tools, budget, model, config, chain, tool_retention, false, deadline).await
}

/// Explicit compression bypasses the automatic context-window threshold.
/// The caller checkpoints the result under the session worker lease.
pub(crate) async fn compact(
    snapshot: &mut ExecutionSnapshot,
    tools: &[ToolInfo],
    budget: &RequestBudget,
    model: &str,
    config: FullCompactProcessorConfig,
) -> Result<bool> {
    // Manual compaction is the terminal full-compact path only; the pluggable
    // chain never runs here (planning §3.4).
    let chain = CompressionChainConfig::default();
    prepare_inner(snapshot, tools, budget, model, config, &chain, None, true, None).await
}

/// Wire the host-facing B0 fallback knobs into the terminal processor (B4).
/// Both knobs live on the chain surface for historical reasons but are enforced
/// by [`FullCompactProcessor`]; without this mapping `Legacy`/`Drop` rollback
/// was unreachable from product configuration (A0004 C-01). The chain defaults
/// are the P0 defaults, so hosts that never touch them are unaffected.
fn apply_p0_fallback_config(
    config: &mut FullCompactProcessorConfig,
    chain: &CompressionChainConfig,
) {
    config.fallback_policy = chain.fallback.clone();
    config.reject_fallback_over_budget = chain.reject_fallback_over_budget;
}

/// A0004 C-08: the durable loop's C7 switch either inserts the state message
/// at index 0 (`state_message_tail = false`, default) or at the tail. In tail
/// mode an unchanged state message is reused **in place**, so with every new
/// turn it drifts into the middle of the history. Full-compact normally
/// re-collects every system message to the front; that silently moves the
/// drifted state message back to index 0 and forfeits C7's prefix-cache win.
///
/// Position is the only signal available here (`prepare` does not receive the
/// C7 switch): a state message at index 0 is the default/head layout and is
/// left exactly as before; a state message anywhere else can only come from
/// the tail layout and is re-appended after compaction. With no state message,
/// or with the default head layout, the output is byte-identical to the
/// pre-A0004 pipeline.
fn state_message_is_tail_anchored(messages: &[BaseMessage]) -> bool {
    match messages
        .iter()
        .position(is_coding_context_state_message)
    {
        // Index 0 is the default head layout (state_message_tail = false).
        Some(0) => false,
        Some(_) => true,
        None => false,
    }
}

fn move_state_messages_to_tail(messages: &mut Vec<BaseMessage>) {
    let mut states = Vec::new();
    messages.retain(|message| {
        if is_coding_context_state_message(message) {
            states.push(message.clone());
            false
        } else {
            true
        }
    });
    messages.extend(states);
}

/// Copy the host-facing B3b ladder settings into the terminal processor config.
/// Only the ladder surface is authoritative here; when the ladder is disabled
/// the processor keeps its own ladder defaults (byte-identical legacy path).
///
/// C-10: the B3a knobs (`transient_retries` / `retry_base_delay_ms`) are copied
/// **unconditionally** from the chain config's own fields — they no longer ride
/// on `overflow_ladder.enabled`, so transient retries can be tuned while the
/// ladder (or the whole chain) stays off.
fn apply_overflow_ladder_config(
    config: &mut FullCompactProcessorConfig,
    chain: &CompressionChainConfig,
) {
    let ladder = &chain.overflow_ladder;
    config.overflow_ladder.enabled = ladder.enabled;
    if ladder.enabled {
        config.overflow_ladder.ratios = ladder.ratios.clone();
        config.overflow_ladder.max_attempts = ladder.max_attempts;
    }
    config.transient_retries = chain.transient_retries;
    config.retry_base_delay_ms = chain.retry_base_delay_ms;
}

/// C-05/C-12: accumulate a compression LLM-call counter in the per-run ledger
/// (`snapshot.compression["llm_calls"]`, which persists for the whole run).
///
/// Field definitions ("口径"):
/// - `summary_calls`: summary LLM invocations (first attempts + B3a retries +
///   ladder levels);
/// - `client_retries`: B3a retry attempts (the only retry channel, because the
///   independent summary client has `max_retries = 0`);
/// - `ladder_attempts`: overflow-ladder shrink levels actually attempted;
/// - `chain_calls`: compression-chain layer model calls;
/// - `offload_calls`: offload-summary model calls;
/// - `total`: `summary_calls + chain_calls + offload_calls` (retries and ladder
///   levels are already included in `summary_calls`).
pub(crate) fn record_llm_calls(
    snapshot: &mut ExecutionSnapshot,
    field: &str,
    delta: u32,
) {
    if delta == 0 {
        return;
    }
    if !snapshot.compression.is_object() {
        snapshot.compression = serde_json::json!({});
    }
    if !snapshot.compression["llm_calls"].is_object() {
        snapshot.compression["llm_calls"] = serde_json::json!({});
    }
    let current = snapshot.compression["llm_calls"][field]
        .as_u64()
        .unwrap_or(0);
    snapshot.compression["llm_calls"][field] = current.saturating_add(delta as u64).into();
    let summary = snapshot.compression["llm_calls"]["summary_calls"]
        .as_u64()
        .unwrap_or(0);
    let chain = snapshot.compression["llm_calls"]["chain_calls"]
        .as_u64()
        .unwrap_or(0);
    let offload = snapshot.compression["llm_calls"]["offload_calls"]
        .as_u64()
        .unwrap_or(0);
    snapshot.compression["llm_calls"]["total"] = serde_json::json!(summary + chain + offload);
}

/// C-06: observe consecutive prepares that re-run the overflow ladder on the
/// same run. `exhausted` is the current prepare's outcome; the counter resets
/// as soon as a prepare does not exhaust the ladder. Only written when there is
/// something to report (keeps the disabled/default path byte-identical).
pub(crate) fn record_ladder_exhaustion(snapshot: &mut ExecutionSnapshot, exhausted: bool) {
    if exhausted {
        if !snapshot.compression.is_object() {
            snapshot.compression = serde_json::json!({});
        }
        let previous = snapshot.compression["ladder_exhausted_repeats"]
            .as_u64()
            .unwrap_or(0);
        snapshot.compression["ladder_exhausted_repeats"] = previous.saturating_add(1).into();
    } else if snapshot
        .compression
        .get("ladder_exhausted_repeats")
        .is_some()
    {
        snapshot.compression["ladder_exhausted_repeats"] = 0.into();
    }
}

/// Enforce the caller-owned run deadline around the whole compression pass.
/// The offload / chain / full-compact calls each own their own model client and
/// retry budget, so without this wrapper one prepare could outlive the run
/// deadline by minutes (A0004 C-05). `None` is the previous unbounded path.
async fn prepare_inner(
    snapshot: &mut ExecutionSnapshot,
    tools: &[ToolInfo],
    budget: &RequestBudget,
    model: &str,
    config: FullCompactProcessorConfig,
    chain: &CompressionChainConfig,
    tool_retention: Option<usize>,
    manual: bool,
    deadline: Option<tokio::time::Instant>,
) -> Result<bool> {
    let work = prepare_inner_work(
        snapshot,
        tools,
        budget,
        model,
        config,
        chain,
        tool_retention,
        manual,
    );
    match deadline {
        Some(deadline) => tokio::select! {
            biased;
            _ = tokio::time::sleep_until(deadline) => Err(RuntimeError::new(
                ErrorKind::Deadline,
                "context preparation exceeded the run deadline",
            )),
            result = work => result,
        },
        None => work.await,
    }
}

async fn prepare_inner_work(
    snapshot: &mut ExecutionSnapshot,
    tools: &[ToolInfo],
    budget: &RequestBudget,
    model: &str,
    mut config: FullCompactProcessorConfig,
    chain: &CompressionChainConfig,
    tool_retention: Option<usize>,
    manual: bool,
) -> Result<bool> {
    // 滚动窗口先做：它是确定性的、不调模型，做完上下文可能已经回落到阈值内，
    // 后面要调模型的 offload / 全量摘要就整段跳过。显式压缩（manual）不做滚动，
    // 那条路径要的是整段历史摘要；没超阈值也不压，避免短会话被无谓截断。
    let rolled = match tool_retention {
        Some(keep)
            if !manual
                && budget.measure(&snapshot.messages, tools, model)
                    > u64::from(budget.context_tokens) * 4 / 5 =>
        {
            retain_recent_tool_outputs(snapshot, tools, budget, model, keep)
        }
        _ => false,
    };
    // 滚动窗口把请求体拉回预算内就够了：后面的 offload / 全量摘要都要调模型，
    // 每一步都是一次额外的模型往返，没必要在已经安全时再付这个代价。
    // 只在**确实滚动了**时短路——没滚动就保持原有顺序，别把「单条大输出即便
    // 总预算宽松也要 offload」这条既有行为一并跳过。
    if rolled
        && !manual
        && budget.measure(&snapshot.messages, tools, model)
            <= u64::from(budget.context_tokens) * 4 / 5
    {
        return Ok(true);
    }
    let offloaded = if manual {
        false
    } else {
        offload(snapshot, budget, model, &config).await?
    };
    // Pluggable pre-compaction chain: after offload, before the 4/5 gate.
    // With `chain.enabled == false` this branch is skipped entirely and the
    // legacy path below is byte-identical (B0 acceptance 1).
    let mut changed = offloaded;
    if !manual && chain.enabled {
        if let Some(outcome) =
            CompressionChain::run(snapshot, tools, budget, model, &config, chain).await?
        {
            changed |= outcome.changed;
        }
    }
    if !manual
        && budget.measure(&snapshot.messages, tools, model)
            <= u64::from(budget.context_tokens) * 4 / 5
    {
        // C-06: no ladder ran in this prepare, so any consecutive-exhaustion
        // streak is over.
        record_ladder_exhaustion(snapshot, false);
        return Ok(changed || rolled);
    }
    // Automatic compression keeps the active turn verbatim. Explicit
    // compression runs only after completion, so the entire closed history
    // may be summarized, including a long first turn.
    let user = current_user_index(&snapshot.messages);
    let end = if manual {
        snapshot.messages.len()
    } else {
        snapshot
            .messages
            .iter()
            .rposition(|m| m.role == "assistant")
            .map(|assistant| assistant.max(user.unwrap_or(0)))
            .unwrap_or(user.unwrap_or(0))
    };
    let prefix: Vec<_> = snapshot.messages[..end]
        .iter()
        .enumerate()
        .filter(|(i, m)| m.role != "system" && (manual || Some(*i) != user))
        .map(|(_, m)| m.clone())
        .collect();
    if prefix.is_empty() {
        return Ok(changed || rolled);
    }
    for call in prefix.iter().flat_map(|m| m.tool_calls.iter().flatten()) {
        if !prefix.iter().any(|m| m.tool_call_id == call.id) {
            return Ok(changed || rolled);
        }
    }
    config.messages_to_keep = 0;
    config.session_memory_enabled = false;
    config.compression_call_max_tokens = budget
        .context_tokens
        .saturating_sub(budget.output_tokens)
        .max(1);
    // B3b: the overflow ladder is a FullCompact failure-path repair. It is
    // configured on the chain surface but stays independent of
    // `chain.enabled` (same rule as the P0 knobs).
    if !manual {
        apply_overflow_ladder_config(&mut config, chain);
        // P0 knobs are read straight from the processor config and stay
        // effective regardless of any chain-level `enabled` switch. Map the B0
        // host surface onto them before construction so `Legacy`/`Drop`
        // rollback is reachable (A0004 C-01). Manual compaction keeps its own
        // processor config: it intentionally ignores the chain surface.
        apply_p0_fallback_config(&mut config, chain);
    }
    let reject_fallback_over_budget = config.reject_fallback_over_budget;
    let mut processor = FullCompactProcessor::new(config).map_err(|_| {
        RuntimeError::new(
            ErrorKind::Provider,
            "context processor initialization failed",
        )
    })?;
    // C-13: ladder sizing uses the same counter as the overflow gate.
    processor.set_token_counter(budget.counter.clone(), model);
    if manual {
        processor.require_model_summary();
    }
    let mut context = Context {
        messages: prefix.clone(),
        snapshot,
        budget,
        model,
        archives: HashMap::new(),
        errors: Vec::new(),
    };
    let result = processor.on_add_messages(&mut context, Vec::new()).await;
    // B3b telemetry: record ladder attempts whether the ladder succeeded or was
    // exhausted (exhaustion abandons compaction and keeps the original text).
    let ladder_attempts = processor.last_ladder_attempts();
    let summary_calls = processor.last_summary_calls();
    let client_retries = processor.last_client_retries();
    let ladder_exhausted = processor.last_ladder_exhausted();
    let produced_messages = std::mem::take(&mut context.messages);
    drop(context);
    if ladder_attempts > 0 {
        if !snapshot.compression.is_object() {
            snapshot.compression = serde_json::json!({});
        }
        // Per-prepare value (existing contract); the per-run cumulative value
        // lives in `llm_calls.ladder_attempts`.
        snapshot.compression["ladder_attempts"] = ladder_attempts.into();
    }
    // C-05: per-run compression call ledger.
    record_llm_calls(snapshot, "summary_calls", summary_calls);
    record_llm_calls(snapshot, "client_retries", client_retries);
    record_llm_calls(snapshot, "ladder_attempts", ladder_attempts);
    // C-06: consecutive ladder re-runs on the same run/context.
    record_ladder_exhaustion(snapshot, ladder_exhausted);
    if result.event.is_none() {
        if manual {
            return Err(RuntimeError::new(
                ErrorKind::Provider,
                "context summary generation failed; original history retained",
            ));
        }
        return Ok(changed || rolled);
    }
    // C-08: remember the state-message layout before this compaction rewrites
    // the history. Only a drifted (non-index-0) state message is tail layout.
    let state_message_tail_layout = state_message_is_tail_anchored(&snapshot.messages);
    let mut messages: Vec<_> = snapshot.messages[..end]
        .iter()
        .filter(|m| {
            m.role == "system" && !m.content_str().starts_with(FULL_COMPACT_BOUNDARY_MARKER)
        })
        .cloned()
        .collect();
    for mut message in produced_messages {
        if message.role == "user" {
            message.metadata = Some(serde_json::json!({"context_summary":true}));
        }
        messages.push(message);
    }
    if let (false, Some(user)) = (manual, user) {
        if user < end {
            messages.push(snapshot.messages[user].clone());
        }
    }
    messages.extend_from_slice(&snapshot.messages[end..]);
    // C-08: keep the tail layout tail-anchored after the system-message
    // re-collection above. Default head layout is untouched.
    if state_message_tail_layout {
        move_state_messages_to_tail(&mut messages);
    }
    // P0: a fallback summary must actually get the request inside the window.
    // A fallback that merely shrinks the history but still overflows would
    // feed the 120004 amplification loop, so refuse it and keep the original
    // history (LLM summaries keep the old "smaller wins" rule).
    if reject_fallback_over_budget
        && processor.last_summary_source() == Some(SummarySource::Fallback)
        && budget.measure(&messages, tools, model) > u64::from(budget.context_tokens)
    {
        if !snapshot.compression.is_object() {
            snapshot.compression = serde_json::json!({});
        }
        snapshot.compression["fallback_rejected"] = "over_budget".into();
        return Ok(offloaded);
    }
    // Do not replace a history with an equally large fallback summary.
    if budget.measure(&messages, tools, model) >= budget.measure(&snapshot.messages, tools, model) {
        return Ok(changed || rolled);
    }
    let handle = uuid::Uuid::new_v4().to_string();
    if !snapshot.compression.is_object() {
        snapshot.compression = serde_json::json!({});
    }
    if !snapshot.compression["archives"].is_object() {
        snapshot.compression["archives"] = serde_json::json!({});
    }
    for message in &mut messages {
        if message
            .metadata
            .as_ref()
            .is_some_and(|m| m["context_summary"] == true)
        {
            message.metadata =
                Some(serde_json::json!({"context_summary":true,"archive_handle":handle}));
            message.content = format!("{}\nOriginal context archive handle: {}. Use context_reload (discover with tool_search if needed) to retrieve original details.", message.content_str(), handle).into();
            break;
        }
    }
    if budget.measure(&messages, tools, model) >= budget.measure(&snapshot.messages, tools, model) {
        return Ok(changed || rolled);
    }
    snapshot.compression["archives"][&handle] = serde_json::to_value(prefix).unwrap();
    snapshot.compression["latest_archive"] = handle.into();
    snapshot.compression["processor"] = "FullCompactProcessor".into();
    let removed = snapshot.messages.len().saturating_sub(messages.len());
    let previous = snapshot.compression["removed_messages"]
        .as_u64()
        .unwrap_or(0);
    snapshot.compression["removed_messages"] = previous.saturating_add(removed as u64).into();
    snapshot.messages = messages;
    Ok(true)
}

async fn offload(
    snapshot: &mut ExecutionSnapshot,
    budget: &RequestBudget,
    model: &str,
    config: &FullCompactProcessorConfig,
) -> Result<bool> {
    use crate::context::processor::offloader::message_summary::{
        MessageSummaryOffloader, MessageSummaryOffloaderConfig,
    };
    let threshold = (budget.context_tokens / 10).max(2);
    if !snapshot.messages.iter().any(|m| {
        m.role == "tool"
            && budget
                .counter
                .count_messages(std::slice::from_ref(m), model)
                > threshold
    }) {
        return Ok(false);
    }
    let mut processor = MessageSummaryOffloader::new(MessageSummaryOffloaderConfig {
        large_message_threshold: threshold,
        tokens_threshold: budget.context_tokens,
        protected_tool_names: vec![
            "file_read".into(),
            "read_file".into(),
            "read_pdf".into(),
            "attachment_read".into(),
            "context_reload".into(),
        ],
        model: config.model.clone(),
        model_client: config.model_client.clone(),
        ..Default::default()
    })
    .map_err(|_| {
        RuntimeError::new(
            ErrorKind::Provider,
            "message offloader initialization failed",
        )
    })?;
    let mut context = Context {
        messages: vec![],
        snapshot,
        budget,
        model,
        archives: HashMap::new(),
        errors: Vec::new(),
    };
    if !processor.trigger_add_messages(&context, &snapshot.messages) {
        return Ok(false);
    }
    let result = processor
        .on_add_messages(&mut context, snapshot.messages.clone())
        .await;
    let mut messages = result.messages.unwrap_or_else(|| snapshot.messages.clone());
    // Summary errors must remain bounded. Reuse the base offloader to retain
    // a short prefix and a reload handle, with the same atomic archive buffer.
    let fallback = crate::context::processor::offloader::message_offloader::MessageOffloader::new(
        crate::context::processor::offloader::message_offloader::MessageOffloaderConfig {
            large_message_threshold: threshold,
            tokens_threshold: budget.context_tokens,
            trim_size: (threshold / 2).clamp(1, 2048), ..Default::default()
        }).map_err(|_| RuntimeError::new(ErrorKind::InvalidInput, "invalid fallback offloader"))?;
    let mut used_fallback = false;
    for message in &mut messages {
        if processor.should_offload_message(message, &snapshot.messages, &context) {
            if let Some(replacement) =
                fallback.offload_message(message, &mut context, "MessageOffloader")
            {
                *message = replacement;
                used_fallback = true;
            }
        }
    }
    let archives = context.archives;
    // C-05: offload-summary LLM calls are part of the per-run compression
    // ledger even when the offload is ultimately discarded below.
    record_llm_calls(snapshot, "offload_calls", processor.llm_calls());
    if archives.is_empty() {
        return Ok(false);
    }
    if !snapshot.compression.is_object() {
        snapshot.compression = serde_json::json!({});
    }
    if !snapshot.compression["archives"].is_object() {
        snapshot.compression["archives"] = serde_json::json!({});
    }
    for (handle, archive) in archives {
        snapshot.compression["archives"][&handle] = serde_json::to_value(archive).unwrap();
    }
    snapshot.messages = messages;
    snapshot.compression["offloader"] = if used_fallback {
        "MessageOffloaderFallback"
    } else {
        "MessageSummaryOffloader"
    }
    .into();
    Ok(true)
}

// —— migrate_tests：原 openjiuwen-harness/tests/contracts/react_runtime.rs 的两个
// context_pipeline 契约用例挪入（context_engine 收私有化后 FullCompactProcessorConfig
// 不再对外可见，而 context_pipeline 此前无内部覆盖；迁移自 Java
// FullCompactProcessorTest 的宏观语义对照）——
#[cfg(test)]
mod migrate_tests {
    use super::*;
    use super::budget::ByteTokenCounter;
    use crate::context::processor::compressor::full_compact::FallbackPolicy;
    use super::compression_chain::{
        CompressionChainConfig, CompressionLayerConfig, CompressionLayerKind,
    };
    use crate::models::tool_call::ToolCall;
    use std::sync::Arc;

    struct Temp(std::path::PathBuf);
    impl Temp {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("ctxp-migrate-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn context(root: &std::path::Path) -> ToolExecutionContext {
        ToolExecutionContext {
            identity: RunIdentity {
                session_id: "s".into(),
                run_id: "r".into(),
                agent_id: "a".into(),
                parent_run_id: None,
            },
            workspace: WorkspaceBinding {
                backend: ExecutionBackend::LocalControlled,
                project_id: "p".into(),
                repo_id: Some("repo".into()),
                worktree_id: None,
                root: root.to_path_buf(),
                cwd: root.to_path_buf(),
                data_dir: root.join("data"),
                temp_dir: root.join("temp"),
                branch: None,
            },
            allowed_tools: std::collections::BTreeSet::from(["write".to_string()]),
            deadline: None,
            cancel: Cancellation::default(),
            events: None,
        }
    }

    #[tokio::test]
    async fn context_pipeline_archives_history_and_preserves_active_tool_pairs_after_restart() {
        let temp = Temp::new();
        let ctx = context(&temp.0);
        let mut snapshot = ExecutionSnapshot::new(&ctx, vec![]);
        let msg = |role: &str, content: String| -> BaseMessage {
            serde_json::from_value(serde_json::json!({"role":role,"content":content})).unwrap()
        };
        snapshot
            .messages
            .push(msg("system", "Keep project rules and todo".into()));
        for i in 0..40 {
            snapshot.messages.push(msg(
                "user",
                format!("Question {i}: {}", "historical detail ".repeat(30)),
            ));
            snapshot
                .messages
                .push(msg("assistant", format!("Answer {i}: durable tool fact")));
        }
        snapshot
            .messages
            .push(msg("user", "Continue coding".into()));
        let mut call = msg("assistant", "".into());
        call.tool_calls = Some(vec![ToolCall::new("pending-1", "write", "{}")]);
        snapshot.messages.push(call);
        let tail = serde_json::to_value(&snapshot.messages[81..]).unwrap();
        let budget = RequestBudget {
            context_tokens: 8000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };
        assert!(prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            FullCompactProcessorConfig::default(),
            &CompressionChainConfig::default(),
            None,
            None,
        )
        .await
        .unwrap());
        assert_eq!(
            snapshot.messages[0].content_str(),
            "Keep project rules and todo"
        );
        let restored: ExecutionSnapshot =
            serde_json::from_value(serde_json::to_value(&snapshot).unwrap()).unwrap();
        let handle = restored.compression["latest_archive"].as_str().unwrap();
        let archive = reload_archive(&restored, handle).unwrap();
        assert!(archive[0].content_str().contains("Question 0"));
        assert_eq!(archive.len(), 80);
        let n = restored.messages.len();
        assert_eq!(
            serde_json::to_value(&restored.messages[n - 2..]).unwrap(),
            tail
        );
        assert!(reload_archive(&restored, "missing").is_err());
    }

    fn state_message(content: &str) -> BaseMessage {
        let mut message: BaseMessage =
            serde_json::from_value(serde_json::json!({"role":"system","content":content})).unwrap();
        message.metadata = Some(serde_json::json!({"coding_context_state": true}));
        message
    }

    /// A0004 C-08: a tail-layout state message that drifted into the compressed
    /// prefix must be re-appended at the tail instead of being hoisted to
    /// index 0 by the system-message re-collection.
    #[tokio::test]
    async fn tail_anchored_state_message_is_reappended_after_compaction() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |role: &str, content: String| -> BaseMessage {
            serde_json::from_value(serde_json::json!({"role":role,"content":content})).unwrap()
        };
        for i in 0..40 {
            snapshot.messages.push(msg(
                "user",
                format!("Question {i}: {}", "historical detail ".repeat(30)),
            ));
            snapshot
                .messages
                .push(msg("assistant", format!("Answer {i}: durable tool fact")));
        }
        let state = state_message("Current task state and project rules: {\"todo\":1}");
        snapshot.messages.insert(41, state.clone());
        snapshot
            .messages
            .push(msg("user", "Continue coding".into()));
        let budget = RequestBudget {
            context_tokens: 8000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };
        assert!(prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            FullCompactProcessorConfig::default(),
            &CompressionChainConfig::default(),
            None,
            None,
        )
        .await
        .unwrap());
        assert_eq!(
            snapshot
                .messages
                .iter()
                .filter(|m| m.metadata.as_ref().is_some_and(|v| {
                    v.get("coding_context_state") == Some(&serde_json::Value::Bool(true))
                }))
                .count(),
            1,
            "the state message must survive exactly once"
        );
        assert_eq!(
            snapshot.messages.last(),
            Some(&state),
            "tail layout must stay tail-anchored after compaction"
        );
    }

    /// A0004 C-08 guard: the default head layout (state message at index 0)
    /// keeps its pre-A0004 position — zero behaviour change on the default path.
    #[tokio::test]
    async fn head_anchored_state_message_keeps_index_zero_after_compaction() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |role: &str, content: String| -> BaseMessage {
            serde_json::from_value(serde_json::json!({"role":role,"content":content})).unwrap()
        };
        let state = state_message("Current task state and project rules: {\"todo\":2}");
        snapshot.messages.push(state.clone());
        for i in 0..40 {
            snapshot.messages.push(msg(
                "user",
                format!("Question {i}: {}", "historical detail ".repeat(30)),
            ));
            snapshot
                .messages
                .push(msg("assistant", format!("Answer {i}: durable tool fact")));
        }
        snapshot
            .messages
            .push(msg("user", "Continue coding".into()));
        let budget = RequestBudget {
            context_tokens: 8000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };
        assert!(prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            FullCompactProcessorConfig::default(),
            &CompressionChainConfig::default(),
            None,
            None,
        )
        .await
        .unwrap());
        assert_eq!(snapshot.messages.first(), Some(&state));
        assert_eq!(snapshot.messages.last().unwrap().role, "user");
    }

    #[tokio::test]
    async fn durable_large_tool_offload_preserves_pair_and_original_handle() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot.messages = vec![
            msg(serde_json::json!({"role":"user","content":"Run tests"})),
            msg(
                serde_json::json!({"role":"assistant","content":"","tool_calls":[{"id":"shell-1","name":"shell","arguments":"{}","type":"function"}]}),
            ),
            msg(
                serde_json::json!({"role":"tool","tool_call_id":"shell-1","content":"test facts ".repeat(3000)}),
            ),
        ];
        let budget = RequestBudget {
            context_tokens: 8000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };
        assert!(prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            FullCompactProcessorConfig::default(),
            &CompressionChainConfig::default(),
            None,
            None,
        )
        .await
        .unwrap());
        assert_eq!(
            snapshot.messages[1].tool_calls.as_ref().unwrap()[0]
                .id
                .as_deref(),
            Some("shell-1")
        );
        assert_eq!(
            snapshot.messages[2].tool_call_id.as_deref(),
            Some("shell-1")
        );
        let archives = snapshot.compression["archives"].as_object().unwrap();
        assert_eq!(archives.len(), 1);
        let original =
            reload_archive(&snapshot, archives.keys().next().unwrap()).unwrap();
        assert_eq!(original[0].content_str(), "test facts ".repeat(3000));
    }

    #[tokio::test]
    async fn fallback_summary_over_budget_is_rejected_and_history_is_kept() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |role: &str, content: String| -> BaseMessage {
            serde_json::from_value(serde_json::json!({"role":role,"content":content})).unwrap()
        };
        for i in 0..4 {
            snapshot.messages.push(msg(
                "user",
                format!("Question {i}: {}", "historical detail ".repeat(20)),
            ));
            snapshot
                .messages
                .push(msg("assistant", format!("Answer {i}: durable fact")));
        }
        let original = serde_json::to_value(&snapshot.messages).unwrap();
        let budget = RequestBudget {
            context_tokens: 2000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };
        let config = FullCompactProcessorConfig {
            // The bounded fallback shrinks the history but the resulting
            // request still exceeds the window, so it must not be applied.
            fallback_policy: FallbackPolicy::Bounded {
                max_summary_chars: 2000,
                max_message_chars: 250,
            },
            reject_fallback_over_budget: true,
            ..Default::default()
        };
        assert!(!prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            config,
            &CompressionChainConfig::default(),
            None,
            None,
        )
        .await
        .unwrap());
        assert_eq!(serde_json::to_value(&snapshot.messages).unwrap(), original);
        assert_eq!(snapshot.compression["fallback_rejected"], "over_budget");
    }

    #[tokio::test]
    async fn disabled_chain_leaves_snapshot_byte_identical_below_threshold() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot.messages = vec![
            msg(serde_json::json!({"role":"user","content":"hello"})),
            msg(serde_json::json!({"role":"assistant","content":"world"})),
        ];
        let before = serde_json::to_value(&snapshot).unwrap();
        let budget = RequestBudget {
            context_tokens: 128_000,
            output_tokens: 4096,
            counter: Arc::new(ByteTokenCounter),
        };
        let prepared = prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            FullCompactProcessorConfig::default(),
            &CompressionChainConfig::default(),
            None,
            None,
        )
        .await
        .unwrap();
        assert!(!prepared);
        assert_eq!(serde_json::to_value(&snapshot).unwrap(), before);
    }

    #[tokio::test]
    async fn enabled_chain_runs_between_offload_and_full_compact() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |role: &str, content: String| -> BaseMessage {
            serde_json::from_value(serde_json::json!({"role":role,"content":content})).unwrap()
        };
        let chunk = "historical detail ".repeat(80);
        for index in 0..3 {
            snapshot
                .messages
                .push(msg("user", format!("Question {index}: {chunk}")));
            snapshot
                .messages
                .push(msg("assistant", format!("Answer {index}: {chunk}")));
        }
        let budget = RequestBudget {
            context_tokens: 12_000,
            output_tokens: 100,
            counter: Arc::new(ByteTokenCounter),
        };
        let chain = CompressionChainConfig {
            enabled: true,
            layers: vec![compression_chain::CompressionLayerConfig {
                kind: compression_chain::CompressionLayerKind::RoundLevel,
                enabled: true,
                trigger_ratio: Some(0.1),
                keep_recent: None,
                options: serde_json::Value::Null,
            }],
            max_llm_calls_per_prepare: 1,
            ..Default::default()
        };
        let prepared = prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            FullCompactProcessorConfig::default(),
            &chain,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(prepared, "the chain truncation must be applied");
        assert_eq!(snapshot.messages.len(), 1);
        assert_eq!(snapshot.compression["processor"], "CompressionChain");
        assert_eq!(snapshot.compression["chain"]["layers"][0]["kind"], "RoundLevel");
        assert_eq!(snapshot.compression["chain"]["layers"][0]["changed"], true);
    }

    #[test]
    fn overflow_ladder_config_is_applied_independently_of_chain_switch() {
        let mut config = FullCompactProcessorConfig::default();
        // `chain.enabled = false` must not disable the failure-path ladder.
        let chain = CompressionChainConfig {
            overflow_ladder: compression_chain::OverflowLadderConfig {
                enabled: true,
                ratios: vec![0.9, 0.4],
                max_attempts: 2,
            },
            transient_retries: 1,
            retry_base_delay_ms: 7,
            ..Default::default()
        };
        apply_overflow_ladder_config(&mut config, &chain);
        assert!(config.overflow_ladder.enabled);
        assert_eq!(config.overflow_ladder.ratios, vec![0.9, 0.4]);
        assert_eq!(config.overflow_ladder.max_attempts, 2);
        assert_eq!(config.transient_retries, 1);
        assert_eq!(config.retry_base_delay_ms, 7);
    }

    /// C-10: the B3a knobs must be effective even with the ladder (and the whole
    /// chain) disabled — the pre-A0004 bug gated them on `ladder.enabled`.
    #[test]
    fn transient_retries_apply_without_overflow_ladder_or_chain() {
        let mut config = FullCompactProcessorConfig::default();
        let chain = CompressionChainConfig {
            enabled: false,
            overflow_ladder: compression_chain::OverflowLadderConfig::default(),
            transient_retries: 5,
            retry_base_delay_ms: 2500,
            ..Default::default()
        };
        apply_overflow_ladder_config(&mut config, &chain);
        assert!(!config.overflow_ladder.enabled);
        assert_eq!(config.transient_retries, 5);
        assert_eq!(config.retry_base_delay_ms, 2500);
    }

    #[test]
    fn disabled_overflow_ladder_keeps_ladder_defaults_but_applies_b3a_knobs() {
        let mut config = FullCompactProcessorConfig::default();
        let before = config.clone();
        apply_overflow_ladder_config(&mut config, &CompressionChainConfig::default());
        assert!(!config.overflow_ladder.enabled);
        assert_eq!(config.overflow_ladder.ratios, before.overflow_ladder.ratios);
        // Defaults agree, but the source of truth is now the chain config.
        assert_eq!(config.transient_retries, 2);
        assert_eq!(config.retry_base_delay_ms, 1000);
    }

    /// C-05/C-12: the per-run ledger accumulates across prepares without
    /// double-counting retries/ladder levels into `total`.
    #[test]
    fn llm_call_ledger_accumulates_per_run() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        record_llm_calls(&mut snapshot, "summary_calls", 3);
        record_llm_calls(&mut snapshot, "client_retries", 2);
        record_llm_calls(&mut snapshot, "ladder_attempts", 1);
        record_llm_calls(&mut snapshot, "chain_calls", 2);
        record_llm_calls(&mut snapshot, "offload_calls", 1);
        // A second prepare keeps accumulating (per-run, not per-prepare).
        record_llm_calls(&mut snapshot, "summary_calls", 1);
        let ledger = &snapshot.compression["llm_calls"];
        assert_eq!(ledger["summary_calls"], 4);
        assert_eq!(ledger["client_retries"], 2);
        assert_eq!(ledger["ladder_attempts"], 1);
        assert_eq!(ledger["chain_calls"], 2);
        assert_eq!(ledger["offload_calls"], 1);
        assert_eq!(ledger["total"], 7);
    }

    /// C-06: consecutive ladder-exhausted prepares are counted; a prepare that
    /// does not exhaust the ladder resets the counter.
    #[test]
    fn ladder_exhaustion_repeat_counter_tracks_consecutive_prepares() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        record_ladder_exhaustion(&mut snapshot, true);
        record_ladder_exhaustion(&mut snapshot, true);
        assert_eq!(snapshot.compression["ladder_exhausted_repeats"], 2);
        record_ladder_exhaustion(&mut snapshot, false);
        assert_eq!(snapshot.compression["ladder_exhausted_repeats"], 0);
    }

    /// Golden guard: a prepare that does nothing (below the gate) must not gain
    /// any of the new observation keys.
    #[test]
    fn ledger_helpers_are_inert_with_zero_delta() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let before = serde_json::to_value(&snapshot).unwrap();
        record_llm_calls(&mut snapshot, "summary_calls", 0);
        record_ladder_exhaustion(&mut snapshot, false);
        assert_eq!(serde_json::to_value(&snapshot).unwrap(), before);
    }

    /// A0004 C-01: the B4 rollback knobs are reachable from the chain surface.
    /// `Legacy`/`Drop`/`reject=false` must survive the mapping into the
    /// processor config, and an untouched chain must leave P0 defaults alone.
    #[test]
    fn chain_fallback_config_reaches_processor_config() {
        let mut config = FullCompactProcessorConfig::default();
        apply_p0_fallback_config(&mut config, &CompressionChainConfig::default());
        assert_eq!(config.fallback_policy, FallbackPolicy::Bounded {
            max_summary_chars: 8192,
            max_message_chars: 4096,
        });
        assert!(config.reject_fallback_over_budget);

        let legacy = CompressionChainConfig {
            fallback: FallbackPolicy::Legacy,
            reject_fallback_over_budget: false,
            ..Default::default()
        };
        apply_p0_fallback_config(&mut config, &legacy);
        assert_eq!(config.fallback_policy, FallbackPolicy::Legacy);
        assert!(!config.reject_fallback_over_budget);

        let drop = CompressionChainConfig {
            fallback: FallbackPolicy::Drop,
            ..Default::default()
        };
        apply_p0_fallback_config(&mut config, &drop);
        assert_eq!(config.fallback_policy, FallbackPolicy::Drop);
    }

    /// A0004 C-05: the caller-owned run deadline cancels a prepare that would
    /// otherwise run unbounded.
    #[tokio::test]
    async fn prepare_returns_deadline_error_when_run_deadline_expired() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        snapshot.messages.push(
            serde_json::from_value(serde_json::json!({"role":"user","content":"hello"})).unwrap(),
        );
        let budget = RequestBudget {
            context_tokens: 128_000,
            output_tokens: 4096,
            counter: Arc::new(ByteTokenCounter),
        };
        let expired = tokio::time::Instant::now() - std::time::Duration::from_millis(1);
        let error = prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            FullCompactProcessorConfig::default(),
            &CompressionChainConfig::default(),
            None,
            Some(expired),
        )
        .await
        .expect_err("an expired run deadline must stop context preparation");
        assert_eq!(error.kind, ErrorKind::Deadline, "{error}");
    }
}
