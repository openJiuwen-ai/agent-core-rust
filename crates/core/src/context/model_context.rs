use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

use crate::context::context_engine_config::ContextEngineConfig;
use crate::context::context_message_buffer::ContextMessageBuffer;
use crate::context::context_utils::{
    find_all_dialogue_round, find_last_n_dialogue_round, is_compression_processor,
    resolve_context_max,
};
use crate::context::processor::base::{ContextProcessor, ProcessorContext};
use crate::context::schema::{ContextStats, ContextWindow, OffloadCapableContext, StatefulContext};
use crate::context::token::TokenCounter;
use crate::models::message::BaseMessage;
use crate::sys_operation::runtime::SysOperationRuntime;
use crate::tools::tool_info::ToolInfo;

/// Model context — holds conversation history and manages context window.
///
/// Supports:
/// - Adding messages (user, assistant, tool)
/// - Getting all messages for LLM input
/// - Truncation based on max_context_message_num
/// A processor held by a `ModelContext`, shared via `Arc<tokio::sync::Mutex<>>`
/// so cloning the context (the engine keeps a copy, the ReAct loop mutates
/// another) shares processor state rather than forking it. `tokio::sync::Mutex`
/// because `on_add_messages`/`on_get_context_window` are `async` (compression
/// processors call `Model::invoke`) and the guard is held across the `.await`;
/// `tokio::sync::MutexGuard` is `Send`, keeping the surrounding future `Send`
/// (the ReAct loop is `tokio::spawn`ed from the JNI layer).
pub(crate) type SharedProcessor = Arc<tokio::sync::Mutex<Box<dyn ContextProcessor + Send>>>;

/// 记录单次 `BeforeModelCall` 窗口内对 `ModelContext` 的变更。
#[derive(Debug, Clone, Default)]
pub(crate) struct ModelContextMutationLog {
    /// 窗口内是否发生过任何消息变更。
    pub(crate) mutated: bool,
    /// 窗口内是否发生过清空、整表替换或删除（需要以完整上下文重建）。
    pub(crate) cleared_or_replaced: bool,
    /// 窗口内通过 `add_message`/`add_messages` 实际追加的消息批次。
    pub(crate) appended: Vec<BaseMessage>,
    /// 仅记录窗口裁掉的原有消息，被裁掉的新增消息直接从 appended 移除。
    pub(crate) trimmed: Vec<BaseMessage>,
}

/// Model context - holds conversation history and manages context window.
///
/// Supports:
/// - Adding messages (user, assistant, tool) - routed through registered
///   `ContextProcessor`s' `trigger_add_messages`/`on_add_messages` hooks.
/// - Getting all messages for LLM input
/// - Truncation based on max_context_message_num
pub struct ModelContext {
    session_id: String,
    /// Context identifier (mirrors Java `ModelContext.contextId()`). Defaults
    /// to `"default_context_id"` - the shared-buffer sentinel Java's
    /// `processContextId` collapses a null id to. The multi-context dimension
    /// (session+context keying) lives in the JNI bridge's global registry; the
    /// rust `ContextEngine` is single-context-per-session, so this field is
    /// informational/identity only here, matching Java `ModelContext.contextId()`.
    context_id: String,
    /// Conversation history, held in a [`ContextMessageBuffer`] (mirrors Java
    /// `SessionModelContext.contextMessageBuffer`). Constructed with no cap and
    /// no history (`ContextMessageBuffer::new`), so it behaves as a plain
    /// `Vec<BaseMessage>` - matching the pre-2.2f `messages: Vec<BaseMessage>`
    /// storage. `add_message`/`add_messages` still enforce
    /// `max_context_message_num` front-truncation; history tracking is opt-in
    /// (unused today) so existing e2e behavior is unchanged.
    message_buffer: ContextMessageBuffer,
    tools: Vec<ToolInfo>,
    processors: Vec<SharedProcessor>,
    workspace_dir: String,
    config: ContextEngineConfig,
    token_counter: Option<Arc<dyn TokenCounter>>,
    /// Optional `SysOperationRuntime` for filesystem offload (mirrors Java
    /// `ModelContext.sysOperation()`). When `None`, the Filesystem offload
    /// path falls back to a direct `std::fs::write` for absolute paths (same
    /// as Java's `sysOperation == null` → `Files.writeString` fallback).
    sys_operation: Option<Arc<SysOperationRuntime>>,
    /// In-memory offload buffer (mirrors Java `SessionModelContext` implementing
    /// `OffloadCapableContext`). Maps `offload_handle` -> offloaded messages.
    /// The offload processors (`MessageOffloader`/`MessageSummaryOffloader`/
    /// `ToolResultBudgetProcessor`) reach this via `as_offload_capable()`; a
    /// future reload tool reads it back via [`ModelContext::get_offloaded_messages`].
    offload_buffer: HashMap<String, Vec<BaseMessage>>,
    /// 当处于 `BeforeModelCall` 窗口内时启用的变更追踪器。
    mutation_log: Option<ModelContextMutationLog>,
    /// 当前调用开始前仍保留的消息数。只在本次调用内有效，不写入检查点。
    turn_start: usize,
}

impl ModelContext {
    /// Back-compat constructor: a context with a given message cap and default
    /// config (used by tests). Engine code prefers [`ModelContext::with_config`].
    pub fn new(session_id: &str, max_messages: u32) -> Self {
        let mut config = ContextEngineConfig::new();
        config.max_context_message_num = max_messages;
        Self::with_config(session_id, config, None)
    }

