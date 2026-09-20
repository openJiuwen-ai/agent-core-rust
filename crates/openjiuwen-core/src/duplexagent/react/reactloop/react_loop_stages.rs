//! `executeLoop` stage helpers extracted from
//! [`crate::duplexagent::react::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop.ReactLoopStages`:
//! `Carry` (mutable state across obtain/persist/tool within one `execute_loop`
//! run) + `obtain_assistant` / `persist_assistant_turn` / `execute_tool_phase`.

use std::collections::HashSet;

use serde_json::Value;

use crate::duplexagent::ability::tool_call_json_support::normalize_tool_calls_for_history;

use crate::context_engine::context::ModelContext;
use crate::context_engine::engine::ContextEngine;
use crate::duplexagent::base::remote_tool_stream_tracker::RemoteToolStreamTracker;
use crate::duplexagent::react::context_commit_policy::ContextCommitPolicy;
use crate::duplexagent::react::context_write_phase::ContextWritePhase;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter;
use crate::foundation::llm::message::{AssistantMessage, BaseMessage, ToolMessage};
use crate::foundation::llm::tool_call::ToolCall;
use crate::foundation::tool::tool_info::ToolInfo;
use crate::session::agent_session::AgentSessionApi;
use crate::single_agent::ability::AbilityManager;
use crate::single_agent::base::BaseAgent;
use crate::single_agent::rail::AgentCallbackContext;
use crate::single_agent::react_agent_config::ReActAgentConfig;

use super::react_force_finish_support as force_finish;
use super::react_gated_tool_support as gated;
use super::react_loop_stream_support as stream;
use super::react_loop_utils as utils;
use super::react_model_invoke as model_invoke;
use super::react_tool_invoke as tool_invoke;

/// Mutable state carried across `obtain_assistant` / `persist_assistant_turn` /
/// `execute_tool_phase` within one `execute_loop` run. Mirrors Java
/// `ReactLoopStages.Carry` (e1bcdeb8 dropped `pendingModelRailsFired` — the
/// pending-A AFTER_MODEL replay is gone; the plan call already fired the rails).
pub(crate) struct Carry {
    pub query: String,
    pub ai_message: Option<AssistantMessage>,
    pub ua_pair_committed: bool,
    pub skip_assistant_persist: bool,
    pub staging_t: Vec<ToolMessage>,
    pub gated_resume_call_ids: HashSet<String>,
    pub forced_after_model: Option<Value>,
}

/// Stage helpers holding a back-reference to the `ReactLoop` orchestrator so
/// the railed model-call / context-write / UA-commit methods remain reachable.
/// Mirrors the Java `ReactLoopStages` holding `roundPolicy` / `contextWrite` /
/// `modelInvoke` (+ the UaCommitListener suppliers).
pub(crate) struct ReactLoopStages<'a> {
    loop_: &'a super::super::react_loop::ReactLoop,
}

impl<'a> ReactLoopStages<'a> {
    pub(crate) fn new(loop_: &'a super::super::react_loop::ReactLoop) -> Self {
        Self { loop_ }
    }

