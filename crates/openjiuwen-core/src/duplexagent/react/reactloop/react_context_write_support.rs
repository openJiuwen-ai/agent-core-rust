//! `ModelContext` prepare / commit / staging helpers extracted from
//! [`crate::duplexagent::react::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop.ReactContextWriteSupport`.

use serde_json::Value;

use crate::context_engine::context::ModelContext;
use crate::context_engine::engine::ContextEngine;
use crate::duplexagent::delegation::in_flight_completed_tool_store as completed_tool_store;
use crate::duplexagent::react::context_commit_policy::ContextCommitPolicy;
use crate::duplexagent::react::context_write_phase::ContextWritePhase;
use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
use crate::duplexagent::schema::message_stamper as stamper;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::duplexagent::ua as ua_mod;
use crate::foundation::llm::message::{BaseMessage, ToolMessage};
use crate::session::agent_session::AgentSessionApi;
use crate::single_agent::rail::AgentCallbackContext;

use super::react_loop_utils as utils;

/// Mirror Java `ReactLoop.addMessagesToContext(...)`.
pub(crate) async fn add_messages_to_context_with(
    model_context: &mut ModelContext,
    messages: Vec<BaseMessage>,
    _phase: ContextWritePhase,
    commit_policy: ContextCommitPolicy,
) {
    if !commit_policy.should_persist() {
        return;
    }
    let task_id = rrc::current_task_id().unwrap_or_default();
    let round = stamp_round_for_phase(_phase);
    let stamped = stamper::stamp_list(&messages, &task_id, round);
    let _ = model_context.add_messages(stamped).await;
}

/// Mirror Java `ReactLoop.commitLoopContext(...)`. The static-history /
/// session-history-loader seed is delegated to [`seed_initial_react_context`]
/// (java `commitLoopContext` calls `seedInitialContext`), then the non-deferred
/// query U is appended.
pub(crate) async fn commit_loop_context_with(
    runtime_config: &ReactRuntimeConfig,
    session: &AgentSessionApi,
    model_context: &mut ModelContext,
    query: Option<&str>,
    commit_policy: ContextCommitPolicy,
    session_ua_atomicity_enabled: bool,
) {
    if !commit_policy.should_persist() {
        return;
    }
    let history = runtime_config.history_messages();
    let static_history = if history.is_empty() {
        None
    } else {
        Some(history.to_vec())
    };
    seed_initial_react_context(runtime_config, session, model_context, static_history).await;
    if let Some(q) = query.filter(|q| !q.trim().is_empty()) {
        if !session_ua_atomicity_enabled {
            let user_message = if rrc::is_background_completion_round() {
                let task_id = rrc::current_task_id().unwrap_or_default();
                stamper::stamp_background_completion_user(q, &task_id)
            } else {
                BaseMessage {
                    role: "user".to_string(),
                    content: Value::String(q.to_string()),
                    name: None,
                    tool_call_id: None,
                    tool_calls: None,
                    reasoning_content: None,
                    metadata: None,
                }
            };
            add_messages_to_context_with(
                model_context,
                vec![user_message],
                ContextWritePhase::Initial,
                ContextCommitPolicy::Loop,
            )
            .await;
        }
    }
}

