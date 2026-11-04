//! Checkpointable adapter for the existing context compressor.
use super::budget::RequestBudget;
use super::*;
use crate::context::processor::compressor::full_compact::{
    FullCompactProcessor, FullCompactProcessorConfig, SummarySource,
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
    deadline: Option<tokio::time::Instant>,
) -> Result<bool> {
    prepare_inner(snapshot, tools, budget, model, config, chain, false, deadline).await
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
    prepare_inner(snapshot, tools, budget, model, config, &chain, true, None).await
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

/// Copy the host-facing B3b ladder settings into the terminal processor config.
/// Only the ladder surface is authoritative here; when the ladder is disabled
/// the processor keeps its own defaults (byte-identical legacy path).
fn apply_overflow_ladder_config(
    config: &mut FullCompactProcessorConfig,
    ladder: &super::compression_chain::OverflowLadderConfig,
) {
    config.overflow_ladder.enabled = ladder.enabled;
    if ladder.enabled {
        config.overflow_ladder.ratios = ladder.ratios.clone();
        config.overflow_ladder.max_attempts = ladder.max_attempts;
        config.transient_retries = ladder.transient_retries;
        config.retry_base_delay_ms = ladder.retry_base_delay_ms;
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
    manual: bool,
    deadline: Option<tokio::time::Instant>,
) -> Result<bool> {
    let work = prepare_inner_work(snapshot, tools, budget, model, config, chain, manual);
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
    manual: bool,
) -> Result<bool> {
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
        return Ok(changed);
    }
    // Automatic compression keeps the active turn verbatim. Explicit
    // compression runs only after completion, so the entire closed history
    // may be summarized, including a long first turn.
    let user = snapshot
        .messages
        .iter()
        .rposition(|m| m.role == "user" && m.metadata.is_none())
        .unwrap_or(0);
    let end = if manual {
        snapshot.messages.len()
    } else {
        snapshot
            .messages
            .iter()
            .rposition(|m| m.role == "assistant")
            .map(|assistant| assistant.max(user))
            .unwrap_or(user)
    };
    let prefix: Vec<_> = snapshot.messages[..end]
        .iter()
        .enumerate()
        .filter(|(i, m)| m.role != "system" && (manual || *i != user))
        .map(|(_, m)| m.clone())
        .collect();
    if prefix.is_empty() {
        return Ok(changed);
    }
    for call in prefix.iter().flat_map(|m| m.tool_calls.iter().flatten()) {
        if !prefix.iter().any(|m| m.tool_call_id == call.id) {
            return Ok(changed);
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
        apply_overflow_ladder_config(&mut config, &chain.overflow_ladder);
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
    // B3b telemetry: record ladder attempts whether the ladder succeeded or was
    // exhausted (exhaustion abandons compaction and keeps the original text).
    let ladder_attempts = processor.last_ladder_attempts();
    let produced_messages = std::mem::take(&mut context.messages);
    drop(context);
    if ladder_attempts > 0 {
        if !snapshot.compression.is_object() {
            snapshot.compression = serde_json::json!({});
        }
        snapshot.compression["ladder_attempts"] = ladder_attempts.into();
    }
    if result.event.is_none() {
        if manual {
            return Err(RuntimeError::new(
                ErrorKind::Provider,
                "context summary generation failed; original history retained",
            ));
        }
        return Ok(changed);
    }
    let mut messages: Vec<_> = snapshot.messages[..end]
        .iter()
        .filter(|m| m.role == "system")
        .cloned()
        .collect();
    for mut message in produced_messages {
        if message.role == "user" {
            message.metadata = Some(serde_json::json!({"context_summary":true}));
        }
        messages.push(message);
    }
    if !manual && user < end {
        messages.push(snapshot.messages[user].clone());
    }
    messages.extend_from_slice(&snapshot.messages[end..]);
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
        return Ok(changed);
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
        return Ok(changed);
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
            &CompressionChainConfig::default(),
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
        )
        .await
        .unwrap());
        assert_eq!(serde_json::to_value(&snapshot.messages).unwrap(), original);
        assert_eq!(snapshot.compression["fallback_rejected"], "over_budget");
    }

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
        let ladder = compression_chain::OverflowLadderConfig {
            enabled: true,
            ratios: vec![0.9, 0.4],
            max_attempts: 2,
            transient_retries: 1,
            retry_base_delay_ms: 7,
        };
        apply_overflow_ladder_config(&mut config, &ladder);
        assert!(config.overflow_ladder.enabled);
        assert_eq!(config.overflow_ladder.ratios, vec![0.9, 0.4]);
        assert_eq!(config.overflow_ladder.max_attempts, 2);
        assert_eq!(config.transient_retries, 1);
        assert_eq!(config.retry_base_delay_ms, 7);
    }

    #[test]
    fn disabled_overflow_ladder_leaves_processor_config_untouched() {
        let mut config = FullCompactProcessorConfig::default();
        let before = config.clone();
        apply_overflow_ladder_config(
            &mut config,
            &compression_chain::OverflowLadderConfig::default(),
        );
        assert!(!config.overflow_ladder.enabled);
        assert_eq!(config.overflow_ladder.ratios, before.overflow_ladder.ratios);
        assert_eq!(config.transient_retries, before.transient_retries);
        assert_eq!(config.retry_base_delay_ms, before.retry_base_delay_ms);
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
            Some(expired),
        )
        .await
        .expect_err("an expired run deadline must stop context preparation");
        assert_eq!(error.kind, ErrorKind::Deadline, "{error}");
    }
}
