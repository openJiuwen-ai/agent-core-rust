//! Commits synthetic TA pairs for tool calls still in-flight when a new user
//! turn arrives.
//!
//! Mirrors Java `InFlightPlaceholderService`. Covers registered remote
//! delegations plus any dangling assistant tool_call row (including local MCP
//! tools such as `search_poi`) so parallel session queries can `mockT`/`mockA`
//! and continue.
//!
//! When the tool has already finished but UA-atomic staging has not yet
//! flushed T into the shared buffer (T ready / A still streaming), closes
//! history with the *real* T and any partial assistant text instead of a fake
//! "still executing" placeholder.
//!
//! ToolCalls registered in [`GatedToolCallRegistry`] are excluded: they are
//! parked for SA cross-DA approval and must keep the same `callId` until real
//! MCP runs (no synthetic T, no barge-in supersede/abandon for that call / its
//! waiting host).
//!
//! Also marks the interrupted host React task(s) as superseded so they stop
//! writing into the shared session buffer ([`SupersededHostTaskStore`]).
//!
//! # Java → Rust translation notes
//!
//! Java reads messages polymorphically (`instanceof AssistantMessage` /
//! `instanceof ToolMessage`) and builds typed `AssistantMessage` / `ToolMessage`
//! via builders. In Rust the context yields `&[BaseMessage]` (a single flat
//! struct, role string distinguishes system/user/assistant/tool), and
//! [`UaCommitHelper::commit_ta_pair`] also takes `&[BaseMessage]` — so the
//! service stays in `BaseMessage` throughout, using role checks in place of
//! `instanceof` and direct struct literals in place of builders.
//!
//! Java's `ContextEngine.getContext(id)` returns a mutable `ModelContext` whose
//! writes are live; Rust's [`ContextEngine::get_context`] returns
//! `Option<&ModelContext>` (immutable), so the service clones it, mutates the
//! owned copy through `commit_ta_pair` / `add_messages`, then writes it back
//! once via [`ContextEngine::update_context`]. `commit_ta_pair` is `async`
//! because [`ModelContext::add_messages`] is `async`, so this service is
//! `async` too.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use crate::common::logging::Loggers;
use crate::context::model_context::ModelContext;
use crate::context::context_engine::ContextEngine;
use crate::duplexagent::schema::gated_tool_call_registry::default_registry;
use crate::duplexagent::schema::in_flight_delegation_keys::InFlightDelegationKeys;
use crate::duplexagent::schema::message_metadata_keys::MessageMetadataKeys;
use crate::duplexagent::schema::synthetic_ta_content::{
    DefaultInFlightPlaceholderFormatter, InFlightPlaceholderFormatter,
};
use crate::duplexagent::ua::session_shared_context_buffer;
use crate::duplexagent::ua::ua_commit_helper::commit_ta_pair;
use crate::models::message::BaseMessage;
use crate::session::agent_session::AgentSessionApi;

/// Overlay mid-loop UA/TA commits from the shared checkpoint buffer (Java
/// `loadStateFromSession` / `session.state("context")` parity).
///
/// Never clobber an engine buffer that already has dangling assistant
/// `tool_calls` with a stale/shorter checkpoint that has none — that race
/// emptied B1 barge scans when U2 arrived before U1 `beforeTool`.
fn hydrate_from_shared_checkpoint(model_context: &mut ModelContext) {
    let engine_msgs = model_context.get_messages().to_vec();
    let engine_dangling = InFlightPlaceholderService::find_dangling_tool_calls(&engine_msgs).len();

    let loaded = session_shared_context_buffer::load_messages(
        model_context.session_id(),
        model_context.context_id(),
    )
    .or_else(|| session_shared_context_buffer::load_any_messages(model_context.session_id()));
    let Some(loaded) = loaded else {
        return;
    };
    let loaded_dangling = InFlightPlaceholderService::find_dangling_tool_calls(&loaded).len();

    if engine_dangling > loaded_dangling {
        return;
    }
    if loaded_dangling > engine_dangling || loaded.len() > engine_msgs.len() {
        model_context.set_messages(loaded);
    }
}

use super::in_flight_completed_tool_store::InFlightCompletedToolStore;
use super::in_flight_delegation::InFlightDelegation;
use super::in_flight_delegation_registry::InFlightDelegationRegistry;
use super::in_flight_delegation_tool_call_filter::InFlightDelegationToolCallFilter;
use super::interrupted_assistant_xml_closer::close_open_tags;
use super::superseded_host_task_store::SupersededHostTaskStore;

/// One call closed with its real parked `T` during the scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealTClose {
    pub call_id: String,
    pub tool_name: String,
    pub user_query: Option<String>,
    pub content: String,
}

/// Host React task ids that should cooperatively hand off planned toolCalls
/// then force-finish after placeholders were committed for this user turn (no
/// hard interrupt cancel). Mirrors Java `CommitResult` record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitResult {
    pub superseded_host_task_ids: HashSet<String>,
    pub abandoned_call_ids: HashSet<String>,
    /// Calls closed with the real parked T (not a synthetic placeholder).
    /// The supersede driver queues these so a successor turn already holding
    /// the dangling `A(tool_calls)` can merge the real result before its next
    /// model call.
    pub real_t_closes: Vec<RealTClose>,
}

impl CommitResult {
    pub fn empty() -> Self {
        Self::default()
    }
}

/// A dangling assistant tool_call with no matching tool response yet.
/// Mirrors Java `DanglingCall` record. Package-visible in Java; `pub` here so
/// the service's helpers (used by the Phase 6 `RemoteAgentDelegationRail`) can
/// share it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DanglingCall {
    pub call_id: String,
    pub tool_name: String,
    pub user_query: Option<String>,
    pub host_task_id: Option<String>,
}