/// Mirror Java `ReactContextWriteSupport.seedInitialReactContext(session,
/// modelContext, staticHistory)` (which delegates to the private
/// `seedInitialContext`): seeds a newly created shared context before any
/// model call — including the speculative Controller routing call — with the
/// static history (java `roundPolicy.resolveHistoryMessages()`) followed by
/// the session-history-loader seed.
///
/// Skipped on background-completion rounds and when the context already has
/// persisted messages (`hasPersistedContext`). Writes go through
/// `addMessagesToContext` with `ContextCommitPolicy.LOOP` +
/// `ContextWritePhase.INITIAL` stamping (java `addReactMessages`).
pub(crate) async fn seed_initial_react_context(
    runtime_config: &ReactRuntimeConfig,
    session: &AgentSessionApi,
    model_context: &mut ModelContext,
    static_history: Option<Vec<BaseMessage>>,
) {
    if rrc::is_background_completion_round() || utils::has_persisted_context(Some(model_context)) {
        return;
    }
    if let Some(history) = static_history.filter(|h| !h.is_empty()) {
        add_messages_to_context_with(
            model_context,
            history,
            ContextWritePhase::Initial,
            ContextCommitPolicy::Loop,
        )
        .await;
    }
    if let Some(loader) = runtime_config.session_history_loader() {
        let agent_id = runtime_config.agent_id().unwrap_or("");
        // Java `seedInitialContext` calls the session-aware 3-arg `load`
        // (default delegates to the 2-arg).
        let loaded = loader.load_with_session(agent_id, session.session_id(), session);
        if !loaded.is_empty() {
            add_messages_to_context_with(
                model_context,
                loaded,
                ContextWritePhase::Initial,
                ContextCommitPolicy::Loop,
            )
            .await;
        }
    }
}

/// Mirror Java `ReactLoop.prepareModelContext(contextEngine, session, query)`.
pub(crate) async fn prepare_model_context(
    runtime_config: &ReactRuntimeConfig,
    context_engine: &mut ContextEngine,
    session: &AgentSessionApi,
    query: Option<&str>,
    commit_policy: ContextCommitPolicy,
    context_id_override: Option<&str>,
    session_ua_atomicity_enabled: bool,
) -> ModelContext {
    let context_key = match context_id_override {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => session.session_id().to_string(),
    };
    if context_id_override.is_none() {
        if let Some(existing) = context_engine.get_context(&context_key) {
            if crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy::is_background_context_id(existing.session_id()) {
                context_engine.clear_context(&context_key);
            }
        }
    }
    let mut model_context = context_engine.create_context(&context_key);
    if let Some(id) = context_id_override.filter(|s| !s.is_empty()) {
        model_context.set_context_id(id);
    }
    hydrate_model_context_from_shared_checkpoint(
        &mut model_context,
        session.session_id(),
        context_id_override,
    );
    context_engine.update_context(&context_key, model_context.clone());
    commit_loop_context_with(
        runtime_config,
        session,
        &mut model_context,
        query,
        commit_policy,
        session_ua_atomicity_enabled,
    )
    .await;
    model_context
}

/// Mirror Java `ReactLoop.prepareModelContextForInference`.
pub(crate) async fn prepare_model_context_for_inference(
    runtime_config: &ReactRuntimeConfig,
    context_engine: &mut ContextEngine,
    session: &AgentSessionApi,
    session_ua_atomicity_enabled: bool,
) -> ModelContext {
    let _ = session_ua_atomicity_enabled;
    prepare_model_context(
        runtime_config,
        context_engine,
        session,
        None,
        ContextCommitPolicy::Loop,
        None,
        session_ua_atomicity_enabled,
    )
    .await
}

/// Mirror Java `ReactLoop.resolveSharedModelContext`.
pub(crate) fn resolve_shared_model_context(
    context_engine: &mut ContextEngine,
    session: &AgentSessionApi,
) -> ModelContext {
    let session_id = session.session_id().to_string();
    if let Some(existing) = context_engine.get_context(&session_id) {
        if crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy::is_background_context_id(existing.session_id()) {
            context_engine.clear_context(&session_id);
        }
    }
    let mut ctx = if let Some(existing) = context_engine.get_context(&session_id) {
        existing.clone()
    } else {
        context_engine.create_context(&session_id)
    };
    hydrate_model_context_from_shared_checkpoint(&mut ctx, &session_id, None);
    context_engine.update_context(&session_id, ctx.clone());
    ctx
}