    /// Build a context from a full config + optional token counter (mirrors
    /// Java `SessionModelContext(config, ...)`). The token counter drives
    /// `ContextStats` token tallies in `get_context_window`; when `None`, token
    /// stats degrade to 0 (matches Java `tokenCounter == null`).
    pub fn with_config(
        session_id: &str,
        config: ContextEngineConfig,
        token_counter: Option<Arc<dyn TokenCounter>>,
    ) -> Self {
        Self {
            session_id: session_id.to_string(),
            context_id: "default_context_id".to_string(),
            message_buffer: ContextMessageBuffer::new(),
            tools: Vec::new(),
            processors: Vec::new(),
            workspace_dir: String::new(),
            config,
            token_counter,
            sys_operation: None,
            offload_buffer: HashMap::new(),
            mutation_log: None,
            turn_start: 0,
        }
    }

    /// Attach a `SysOperationRuntime` for filesystem offload support (mirrors
    /// Java `ModelContext` carrying `sysOperation`). When set, the Filesystem
    /// offload branch routes writes through `SysOperationRuntime::write_file_sync`
    /// (honoring `work_dir` resolution); when unset, it falls back to direct
    /// `std::fs::write` for absolute paths (matching Java's null-sysOperation
    /// fallback).
    pub fn with_sys_operation(&mut self, sys_op: Arc<SysOperationRuntime>) {
        self.sys_operation = Some(sys_op);
    }

    /// 经处理器追加一条消息，按配置裁剪窗口。
    pub async fn add_message(&mut self, message: BaseMessage) {
        self.add_messages(vec![message]).await;
    }

    /// 记录调用开始时的历史边界，后续追加同内容消息不会移动它。
    pub(crate) fn begin_turn(&mut self) {
        self.turn_start = self.message_buffer.len();
    }

    /// 取得随窗口裁剪和消息替换调整后的本轮起点。
    pub(crate) fn turn_start(&self) -> usize {
        self.turn_start
    }

    /// Run the `on_add_messages` processor pipeline over `batch`.
    ///
    /// Arcs are cloned out first so the loop body can borrow `self` (as the
    /// `&mut dyn ProcessorContext` the hooks read/replace messages through)
    /// without holding a borrow of `self.processors` simultaneously.
    async fn run_add_messages_processors(
        &mut self,
        mut batch: Vec<BaseMessage>,
    ) -> Vec<BaseMessage> {
        if self.processors.is_empty() {
            return batch;
        }
        let procs: Vec<SharedProcessor> = self.processors.clone();
        for proc_arc in procs {
            let mut proc = proc_arc.lock().await;
            if proc.trigger_add_messages(self as &dyn ProcessorContext, &batch) {
                // Clone the batch into the hook: if the processor returns
                // `messages: None` (pass-through / only a context_window), the
                // original batch is retained; if `Some`, it's replaced.
                let result = proc
                    .on_add_messages(self as &mut dyn ProcessorContext, batch.clone())
                    .await;
                if let Some(msgs) = result.messages {
                    batch = msgs;
                }
            }
        }
        batch
    }

    pub fn get_messages(&self) -> &[BaseMessage] {
        self.message_buffer.messages()
    }

    /// Whether a tool message with `tool_call_id == call_id` exists in the
    /// buffer - mirrors Java `GatedToolBargeCancelSupport.hasToolResponse`.
    pub fn has_tool_response(&self, call_id: &str) -> bool {
        if call_id.is_empty() {
            return false;
        }
        self.message_buffer
            .messages()
            .iter()
            .any(|m| m.role == "tool" && m.tool_call_id.as_deref() == Some(call_id))
    }

    /// Replace all messages at once (bypasses max_messages truncation).
    ///
    /// Used by checkpointer recover to restore the full conversation history
    /// — `add_message` would truncate a long history to `max_messages`, which
    /// is wrong for restore. This replaces wholesale (buffer history reset).
    pub fn set_messages(&mut self, messages: Vec<BaseMessage>) {
        // 整表替换后只有原样保留的历史前缀仍可视作已提交。
        self.turn_start = self
            .get_messages()
            .iter()
            .take(self.turn_start)
            .zip(&messages)
            .take_while(|(old, new)| old == new)
            .count();
        self.message_buffer.replace_all(messages);
        if let Some(log) = self.mutation_log.as_mut() {
            log.mutated = true;
            log.cleared_or_replaced = true;
            log.appended.clear();
        }
    }

    pub fn set_tools(&mut self, tools: Vec<ToolInfo>) {
        self.tools = tools;
    }

    pub fn get_tools(&self) -> &[ToolInfo] {
        &self.tools
    }

    pub fn clear_messages(&mut self) {
        self.message_buffer.clear();
        self.turn_start = 0;
        if let Some(log) = self.mutation_log.as_mut() {
            log.mutated = true;
            log.cleared_or_replaced = true;
            log.appended.clear();
        }
    }

    /// 开启 `BeforeModelCall` 窗口变更追踪。
    pub(crate) fn begin_mutation_tracking(&mut self) {
        self.mutation_log = Some(ModelContextMutationLog::default());
    }

    /// 结束并取出 `BeforeModelCall` 窗口内的变更记录。
    pub(crate) fn take_mutation_tracking(&mut self) -> ModelContextMutationLog {
        self.mutation_log.take().unwrap_or_default()
    }

    /// Attach context processors (mirrors Java `createContext(..., specs)`
    /// instantiating processors onto the ModelContext). Arc-shared so the
    /// engine's copy and the ReAct loop's copy see the same processor state.
    pub fn set_processors(&mut self, processors: Vec<SharedProcessor>) {
        self.processors = processors;
    }

    /// Read-only view of the attached processors (mainly for tests/inspection).
    pub fn processors(&self) -> &[SharedProcessor] {
        &self.processors
    }