/// Process-wide service; all access is via associated functions.
pub struct InFlightPlaceholderService {
    _private: (),
}

impl InFlightPlaceholderService {
    /// Commit synthetic TA pairs for in-flight tool calls using the default
    /// placeholder formatter. Mirrors Java
    /// `commitPlaceholdersForNewUserTurn(ContextEngine, AgentSessionApi, int)`.
    pub async fn commit_placeholders_for_new_user_turn(
        context_engine: &mut ContextEngine,
        session: &AgentSessionApi,
        new_ua_turn_seq: i32,
    ) -> CommitResult {
        Self::commit_placeholders_for_new_user_turn_with_formatter(
            context_engine,
            session,
            new_ua_turn_seq,
            None,
        )
        .await
    }

    /// Commit placeholders with an explicit merge window. A parked real T that
    /// arrives within `grace_ms` is consumed by the placeholder scan instead
    /// of being replaced by a synthetic placeholder.
    pub async fn commit_placeholders_for_new_user_turn_with_grace(
        context_engine: &mut ContextEngine,
        session: &AgentSessionApi,
        new_ua_turn_seq: i32,
        grace_ms: u64,
    ) -> CommitResult {
        Self::commit_placeholders_for_new_user_turn_with_formatter_and_grace(
            context_engine,
            session,
            new_ua_turn_seq,
            None,
            grace_ms,
        )
        .await
    }

    /// Commit synthetic TA pairs for in-flight tool calls with an explicit
    /// placeholder formatter (`None` falls back to the default formatter).
    /// Mirrors Java
    /// `commitPlaceholdersForNewUserTurn(ContextEngine, AgentSessionApi, int, InFlightPlaceholderFormatter)`.
    pub async fn commit_placeholders_for_new_user_turn_with_formatter(
        context_engine: &mut ContextEngine,
        session: &AgentSessionApi,
        new_ua_turn_seq: i32,
        formatter: Option<&dyn InFlightPlaceholderFormatter>,
    ) -> CommitResult {
        Self::commit_placeholders_for_new_user_turn_with_formatter_and_grace(
            context_engine,
            session,
            new_ua_turn_seq,
            formatter,
            0,
        )
        .await
    }