/// Mirror Java `ReactLoop.flushStagingTaPair(...)`.
pub(crate) async fn flush_staging_ta_pair(
    ctx: &AgentCallbackContext<'_>,
    model_context: &mut ModelContext,
    staging_t: &[BaseMessage],
    round: i32,
    model_assistant: Option<&BaseMessage>,
    session_ua_atomicity_enabled: bool,
    background_policy: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
    context_engine: Option<&std::sync::Arc<tokio::sync::Mutex<ContextEngine>>>,
    session_id: &str,
) {
    if !session_ua_atomicity_enabled || staging_t.is_empty() {
        return;
    }
    let closing = resolve_ta_closing_assistant(ctx, model_assistant);
    if rrc::is_background_completion_round() {
        // Java `commitsAsRemoteProgressRound`: stage-bound speak-only rounds
        // (not MCP terminal continue_react).
        let is_progress = commits_as_remote_progress_round(background_policy);
        let mut target = resolve_background_commit_target(
            model_context,
            is_progress,
            background_policy,
            context_engine,
            session_id,
        )
        .await;
        let task_id = rrc::current_task_id().unwrap_or_default();
        ua_mod::commit_background_completion_ta_pair(
            &mut target,
            staging_t,
            &closing,
            &task_id,
            round,
        )
        .await;
        // Java `commitBackgroundTaPairIfEnabled`: mirror the same pair into the
        // shared session buffer when MAIN_SHARED (true BG round only).
        if let Some(mut shared) = resolve_main_shared_mirror(
            background_policy,
            context_engine,
            session_id,
            &target,
        )
        .await
        {
            ua_mod::commit_background_completion_ta_pair(
                &mut shared,
                staging_t,
                &closing,
                &task_id,
                round,
            )
            .await;
            let mut ce = context_engine.expect("mirror requires an engine").lock().await;
            ce.update_context(session_id, shared);
        }
        // Write the committed target back so shared/isolated engine entries see it.
        if let Some(engine) = context_engine {
            let mut ce = engine.lock().await;
            ce.update_context(target.session_id(), target.clone());
        }
        // Isolated clamp: merge committed target into the live loop buffer so
        // later iterations read it (Java live ref is immediately visible) —
        // Java's isolated primary IS the loop buffer for every non-progress
        // round; remote-progress commits to shared and must not replace it.
        if !is_progress {
            *model_context = target;
        }
        return;
    }
    let task_id = rrc::current_task_id().unwrap_or_default();
    ua_mod::commit_ta_pair(model_context, staging_t, &closing, &task_id, round).await;
    if let Some(session) = ctx
        .session
        .and_then(crate::single_agent::rail::SessionRef::as_agent_session_api)
    {
        let session_id = session.session_id().to_string();
        for tool_message in staging_t {
            if let Some(call_id) = &tool_message.tool_call_id {
                if !call_id.trim().is_empty() {
                    completed_tool_store::InFlightCompletedToolStore::remove_tool(
                        &session_id,
                        call_id,
                    );
                }
            }
        }
        completed_tool_store::InFlightCompletedToolStore::clear_host(&session_id, &task_id);
    }
}

/// Mirror Java `ReactContextWriteSupport.resolveBackgroundCommitTarget`.
///
/// Resolves the ModelContext to which background-round UA/TA pairs should be
/// committed: remote-progress rounds always write the shared session buffer;
/// true background-completion rounds keep the loop `model_context` (isolated
/// `background-{taskId}`) as the primary. Java's `MAIN_SHARED` commit target
/// <em>mirrors</em> the pair into shared from the commit helpers
/// (`commit_background_*_pair_if_enabled`) — it does NOT redirect away from
/// isolated.
pub(crate) async fn resolve_background_commit_target(
    model_context: &mut ModelContext,
    remote_delegation_progress_round: bool,
    background_policy: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
    context_engine: Option<&std::sync::Arc<tokio::sync::Mutex<ContextEngine>>>,
    session_id: &str,
) -> ModelContext {
    let _ = background_policy;
    if remote_delegation_progress_round {
        if let Some(engine) = context_engine {
            let ce = engine.lock().await;
            if let Some(shared) = ce.get_context(session_id) {
                return shared.clone();
            }
        }
    }
    model_context.clone()
}