    /// Workspace dir used by filesystem-offload processors (empty when none).
    pub fn set_workspace_dir(&mut self, dir: impl Into<String>) {
        self.workspace_dir = dir.into();
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// The context identifier (mirrors Java `ModelContext.contextId()`).
    /// Defaults to `"default_context_id"` (the shared-buffer sentinel).
    pub fn context_id(&self) -> &str {
        &self.context_id
    }

    /// Set the context identifier (mirrors Java `processContextId`-normalized id).
    pub fn set_context_id(&mut self, id: impl Into<String>) {
        self.context_id = id.into();
    }

    /// Retrieve messages from the context (mirrors Java
    /// `ModelContext.getMessages(Integer size, boolean withHistory)`).
    ///
    /// `size=None` returns all messages; `size=Some(n)` returns the most recent
    /// `n` in chronological order. `with_history` toggles whether the buffer's
    /// history prefix is included (the buffer is constructed with no history, so
    /// this is a no-op today - retained for Java API parity).
    pub fn get_messages_with(&self, size: Option<usize>, with_history: bool) -> Vec<BaseMessage> {
        self.message_buffer.get_back(size, with_history)
    }

    /// Remove and return the oldest `size` messages (mirrors Java
    /// `ModelContext.popMessages(int size, boolean withHistory)`).
    pub fn pop_messages(&mut self, size: usize, with_history: bool) -> Vec<BaseMessage> {
        let popped = self.message_buffer.pop_back(Some(size), with_history);
        if !popped.is_empty() {
            self.turn_start = self.turn_start.min(self.message_buffer.len());
            if let Some(log) = self.mutation_log.as_mut() {
                log.mutated = true;
                log.cleared_or_replaced = true;
                log.appended.clear();
            }
        }
        popped
    }

    /// Read back messages offloaded under `handle` (cloned). Mirrors the
    /// retrieval side of Java's offload/reload flow: a reload tool resolves an
    /// offload marker's handle through this accessor. Returns `None` when no
    /// messages were offloaded under `handle` (e.g. filesystem offload, which
    /// writes to disk instead of this buffer).
    pub fn get_offloaded_messages(&self, handle: &str) -> Option<Vec<BaseMessage>> {
        self.offload_buffer.get(handle).cloned()
    }

    /// The bound config (for diagnostics / engine wiring).
    pub fn config(&self) -> &ContextEngineConfig {
        &self.config
    }

    /// The bound token counter (if any).
    pub fn token_counter(&self) -> Option<&Arc<dyn TokenCounter>> {
        self.token_counter.as_ref()
    }

    // -- Batch add (Java `addMessages` parity) ------------------------------

    /// Append a batch of messages, routing through the `on_add_messages`
    /// processor pipeline first (mirrors Java `SessionModelContext.addMessages`).
    /// Returns the (possibly transformed) batch that was actually appended.
    pub async fn add_messages(&mut self, messages: Vec<BaseMessage>) -> Vec<BaseMessage> {
        let mut batch = messages;
        batch = self.run_add_messages_processors(batch).await;
        let cap = self.config.max_context_message_num as usize;
        self.message_buffer.add_back(&batch);
        let excess = self.message_buffer.len().saturating_sub(cap);
        if let Some(log) = self.mutation_log.as_mut() {
            log.mutated = true;
            if !log.cleared_or_replaced {
                log.appended.extend_from_slice(&batch);
                let original = self.message_buffer.len() - log.appended.len();
                let trimmed = excess.min(original);
                log.trimmed
                    .extend_from_slice(&self.message_buffer.messages()[..trimmed]);
                log.appended.drain(..excess - trimmed);
            }
        }
        if excess > 0 {
            self.message_buffer.drain_front(excess);
            self.turn_start = self.turn_start.saturating_sub(excess);
        }
        batch
    }

    // -- Context window (Java `getContextWindow` parity) --------------------

    /// Build the context window for a model call.
    ///
    /// Mirrors Java `SessionModelContext.getContextWindow(systemMessages, tools,
    /// windowSize, dialogueRound, kwargs)`:
    /// 1. Validate windowSize/dialogueRound (>0).
    /// 2. Prepend system messages (+ reloader prompt when `enable_reload`).
    /// 3. Slice the message buffer by dialogue round then window size.
    /// 4. Run `on_get_context_window` processors (gated by `trigger_*`).
    /// 5. Strip leading tool messages (`validate_and_fix_context_window`).
    /// 6. Attach `ContextStats` (`stat_context_window`).
    ///
    /// Stubs (deferred, non-blocking): `KVCacheManager.release` and
    /// `ContextProcessorStateRecorder` telemetry - neither affects the returned
    /// window.
    pub async fn get_context_window(
        &mut self,
        system_messages: Vec<BaseMessage>,
        tools: Vec<ToolInfo>,
        window_size: Option<u32>,
        dialogue_round: Option<u32>,
        kwargs: &mut HashMap<String, Value>,
    ) -> ContextWindow {
        if let Some(w) = window_size {
            assert!(w > 0, "window size should be larger than 0");
        }
        if let Some(r) = dialogue_round {
            assert!(r > 0, "dialogue round should be larger than 0");
        }

        // Step 2 - system messages (+ reloader prompt when enabled).
        let mut sys_msgs = system_messages;
        if self.config.enable_reload {
            sys_msgs.push(BaseMessage {
                role: "system".to_string(),
                content: Value::String(Self::RELOADER_SYSTEM_PROMPT.to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            });
        }

        // Step 3+4 - window messages (round slice + size slice) then build.
        let (sys_msgs, context_msgs) =
            self.get_window_messages(sys_msgs, window_size, dialogue_round);
        let mut window = ContextWindow {
            system_messages: sys_msgs,
            context_messages: context_msgs,
            tools,
            statistic: ContextStats::default(),
        };

        // Side-effect: inject window_size into kwargs (Java parity - processors
        // and callers observe it). Telemetry-only contextMax is stubbed.
        kwargs.insert(
            "window_size".to_string(),
            serde_json::to_value(window_size).unwrap_or(Value::Null),
        );

        // Step 5 - run on_get_context_window processors.
        window = self.run_get_context_window_processors(window).await;

        // Step 6 - strip leading tool messages.
        Self::validate_and_fix_context_window(&mut window);

        // Step 7 - KV cache release: stub (KVCacheManager not yet ported).

        // Attach stats.
        window.statistic = self.stat_context_window(&window);
        window
    }

    /// Slice the message buffer for the context window (Java `getWindowMessages`).
    /// Returns `(system_messages, context_messages)`. Round-based slice is
    /// applied before the window-size slice (matches Java order).
    fn get_window_messages(
        &self,
        mut system_messages: Vec<BaseMessage>,
        window_size: Option<u32>,
        dialogue_round: Option<u32>,
    ) -> (Vec<BaseMessage>, Vec<BaseMessage>) {
        let mut context_messages = self.message_buffer.messages().to_vec();

        // Round-based slice: keep messages from the start of the last N rounds.
        let effective_round = dialogue_round.or(self.config.default_window_round_num);
        if let Some(round) = effective_round {
            let round_index = find_last_n_dialogue_round(&context_messages, round as usize);
            if round_index >= 0 && (round_index as usize) < context_messages.len() {
                context_messages = context_messages[round_index as usize..].to_vec();
            }
        }

        // Window-size slice: keep the last `effective_window` messages total,
        // split as sysSize (last N system msgs) + contextSize (last N context msgs).
        let effective_window = window_size.or(self.config.default_window_message_num);
        if let Some(window) = effective_window {
            let window = window as usize;
            let sys_size = std::cmp::min(system_messages.len(), window);
            system_messages = if sys_size == 0 {
                Vec::new()
            } else {
                system_messages[system_messages.len() - sys_size..].to_vec()
            };
            let context_size = window.saturating_sub(sys_size);
            if context_size > 0 {
                let start = context_messages.len().saturating_sub(context_size);
                context_messages = context_messages[start..].to_vec();
            } else {
                context_messages.clear();
            }
        }

        (system_messages, context_messages)
    }

    /// Run `trigger_get_context_window`/`on_get_context_window` over the
    /// attached processors (Java `getContextWindow` step 5). Each processor may
    /// replace the window via `ProcessResult.context_window`; pass a clone so a
    /// pass-through processor (returning `None`) leaves the window intact.
    async fn run_get_context_window_processors(
        &mut self,
        mut window: ContextWindow,
    ) -> ContextWindow {
        if self.processors.is_empty() {
            return window;
        }
        let procs: Vec<SharedProcessor> = self.processors.clone();
        for proc_arc in procs {
            let mut proc = proc_arc.lock().await;
            if proc.trigger_get_context_window(self as &dyn ProcessorContext, &window) {
                log::info!("trigger context processor {} on GET", proc.processor_type());
                let result = proc
                    .on_get_context_window(self as &mut dyn ProcessorContext, window.clone())
                    .await;
                if let Some(w) = result.context_window {
                    window = w;
                }
            }
        }
        window
    }

    /// Strip leading `tool` messages from `context_messages` (Java
    /// `validateAndFixContextWindow`). A leading tool message with no preceding
    /// assistant tool_call is invalid for the LLM; if the entire context is
    /// tool messages, empty it.
    fn validate_and_fix_context_window(window: &mut ContextWindow) {
        let msgs = &mut window.context_messages;
        if msgs.is_empty() {
            return;
        }
        let first_non_tool = msgs
            .iter()
            .position(|m| m.role != "tool")
            .unwrap_or(msgs.len());
        if first_non_tool == msgs.len() {
            msgs.clear();
        } else if first_non_tool > 0 {
            *msgs = msgs[first_non_tool..].to_vec();
        }
    }

    /// Compute `ContextStats` for a window (Java `statContextWindow`).
    fn stat_context_window(&self, window: &ContextWindow) -> ContextStats {
        let messages = window.get_messages();
        let tools = window.get_tool_list();
        let mut stat = ContextStats::default();
        Self::stat_messages(&mut stat, &messages, self.token_counter.as_deref());
        Self::stat_tools(&mut stat, tools, self.token_counter.as_deref());
        stat.total_dialogues = find_all_dialogue_round(&messages).len() as i32;
        stat
    }

    fn stat_messages(
        stat: &mut ContextStats,
        messages: &[BaseMessage],
        counter: Option<&dyn TokenCounter>,
    ) {
        stat.total_messages = messages.len() as i32;
        for msg in messages {
            let tokens = counter
                .map(|c| c.count_messages(std::slice::from_ref(msg), "") as i32)
                .unwrap_or(0);
            match msg.role.as_str() {
                "assistant" => {
                    stat.assistant_messages += 1;
                    stat.assistant_message_tokens += tokens;
                }
                "user" => {
                    stat.user_messages += 1;
                    stat.user_message_tokens += tokens;
                }
                "system" => {
                    stat.system_messages += 1;
                    stat.system_message_tokens += tokens;
                }
                "tool" => {
                    stat.tool_messages += 1;
                    stat.tool_message_tokens += tokens;
                }
                _ => {}
            }
        }
        stat.total_tokens += stat.assistant_message_tokens
            + stat.user_message_tokens
            + stat.system_message_tokens
            + stat.tool_message_tokens;
    }

    fn stat_tools(stat: &mut ContextStats, tools: &[ToolInfo], counter: Option<&dyn TokenCounter>) {
        stat.tools = tools.len() as i32;
        let tool_tokens = counter
            .map(|c| c.count_tools(tools, "") as i32)
            .unwrap_or(0);
        stat.tool_tokens = tool_tokens;
        stat.total_tokens += tool_tokens;
    }

    // -- Compress (Java `compressContext` parity) ---------------------------

    /// Actively run compression processors (mirrors Java `compressContext`).
    /// Returns `"compressed"` if any processor reported modified messages,
    /// else `"noop"`. Reuses `on_add_messages` with an empty batch as the
    /// compress signal (Java has no dedicated compress hook). Selects only
    /// compression processors, optionally filtered by `processor_types`.
    pub async fn compress_context(
        &mut self,
        processor_types: Option<&[String]>,
        _kwargs: &mut HashMap<String, Value>,
    ) -> String {
        let selected = self.select_processors(processor_types, true).await;
        if selected.is_empty() {
            return "noop".to_string();
        }
        let mut is_changed = false;
        for proc_arc in selected {
            let mut proc = proc_arc.lock().await;
            // Direct on_add_messages with an empty batch (no trigger check).
            let result = proc
                .on_add_messages(self as &mut dyn ProcessorContext, Vec::new())
                .await;
            if let Some(event) = &result.event {
                if !event.messages_to_modify.is_empty() {
                    is_changed = true;
                }
            }
        }
        if is_changed {
            "compressed".to_string()
        } else {
            "noop".to_string()
        }
    }

    /// Select processors, optionally filtered by type and/or restricted to
    /// compression processors (Java `selectProcessors`).
    async fn select_processors(
        &self,
        processor_types: Option<&[String]>,
        compression_only: bool,
    ) -> Vec<SharedProcessor> {
        let mut selected: Vec<SharedProcessor> = self.processors.clone();
        if let Some(types) = processor_types {
            if !types.is_empty() {
                // Collect matches first to avoid holding locks across the retain
                // closure's multiple lock acquisitions.
                let mut keep: Vec<bool> = Vec::with_capacity(selected.len());
                for p in &selected {
                    let g = p.lock().await;
                    let m = types.iter().any(|t| t == g.processor_type());
                    keep.push(m);
                }
                let mut iter = keep.into_iter();
                selected.retain(|_| iter.next().unwrap_or(false));
            }
        }
        if compression_only {
            let mut keep: Vec<bool> = Vec::with_capacity(selected.len());
            for p in &selected {
                let g = p.lock().await;
                let m = is_compression_processor(g.processor_type(), "");
                keep.push(m);
            }
            let mut iter = keep.into_iter();
            selected.retain(|_| iter.next().unwrap_or(false));
        }
        selected
    }

    /// System prompt appended when `enable_reload` is on (Java
    /// `RELOADER_SYSTEM_PROMPT`). Instructs the model how to reload offloaded
    /// context via the `reload_original_context_messages` tool.
    const RELOADER_SYSTEM_PROMPT: &'static str = "You may see offloaded content markers in your context: [[OFFLOAD: handle=<id>, type=<type>]].\n\nWhen you see an offloaded-content marker and believe retrieving it will help your answer, feel free to call reload_original_context_messages:\n- Call reload_original_context_messages(offload_handle=\"<id>\", offload_type=\"<type>\") with the exact values from the marker\n- Do not guess or make up the missing content\n\nStorage types: \"in_memory\" (session cache).";
}

/// Clone-like interface for context sharing.
impl Clone for ModelContext {
    fn clone(&self) -> Self {
        Self {
            session_id: self.session_id.clone(),
            context_id: self.context_id.clone(),
            message_buffer: self.message_buffer.clone(),
            tools: self.tools.clone(),
            // Arc clones - processor state is shared, not forked.
            processors: self.processors.clone(),
            workspace_dir: self.workspace_dir.clone(),
            config: self.config.clone(),
            token_counter: self.token_counter.clone(),
            sys_operation: self.sys_operation.clone(),
            offload_buffer: self.offload_buffer.clone(),
            mutation_log: None,
            turn_start: 0,
        }
    }
}

/// `ModelContext` as a `ProcessorContext` - the view context processors
/// read/replace messages through. `ModelContext` carries its own in-memory
/// offload buffer (mirrors Java `SessionModelContext implements
/// OffloadCapableContext`), so `as_offload_capable` returns `Some` and the
/// offload processors can store offloaded messages + produce markers. This
/// mirrors Java `SessionModelContext implements ModelContext` (the
/// processor-facing interface) - the rust `ModelContext` is both the concrete
/// context and its processor-facing view, unified.
impl ProcessorContext for ModelContext {
    fn messages(&self) -> &[BaseMessage] {
        self.message_buffer.messages()
    }

    fn set_messages(&mut self, messages: Vec<BaseMessage>) {
        ModelContext::set_messages(self, messages);
    }

    fn size(&self) -> usize {
        // Raw (uncapped) count: the buffer is constructed with no cap, so this
        // equals the pre-2.2f `self.messages.len()` and matches the Java
        // `contextMessages.size()` view used by processors.
        self.message_buffer.size()
    }

    fn session_id(&self) -> &str {
        &self.session_id
    }

    fn context_id(&self) -> &str {
        &self.context_id
    }

    fn workspace_dir(&self) -> &str {
        &self.workspace_dir
    }

    fn count_messages_tokens(&self, messages: &[BaseMessage]) -> Option<u32> {
        self.token_counter
            .as_ref()
            .map(|c| c.count_messages(messages, ""))
    }

    fn as_offload_capable(&mut self) -> Option<&mut dyn OffloadCapableContext> {
        // ModelContext carries its own in-memory offload buffer (mirrors Java
        // `SessionModelContext implements OffloadCapableContext`), so offload
        // processors can store offloaded messages + produce replacement markers.
        Some(&mut self.offload_buffer)
    }

    fn sys_operation(&self) -> Option<&SysOperationRuntime> {
        self.sys_operation.as_deref()
    }
}

/// `ModelContext` as a `StatefulContext` (mirrors Java `SessionModelContext
/// implements StatefulContext`). No-op like the Java delegate: the rust context
/// owns its message state in `message_buffer`, and persistence flows through the
/// session checkpointer (`ContextEngine::save_contexts`/`recover_context`), not
/// through this hook. Implemented for API parity so consuming code that expects
/// the `StatefulContext` contract compiles unchanged.
impl StatefulContext for ModelContext {
    fn save_state(&self) -> HashMap<String, Value> {
        HashMap::new()
    }

    fn load_state(&mut self, _state: &HashMap<String, Value>) {
        // No-op: message state is owned by `message_buffer` and restored via
        // `set_messages` from the checkpointer path, not from this map.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::BaseMessage;
    use async_trait::async_trait;

    #[test]
    fn model_context_new() {
        let ctx = ModelContext::new("s1", 200);
        assert_eq!(ctx.session_id(), "s1");
        assert!(ctx.get_messages().is_empty());
    }

    #[tokio::test]
    async fn model_context_add_message() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("hello".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        })
        .await;
        assert_eq!(ctx.get_messages().len(), 1);
    }

    #[tokio::test]
    async fn model_context_truncation() {
        let mut ctx = ModelContext::new("s1", 3);
        for i in 0..5 {
            ctx.add_message(BaseMessage {
                role: "user".into(),
                content: serde_json::Value::String(format!("msg {}", i)),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            })
            .await;
        }
        assert_eq!(ctx.get_messages().len(), 3);
        // Oldest messages should be dropped
        assert_eq!(
            ctx.get_messages()[0].content,
            serde_json::Value::String("msg 2".into())
        );
    }

    #[tokio::test]
    async fn model_context_clear() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("hello".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        })
        .await;
        ctx.clear_messages();
        assert!(ctx.get_messages().is_empty());
    }

    #[tokio::test]
    async fn model_context_clone() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("hello".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        })
        .await;
        let cloned = ctx.clone();
        assert_eq!(cloned.get_messages().len(), 1);
    }

    #[tokio::test]
    async fn add_message_runs_processor_pipeline() {
        use crate::context::processor::base::{ContextProcessor, ProcessResult};
        use std::sync::Arc;
        use tokio::sync::Mutex;

        // A processor that uppercases every incoming message's content.
        struct UppercaseProcessor;
        #[async_trait]
        impl ContextProcessor for UppercaseProcessor {
            fn processor_type(&self) -> &str {
                "Uppercase"
            }
            fn trigger_add_messages(
                &mut self,
                _ctx: &dyn ProcessorContext,
                _msgs: &[BaseMessage],
            ) -> bool {
                true
            }
            async fn on_add_messages(
                &mut self,
                _ctx: &mut dyn ProcessorContext,
                messages_to_add: Vec<BaseMessage>,
            ) -> ProcessResult {
                let transformed: Vec<BaseMessage> = messages_to_add
                    .into_iter()
                    .map(|mut m| {
                        if let serde_json::Value::String(s) = &m.content {
                            m.content = serde_json::Value::String(s.to_uppercase());
                        }
                        m
                    })
                    .collect();
                ProcessResult::of_messages(None, transformed)
            }
        }

        let mut ctx = ModelContext::new("s1", 200);
        ctx.set_processors(vec![Arc::new(Mutex::new(
            Box::new(UppercaseProcessor) as Box<dyn ContextProcessor + Send>
        ))]);
        ctx.add_message(BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("hello".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        })
        .await;
        assert_eq!(ctx.get_messages().len(), 1);
        assert_eq!(
            ctx.get_messages()[0].content,
            serde_json::Value::String("HELLO".into())
        );
    }

    #[tokio::test]
    async fn passthrough_processor_leaves_batch_untouched() {
        use crate::context::processor::base::ContextProcessor;
        use std::sync::Arc;
        use tokio::sync::Mutex;

        // trigger_add_messages defaults to false -> on_add_messages never
        // called, the batch passes through unchanged.
        struct NoOpProcessor;
        #[async_trait]
        impl ContextProcessor for NoOpProcessor {
            fn processor_type(&self) -> &str {
                "NoOp"
            }
        }

        let mut ctx = ModelContext::new("s1", 200);
        ctx.set_processors(vec![Arc::new(Mutex::new(
            Box::new(NoOpProcessor) as Box<dyn ContextProcessor + Send>
        ))]);
        ctx.add_message(BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("hello".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        })
        .await;
        assert_eq!(
            ctx.get_messages()[0].content,
            serde_json::Value::String("hello".into())
        );
    }

    // -- get_context_window / compress_context / add_messages tests ----------

    fn helper_msg(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.into(),
            content: serde_json::Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    /// Config with no default window/round truncation so tests control slicing
    /// via explicit `window_size`/`dialogue_round` args.
    fn window_test_config() -> ContextEngineConfig {
        let mut c = ContextEngineConfig::new();
        c.default_window_round_num = None;
        c.default_window_message_num = None;
        c
    }

    #[tokio::test]
    async fn turn_start_tracks_window_trimming_and_replacement() {
        let mut ctx = ModelContext::new("turn", 3);
        ctx.set_messages(vec![
            helper_msg("user", "same"),
            helper_msg("assistant", "ok"),
        ]);
        ctx.begin_turn();
        ctx.add_message(helper_msg("user", "same")).await;
        assert_eq!(ctx.turn_start(), 2);
        ctx.add_messages(vec![helper_msg("user", "same")]).await;
        assert_eq!(ctx.turn_start(), 1);
        ctx.set_messages(vec![
            helper_msg("assistant", "ok"),
            helper_msg("user", "changed"),
        ]);
        assert_eq!(ctx.turn_start(), 1);
        ctx.set_messages(vec![helper_msg("user", "changed")]);
        assert_eq!(ctx.turn_start(), 0);
    }

    #[tokio::test]
    async fn add_messages_batch_appends_all() {
        let mut ctx = ModelContext::new("s1", 200);
        let batch = vec![helper_msg("user", "a"), helper_msg("assistant", "b")];
        let appended = ctx.add_messages(batch).await;
        assert_eq!(appended.len(), 2);
        assert_eq!(ctx.get_messages().len(), 2);
    }

    #[tokio::test]
    async fn get_context_window_slices_by_window_size() {
        let mut ctx = ModelContext::with_config("s1", window_test_config(), None);
        for i in 0..6 {
            ctx.add_message(helper_msg("user", &format!("u{}", i)))
                .await;
            ctx.add_message(helper_msg("assistant", &format!("a{}", i)))
                .await;
        }
        // 12 messages; window_size=4, no system msgs -> last 4 context msgs.
        let mut kwargs = HashMap::new();
        let window = ctx
            .get_context_window(vec![], vec![], Some(4), None, &mut kwargs)
            .await;
        assert_eq!(window.system_messages.len(), 0);
        assert_eq!(window.context_messages.len(), 4);
        assert_eq!(
            window.context_messages[0].content,
            serde_json::Value::String("u4".into())
        );
        assert_eq!(
            window.context_messages[3].content,
            serde_json::Value::String("a5".into())
        );
        // kwargs side-effect: window_size injected.
        assert_eq!(kwargs.get("window_size").and_then(|v| v.as_u64()), Some(4));
    }

    #[tokio::test]
    async fn get_context_window_keeps_system_messages() {
        let mut ctx = ModelContext::with_config("s1", window_test_config(), None);
        ctx.add_message(helper_msg("user", "hi")).await;
        let sys = vec![helper_msg("system", "you are helpful")];
        let mut kwargs = HashMap::new();
        let window = ctx
            .get_context_window(sys, vec![], None, None, &mut kwargs)
            .await;
        assert_eq!(window.system_messages.len(), 1);
        assert_eq!(window.context_messages.len(), 1);
        assert_eq!(window.context_messages[0].role, "user");
    }

    #[tokio::test]
    async fn get_context_window_slices_by_dialogue_round() {
        let mut ctx = ModelContext::with_config("s1", window_test_config(), None);
        for i in 0..3 {
            ctx.add_message(helper_msg("user", &format!("u{}", i)))
                .await;
            ctx.add_message(helper_msg("assistant", &format!("a{}", i)))
                .await;
        }
        // 6 messages, 3 rounds; dialogue_round=1 -> last round only (u2, a2).
        let mut kwargs = HashMap::new();
        let window = ctx
            .get_context_window(vec![], vec![], None, Some(1), &mut kwargs)
            .await;
        assert_eq!(window.context_messages.len(), 2);
        assert_eq!(
            window.context_messages[0].content,
            serde_json::Value::String("u2".into())
        );
        assert_eq!(
            window.context_messages[1].content,
            serde_json::Value::String("a2".into())
        );
    }

    #[tokio::test]
    async fn get_context_window_strips_leading_tool_messages() {
        let mut ctx = ModelContext::with_config("s1", window_test_config(), None);
        ctx.add_message(helper_msg("tool", "result1")).await;
        ctx.add_message(helper_msg("tool", "result2")).await;
        ctx.add_message(helper_msg("user", "hello")).await;
        let mut kwargs = HashMap::new();
        let window = ctx
            .get_context_window(vec![], vec![], None, None, &mut kwargs)
            .await;
        assert_eq!(window.context_messages.len(), 1);
        assert_eq!(window.context_messages[0].role, "user");
    }

    #[tokio::test]
    async fn get_context_window_all_tool_messages_empties_context() {
        let mut ctx = ModelContext::with_config("s1", window_test_config(), None);
        ctx.add_message(helper_msg("tool", "r1")).await;
        ctx.add_message(helper_msg("tool", "r2")).await;
        let mut kwargs = HashMap::new();
        let window = ctx
            .get_context_window(vec![], vec![], None, None, &mut kwargs)
            .await;
        assert!(window.context_messages.is_empty());
    }

    #[tokio::test]
    async fn get_context_window_attaches_stats() {
        let mut ctx = ModelContext::with_config("s1", window_test_config(), None);
        ctx.add_message(helper_msg("system", "sys")).await;
        ctx.add_message(helper_msg("user", "u")).await;
        ctx.add_message(helper_msg("assistant", "a")).await;
        let mut kwargs = HashMap::new();
        let window = ctx
            .get_context_window(vec![], vec![], None, None, &mut kwargs)
            .await;
        let stat = &window.statistic;
        assert_eq!(stat.total_messages, 3);
        assert_eq!(stat.system_messages, 1);
        assert_eq!(stat.user_messages, 1);
        assert_eq!(stat.assistant_messages, 1);
        assert!(stat.total_dialogues >= 1);
    }

    #[tokio::test]
    async fn compress_context_noop_without_compression_processor() {
        use crate::context::processor::base::ContextProcessor;
        use std::sync::Arc;
        use tokio::sync::Mutex;
        struct NoOpProc;
        #[async_trait]
        impl ContextProcessor for NoOpProc {
            fn processor_type(&self) -> &str {
                "NoOp"
            }
        }
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(helper_msg("user", "hi")).await;
        ctx.set_processors(vec![Arc::new(Mutex::new(
            Box::new(NoOpProc) as Box<dyn ContextProcessor + Send>
        ))]);
        let mut kwargs = HashMap::new();
        let result = ctx.compress_context(None, &mut kwargs).await;
        assert_eq!(result, "noop");
    }

    #[tokio::test]
    async fn compress_context_runs_compression_processor() {
        use crate::context::processor::base::{ContextProcessor, ProcessResult};
        use crate::context::schema::ContextEvent;
        use std::sync::Arc;
        use tokio::sync::Mutex;
        // A compressor-type processor that reports a modified index on the
        // empty-batch compress signal.
        struct StubCompressor;
        #[async_trait]
        impl ContextProcessor for StubCompressor {
            fn processor_type(&self) -> &str {
                "MicroCompactCompressor"
            }
            async fn on_add_messages(
                &mut self,
                _ctx: &mut dyn ProcessorContext,
                messages_to_add: Vec<BaseMessage>,
            ) -> ProcessResult {
                ProcessResult {
                    event: Some(ContextEvent {
                        event_type: Some("compress".into()),
                        messages_to_modify: vec![0],
                    }),
                    messages: Some(messages_to_add),
                    context_window: None,
                }
            }
        }
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(helper_msg("user", "hi")).await;
        ctx.set_processors(vec![Arc::new(Mutex::new(
            Box::new(StubCompressor) as Box<dyn ContextProcessor + Send>
        ))]);
        let mut kwargs = HashMap::new();
        let result = ctx.compress_context(None, &mut kwargs).await;
        assert_eq!(result, "compressed");
    }

    // -- A1: offload buffer -----------------------------------------------

    #[tokio::test]
    async fn model_context_offload_buffer_stores_and_marks() {
        use crate::context::processor::base::{offload_messages, OffloadType};
        use std::collections::HashMap;
        let mut ctx = ModelContext::new("s1", 200);
        let to_offload = vec![helper_msg("tool", "big result payload")];
        let extra = HashMap::new();
        let replacement = offload_messages(
            "tool",
            "trimmed",
            &to_offload,
            &mut ctx,
            Some("h1"),
            &OffloadType::InMemory,
            &extra,
        )
        .expect("offload produces a marker against a real ModelContext");
        // messages stored in the buffer under h1
        assert_eq!(ctx.get_offloaded_messages("h1").map(|v| v.len()), Some(1));
        assert_eq!(
            ctx.get_offloaded_messages("h1").map(|v| v[0].content_str()),
            Some("big result payload".to_string())
        );
        // marker produced
        assert!(replacement.content_str().contains("[[OFFLOAD:"));
        let meta = replacement.metadata.expect("metadata set");
        let obj = meta.as_object().expect("metadata object");
        assert_eq!(
            obj.get("offload_type").and_then(|v| v.as_str()),
            Some("in_memory")
        );
        assert_eq!(
            obj.get("offload_handle").and_then(|v| v.as_str()),
            Some("h1")
        );
    }

    #[test]
    fn model_context_offload_buffer_unknown_handle_returns_none() {
        let ctx = ModelContext::new("s1", 200);
        assert!(ctx.get_offloaded_messages("nope").is_none());
    }

    // -- A2: context_id ----------------------------------------------------

    #[test]
    fn model_context_default_context_id() {
        let ctx = ModelContext::new("s1", 200);
        assert_eq!(ctx.context_id(), "default_context_id");
    }

    #[test]
    fn model_context_set_context_id() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.set_context_id("my_ctx");
        assert_eq!(ctx.context_id(), "my_ctx");
    }

    #[test]
    fn model_context_clone_preserves_context_id() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.set_context_id("c1");
        let cloned = ctx.clone();
        assert_eq!(cloned.context_id(), "c1");
    }

    // -- A3: popMessages (newest N, mirrors Java popMessages -> popBack) ---

    #[tokio::test]
    async fn model_context_pop_messages_removes_newest() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(helper_msg("user", "a")).await;
        ctx.add_message(helper_msg("user", "b")).await;
        ctx.add_message(helper_msg("user", "c")).await;
        // Java popMessages -> popBack pops the NEWEST N ([b, c]), leaving [a].
        let popped = ctx.pop_messages(2, true);
        assert_eq!(popped.len(), 2);
        assert_eq!(popped[0].content_str(), "b");
        assert_eq!(popped[1].content_str(), "c");
        assert_eq!(ctx.get_messages().len(), 1);
        assert_eq!(ctx.get_messages()[0].content_str(), "a");
    }

    // -- A4: getMessages(size, withHistory) --------------------------------

    #[tokio::test]
    async fn model_context_get_messages_with_recent_n() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(helper_msg("user", "a")).await;
        ctx.add_message(helper_msg("user", "b")).await;
        ctx.add_message(helper_msg("user", "c")).await;
        // None = all
        let all = ctx.get_messages_with(None, true);
        assert_eq!(all.len(), 3);
        // Some(2) = newest 2 in chronological order ([b, c])
        let recent = ctx.get_messages_with(Some(2), true);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].content_str(), "b");
        assert_eq!(recent[1].content_str(), "c");
    }

    // -- B3: StatefulContext (no-op parity) --------------------------------

    #[test]
    fn model_context_stateful_context_noop() {
        use crate::context::schema::StatefulContext;
        let mut ctx = ModelContext::new("s1", 200);
        let saved = ctx.save_state();
        assert!(saved.is_empty());
        // load_state is a no-op; must not panic on an empty map.
        ctx.load_state(&saved);
    }
}