    /// [`Self::commit_placeholders_for_new_user_turn_with_formatter`] carrying
    /// the merge-window grace (milliseconds). `0` preserves the legacy
    /// immediate scan.
    pub async fn commit_placeholders_for_new_user_turn_with_formatter_and_grace(
        context_engine: &mut ContextEngine,
        session: &AgentSessionApi,
        new_ua_turn_seq: i32,
        formatter: Option<&dyn InFlightPlaceholderFormatter>,
        grace_ms: u64,
    ) -> CommitResult {
        // `None` (or a Java `null` formatter) falls back to the default
        // formatter - mirrors Java `InFlightPlaceholderFormatter.DEFAULT`.
        let default_formatter = DefaultInFlightPlaceholderFormatter;
        let resolved_formatter: &dyn InFlightPlaceholderFormatter =
            formatter.unwrap_or(&default_formatter);

        let session_id = session.session_id().to_string();
        // Clone the engine-backed context so we can mutate it (rust's get_context
        // returns an immutable reference). Prefer the shared checkpoint buffer
        // (Java session.state("context")) so mid-loop UA commits from a peer
        // React clone are visible before that peer's finally update_context.
        // Java bails with an empty result when the engine pool has no context
        // (`ContextEngine.getContext` is a plain lookup) — mirror that.
        let Some(mut model_context) = context_engine.get_context(&session_id).cloned() else {
            return CommitResult::empty();
        };
        let pre_hydrate_len = model_context.get_messages().len();
        hydrate_from_shared_checkpoint(&mut model_context);

        let messages: Vec<BaseMessage> = model_context.get_messages().to_vec();
        let dangling_by_call_id = Self::find_dangling_tool_calls(&messages);
        let needing = InFlightDelegationRegistry::list_needing_placeholder(session);
        let scan_msg = format!(
            "[BARGE-PLACEHOLDER-SCAN] sessionId={}, uaTurnSeq={}, msgsPre={}, msgsPost={}, \
             dangling={}, needingPlaceholder={}, hosts={}",
            session_id,
            new_ua_turn_seq,
            pre_hydrate_len,
            messages.len(),
            dangling_by_call_id
                .values()
                .map(|d| format!(
                    "{}:{}@{}",
                    d.call_id,
                    d.tool_name,
                    d.host_task_id.as_deref().unwrap_or("-")
                ))
                .collect::<Vec<_>>()
                .join(","),
            needing
                .iter()
                .map(|d| d.call_id().to_string())
                .collect::<Vec<_>>()
                .join(","),
            dangling_by_call_id
                .values()
                .filter_map(|d| d.host_task_id.as_deref())
                .filter(|h| !h.is_empty())
                .collect::<HashSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join(","),
        );
        Loggers::agent().info(&scan_msg);
        // Also emit via log so RUST_LOG / JNI stderr captures early-barge scans
        // when JUL bridging is incomplete.
        log::info!("{scan_msg}");

        // Merge window: give the old workers a short grace to park their real
        // T before we commit a synthetic placeholder. This is the difference
        // between "the old result arrived just after the barge" (merge it)
        // and "it is still running" (placeholder now, background later).
        if grace_ms > 0 {
            let mut call_ids: HashSet<String> =
                dangling_by_call_id.keys().cloned().collect();
            call_ids.extend(needing.iter().map(|d| d.call_id().to_string()));
            if !call_ids.is_empty() {
                let deadline = std::time::Instant::now()
                    + std::time::Duration::from_millis(grace_ms);
                while std::time::Instant::now() < deadline {
                    if call_ids.iter().all(|call_id| {
                        InFlightCompletedToolStore::get_tool(&session_id, call_id).is_some()
                    }) {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            }
        }
        let mut superseded_hosts: HashSet<String> = HashSet::new();
        let mut abandoned_calls: HashSet<String> = HashSet::new();
        let mut real_t_closes: Vec<RealTClose> = Vec::new();

        // Java calls `listNeedingPlaceholder` once and reuses the snapshot for
        // both the scan log and the loop — reuse `needing` instead of re-querying.
        for delegation in needing {
            if default_registry().is_gated(&session_id, delegation.call_id()) {
                continue;
            }
            if Self::has_tool_response_for_call_id(&messages, delegation.call_id()) {
                InFlightDelegationRegistry::mark_placeholder_committed(
                    session,
                    delegation.call_id(),
                );
                continue;
            }
            // Java skips registry rows whose assistant tool_call row is not
            // dangling in the scanned messages (no synthetic placeholder for a
            // registry-only row).
            let Some(dangling) = dangling_by_call_id.get(delegation.call_id()).cloned() else {
                continue;
            };
            let with_host = Self::ensure_host_task_id(delegation, &dangling);
            if let Some(close) = Self::try_commit_real_tool_result_closing(
                &mut model_context,
                session,
                &session_id,
                &with_host,
                &dangling,
            )
            .await
            {
                real_t_closes.push(close);
                Self::remember_supersede(
                    session,
                    &mut superseded_hosts,
                    &mut abandoned_calls,
                    &with_host,
                    false,
                );
                continue;
            }
            if Self::commit_placeholder(&mut model_context, session, &with_host, resolved_formatter)
                .await
            {
                Self::remember_supersede(
                    session,
                    &mut superseded_hosts,
                    &mut abandoned_calls,
                    &with_host,
                    true,
                );
            } else if let Some(close) = Self::try_commit_real_tool_result_closing(
                &mut model_context,
                session,
                &session_id,
                &with_host,
                &dangling,
            )
            .await
            {
                // A real T parked between the first check and the synthetic
                // claim. Close with the real result instead of synthesizing.
                real_t_closes.push(close);
                Self::remember_supersede(
                    session,
                    &mut superseded_hosts,
                    &mut abandoned_calls,
                    &with_host,
                    false,
                );
            }
        }
        for dangling in dangling_by_call_id.values() {
            if default_registry().is_gated(&session_id, &dangling.call_id) {
                continue;
            }
            let existing = InFlightDelegationRegistry::get(session, &dangling.call_id);
            if let Some(ref e) = existing {
                if e.is_placeholder_committed() {
                    continue;
                }
            }
            if Self::has_tool_response_for_call_id(&messages, &dangling.call_id) {
                continue;
            }
            let delegation = match &existing {
                Some(e) => Self::ensure_host_task_id(e.clone(), dangling),
                // Java: `isUsableHostTaskId(dangling.hostTaskId()) ? it : null`.
                None => InFlightDelegation::builder()
                    .call_id(dangling.call_id.clone())
                    .tool_name(dangling.tool_name.clone())
                    .user_query(dangling.user_query.clone())
                    .host_task_id(
                        dangling
                            .host_task_id
                            .clone()
                            .filter(|s| !s.trim().is_empty()),
                    )
                    .ua_turn_seq(new_ua_turn_seq)
                    .placeholder_committed(false)
                    .build()
                    .expect("dangling call yields a valid delegation"),
            };
            if let Some(close) = Self::try_commit_real_tool_result_closing(
                &mut model_context,
                session,
                &session_id,
                &delegation,
                dangling,
            )
            .await
            {
                real_t_closes.push(close);
                Self::remember_supersede(
                    session,
                    &mut superseded_hosts,
                    &mut abandoned_calls,
                    &delegation,
                    false,
                );
                continue;
            }
            // Java: `existing == null || !isUsableHostTaskId(existing.getHostTaskId())`.
            match &existing {
                None => InFlightDelegationRegistry::register(session, delegation.clone()),
                Some(e) if !InFlightDelegation::is_usable_host_task_id(e.host_task_id()) => {
                    InFlightDelegationRegistry::register(session, delegation.clone());
                }
                _ => {}
            }
            if Self::commit_placeholder(
                &mut model_context,
                session,
                &delegation,
                resolved_formatter,
            )
            .await
            {
                Self::remember_supersede(
                    session,
                    &mut superseded_hosts,
                    &mut abandoned_calls,
                    &delegation,
                    true,
                );
            } else if let Some(close) = Self::try_commit_real_tool_result_closing(
                &mut model_context,
                session,
                &session_id,
                &delegation,
                dangling,
            )
            .await
            {
                real_t_closes.push(close);
                Self::remember_supersede(
                    session,
                    &mut superseded_hosts,
                    &mut abandoned_calls,
                    &delegation,
                    false,
                );
            }
        }

        // Do not supersede a host that still has WAITING gated toolCalls (same-callId park).
        superseded_hosts.retain(|host_task_id| {
            !default_registry().has_waiting_for_host(&session_id, host_task_id)
        });

        for host_task_id in &superseded_hosts {
            SupersededHostTaskStore::mark(
                session,
                Some(host_task_id),
                Some(&abandoned_calls.iter().cloned().collect::<Vec<_>>()),
            );
        }
        if superseded_hosts.is_empty() && !abandoned_calls.is_empty() {
            SupersededHostTaskStore::mark(
                session,
                None,
                Some(&abandoned_calls.iter().cloned().collect::<Vec<_>>()),
            );
        }

        // Flush the mutated context back to the engine.
        context_engine.update_context(&session_id, model_context);

        CommitResult {
            superseded_host_task_ids: superseded_hosts,
            abandoned_call_ids: abandoned_calls,
            real_t_closes,
        }
    }

    fn remember_supersede(
        session: &AgentSessionApi,
        superseded_hosts: &mut HashSet<String>,
        abandoned_calls: &mut HashSet<String>,
        delegation: &InFlightDelegation,
        abandon_call: bool,
    ) {
        let call_id = delegation.call_id();
        // Java `!callId.isBlank()` — a trim-based blank test, not a plain
        // empty-string test.
        if !call_id.trim().is_empty() && default_registry().is_gated(session.session_id(), call_id) {
            return;
        }
        // Real-T close must not mark abandoned: otherwise ReactLoop republishes staging as U*.
        if abandon_call && !call_id.trim().is_empty() {
            abandoned_calls.insert(call_id.to_string());
        }
        if let Some(host_task_id) = delegation.host_task_id() {
            // Java adds the raw host task id (`isUsableHostTaskId` only rejects
            // blank values, it does not trim) and passes it raw to
            // `hasWaitingForHost`.
            if !host_task_id.trim().is_empty()
                && !default_registry().has_waiting_for_host(session.session_id(), host_task_id)
            {
                superseded_hosts.insert(host_task_id.to_string());
            }
        }
    }

    /// T already finished (UA-staged) but not yet in the shared buffer: commit
    /// real T + partial A. Returns `true` when a real closing was written
    /// (caller must not synthesize in-flight T*A*). Mirrors Java
    /// `tryCommitRealToolResultClosing`.
    ///
    /// Deliberately does NOT publish a background completion. Gold
    /// `InFlightLocalToolInterruptRail.afterToolCall` only reaches
    /// `dispatchBackgroundCompletion` when `hadPlaceholder` is true; when the
    /// tool finished *before* any barge placeholder it stashes the real T into
    /// `InFlightCompletedToolStore`, calls `complete()`, and returns silently.
    /// This branch is exactly that case (a placeholder was never committed for
    /// this callId — otherwise we would be in `commit_placeholder`), so the
    /// real T lands in the shared buffer as history and nothing is published.
    /// Publishing here produced an A2A artifact owned by a host that the same
    /// scan had just superseded, which the SA then attributed to the *next*
    /// turn's call — one turn's POI list bleeding into another's stream.
    async fn try_commit_real_tool_result_closing(
        model_context: &mut ModelContext,
        _session: &AgentSessionApi,
        session_id: &str,
        delegation: &InFlightDelegation,
        dangling: &DanglingCall,
    ) -> Option<RealTClose> {
        let call_id = delegation.call_id();
        // Java only null-checks (`delegation == null || delegation.getCallId()
        // == null`): an empty call id still proceeds (and simply misses the
        // completed-tool store lookup). `take_tool` is atomic with the
        // synthetic claim, so a result parked between the scan's two checks is
        // consumed exactly once.
        let Some(real_t) = InFlightCompletedToolStore::take_tool(session_id, call_id) else {
            return None;
        };
        // Java: delegation host -> dangling host -> null (unusable). A blank
        // task id is passed as "" so stamping skips TASK_REF (Java passes null
        // and `MessageStamper.stamp` returns the messages unchanged). Java
        // keeps the raw (possibly untrimmed) id — `isUsableHostTaskId` only
        // rejects blanks, it does not trim the value.
        let mut host_task_id = delegation
            .host_task_id()
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty());
        if host_task_id.is_none() {
            host_task_id = dangling
                .host_task_id
                .clone()
                .filter(|s| !s.trim().is_empty());
        }
        let host_task_id = host_task_id.unwrap_or_default();
        let partial_a =
            InFlightCompletedToolStore::get_partial_assistant(session_id, &host_task_id);
        let closed_partial_a = close_open_tags(&partial_a);
        let closing_a = BaseMessage {
            role: "assistant".to_string(),
            content: Value::String(closed_partial_a.clone()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        };
        commit_ta_pair(
            model_context,
            &[real_t.clone()],
            &closing_a,
            &host_task_id,
            0,
        )
        .await;
        InFlightDelegationRegistry::complete(_session, call_id);
        // Java logs the raw (possibly null) host task id — an unusable id
        // prints as "null".
        let host_task_id_log = if host_task_id.is_empty() {
            "null".to_string()
        } else {
            host_task_id.clone()
        };
        Loggers::agent().info(&format!(
            "[BARGE-REAL-T] callId={}, toolName={}, hostTaskId={}, \
             T:toolCallId={},content={}, partialALen={}, closedPartialALen={}, \
             rail=real_t_ready",
            call_id,
            delegation.tool_name(),
            host_task_id_log,
            call_id,
            Self::one_line(&real_t.content_str()),
            partial_a.len(),
            closed_partial_a.len(),
        ));
        Some(RealTClose {
            call_id: call_id.to_string(),
            tool_name: delegation.tool_name().to_string(),
            user_query: delegation.user_query().map(str::to_string),
            content: real_t.content_str(),
        })
    }

    fn ensure_host_task_id(
        delegation: InFlightDelegation,
        dangling: &DanglingCall,
    ) -> InFlightDelegation {
        if InFlightDelegation::is_usable_host_task_id(delegation.host_task_id()) {
            return delegation;
        }
        if dangling
            .host_task_id
            .as_deref()
            .map(|s| s.trim().is_empty())
            .unwrap_or(true)
        {
            return delegation;
        }
        InFlightDelegation::builder()
            .call_id(delegation.call_id().to_string())
            .tool_name(delegation.tool_name().to_string())
            .user_query(delegation.user_query().map(|s| s.to_string()))
            .host_task_id(dangling.host_task_id.clone())
            .ua_turn_seq(delegation.ua_turn_seq())
            .placeholder_committed(delegation.is_placeholder_committed())
            .build()
            .expect("ensure_host_task_id preserves a valid delegation")
    }

    /// Commit a synthetic T/A pair for `delegation`.
    ///
    /// Returns `false` without writing anything when a real result is already
    /// parked or the call was closed by another scan; the caller then retries
    /// the real-T close. This claim is atomic with
    /// [`InFlightCompletedToolStore::put_tool`], so a worker result can never
    /// slip between the store check and the synthetic commit.
    async fn commit_placeholder(
        model_context: &mut ModelContext,
        session: &AgentSessionApi,
        delegation: &InFlightDelegation,
        formatter: &dyn InFlightPlaceholderFormatter,
    ) -> bool {
        let call_id = delegation.call_id().to_string();
        if !InFlightCompletedToolStore::claim_synthetic_close(session.session_id(), &call_id) {
            return false;
        }
        let tool_name = delegation.tool_name().to_string();
        // Java nulls an unusable host task id (MessageStamper then skips
        // TASK_REF); "" has the same skip effect in rust stamping. The raw
        // value is kept — Java only tests blankness, it does not trim.
        let host_task_id = delegation
            .host_task_id()
            .map(|s| s.to_string())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_default();

        let mut metadata = Map::new();
        metadata.insert(
            InFlightDelegationKeys::METADATA_SYNTHETIC.to_string(),
            Value::Bool(true),
        );
        metadata.insert(
            InFlightDelegationKeys::METADATA_IN_FLIGHT.to_string(),
            Value::Bool(true),
        );
        metadata.insert(
            InFlightDelegationKeys::METADATA_DELEGATION_STATUS.to_string(),
            Value::String(InFlightDelegationKeys::METADATA_DELEGATION_STATUS_EXECUTING.to_string()),
        );
        metadata.insert(
            InFlightDelegationKeys::METADATA_TOOL_NAME.to_string(),
            Value::String(tool_name.clone()),
        );

        let content = formatter.format(Some(&tool_name), delegation.user_query());
        let synthetic_t = BaseMessage {
            role: "tool".to_string(),
            content: Value::String(content.tool_message_content.clone()),
            name: None,
            tool_call_id: Some(call_id.clone()),
            tool_calls: None,
            reasoning_content: None,
            metadata: Some(Value::Object(metadata)),
        };
        let mut assistant_metadata = Map::new();
        assistant_metadata.insert(
            InFlightDelegationKeys::METADATA_SYNTHETIC.to_string(),
            Value::Bool(true),
        );
        assistant_metadata.insert(
            InFlightDelegationKeys::METADATA_IN_FLIGHT.to_string(),
            Value::Bool(true),
        );
        let synthetic_a = BaseMessage {
            role: "assistant".to_string(),
            content: Value::String(content.assistant_message_content.clone()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: Some(Value::Object(assistant_metadata)),
        };

        commit_ta_pair(
            model_context,
            &[synthetic_t],
            &synthetic_a,
            &host_task_id,
            0,
        )
        .await;
        InFlightDelegationRegistry::mark_placeholder_committed(session, &call_id);
        let t_content = Self::one_line(&content.tool_message_content);
        let a_content = Self::one_line(&content.assistant_message_content);
        // Java logs the raw (possibly null) host task id — an unusable id
        // prints as "null".
        let host_task_id_log = if host_task_id.is_empty() {
            "null".to_string()
        } else {
            host_task_id
        };
        Loggers::agent().info(&format!(
            "[BARGE-PLACEHOLDER] callId={}, toolName={}, hostTaskId={}, \
             T:toolCallId={},content={},rail=in_flight_t, \
             A:{},rail=in_flight_a",
            call_id, tool_name, host_task_id_log, call_id, t_content, a_content
        ));
        true
    }

    fn one_line(text: &str) -> String {
        text.replace('\r', " ")
            .replace('\n', " ")
            .trim()
            .to_string()
    }

    fn has_tool_response_for_call_id(messages: &[BaseMessage], call_id: &str) -> bool {
        // Java only null-checks `callId` (and `messages`): an empty call id
        // still scans for a matching (empty-id) tool message.
        for message in messages {
            if message.role == "tool" {
                if let Some(tc_id) = message.tool_call_id.as_deref() {
                    if tc_id == call_id {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Scan the conversation for assistant tool_calls that have not yet
    /// received a tool response. Mirrors package-private Java
    /// `findDanglingToolCalls`.
    pub fn find_dangling_tool_calls(messages: &[BaseMessage]) -> HashMap<String, DanglingCall> {
        let mut pending: HashMap<String, DanglingCall> = HashMap::new();
        for message in messages {
            if message.role == "assistant" {
                if let Some(tool_calls) = message.tool_calls.as_ref() {
                    let host_task_id = Self::task_ref_of(message);
                    for tool_call in tool_calls {
                        // Java skips only `toolCall.getId() == null`; a blank
                        // id is collected (and later removed by a matching
                        // blank tool message, like any other id).
                        let Some(id) = tool_call.id.as_deref() else {
                            continue;
                        };
                        let query = InFlightDelegationToolCallFilter::extract_query_from_tool_args(
                            &tool_call.arguments,
                        );
                        pending.insert(
                            id.to_string(),
                            DanglingCall {
                                call_id: id.to_string(),
                                tool_name: tool_call.name.clone(),
                                user_query: query,
                                host_task_id: host_task_id.clone(),
                            },
                        );
                    }
                }
            }
            if message.role == "tool" {
                // Java removes for any non-null `toolCallId` (blank ids
                // included).
                if let Some(tc_id) = message.tool_call_id.as_deref() {
                    pending.remove(tc_id);
                }
            }
        }
        pending
    }

    fn task_ref_of(assistant_message: &BaseMessage) -> Option<String> {
        let metadata = assistant_message.metadata.as_ref()?.as_object()?;
        let raw = metadata.get(MessageMetadataKeys::TASK_REF_KEY)?;
        let task_ref = match raw {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        // Java returns the raw (non-trimmed) non-blank value.
        if task_ref.trim().is_empty() {
            None
        } else {
            Some(task_ref)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::context_engine_config::ContextEngineConfig;
    use crate::models::tool_call::ToolCall;
    use crate::session::agent_session::AgentSessionApi;
    use serde_json::Value;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn unique(label: &str) -> String {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        format!("{}-{}", label, COUNTER.fetch_add(1, Ordering::SeqCst))
    }

    fn fresh_session() -> AgentSessionApi {
        AgentSessionApi::with_id(Some(&unique("sid")))
    }

    fn assistant_with_call(
        call_id: &str,
        tool_name: &str,
        args: &str,
        task_ref: Option<&str>,
    ) -> BaseMessage {
        let tc = ToolCall {
            id: Some(call_id.to_string()),
            type_: "function".to_string(),
            name: tool_name.to_string(),
            arguments: args.to_string(),
            index: None,
        };
        let metadata = task_ref.map(|t| {
            let mut m = Map::new();
            m.insert(
                MessageMetadataKeys::TASK_REF_KEY.to_string(),
                Value::String(t.to_string()),
            );
            Value::Object(m)
        });
        BaseMessage {
            role: "assistant".to_string(),
            content: Value::Null,
            name: None,
            tool_call_id: None,
            tool_calls: Some(vec![tc]),
            reasoning_content: None,
            metadata,
        }
    }

    fn tool_response(call_id: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: Some(call_id.to_string()),
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn find_dangling_collects_open_assistant_tool_calls() {
        let msgs = vec![assistant_with_call(
            "c1",
            "navi_search",
            r#"{"query":"x"}"#,
            Some("host-1"),
        )];
        let dangling = InFlightPlaceholderService::find_dangling_tool_calls(&msgs);
        assert_eq!(dangling.len(), 1);
        let d = dangling.get("c1").expect("present");
        assert_eq!(d.call_id, "c1");
        assert_eq!(d.tool_name, "navi_search");
        assert_eq!(d.user_query.as_deref(), Some("x"));
        assert_eq!(d.host_task_id.as_deref(), Some("host-1"));
    }

    #[test]
    fn find_dangling_removes_resolved_calls() {
        let msgs = vec![
            assistant_with_call("c1", "navi_search", r#"{"query":"x"}"#, None),
            tool_response("c1", "done"),
        ];
        let dangling = InFlightPlaceholderService::find_dangling_tool_calls(&msgs);
        assert!(dangling.is_empty());
    }

    #[test]
    fn find_dangling_keeps_blank_ids_like_java() {
        // Java skips only null tool-call ids (`toolCall.getId() == null`);
        // a blank id is collected and removed again by a matching blank tool
        // response, exactly like any other id.
        let msgs = vec![assistant_with_call(
            "",
            "navi_search",
            r#"{"query":"x"}"#,
            None,
        )];
        let dangling = InFlightPlaceholderService::find_dangling_tool_calls(&msgs);
        assert!(dangling.contains_key(""));
        let msgs = vec![
            assistant_with_call("", "navi_search", r#"{"query":"x"}"#, None),
            tool_response("", "done"),
        ];
        assert!(InFlightPlaceholderService::find_dangling_tool_calls(&msgs).is_empty());
    }

    #[test]
    fn has_tool_response_for_call_id_detects_tool_message() {
        let msgs = vec![tool_response("c1", "r")];
        assert!(InFlightPlaceholderService::has_tool_response_for_call_id(
            &msgs, "c1"
        ));
        assert!(!InFlightPlaceholderService::has_tool_response_for_call_id(
            &msgs, "c2"
        ));
        assert!(!InFlightPlaceholderService::has_tool_response_for_call_id(
            &msgs, ""
        ));
    }

    #[test]
    fn commit_result_empty_is_empty() {
        let r = CommitResult::empty();
        assert!(r.superseded_host_task_ids.is_empty());
        assert!(r.abandoned_call_ids.is_empty());
    }

    #[test]
    fn one_line_collapses_newlines() {
        // Java replace('\r',' ').replace('\n',' ') does not collapse the double
        // space produced by "\r\n"; trim only strips the ends.
        assert_eq!(InFlightPlaceholderService::one_line("a\nb\r\nc"), "a b  c");
        assert_eq!(InFlightPlaceholderService::one_line("  hi  "), "hi");
    }

    #[test]
    fn hydrate_does_not_clobber_engine_dangling_with_stale_checkpoint() {
        use crate::duplexagent::ua::session_shared_context_buffer;

        let sid = unique("hydrate-sid");
        session_shared_context_buffer::clear_session(&sid);

        let call_id = unique("call");
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let mut engine_ctx = engine.create_context(&sid);
        engine_ctx.set_messages(vec![
            BaseMessage {
                role: "user".to_string(),
                content: Value::String("导航去陆家嘴".to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            assistant_with_call(
                &call_id,
                "navi-agent",
                r#"{"subtask":"导航去陆家嘴"}"#,
                Some("host-u1"),
            ),
        ]);

        // Stale checkpoint: user-only, no dangling tool_calls.
        session_shared_context_buffer::persist_messages(
            &sid,
            "default_context_id",
            vec![BaseMessage {
                role: "user".to_string(),
                content: Value::String("导航去陆家嘴".to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            }],
        );

        hydrate_from_shared_checkpoint(&mut engine_ctx);
        let dangling =
            InFlightPlaceholderService::find_dangling_tool_calls(engine_ctx.get_messages());
        assert!(
            dangling.contains_key(&call_id),
            "engine dangling must survive stale checkpoint hydrate"
        );

        session_shared_context_buffer::clear_session(&sid);
    }

    #[tokio::test]
    async fn commit_placeholders_missing_engine_context_returns_empty() {
        // Java parity: `ContextEngine.getContext` is a plain pool lookup; a
        // missing context yields `CommitResult.empty()` and no context is
        // created (Java `commitPlaceholdersForNewUserTurn` bails on null).
        let session = fresh_session();
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let result = InFlightPlaceholderService::commit_placeholders_for_new_user_turn(
            &mut engine,
            &session,
            1,
        )
        .await;
        assert_eq!(result, CommitResult::empty());
        assert!(engine.get_context(session.session_id()).is_none());
    }

    #[tokio::test]
    async fn commit_placeholders_hydrates_shared_checkpoint_when_engine_stale() {
        use crate::duplexagent::ua::session_shared_context_buffer;
        use crate::duplexagent::ua::{
            is_checkpoint_persist_enabled, set_checkpoint_persist_enabled,
        };

        let was = is_checkpoint_persist_enabled();
        set_checkpoint_persist_enabled(true);
        let session = fresh_session();
        let sid = session.session_id().to_string();
        session_shared_context_buffer::clear_session(&sid);

        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        // Stale engine context: user only (no assistant tool_calls).
        let mut stale = engine.create_context(&sid);
        stale
            .add_messages(vec![BaseMessage {
                role: "user".to_string(),
                content: Value::String("导航去陆家嘴".to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            }])
            .await;
        engine.update_context(&sid, stale);

        let call_id = unique("call");
        session_shared_context_buffer::persist_messages(
            &sid,
            "default_context_id",
            vec![
                BaseMessage {
                    role: "user".to_string(),
                    content: Value::String("导航去陆家嘴".to_string()),
                    name: None,
                    tool_call_id: None,
                    tool_calls: None,
                    reasoning_content: None,
                    metadata: None,
                },
                assistant_with_call(
                    &call_id,
                    "navi-agent",
                    r#"{"subtask":"导航去陆家嘴"}"#,
                    Some("host-u1"),
                ),
            ],
        );

        let result = InFlightPlaceholderService::commit_placeholders_for_new_user_turn(
            &mut engine,
            &session,
            1,
        )
        .await;
        assert!(
            result.superseded_host_task_ids.contains("host-u1"),
            "expected host-u1 superseded after hydrate, got {:?}",
            result.superseded_host_task_ids
        );
        assert!(result.abandoned_call_ids.contains(&call_id));

        session_shared_context_buffer::clear_session(&sid);
        set_checkpoint_persist_enabled(was);
    }

    #[tokio::test]
    async fn commit_placeholders_synthesizes_for_dangling_call() {
        let session = fresh_session();
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        // Seed a context with an assistant tool_call that has no tool response.
        let mut mc = engine.create_context(session.session_id());
        let call_id = unique("call");
        mc.add_messages(vec![assistant_with_call(
            &call_id,
            "navi_search",
            r#"{"query":"去哪"}"#,
            None,
        )])
        .await;
        engine.update_context(session.session_id(), mc);

        let result = InFlightPlaceholderService::commit_placeholders_for_new_user_turn(
            &mut engine,
            &session,
            1,
        )
        .await;
        // A dangling call with a blank host_task_id is not superseded (placeholder
        // host id is excluded), so no superseded hosts; the call is marked committed.
        assert!(InFlightDelegationRegistry::had_placeholder(
            &session, &call_id
        ));
        let _ = result;
    }

    #[tokio::test]
    async fn commit_placeholders_skips_when_tool_response_exists() {
        let session = fresh_session();
        // Same session-id collision with `in_flight_delegation_registry` tests
        // as in `commit_placeholders_missing_engine_context_creates_and_scans`;
        // a stale peer registration must not extend `needingPlaceholder`.
        InFlightDelegationRegistry::clear_live_session(session.session_id());
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let mut mc = engine.create_context(session.session_id());
        let call_id = unique("call");
        mc.add_messages(vec![
            assistant_with_call(&call_id, "navi_search", r#"{"query":"x"}"#, None),
            tool_response(&call_id, "done"),
        ])
        .await;
        engine.update_context(session.session_id(), mc);

        InFlightDelegationRegistry::register(
            &session,
            InFlightDelegation::builder()
                .call_id(call_id.clone())
                .tool_name("navi_search".to_string())
                .host_task_id(Some("host-1".to_string()))
                .build()
                .expect("valid"),
        );
        let result = InFlightPlaceholderService::commit_placeholders_for_new_user_turn(
            &mut engine,
            &session,
            1,
        )
        .await;
        // Already answered: no synthetic placeholder is committed, no host
        // supersede. Java marks the delegation placeholder-committed to short-
        // circuit the loop, but no synthetic T/A is appended.
        assert!(result.superseded_host_task_ids.is_empty());
        // No synthetic messages were appended (only the seeded 2 remain).
        let after = engine
            .get_context(session.session_id())
            .map(|c| c.get_messages().len())
            .unwrap_or(0);
        assert_eq!(after, 2);
    }

    /// Barge scan closing a call with an already-finished real T must NOT
    /// publish a background completion.
    ///
    /// Gold `InFlightLocalToolInterruptRail.afterToolCall` gates
    /// `dispatchBackgroundCompletion` behind `hadPlaceholder`; when the tool
    /// finished before any placeholder was committed it stashes the real T and
    /// returns silently. This branch is that case, so the real T becomes shared
    /// history (T/A pair) and nothing is emitted to the SA.
    ///
    /// Publishing here made the payload carry a `host_task_id` that this very
    /// scan had just superseded, so the SA attributed the artifact to the *next*
    /// turn's tool call — turn-1's POI list bled into turn-2's A2A stream and
    /// turn-1's delegation never reached a terminal state.
    #[tokio::test]
    async fn barge_real_t_close_does_not_publish_background_completion() {
        use crate::duplexagent::delegation::in_flight_completed_tool_store::InFlightCompletedToolStore;

        let session = fresh_session();
        let sid = session.session_id().to_string();
        InFlightDelegationRegistry::clear_live_session(&sid);
        InFlightCompletedToolStore::clear_session(&sid);

        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let mut mc = engine.create_context(&sid);
        let call_id = unique("call");
        // Dangling assistant tool_call owned by host-1, no tool response yet.
        mc.add_messages(vec![assistant_with_call(
            &call_id,
            "poi_search",
            r#"{"query":"陆家嘴"}"#,
            Some("host-1"),
        )])
        .await;
        engine.update_context(&sid, mc);

        // The tool finished before the barge landed: its real T is staged but
        // was never flushed into the shared buffer, and no placeholder exists.
        InFlightCompletedToolStore::put_tool(&sid, tool_response(&call_id, "陆家嘴 POI 列表"));
        assert!(!InFlightDelegationRegistry::had_placeholder(
            &session, &call_id
        ));

        let result = InFlightPlaceholderService::commit_placeholders_for_new_user_turn(
            &mut engine,
            &session,
            1,
        )
        .await;

        // Real-T branch ran: the staged T was consumed and committed as history.
        assert!(
            InFlightCompletedToolStore::get_tool(&sid, &call_id).is_none(),
            "real T should have been consumed by the real-T closing branch"
        );
        assert_eq!(result.real_t_closes.len(), 1, "{result:?}");
        assert_eq!(result.real_t_closes[0].call_id, call_id);
        assert_eq!(result.real_t_closes[0].tool_name, "poi_search");
        assert_eq!(result.real_t_closes[0].content, "陆家嘴 POI 列表");
        let messages = engine
            .get_context(&sid)
            .map(|c| c.get_messages().to_vec())
            .unwrap_or_default();
        assert!(
            messages
                .iter()
                .any(|m| m.role == "tool" && m.tool_call_id.as_deref() == Some(call_id.as_str())),
            "real T must land in the shared buffer as history, got roles {:?}",
            messages.iter().map(|m| m.role.as_str()).collect::<Vec<_>>()
        );

        // Java `rememberSupersede(..., false)`: the host is superseded but the
        // callId is NOT abandoned, so `publishStagingAsBackgroundCompletion`
        // later skips it too (its gate is abandoned || hadPlaceholder).
        assert!(
            result.superseded_host_task_ids.contains("host-1"),
            "host-1 must be superseded, got {:?}",
            result.superseded_host_task_ids
        );
        assert!(
            !result.abandoned_call_ids.contains(&call_id),
            "real-T close must not mark the call abandoned (would trigger a U* republish)"
        );
        assert!(
            !InFlightDelegationRegistry::had_placeholder(&session, &call_id),
            "no synthetic placeholder may be committed on the real-T branch"
        );

        InFlightCompletedToolStore::clear_session(&sid);
    }

    /// The *registered-delegation* loop also has a real-T branch. Java parity
    /// note: after that branch calls `complete()` the registry row is gone, so
    /// the second (dangling) loop sees `existing == null` and commits a
    /// placeholder for the same callId — Java's
    /// `InFlightPlaceholderService` does exactly the same (its loop-2 skip is
    /// `existing != null && existing.isPlaceholderCommitted()`). This test pins
    /// that two-loop interaction so a future refactor cannot silently turn it
    /// into a background publish.
    #[tokio::test]
    async fn barge_real_t_close_registered_delegation_matches_java_two_loop_flow() {
        use crate::duplexagent::delegation::in_flight_completed_tool_store::InFlightCompletedToolStore;

        let session = fresh_session();
        let sid = session.session_id().to_string();
        InFlightDelegationRegistry::clear_live_session(&sid);
        InFlightCompletedToolStore::clear_session(&sid);

        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let mut mc = engine.create_context(&sid);
        let call_id = unique("call");
        mc.add_messages(vec![assistant_with_call(
            &call_id,
            "poi_search",
            r#"{"query":"陆家嘴"}"#,
            Some("host-1"),
        )])
        .await;
        engine.update_context(&sid, mc);

        // Pre-registered (not yet placeholder-committed) delegation → the first
        // loop handles this callId.
        InFlightDelegationRegistry::register(
            &session,
            InFlightDelegation::builder()
                .call_id(call_id.clone())
                .tool_name("poi_search".to_string())
                .host_task_id(Some("host-1".to_string()))
                .build()
                .expect("valid"),
        );
        InFlightCompletedToolStore::put_tool(&sid, tool_response(&call_id, "陆家嘴 POI 列表"));

        let result = InFlightPlaceholderService::commit_placeholders_for_new_user_turn(
            &mut engine,
            &session,
            1,
        )
        .await;

        // Loop 1's real-T branch ran: the staged T was consumed and committed.
        assert!(
            InFlightCompletedToolStore::get_tool(&sid, &call_id).is_none(),
            "real T should have been consumed by the real-T closing branch"
        );
        assert_eq!(result.real_t_closes.len(), 1, "{result:?}");
        assert_eq!(result.real_t_closes[0].call_id, call_id);
        assert_eq!(result.real_t_closes[0].tool_name, "poi_search");
        assert_eq!(result.real_t_closes[0].content, "陆家嘴 POI 列表");
        let messages = engine
            .get_context(&sid)
            .map(|c| c.get_messages().to_vec())
            .unwrap_or_default();
        assert!(
            messages
                .iter()
                .any(|m| m.role == "tool" && m.tool_call_id.as_deref() == Some(call_id.as_str())),
            "real T must land in the shared buffer as history"
        );
        assert!(
            result.superseded_host_task_ids.contains("host-1"),
            "host-1 must be superseded, got {:?}",
            result.superseded_host_task_ids
        );

        InFlightCompletedToolStore::clear_session(&sid);
    }
}