    /// Stage: obtain assistant for this iteration (gated resume / railed
    /// model). Mirrors Java `obtainAssistant` (e1bcdeb8: no pending-A
    /// AFTER_MODEL replay — a resumed pending message is not re-railed here).
    ///
    /// Returns `Ok(Some(value))` for an early terminal result (force-finish or
    /// model-call skipped), `Ok(None)` to continue the loop shell.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn obtain_assistant<'b>(
        &self,
        agent: Option<&dyn BaseAgent>,
        ctx: &mut AgentCallbackContext<'b>,
        model_context: &mut ModelContext,
        tools: &[ToolInfo],
        config: &ReActAgentConfig,
        session: Option<&AgentSessionApi>,
        event_emitter: Option<&AgentStreamEventEmitter>,
        stream_tracker: &mut RemoteToolStreamTracker,
        iteration: i32,
        carry: &mut Carry,
        context_engine: Option<&std::sync::Arc<tokio::sync::Mutex<ContextEngine>>>,
    ) -> Result<Option<Value>, String> {
        carry.forced_after_model = None;
        if carry.ai_message.is_none() {
            // Java's foreground loop and RemoteA2aProgressSpeakBridge mutate
            // the same SessionLockedModelContext. Rust loops hold a clone, so
            // refresh bridge-stamped progress U/A before constructing the next
            // model input (most importantly after an awaited remote tool).
            if !rrc::is_background_completion_round() {
                if let (Some(engine), Some(session)) = (context_engine, session) {
                    let shared = {
                        let ce = engine.lock().await;
                        ce.get_context(session.session_id()).cloned()
                    };
                    if let Some(shared) = shared {
                        if super::react_context_write_support::merge_remote_progress_from_shared(
                            model_context,
                            &shared,
                        ) {
                            log::info!(
                                "[CONTEXT-MERGE] restored concurrent remote progress before model call sessionId={}, iteration={}",
                                session.session_id(),
                                iteration + 1,
                            );
                        }
                    }
                }
            }
            let gated_resume = gated::try_prepare_gated_tool_resume(session, &carry.query);
            if let Some(gated) = gated_resume {
                // Resume marker is internal — never persist as U; restore human query for UA/LLM.
                let restored = gated::resolve_gated_resume_user_query(session, &carry.query);
                if let Some(r) = restored.as_ref().filter(|r| !r.trim().is_empty()) {
                    carry.query = r.clone();
                    ctx.extra.insert(
                        "react_user_query".to_string(),
                        Value::String(carry.query.clone()),
                    );
                }
                // Mirror Java `obtainAssistant`: `gatedResumeCallIds =
                // ReactGatedToolSupport.toolCallIdsOf(gatedResume)`.
                carry.gated_resume_call_ids = gated::tool_call_ids_of(&gated);
                carry.ai_message = Some(gated);
                log::info!(
                    "Gated tool resume: skip LLM, execute callIds={:?}, uaQuery={}",
                    carry.gated_resume_call_ids,
                    carry.query
                );
            } else {
                model_invoke::stamp_model_call_iteration(ctx, iteration + 1);
                let deferred_query = if self.loop_.should_defer_user_query(carry.ua_pair_committed)
                {
                    Some(carry.query.as_str())
                } else {
                    None
                };
                let staging_ref: &[ToolMessage] = &carry.staging_t;
                let response = model_invoke::railed_call_model(
                    self.loop_.model(),
                    self.loop_.runtime_config(),
                    agent,
                    ctx,
                    model_context,
                    tools,
                    config,
                    session,
                    event_emitter,
                    stream_tracker,
                    deferred_query,
                    staging_ref,
                    iteration,
                    self.loop_.is_session_ua_atomicity_enabled(),
                    // Loop body (mirrors java `this::invokeModelBody`).
                    false,
                )
                .await?;
                carry.ai_message = response;
                if carry.ai_message.is_none() {
                    let forced = force_finish::try_consume_force_finish(ctx);
                    if let Some(forced) = forced {
                        // Mirror Java `obtainAssistant`: delegate the whole
                        // force-finish exit to `finishForced.finish(...)` (BG
                        // progress UA, flush staging TA, emit terminal outcome).
                        // Java passes progressAssistant=null, flushAssistant=null
                        // and closeNonUaToolResults=false here.
                        let result = self
                            .loop_
                            .finish_forced(
                                ctx,
                                model_context,
                                session,
                                event_emitter,
                                &carry.query,
                                None,
                                None,
                                forced,
                                carry.ua_pair_committed,
                                &carry.staging_t,
                                iteration,
                                context_engine,
                                self.loop_.is_session_ua_atomicity_enabled(),
                                false,
                            )
                            .await;
                        return Ok(Some(result));
                    }
                    let error_result =
                        utils::build_result("error", "Model call skipped without result");
                    stream::emit_terminal_outcome(ctx, event_emitter, error_result.clone());
                    return Ok(Some(error_result));
                }
                carry.forced_after_model = force_finish::try_consume_force_finish(ctx);
            }
        }
        Ok(None)
    }

    /// Stage: persist the assistant turn into shared history (UA pair / TA
    /// flush / add A / handoff skip). Mirrors Java
    /// `ReactLoopStages.persistAssistantTurn`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn persist_assistant_turn(
        &self,
        ctx: &AgentCallbackContext<'_>,
        model_context: &mut ModelContext,
        session: Option<&AgentSessionApi>,
        carry: &mut Carry,
        valid_tool_calls: &[ToolCall],
        host_superseded: bool,
        iteration: i32,
        ua_atomicity: bool,
        context_engine: Option<&std::sync::Arc<tokio::sync::Mutex<ContextEngine>>>,
        engine_context_key: &str,
    ) {
        let _ = ctx;
        let assistant_to_persist = {
            let ai = carry.ai_message.as_ref().unwrap();
            // Java `persistAssistantTurn` normalizes the planned tool calls for
            // history (`ToolCallJsonSupport.normalizeToolCallsForHistory`) so
            // the persisted assistant carries canonicalized `arguments`. The
            // raw `valid_tool_calls.to_vec()` would persist double-encoded or
            // non-canonical args into the shared buffer.
            let tcs = if valid_tool_calls.is_empty() {
                None
            } else {
                let normalized = normalize_tool_calls_for_history(valid_tool_calls);
                (!normalized.is_empty()).then_some(normalized)
            };
            let mut am = AssistantMessage::new(&ai.content_str());
            am.tool_calls = tcs;
            am
        };
        // Java persists `assistantToPersist` with toolCalls intact; the
        // content-only `assistant_base` projection would drop them and orphan
        // the following tool-result messages (DeepSeek 400).
        let assistant_persist_base =
            super::super::react_loop::assistant_persist_base(&assistant_to_persist);
        // Newer UA already committed T*A* for dangling tool_calls — do not rewrite shared history.
        let skip_persist_for_handoff = host_superseded && !valid_tool_calls.is_empty();
        if skip_persist_for_handoff {
            log::info!(
                "Host superseded: handoff-executing planned toolCalls without rewriting shared buffer taskId={}, toolCalls={}",
                rrc::current_task_id().as_deref().unwrap_or(""),
                utils::format_tool_calls(valid_tool_calls)
            );
            carry.skip_assistant_persist = false;
        } else if carry.skip_assistant_persist {
            carry.skip_assistant_persist = false;
        } else if ua_atomicity && !carry.ua_pair_committed {
            if rrc::is_background_completion_round() {
                // Java `roundPolicy.commitsAsRemoteProgressRound()` — stage-bound
                // speak-only rounds (not MCP terminal continue_react).
                let is_progress = self.loop_.commits_as_remote_progress_round();
                let sid = session
                    .map(|s| s.session_id().to_string())
                    .unwrap_or_else(|| model_context.session_id().to_string());
                let mut target =
                    super::react_context_write_support::resolve_background_commit_target(
                        model_context,
                        is_progress,
                        self.loop_.background_completion_policy(),
                        context_engine,
                        &sid,
                    )
                    .await;
                super::react_context_write_support::commit_background_ua_pair_if_enabled(
                    &mut target,
                    &carry.query,
                    &assistant_persist_base,
                    self.loop_.background_completion_policy(),
                    context_engine,
                    &sid,
                )
                .await;
                if let Some(engine) = context_engine {
                    let mut ce = engine.lock().await;
                    ce.update_context(target.session_id(), target.clone());
                }
                // Isolated clamp: merge the committed target back into the loop
                // buffer so later iterations see it (Java live ref is visible
                // immediately). Shared (MAIN_SHARED / remote-progress) writes go
                // to the shared session buffer and must NOT replace the loop's
                // isolated `background-*` buffer.
                if !is_progress {
                    *model_context = target;
                }
            } else {
                use crate::duplexagent::ua::ua_commit_helper::commit_ua_pair;
                let listener = self.loop_.ua_commit_listener();
                let session_id = session
                    .map(|s| s.session_id().to_string())
                    .unwrap_or_else(|| model_context.session_id().to_string());
                let ua_turn_seq = rrc::current_ua_turn_seq();
                // Persist UA without notifying the gate yet: rust ContextEngine
                // is clone-based, so write the buffer back before unblocking
                // barge waiters (Java getContext already sees the live object).
                commit_ua_pair(
                    model_context,
                    &carry.query,
                    &assistant_persist_base,
                    rrc::current_task_id().as_deref().unwrap_or(""),
                    ua_turn_seq,
                    &session_id,
                    None,
                )
                .await;
                super::super::react_loop::ReactLoop::sync_engine_after_commit(
                    context_engine,
                    engine_context_key,
                    model_context,
                )
                .await;
                // Pre-register planned remote toolCalls so barge placeholder
                // can list_needing_placeholder before beforeTool runs
                // (U2 awaits first A, then scans while U1 still pre-tool).
                if let Some(session) = session {
                    super::super::react_loop::ReactLoop::preregister_planned_remote_delegations(
                        session,
                        valid_tool_calls,
                        &carry.query,
                        ua_turn_seq,
                    );
                    // Early barge: U2 may already be waiting. Commit T*A*
                    // from this host's buffer (has tool_calls) before
                    // mark_first_a — peer engine clones may still be empty.
                    self.loop_
                        .commit_placeholders_if_barge_waiting(
                            session,
                            context_engine,
                            model_context,
                            engine_context_key,
                            &session_id,
                            ua_turn_seq,
                        )
                        .await;
                }
                listener.on_ua_pair_committed(&session_id, ua_turn_seq);
            }
            // Java: uaPairCommitted = true after either background or FG UA commit,
            // so later iters do not re-inject deferred U (would become SUATUA).
            carry.ua_pair_committed = true;
        } else if ua_atomicity && !carry.staging_t.is_empty() {
            if rrc::is_background_completion_round() {
                // Java `roundPolicy.commitsAsRemoteProgressRound()` — stage-bound
                // speak-only rounds (not MCP terminal continue_react).
                let is_progress = self.loop_.commits_as_remote_progress_round();
                let sid = session
                    .map(|s| s.session_id().to_string())
                    .unwrap_or_else(|| model_context.session_id().to_string());
                let mut target =
                    super::react_context_write_support::resolve_background_commit_target(
                        model_context,
                        is_progress,
                        self.loop_.background_completion_policy(),
                        context_engine,
                        &sid,
                    )
                    .await;
                super::react_context_write_support::commit_background_ta_pair_if_enabled(
                    &mut target,
                    &carry.staging_t,
                    &assistant_persist_base,
                    iteration,
                    self.loop_.background_completion_policy(),
                    context_engine,
                    &sid,
                )
                .await;
                if let Some(engine) = context_engine {
                    let mut ce = engine.lock().await;
                    ce.update_context(target.session_id(), target.clone());
                }
                if !is_progress {
                    *model_context = target;
                }
            } else {
                super::react_context_write_support::commit_ta_pair(
                    model_context,
                    &carry.staging_t,
                    &assistant_persist_base,
                    iteration,
                )
                .await;
                super::super::react_loop::ReactLoop::sync_engine_after_commit(
                    context_engine,
                    engine_context_key,
                    model_context,
                )
                .await;
            }
            carry.staging_t = Vec::new();
        } else {
            super::react_context_write_support::add_messages_to_context_with(
                model_context,
                vec![assistant_persist_base.clone()],
                ContextWritePhase::Assistant,
                ContextCommitPolicy::Loop,
            )
            .await;
            super::super::react_loop::ReactLoop::sync_engine_after_commit(
                context_engine,
                engine_context_key,
                model_context,
            )
            .await;
        }
    }

    /// Stage: invoke tools, gated complete/await, stage T / write T,
    /// force-finish after tools. Returns `Ok(Some(value))` for an early
    /// terminal result (answer / handoff / force-finish), `Ok(None)` to clear
    /// `carry.ai_message` and continue the loop.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn execute_tool_phase<'b>(
        &self,
        ctx: &mut AgentCallbackContext<'b>,
        model_context: &mut ModelContext,
        session: Option<&AgentSessionApi>,
        ability_manager: &dyn AbilityManager,
        agent_tag: &str,
        carry: &mut Carry,
        valid_tool_calls: &[ToolCall],
        host_superseded: bool,
        iteration: i32,
        ua_atomicity: bool,
        event_emitter: Option<&AgentStreamEventEmitter>,
        context_engine: Option<&std::sync::Arc<tokio::sync::Mutex<ContextEngine>>>,
    ) -> Result<Option<Value>, String> {
        // Mirror Java `ReactLoopStages.executeToolPhase`: no answer early-return
        // here. Java decides the final-answer case in `ReactLoop.executeLoop`
        // (`validToolCalls.isEmpty()` -> buildResult("answer", ...)) before
        // calling `executeToolPhase`. The rust call site (react_loop.rs) mirrors
        // that split. An empty list reaching this stage is a rust-only
        // defensive echo of the loop shell's answer branch — do NOT build a
        // terminal here, or the same answer could be emitted twice (once in the
        // loop, once here) when iterating.
        assert!(
            !valid_tool_calls.is_empty(),
            "execute_tool_phase must not run with empty tool calls; \
             the loop shell answers before this stage."
        );

        let mut tool_messages = tool_invoke::invoke_tools(
            ctx,
            ability_manager,
            valid_tool_calls,
            session,
            Some(agent_tag),
        )
        .await;
        gated::complete_gated_tool_calls(session, &carry.gated_resume_call_ids, valid_tool_calls);
        carry.gated_resume_call_ids = HashSet::new();
        let released_gated = gated::await_or_background_remaining_gated_tools(
            ctx,
            ability_manager,
            session,
            agent_tag,
        )
        .await;
        if !released_gated.is_empty() {
            let mut merged = tool_messages;
            merged.extend(released_gated);
            tool_messages = merged;
        }
        // Java gates this on `hostSuperseded || isCurrentHostSuperseded(session)`
        // only; the abandoned/placeholder extension via
        // `should_cooperative_finish_after_tools` is the documented clone-engine
        // adaptation (see react_loop.rs) — Java reaches the same stop through the
        // placeholder scan's host-superseded mark, which rust peers can miss.
        let barge_finish = host_superseded
            || session
                .map(|s| {
                    super::super::react_loop::ReactLoop::should_cooperative_finish_after_tools(
                        s,
                        &tool_messages,
                    )
                })
                .unwrap_or(false);
        if barge_finish {
            if let Some(session) = session {
                if let Some(host) = rrc::current_task_id() {
                    if !host.trim().is_empty()
                        && !crate::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore::is_host_superseded(session, &host)
                    {
                        let abandoned: Vec<String> = tool_messages
                            .iter()
                            .map(|tm| tm.tool_call_id.clone())
                            .filter(|id| !id.trim().is_empty())
                            .collect();
                        crate::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore::mark(
                            session,
                            Some(&host),
                            if abandoned.is_empty() {
                                None
                            } else {
                                Some(&abandoned)
                            },
                        );
                    }
                }
            }
            let mut from_tool_rail = false;
            let mut handoff_finish = force_finish::try_consume_force_finish(ctx);
            if handoff_finish.is_some() {
                from_tool_rail = true;
                log::info!(
                    "Host React superseded by newer UA turn, force-finish phase=after_tool_handoff, taskId={} (from tool rail)",
                    rrc::current_task_id().as_deref().unwrap_or("")
                );
            } else {
                let tm_ref: &[ToolMessage] = &tool_messages;
                handoff_finish = force_finish::force_finish_if_host_superseded(
                    ctx,
                    session,
                    tm_ref,
                    "after_tool_handoff",
                );
            }
            let handoff_finish =
                handoff_finish.unwrap_or_else(force_finish::background_staging_handoff_finish);
            crate::common::logging::Loggers::agent().info(&format!(
                "[BARGE-ATTR] afterTool decision=force_finish_handoff reason={} callIds={} hostTaskId={} sessionId={}",
                if from_tool_rail { "tool_rail_after_dispatchU*" } else { "cooperative_finish" },
                tool_messages
                    .iter()
                    .map(|tm| tm.tool_call_id.as_str())
                    .filter(|id| !id.is_empty())
                    .collect::<Vec<_>>()
                    .join(","),
                rrc::current_task_id().as_deref().unwrap_or("-"),
                session.map(|s| s.session_id()).unwrap_or("-"),
            ));
            // Mirrors Java e1bcdeb8: the superseded handoff exit delegates to
            // `finishForced.finish` (NOT a bare emit) — java passes
            // progressAssistant=carry.aiMessage, stagingT=null,
            // flushAssistant=carry.aiMessage, closeNonUaToolResults=false so
            // the deferred-FG UA / BG progress commit still runs before the
            // terminal outcome. Staging is NOT flushed into the shared buffer
            // (the newer turn already wrote T*A*).
            let flush_assistant: Option<BaseMessage> = carry
                .ai_message
                .as_ref()
                .map(super::super::react_loop::assistant_persist_base);
            return Ok(Some(
                self.loop_
                    .finish_forced(
                        ctx,
                        model_context,
                        session,
                        event_emitter,
                        &carry.query,
                        carry.ai_message.as_ref(),
                        flush_assistant.as_ref(),
                        handoff_finish,
                        carry.ua_pair_committed,
                        &[],
                        iteration,
                        context_engine,
                        self.loop_.is_session_ua_atomicity_enabled(),
                        false,
                    )
                    .await,
            ));
        }
        let tool_results_already_persisted = ctx
            .extra
            .get(super::super::react_loop::REACT_TOOL_RESULTS_PERSISTED)
            .map(|v| v.as_bool().unwrap_or(false))
            .unwrap_or(false);
        // Computed before `tool_messages` may move into `staging_t` below —
        // mirrors java `finishForced`'s `closeNonUaToolResults` argument.
        let close_non_ua_tool_results =
            !tool_messages.is_empty() && !tool_results_already_persisted;
        if ua_atomicity {
            carry.staging_t = if tool_results_already_persisted {
                Vec::new()
            } else {
                tool_messages
            };
            if !carry.staging_t.is_empty() {
                if let Some(session) = session {
                    let base: Vec<BaseMessage> = carry
                        .staging_t
                        .iter()
                        .map(tool_invoke::tool_message_to_base)
                        .collect();
                    crate::duplexagent::delegation::in_flight_completed_tool_store::InFlightCompletedToolStore::put_tools(
                        session.session_id(),
                        base,
                    );
                }
            }
        } else if !tool_messages.is_empty() && !tool_results_already_persisted {
            let base: Vec<BaseMessage> = tool_messages
                .iter()
                .map(tool_invoke::tool_message_to_base)
                .collect();
            super::react_context_write_support::add_messages_to_context_with(
                model_context,
                base,
                ContextWritePhase::ToolResults,
                ContextCommitPolicy::Loop,
            )
            .await;
        }
        if let Some(forced_after_tools) = force_finish::try_consume_force_finish(ctx) {
            // Delegate to `ReactLoop.finishForced` (mirror Java
            // `ReactLoopStages.executeToolPhase` calling `finishForced.finish`):
            // UA on -> flush staging TA; UA off + T already written ->
            // `closeNonUaToolResults` appends a closing A so the next turn is
            // not tool→user (DashScope HTTP 400 on sticky DA sessions).
            return Ok(Some(
                self.loop_
                    .finish_forced(
                        ctx,
                        model_context,
                        session,
                        event_emitter,
                        &carry.query,
                        carry.ai_message.as_ref(),
                        None,
                        forced_after_tools,
                        carry.ua_pair_committed,
                        &carry.staging_t,
                        iteration,
                        context_engine,
                        ua_atomicity,
                        close_non_ua_tool_results,
                    )
                    .await,
            ));
        }
        carry.ai_message = None;
        Ok(None)
    }
}

#[cfg(test)]
mod tests_moved {
    use super::*;
    use crate::duplexagent::react::react_loop::ReactLoop;
    use crate::foundation::llm::message::BaseMessage;
    use crate::single_agent::rail::AgentCallbackContext;
    use crate::single_agent::react_agent_config::ReActAgentConfig;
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
}