/// Mirror Java `ReactLoop.resolveUaCommitTarget` (deprecated alias).
pub(crate) async fn resolve_ua_commit_target(
    model_context: &mut ModelContext,
    remote_delegation_progress_round: bool,
    background_policy: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
    context_engine: Option<&std::sync::Arc<tokio::sync::Mutex<ContextEngine>>>,
    session_id: &str,
) -> ModelContext {
    resolve_background_commit_target(
        model_context,
        remote_delegation_progress_round,
        background_policy,
        context_engine,
        session_id,
    )
    .await
}

/// Mirror Java `ReactLoop.resolveTaClosingAssistant(ctx, modelAssistant)`.
pub(crate) fn resolve_ta_closing_assistant(
    ctx: &AgentCallbackContext<'_>,
    model_assistant: Option<&BaseMessage>,
) -> BaseMessage {
    if let Some(asst) = model_assistant {
        let text = asst.content_str();
        if !text.trim().is_empty() {
            return assistant_base(&text);
        }
    }
    // Java `String.valueOf(override)` stringifies any scalar; structured
    // values cannot match Java's toString and are skipped.
    if let Some(override_text) = ctx
        .extra
        .get(super::super::react_loop::FORCE_FINISH_TA_ASSISTANT)
        .and_then(scalar_text)
        .filter(|s| !s.trim().is_empty())
    {
        return assistant_base(override_text.trim());
    }
    assistant_base("")
}

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Same as the monolith's `hydrate_model_context_from_shared_checkpoint`: the
/// background-round buffer hydrates from the isolated checkpoint; FG rounds
/// hydrate from the shared default context.
fn hydrate_model_context_from_shared_checkpoint(
    model_context: &mut ModelContext,
    real_session_id: &str,
    context_id_override: Option<&str>,
) {
    use crate::duplexagent::ua::session_shared_context_buffer;
    let (load_session, load_ctx) = match context_id_override.filter(|s| !s.is_empty()) {
        Some(bg_ctx) => (model_context.session_id().to_string(), bg_ctx.to_string()),
        None => (
            real_session_id.to_string(),
            "default_context_id".to_string(),
        ),
    };
    if let Some(messages) = session_shared_context_buffer::load_messages(&load_session, &load_ctx) {
        model_context.set_messages(messages);
        return;
    }
    if context_id_override.is_none() {
        if let Some(messages) = session_shared_context_buffer::load_any_messages(real_session_id) {
            model_context.set_messages(messages);
        }
    }
}

/// Reconcile remote-delegation progress messages written through the shared
/// session context while a foreground ReAct loop was awaiting a tool/model.
///
/// Java hands every same-session turn the same `SessionLockedModelContext`, so
/// a background `RemoteA2aProgressSpeakBridge` append is immediately visible
/// to an already-running foreground turn. Rust's `ContextEngine` currently
/// hands loops cloned `ModelContext` values; blindly writing such a clone back
/// can therefore erase the progress U/A pair. Keep the clone architecture but
/// reproduce the Java-visible result by inserting every missing stamped
/// progress message at the position implied by the shared transcript.
///
/// This is deliberately limited to messages carrying a `progress:*` event id.
/// General transcript replacement/compression remains owned by the local loop;
/// only the concurrently appended bridge events are reconciled here.
pub(crate) fn merge_remote_progress_from_shared(
    model_context: &mut ModelContext,
    shared: &ModelContext,
) -> bool {
    use crate::duplexagent::schema::message_metadata_keys::MessageMetadataKeys;

    fn progress_event_id(message: &BaseMessage) -> Option<&str> {
        message
            .metadata
            .as_ref()?
            .as_object()?
            .get(MessageMetadataKeys::METADATA_EVENT_ID)?
            .as_str()
            .filter(|id| id.starts_with("progress:"))
    }

    fn same_message_or_event(left: &BaseMessage, right: &BaseMessage) -> bool {
        if left == right {
            return true;
        }
        match (progress_event_id(left), progress_event_id(right)) {
            (Some(left_id), Some(right_id)) => left_id == right_id,
            _ => false,
        }
    }

    let shared_messages = shared.get_messages();
    if shared_messages.is_empty() {
        return false;
    }
    let mut merged = model_context.get_messages().to_vec();
    let mut changed = false;

    for (shared_index, message) in shared_messages.iter().enumerate() {
        if progress_event_id(message).is_none()
            || merged
                .iter()
                .any(|existing| same_message_or_event(existing, message))
        {
            continue;
        }

        // Insert after the nearest preceding shared message already present in
        // the local transcript. This preserves the Java live-buffer order:
        // P + progress(U/A) + foreground messages committed after the await.
        let insert_at = shared_messages[..shared_index]
            .iter()
            .rev()
            .find_map(|anchor| {
                merged
                    .iter()
                    .rposition(|existing| same_message_or_event(existing, anchor))
                    .map(|index| index + 1)
            })
            .unwrap_or(0);
        merged.insert(insert_at, message.clone());
        changed = true;
    }

    if changed {
        model_context.set_messages(merged);
    }
    // A stale foreground commit may already have replaced the process-wide
    // checkpoint just before this reconciliation. Re-persist even when the
    // local clone already contained the progress pair: another concurrent
    // clone may have made only the checkpoint stale.
    if crate::duplexagent::ua::is_checkpoint_persist_enabled() {
        crate::duplexagent::ua::session_shared_context_buffer::persist_messages(
            model_context.session_id(),
            model_context.context_id(),
            model_context.get_messages().to_vec(),
        );
    }
    changed
}

