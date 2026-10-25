//! Checkpointable adapter for the existing context compressor.
use super::budget::RequestBudget;
use super::*;
use crate::context::processor::compressor::full_compact::{
    FullCompactProcessor, FullCompactProcessorConfig, FULL_COMPACT_BOUNDARY_MARKER,
};
use crate::context::processor::{base::ProcessorContext, ContextProcessor};
use crate::tools::tool_info::ToolInfo;
use std::collections::HashMap;

struct Context<'a> {
    messages: Vec<BaseMessage>,
    snapshot: &'a ExecutionSnapshot,
    budget: &'a RequestBudget,
    model: &'a str,
    archives: HashMap<String, Vec<BaseMessage>>,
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

pub async fn prepare(
    snapshot: &mut ExecutionSnapshot,
    tools: &[ToolInfo],
    budget: &RequestBudget,
    model: &str,
    config: FullCompactProcessorConfig,
    tool_retention: Option<usize>,
) -> Result<bool> {
    prepare_inner(snapshot, tools, budget, model, config, tool_retention, false).await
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
    prepare_inner(snapshot, tools, budget, model, config, None, true).await
}

async fn prepare_inner(
    snapshot: &mut ExecutionSnapshot,
    tools: &[ToolInfo],
    budget: &RequestBudget,
    model: &str,
    mut config: FullCompactProcessorConfig,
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
    if !manual
        && budget.measure(&snapshot.messages, tools, model)
            <= u64::from(budget.context_tokens) * 4 / 5
    {
        return Ok(rolled || offloaded);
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
        return Ok(rolled || offloaded);
    }
    for call in prefix.iter().flat_map(|m| m.tool_calls.iter().flatten()) {
        if !prefix.iter().any(|m| m.tool_call_id == call.id) {
            return Ok(rolled || offloaded);
        }
    }
    config.messages_to_keep = 0;
    config.session_memory_enabled = false;
    config.compression_call_max_tokens = budget
        .context_tokens
        .saturating_sub(budget.output_tokens)
        .max(1);
    let mut processor = FullCompactProcessor::new(config).map_err(|_| {
        RuntimeError::new(
            ErrorKind::Provider,
            "context processor initialization failed",
        )
    })?;
    if manual {
        processor.require_model_summary();
    }
    let mut context = Context {
        messages: prefix.clone(),
        snapshot,
        budget,
        model,
        archives: HashMap::new(),
    };
    let result = processor.on_add_messages(&mut context, Vec::new()).await;
    if result.event.is_none() {
        if manual {
            return Err(RuntimeError::new(
                ErrorKind::Provider,
                "context summary generation failed; original history retained",
            ));
        }
        return Ok(rolled || offloaded);
    }
    // 上一次压缩的边界标记不带任何信息，新的边界由本次处理器输出提供；留下来
    // 只会让每压缩一次就多一条 boundary。
    let mut messages: Vec<_> = snapshot.messages[..end]
        .iter()
        .filter(|m| {
            m.role == "system" && !m.content_str().starts_with(FULL_COMPACT_BOUNDARY_MARKER)
        })
        .cloned()
        .collect();
    for mut message in context.messages {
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
    // Do not replace a history with an equally large fallback summary.
    if budget.measure(&messages, tools, model) >= budget.measure(&snapshot.messages, tools, model) {
        return Ok(rolled || offloaded);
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
        return Ok(rolled || offloaded);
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
            None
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
            None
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

    /// 压缩不得把系统提示词当成「当前轮用户输入」复制一份。
    ///
    /// `save()` 会给每条消息补 `timestamp`/`run_id`，所以落过一次盘的历史里
    /// 没有 `metadata.is_none()` 的 user。旧实现在这一步兜底成下标 0，于是每次
    /// 压缩都把 `messages[0]` 的系统提示词再复制一份——长任务压缩几次后请求预算
    /// 就装不下，模型调用以 `protected context and output reserve exceed token
    /// budget` 失败。
    #[tokio::test]
    async fn compaction_keeps_one_system_prompt_when_history_was_checkpointed() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot.messages = vec![
            msg(serde_json::json!({
                "role": "system",
                "content": "SYSTEM PROMPT"
            })),
            // 上一次压缩留下的边界：不带信息，不应被下一次压缩继承。
            msg(serde_json::json!({
                "role": "system",
                "content": format!("{FULL_COMPACT_BOUNDARY_MARKER}\nConversation compacted")
            })),
        ];
        // 落盘后的原始用户输入：留着 metadata，不再是 metadata.is_none()。
        snapshot.messages.push(msg(serde_json::json!({
            "role": "user",
            "content": "写一个 hap",
            "metadata": {"timestamp": 1, "run_id": "r"}
        })));
        for i in 0..40 {
            snapshot.messages.push(msg(serde_json::json!({
                "role": "assistant",
                "content": format!("Step {i}: {}", "historical detail ".repeat(30)),
                "metadata": {"timestamp": i, "run_id": "r"}
            })));
        }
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
            None
        )
        .await
        .unwrap());
        let prompts = snapshot
            .messages
            .iter()
            .filter(|message| message.role == "system")
            .filter(|message| message.content_str() == "SYSTEM PROMPT")
            .count();
        assert_eq!(prompts, 1, "压缩后系统提示词必须只有一份：{:?}", snapshot.messages);
        let boundaries = snapshot
            .messages
            .iter()
            .filter(|message| {
                message
                    .content_str()
                    .starts_with(FULL_COMPACT_BOUNDARY_MARKER)
            })
            .count();
        assert_eq!(boundaries, 1, "旧压缩边界不得被继承：{:?}", snapshot.messages);
        assert!(
            snapshot
                .messages
                .iter()
                .any(|message| message.role == "user" && message.content_str().contains("写一个 hap")),
            "当前轮用户输入必须原样保留：{:?}",
            snapshot.messages
        );
    }

    /// 一组「assistant 调用 + 大工具输出」的交换，模拟成员轮反复读写文件。
    fn tool_exchanges(snapshot: &mut ExecutionSnapshot, count: usize) {
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        for i in 0..count {
            snapshot.messages.push(msg(serde_json::json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": format!("call-{i}"),
                    "name": "file_read",
                    "arguments": "{}",
                    "type": "function"
                }]
            })));
            snapshot.messages.push(msg(serde_json::json!({
                "role": "tool",
                "tool_call_id": format!("call-{i}"),
                "content": format!("FILE-{i}-BEGIN {}", "content line ".repeat(1200))
            })));
        }
    }

    /// 成员轮的工具输出滚动窗口：最多保留最近 `keep` 条原文，且保留量必须落在
    /// 字节水位内；更早的压成预览 + 归档句柄。
    ///
    /// 长任务里工具输出是上下文膨胀的主因：`fit` 永不单独丢弃 tool 消息、`offload`
    /// 又豁免 `file_read`/`read_file`。不滚动就会撞
    /// `protected context and output reserve exceed token budget`。
    #[test]
    fn tool_output_window_keeps_recent_outputs_and_archives_earlier_ones() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot
            .messages
            .push(msg(serde_json::json!({"role":"system","content":"SYS"})));
        snapshot
            .messages
            .push(msg(serde_json::json!({"role":"user","content":"写一个 hap"})));
        tool_exchanges(&mut snapshot, 6);
        // 水位 4/5 × 50000 = 40000：全压后约 4K，放回两条 15.6K 的原文后仍在水位内，
        // 放回第三条就超——所以保留窗口由字节决定，条数上限只负责封顶。
        let budget = RequestBudget {
            context_tokens: 50_000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };

        assert!(retain_recent_tool_outputs(&mut snapshot, &[], &budget, "", 2));

        let tools: Vec<_> = snapshot
            .messages
            .iter()
            .filter(|m| m.role == "tool")
            .collect();
        // tool 消息一条都不能少：丢掉一条就破坏了与 assistant 调用的配对。
        assert_eq!(tools.len(), 6);
        assert!(tools[4].content_str().contains("FILE-4-BEGIN"));
        assert!(tools[5].content_str().contains("FILE-5-BEGIN"));
        for message in &tools[..4] {
            assert!(
                message.content_str().contains("tool output compacted"),
                "早期输出应被压成摘要：{}",
                message.content_str()
            );
            assert!(
                message.content_str().len() < 2000,
                "摘要要有界：{} 字节",
                message.content_str().len()
            );
        }
        let calls = snapshot
            .messages
            .iter()
            .flat_map(|m| m.tool_calls.iter().flatten())
            .count();
        assert_eq!(calls, 6, "assistant 的工具调用必须原样保留");

        let handle = snapshot.compression["tool_output_window"]["archive_handle"]
            .as_str()
            .unwrap();
        let archive = reload_archive(&snapshot, handle).unwrap();
        assert_eq!(archive.len(), 4);
        assert!(archive[0].content_str().contains("FILE-0-BEGIN"));
        assert!(archive[3].content_str().contains("FILE-3-BEGIN"));
        // 第二次调用不再重复压缩已经压过的消息。
        assert!(!retain_recent_tool_outputs(&mut snapshot, &[], &budget, "", 2));
    }

    /// 压缩后的预览必须注明「哪次调用、作用在什么对象上」。
    ///
    /// 正文被压成一截预览后，模型若认不出这是哪个文件，就只能重读一遍；重读
    /// 又把上下文填回水位、再触发一次摘要——实测这条闭环吃掉成员轮六成时间。
    /// 路径在 assistant 的 `tool_calls` 里，不在 tool 消息自己身上，所以必须
    /// 跨消息取。
    #[test]
    fn compacted_tool_output_names_the_call_and_its_target() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot
            .messages
            .push(msg(serde_json::json!({"role":"system","content":"SYS"})));
        snapshot
            .messages
            .push(msg(serde_json::json!({"role":"user","content":"写一个 hap"})));
        snapshot.messages.push(msg(serde_json::json!({
            "role": "assistant",
            "content": "",
            "tool_calls": [{
                "id": "call-0",
                "name": "file_read",
                "arguments": r#"{"path":"entry/src/main/ets/model/Models.ets"}"#,
                "type": "function"
            }]
        })));
        snapshot.messages.push(msg(serde_json::json!({
            "role": "tool",
            "tool_call_id": "call-0",
            "content": format!("FILE-BEGIN {}", "content line ".repeat(1200))
        })));
        let budget = RequestBudget {
            context_tokens: 5_000,
            output_tokens: 500,
            counter: Arc::new(ByteTokenCounter),
        };

        // `keep = 0`：一条都不放回，全部压成预览。
        assert!(retain_recent_tool_outputs(
            &mut snapshot,
            &[],
            &budget,
            "",
            0
        ));

        let text = snapshot
            .messages
            .iter()
            .find(|m| m.role == "tool")
            .unwrap()
            .content_str();
        assert!(text.contains("tool=file_read"), "{text}");
        assert!(
            text.contains("target=entry/src/main/ets/model/Models.ets"),
            "{text}"
        );
    }

    /// 保留窗口由 token 估算水位决定，条数上限只是封顶：`keep` 给到 100 时，仍然只
    /// 留得下两条原文，因为第三条就会把请求顶出 4/5 水位。
    #[test]
    fn tool_output_window_stops_at_token_budget_not_item_count() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot
            .messages
            .push(msg(serde_json::json!({"role":"user","content":"写一个 hap"})));
        tool_exchanges(&mut snapshot, 6);
        // 计数口径是「码点数 / 3」，故这里的阈值取旧的字节水位除以 3：六条
        // ~15.6 K 字符的工具输出合起来约 31 K 估算 token，仍在 4/5 水位之上。
        let budget = RequestBudget {
            context_tokens: 17_000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };

        assert!(retain_recent_tool_outputs(
            &mut snapshot,
            &[],
            &budget,
            "",
            100
        ));

        let window = &snapshot.compression["tool_output_window"];
        assert_eq!(window["kept"], 2, "token 估算水位只放得下最近两条原文");
        assert_eq!(window["elided"], 4);
        assert_eq!(window["keep_limit"], 100);
        // 放回的是最新的两条，顺序不能被倒过来。
        let tools: Vec<_> = snapshot
            .messages
            .iter()
            .filter(|m| m.role == "tool")
            .collect();
        assert!(tools[4].content_str().contains("FILE-4-BEGIN"));
        assert!(tools[5].content_str().contains("FILE-5-BEGIN"));
        assert!(tools[3].content_str().contains("tool output compacted"));
    }

    /// 写侧：`file_write` 的整份文件内容在参数里，而它的 tool 回复只有一句
    /// 「写入成功」——够不上 tool 正文那条门槛。不单独压参数，这份内容就一直
    /// 留在上下文里，直到被整体压缩连摘要一起吞掉。
    #[test]
    fn file_write_arguments_are_elided_even_when_the_tool_reply_is_short() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot
            .messages
            .push(msg(serde_json::json!({"role":"user","content":"写一个 hap"})));
        snapshot.messages.push(msg(serde_json::json!({
            "role": "assistant",
            "content": "",
            "tool_calls": [{
                "id": "call-0",
                "name": "file_write",
                "arguments": serde_json::json!({
                    "path": "entry/src/main/ets/App.ets",
                    "content": "content line ".repeat(600),
                })
                .to_string(),
                "type": "function"
            }]
        })));
        snapshot.messages.push(msg(serde_json::json!({
            "role": "tool",
            "tool_call_id": "call-0",
            "content": "wrote 1 file"
        })));
        let budget = RequestBudget {
            context_tokens: 50_000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };

        assert!(retain_recent_tool_outputs(&mut snapshot, &[], &budget, "", 0));

        let call = snapshot
            .messages
            .iter()
            .flat_map(|m| m.tool_calls.iter().flatten())
            .next()
            .unwrap();
        // 配对字段一个都不能动，否则 `fit` 下一次就报 incomplete tool exchange。
        assert_eq!(call.id.as_deref(), Some("call-0"));
        assert_eq!(call.name, "file_write");
        assert!(
            call.arguments.contains("entry/src/main/ets/App.ets"),
            "短字段 path 是模型认路的锚点，必须留着：{}",
            call.arguments
        );
        assert!(!call.arguments.contains("content line"), "正文应被压掉");
        assert!(call.arguments.contains("context_reload"), "{}", call.arguments);

        let handle = snapshot.compression["tool_output_window"]["archive_handle"]
            .as_str()
            .unwrap();
        let archive = reload_archive(&snapshot, handle).unwrap();
        assert_eq!(archive.len(), 1);
        assert!(
            archive[0].tool_calls.as_ref().unwrap()[0]
                .arguments
                .contains("content line"),
            "原文必须留在归档里，否则模型只能重写一遍"
        );
        // 压过的消息不会再压第二次。
        assert!(!retain_recent_tool_outputs(&mut snapshot, &[], &budget, "", 0));
    }

    /// 写侧与 tool 正文同口径：最近 `keep` 次调用保留原文，更早的才压。
    #[test]
    fn tool_arguments_keep_the_most_recent_calls() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot
            .messages
            .push(msg(serde_json::json!({"role":"user","content":"写三个文件"})));
        for i in 0..3 {
            snapshot.messages.push(msg(serde_json::json!({
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": format!("call-{i}"),
                    "name": "file_write",
                    "arguments": serde_json::json!({
                        "path": format!("src/f{i}.ets"),
                        "content": format!("FILE-{i} {}", "content line ".repeat(600)),
                    })
                    .to_string(),
                    "type": "function"
                }]
            })));
            snapshot.messages.push(msg(serde_json::json!({
                "role": "tool",
                "tool_call_id": format!("call-{i}"),
                "content": "ok"
            })));
        }
        let budget = RequestBudget {
            context_tokens: 50_000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };

        assert!(retain_recent_tool_outputs(&mut snapshot, &[], &budget, "", 1));

        let calls: Vec<_> = snapshot
            .messages
            .iter()
            .flat_map(|m| m.tool_calls.iter().flatten())
            .collect();
        assert_eq!(calls.len(), 3, "调用一条都不能少");
        assert!(
            !calls[0].arguments.contains("content line"),
            "最早一次应被压"
        );
        assert!(
            !calls[1].arguments.contains("content line"),
            "次早一次应被压"
        );
        assert!(
            calls[2].arguments.contains("content line"),
            "最近一次保留原文"
        );
        assert!(calls[0].arguments.contains("src/f0.ets"), "路径保留");
        let window = &snapshot.compression["tool_output_window"];
        assert_eq!(window["arguments_elided"], 2);
        assert_eq!(window["elided"], 0, "写侧不占 tool 正文的计数");
    }

    /// 没超过自动压缩阈值时不压：短会话保持原样。
    #[tokio::test]
    async fn prepare_leaves_short_tool_exchanges_verbatim() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot
            .messages
            .push(msg(serde_json::json!({"role":"user","content":"看看这个文件"})));
        tool_exchanges(&mut snapshot, 3);
        let budget = RequestBudget {
            context_tokens: 4_000_000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };
        prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            FullCompactProcessorConfig::default(),
            Some(1),
        )
        .await
        .unwrap();
        assert!(snapshot
            .messages
            .iter()
            .filter(|m| m.role == "tool")
            .all(|m| m.content_str().contains("content line")));
    }

    /// 阈值之上的长会话：`prepare` 启用滚动窗口后就地压缩，并如实汇报「已处理」。
    #[tokio::test]
    async fn prepare_rolls_tool_outputs_once_over_threshold() {
        let temp = Temp::new();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0), vec![]);
        let msg = |value| -> BaseMessage { serde_json::from_value(value).unwrap() };
        snapshot
            .messages
            .push(msg(serde_json::json!({"role":"user","content":"写一个 hap"})));
        tool_exchanges(&mut snapshot, 6);
        // 预算选在「原始上下文超阈值、滚动之后回落到阈值内」的区间：滚动窗口把
        // 请求拉回安全线后就该短路，不再付模型摘要的那次往返。阈值按「码点数 / 3」
        // 的口径取旧字节水位的 1/3。
        let budget = RequestBudget {
            context_tokens: 17_000,
            output_tokens: 1000,
            counter: Arc::new(ByteTokenCounter),
        };
        assert!(budget.measure(&snapshot.messages, &[], "") > 17_000 * 4 / 5);
        assert!(prepare(
            &mut snapshot,
            &[],
            &budget,
            "",
            FullCompactProcessorConfig::default(),
            Some(2),
        )
        .await
        .unwrap());
        let elided = snapshot
            .messages
            .iter()
            .filter(|m| m.content_str().contains("tool output compacted"))
            .count();
        assert_eq!(elided, 4, "只压最近 2 条之外的输出");
    }
}