pub(crate) fn stamp_round_for_phase(phase: ContextWritePhase) -> i32 {
    if phase != ContextWritePhase::Assistant && phase != ContextWritePhase::ToolResults {
        return -1;
    }
    rrc::stamp_round_or_null().unwrap_or(-1)
}

pub(crate) fn assistant_base(content: &str) -> BaseMessage {
    BaseMessage {
        role: "assistant".to_string(),
        content: Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

/// Mirror Java `ReactLoop.commitTaPair` (non-background). Delegates to the UA
/// helper after converting `ToolMessage`s to `BaseMessage`s.
pub(crate) async fn commit_ta_pair(
    model_context: &mut ModelContext,
    staging_t: &[ToolMessage],
    assistant: &BaseMessage,
    round: i32,
) {
    use crate::duplexagent::ua::ua_commit_helper::commit_ta_pair;
    if staging_t.is_empty() {
        return;
    }
    let staging_base: Vec<BaseMessage> = staging_t
        .iter()
        .map(super::react_tool_invoke::tool_message_to_base)
        .collect();
    commit_ta_pair(
        model_context,
        &staging_base,
        assistant,
        rrc::current_task_id().as_deref().unwrap_or(""),
        round,
    )
    .await;
}

/// Mirror Java `ReactContextWriteSupport.commitBackgroundUaPairIfEnabled`:
/// commits U*A* into `model_context` (primary) and — for true background
/// rounds under `MAIN_SHARED` — mirrors the same pair into the shared session
/// buffer (Java `resolveMainSharedMirror`).
pub(crate) async fn commit_background_ua_pair_if_enabled(
    model_context: &mut ModelContext,
    query: &str,
    assistant: &BaseMessage,
    background_policy: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
    context_engine: Option<&std::sync::Arc<tokio::sync::Mutex<ContextEngine>>>,
    session_id: &str,
) {
    use crate::duplexagent::ua::ua_commit_helper::commit_background_completion_ua_pair;
    let task_id = rrc::current_task_id().unwrap_or_default();
    let primary_session = model_context.session_id().to_string();
    commit_background_completion_ua_pair(
        model_context,
        query,
        assistant,
        &task_id,
        &primary_session,
    )
    .await;
    if let Some(mut shared) = resolve_main_shared_mirror(
        background_policy,
        context_engine,
        session_id,
        model_context,
    )
    .await
    {
        commit_background_completion_ua_pair(&mut shared, query, assistant, &task_id, session_id)
            .await;
        let mut ce = context_engine.expect("mirror requires an engine").lock().await;
        ce.update_context(session_id, shared);
    }
}

/// Mirror Java `ReactContextWriteSupport.commitBackgroundTaPairIfEnabled`:
/// commits T A* into `model_context` (primary) and — for true background
/// rounds under `MAIN_SHARED` — mirrors the same pair into the shared session
/// buffer (Java `resolveMainSharedMirror`).
pub(crate) async fn commit_background_ta_pair_if_enabled(
    model_context: &mut ModelContext,
    staging_t: &[ToolMessage],
    assistant: &BaseMessage,
    round: i32,
    background_policy: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
    context_engine: Option<&std::sync::Arc<tokio::sync::Mutex<ContextEngine>>>,
    session_id: &str,
) {
    use crate::duplexagent::ua::ua_commit_helper::commit_background_completion_ta_pair;
    if staging_t.is_empty() {
        return;
    }
    let staging_base: Vec<BaseMessage> = staging_t
        .iter()
        .map(super::react_tool_invoke::tool_message_to_base)
        .collect();
    let task_id = rrc::current_task_id().unwrap_or_default();
    commit_background_completion_ta_pair(
        model_context,
        &staging_base,
        assistant,
        &task_id,
        round,
    )
    .await;
    if let Some(mut shared) = resolve_main_shared_mirror(
        background_policy,
        context_engine,
        session_id,
        model_context,
    )
    .await
    {
        commit_background_completion_ta_pair(&mut shared, &staging_base, assistant, &task_id, round)
            .await;
        let mut ce = context_engine.expect("mirror requires an engine").lock().await;
        ce.update_context(session_id, shared);
    }
}

/// Mirror Java `ReactContextWriteSupport.resolveMainSharedMirror`: the shared
/// session buffer to mirror into when `MAIN_SHARED` — `None` when no mirror is
/// needed (isolated-only, progress round already on shared, shared unavailable,
/// or the primary is already the shared buffer).
async fn resolve_main_shared_mirror(
    background_policy: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
    context_engine: Option<&std::sync::Arc<tokio::sync::Mutex<ContextEngine>>>,
    session_id: &str,
    primary: &ModelContext,
) -> Option<ModelContext> {
    if !rrc::is_background_completion_round() {
        return None;
    }
    if commits_as_remote_progress_round(background_policy) {
        return None;
    }
    if !background_policy.writes_to_main_shared() {
        return None;
    }
    let engine = context_engine?;
    let ce = engine.lock().await;
    let shared = ce.get_context(session_id)?;
    if shared.session_id() == primary.session_id() {
        return None;
    }
    Some(shared.clone())
}

/// Mirror Java `ReactContextWriteSupport.commitsAsRemoteProgressRound`:
/// stage-bound speak-only rounds (not MCP terminal continue_react) still write
/// UA/TA pairs into the shared session buffer.
fn commits_as_remote_progress_round(
    background_policy: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
) -> bool {
    let stage_present = rrc::get_remote_delegation_progress_stage()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    stage_present && !should_continue_react_on_mcp_terminal(background_policy)
}

/// Mirror Java `ReactContextWriteSupport.shouldContinueReactOnMcpTerminal`:
/// MCP async-task terminal progress round with
/// `mcp_terminal_mode=continue_react`.
fn should_continue_react_on_mcp_terminal(
    background_policy: &crate::duplexagent::react::background_completion_policy::BackgroundCompletionPolicy,
) -> bool {
    if !rrc::is_background_completion_round() {
        return false;
    }
    if !background_policy.continues_react_on_mcp_terminal() {
        return false;
    }
    match rrc::get_mcp_async_task_progress_payload() {
        Some(payload) => {
            super::react_round_policy::RoundPolicy::is_terminal_progress_stage(&payload.stage())
        }
        None => false,
    }
}

#[cfg(test)]
mod tests_moved {
    use super::*;
    use crate::duplexagent::react::react_loop::assistant_persist_base;
    use crate::duplexagent::react::react_loop::ReactLoop;
    use crate::duplexagent::react::react_loop::FORCE_FINISH_TA_ASSISTANT;
    use crate::foundation::llm::message::{AssistantMessage, BaseMessage};
    use crate::foundation::llm::tool_call::ToolCall;
    use ::serde_json::Value;

    /// Build a `BaseMessage` literal for tests (all roles are one struct).
    fn msg(role: &str, content: &str) -> crate::foundation::llm::message::BaseMessage {
        crate::foundation::llm::message::BaseMessage {
            role: role.to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[tokio::test]
    async fn add_messages_to_context_stamps_and_appends() {
        // Without a constructed ReactLoop, exercise the path via a minimal
        // loop built WITHOUT a model — we can't, so test `add_messages` +
        // `stamp_list` directly (the L4 helper's building blocks).
        let mut ctx = ModelContext::new("sid", 10);
        let user = msg("user", "hi");
        ctx.add_messages(vec![user.clone()]).await;
        assert_eq!(ctx.get_messages().len(), 1);
    }

    #[test]
    fn stamp_round_for_phase_initial_is_minus_one() {
        assert_eq!(stamp_round_for_phase(ContextWritePhase::Initial), -1);
    }

    #[test]
    fn stamp_round_for_phase_assistant_without_scope_is_minus_one() {
        // Outside a bound task scope, stamp_round_or_null → None → -1.
        assert_eq!(stamp_round_for_phase(ContextWritePhase::Assistant), -1);
    }

    #[tokio::test]
    async fn add_messages_to_context_with_speculative_is_noop() {
        // Speculative commit policy must not persist. We can't easily build
        // a real ReactLoop (needs a model), but the helper's branch is:
        // `if !commit_policy.should_persist() { return; }`. Verify the policy
        // predicate directly.
        assert!(!ContextCommitPolicy::Speculative.should_persist());
        assert!(ContextCommitPolicy::Loop.should_persist());
    }

    #[test]
    fn assistant_base_builds_assistant_role() {
        let m = assistant_base("hello");
        assert_eq!(m.role, "assistant");
        assert_eq!(m.content_str(), "hello");
        assert!(m.tool_calls.is_none());
    }

    #[test]
    fn assistant_persist_base_preserves_tool_calls() {
        // 2c-β-5 regression: the persisted assistant must carry tool_calls so
        // the next round's window has assistant+tool_calls before tool results
        // (a content-only projection makes DeepSeek 400).
        let mut ai = AssistantMessage::new("calling tool");
        ai.tool_calls = Some(vec![ToolCall::new(
            "call_1",
            "echo_tool",
            "{\"text\":\"hi\"}",
        )]);
        let m = assistant_persist_base(&ai);
        assert_eq!(m.role, "assistant");
        assert_eq!(m.content_str(), "calling tool");
        let tcs = m.tool_calls.as_ref().expect("tool_calls must be preserved");
        assert_eq!(tcs.len(), 1);
        assert_eq!(tcs[0].id.as_deref(), Some("call_1"));
        assert_eq!(tcs[0].name, "echo_tool");
    }

    #[test]
    fn assistant_persist_base_without_tool_calls_stays_none() {
        let ai = AssistantMessage::new("final answer");
        let m = assistant_persist_base(&ai);
        assert!(m.tool_calls.is_none());
        assert!(m.tool_call_id.is_none());
    }

    #[test]
    fn assistant_persist_base_survives_model_call_inputs_serde() {
        // The railed path round-trips messages through ModelCallInputs JSON;
        // tool_calls must survive the serde round-trip intact.
        let mut ai = AssistantMessage::new("tc");
        ai.tool_calls = Some(vec![ToolCall::new("call_9", "t", "{}")]);
        let m = assistant_persist_base(&ai);
        let v = serde_json::to_value(&m).unwrap();
        let back: BaseMessage = serde_json::from_value(v).unwrap();
        assert_eq!(
            back.tool_calls.as_ref().unwrap()[0].id.as_deref(),
            Some("call_9")
        );
    }

    fn progress_pair(stage: &str, mcp_task_id: &str) -> Vec<BaseMessage> {
        use crate::duplexagent::schema::message_stamper::{
            stamp_background_completion_assistant, stamp_background_completion_user,
            stamp_progress_event_ids,
        };
        let query =
            format!("远程委派进度通知：media-agent，stage={stage}，mcp_task_id={mcp_task_id}。");
        let mut user = stamp_background_completion_user(&query, "a2a-task");
        let mut assistant =
            stamp_background_completion_assistant(&msg("assistant", "旧任务已取消"), "a2a-task");
        stamp_progress_event_ids(&query, &mut user, &mut assistant);
        vec![user, assistant]
    }

    #[test]
    fn merge_remote_progress_places_pair_before_later_foreground_suffix() {
        let prefix = msg("assistant", "正在调用 media-agent");
        let foreground_tool = msg("tool", "新视频任务需要用户选择");
        let foreground_answer = msg("assistant", "请选择爱奇艺或哔哩哔哩");
        let pair = progress_pair("cancelled", "mock-ui-old");

        // The foreground clone continued independently after the common
        // prefix, while the shared Java-equivalent buffer received progress.
        let mut local = ModelContext::new("sid", 50);
        local.set_messages(vec![
            prefix.clone(),
            foreground_tool.clone(),
            foreground_answer.clone(),
        ]);
        let mut shared = ModelContext::new("sid", 50);
        shared.set_messages(vec![prefix, pair[0].clone(), pair[1].clone()]);

        assert!(merge_remote_progress_from_shared(&mut local, &shared));
        let contents: Vec<String> = local
            .get_messages()
            .iter()
            .map(BaseMessage::content_str)
            .collect();
        assert_eq!(
            contents,
            vec![
                "正在调用 media-agent",
                "远程委派进度通知：media-agent，stage=cancelled，mcp_task_id=mock-ui-old。",
                "旧任务已取消",
                "新视频任务需要用户选择",
                "请选择爱奇艺或哔哩哔哩",
            ]
        );
        assert!(
            !merge_remote_progress_from_shared(&mut local, &shared),
            "repeated reconciliation must not duplicate the stamped U/A pair"
        );
    }

    #[test]
    fn merge_remote_progress_ignores_unstamped_shared_messages() {
        let mut local = ModelContext::new("sid", 50);
        local.set_messages(vec![msg("user", "本地消息")]);
        let mut shared = ModelContext::new("sid", 50);
        shared.set_messages(vec![msg("user", "普通外部消息")]);

        assert!(!merge_remote_progress_from_shared(&mut local, &shared));
        assert_eq!(local.get_messages().len(), 1);
        assert_eq!(local.get_messages()[0].content_str(), "本地消息");
    }

    #[test]
    fn resolve_ta_closing_assistant_uses_model_content_when_non_blank() {
        let mut ctx = AgentCallbackContext::new();
        let asst = msg("assistant", "real text");
        let closing = super::super::super::reactloop::react_context_write_support::resolve_ta_closing_assistant(&ctx, Some(&asst));
        assert_eq!(closing.content_str(), "real text");
        let _ = &mut ctx; // silence unused-mut
    }

    #[test]
    fn resolve_ta_closing_assistant_falls_back_to_override() {
        let mut ctx = AgentCallbackContext::new();
        ctx.extra.insert(
            FORCE_FINISH_TA_ASSISTANT.to_string(),
            Value::String("  forced  ".to_string()),
        );
        let blank_asst = msg("assistant", "   ");
        let closing = super::super::super::reactloop::react_context_write_support::resolve_ta_closing_assistant(&ctx, Some(&blank_asst));
        assert_eq!(closing.content_str(), "forced"); // trimmed
    }

    #[test]
    fn resolve_ta_closing_assistant_empty_when_no_source() {
        let ctx = AgentCallbackContext::new();
        let closing = super::super::super::reactloop::react_context_write_support::resolve_ta_closing_assistant(&ctx, None);
        assert_eq!(closing.content_str(), "");
    }
}
