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
use crate::context_engine::engine::ContextEngine;
use crate::context_engine::context::ModelContext;
use crate::duplexagent::schema::gated::default_registry;
use crate::duplexagent::schema::synthetic_ta_content::{
    DefaultInFlightPlaceholderFormatter, InFlightPlaceholderFormatter,
};
use crate::duplexagent::schema::keys::{InFlightDelegationKeys, MessageMetadataKeys};
use crate::duplexagent::ua::ua_commit_helper::commit_ta_pair;
use crate::foundation::llm::message::BaseMessage;
use crate::session::agent_session::AgentSessionApi;

use super::in_flight_completed_tool_store::InFlightCompletedToolStore;
use super::in_flight_delegation::InFlightDelegation;
use super::in_flight_delegation_registry::InFlightDelegationRegistry;
use super::in_flight_delegation_tool_call_filter::InFlightDelegationToolCallFilter;
use super::interrupted_assistant_xml_closer::close_open_tags;
use super::superseded_host_task_store::SupersededHostTaskStore;

/// Host React task ids that should cooperatively hand off planned toolCalls
/// then force-finish after placeholders were committed for this user turn (no
/// hard interrupt cancel). Mirrors Java `CommitResult` record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitResult {
    pub superseded_host_task_ids: HashSet<String>,
    pub abandoned_call_ids: HashSet<String>,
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
        // `None` (or a Java `null` formatter) falls back to the default
        // formatter - mirrors Java `InFlightPlaceholderFormatter.DEFAULT`.
        let default_formatter = DefaultInFlightPlaceholderFormatter;
        let resolved_formatter: &dyn InFlightPlaceholderFormatter =
            formatter.unwrap_or(&default_formatter);

        let session_id = session.session_id().to_string();
        // Clone the engine-backed context so we can mutate it (rust's get_context
        // returns an immutable reference). Writes are flushed once via
        // update_context after all commits land.
        let mut model_context = match context_engine.get_context(&session_id).cloned() {
            Some(mc) => mc,
            None => return CommitResult::empty(),
        };

        let messages: Vec<BaseMessage> = model_context.get_messages().to_vec();
        let dangling_by_call_id = Self::find_dangling_tool_calls(&messages);
        let mut superseded_hosts: HashSet<String> = HashSet::new();
        let mut abandoned_calls: HashSet<String> = HashSet::new();

        for delegation in InFlightDelegationRegistry::list_needing_placeholder(session) {
            if default_registry().is_gated(&session_id, delegation.call_id()) {
                continue;
            }
            if Self::has_tool_response_for_call_id(&messages, delegation.call_id()) {
                InFlightDelegationRegistry::mark_placeholder_committed(session, delegation.call_id());
                continue;
            }
            let Some(dangling) = dangling_by_call_id.get(delegation.call_id()).cloned() else {
                continue;
            };
            let with_host = Self::ensure_host_task_id(delegation, &dangling);
            if Self::try_commit_real_tool_result_closing(
                &mut model_context,
                session,
                &session_id,
                &with_host,
                &dangling,
            )
            .await
            {
                Self::remember_supersede(session, &mut superseded_hosts, &mut abandoned_calls, &with_host, false);
                continue;
            }
            Self::commit_placeholder(&mut model_context, session, &with_host, resolved_formatter).await;
            Self::remember_supersede(session, &mut superseded_hosts, &mut abandoned_calls, &with_host, true);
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
                None => InFlightDelegation::builder()
                    .call_id(dangling.call_id.clone())
                    .tool_name(dangling.tool_name.clone())
                    .user_query(dangling.user_query.clone())
                    .host_task_id(dangling.host_task_id.clone())
                    .ua_turn_seq(new_ua_turn_seq)
                    .placeholder_committed(false)
                    .build()
                    .expect("dangling call yields a valid delegation"),
            };
            if Self::try_commit_real_tool_result_closing(
                &mut model_context,
                session,
                &session_id,
                &delegation,
                dangling,
            )
            .await
            {
                Self::remember_supersede(session, &mut superseded_hosts, &mut abandoned_calls, &delegation, false);
                continue;
            }
            match &existing {
                None => InFlightDelegationRegistry::register(session, delegation.clone()),
                Some(e) if e.host_task_id().map(|s| s.trim().is_empty()).unwrap_or(true) => {
                    InFlightDelegationRegistry::register(session, delegation.clone());
                }
                _ => {}
            }
            Self::commit_placeholder(&mut model_context, session, &delegation, resolved_formatter).await;
            Self::remember_supersede(session, &mut superseded_hosts, &mut abandoned_calls, &delegation, true);
        }

        // Do not supersede a host that still has WAITING gated toolCalls (same-callId park).
        superseded_hosts.retain(|host_task_id| {
            !default_registry().has_waiting_for_host(&session_id, host_task_id)
        });

        for host_task_id in &superseded_hosts {
            SupersededHostTaskStore::mark(session, Some(host_task_id), Some(&abandoned_calls.iter().cloned().collect::<Vec<_>>()));
        }
        if superseded_hosts.is_empty() && !abandoned_calls.is_empty() {
            SupersededHostTaskStore::mark(session, None, Some(&abandoned_calls.iter().cloned().collect::<Vec<_>>()));
        }

        // Flush the mutated context back to the engine.
        context_engine.update_context(&session_id, model_context);

        CommitResult {
            superseded_host_task_ids: superseded_hosts,
            abandoned_call_ids: abandoned_calls,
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
        if !call_id.is_empty()
            && default_registry().is_gated(session.session_id(), call_id)
        {
            return;
        }
        // Real-T close must not mark abandoned: otherwise ReactLoop republishes staging as U*.
        if abandon_call && !call_id.is_empty() {
            abandoned_calls.insert(call_id.to_string());
        }
        if let Some(host_task_id) = delegation.host_task_id() {
            let host_task_id = host_task_id.trim();
            if !host_task_id.is_empty()
                && host_task_id != "in-flight-placeholder"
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
    async fn try_commit_real_tool_result_closing(
        model_context: &mut ModelContext,
        _session: &AgentSessionApi,
        session_id: &str,
        delegation: &InFlightDelegation,
        dangling: &DanglingCall,
    ) -> bool {
        let call_id = delegation.call_id();
        if call_id.is_empty() {
            return false;
        }
        let Some(real_t) = InFlightCompletedToolStore::get_tool(session_id, call_id) else {
            return false;
        };
        let mut host_task_id = delegation.host_task_id().map(|s| s.to_string());
        if host_task_id.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true) {
            host_task_id = dangling.host_task_id.clone();
        }
        if host_task_id.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true) {
            host_task_id = Some("in-flight-placeholder".to_string());
        }
        let host_task_id = host_task_id.unwrap_or_default();
        let partial_a = InFlightCompletedToolStore::get_partial_assistant(session_id, &host_task_id);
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
        commit_ta_pair(model_context, &[real_t.clone()], &closing_a, &host_task_id, 0).await;
        InFlightCompletedToolStore::remove_tool(session_id, call_id);
        InFlightDelegationRegistry::complete(_session, call_id);
        Loggers::agent().info(&format!(
            "[BARGE-REAL-T] callId={}, toolName={}, hostTaskId={}, \
             T:toolCallId={},content={}, partialALen={}, closedPartialALen={}, \
             rail=real_t_ready",
            call_id,
            delegation.tool_name(),
            host_task_id,
            call_id,
            Self::one_line(&real_t.content_str()),
            partial_a.len(),
            closed_partial_a.len(),
        ));
        true
    }

    fn ensure_host_task_id(delegation: InFlightDelegation, dangling: &DanglingCall) -> InFlightDelegation {
        if delegation
            .host_task_id()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
        {
            return delegation;
        }
        if dangling.host_task_id.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true) {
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

    async fn commit_placeholder(
        model_context: &mut ModelContext,
        session: &AgentSessionApi,
        delegation: &InFlightDelegation,
        formatter: &dyn InFlightPlaceholderFormatter,
    ) {
        let call_id = delegation.call_id().to_string();
        let tool_name = delegation.tool_name().to_string();
        let mut host_task_id = delegation.host_task_id().map(|s| s.to_string());
        if host_task_id.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true) {
            host_task_id = Some("in-flight-placeholder".to_string());
        }
        let host_task_id = host_task_id.unwrap_or_else(|| "in-flight-placeholder".to_string());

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

        let content = formatter.format(
            Some(&tool_name),
            delegation.user_query(),
        );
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

        commit_ta_pair(model_context, &[synthetic_t], &synthetic_a, &host_task_id, 0).await;
        InFlightDelegationRegistry::mark_placeholder_committed(session, &call_id);
        let t_content = Self::one_line(&content.tool_message_content);
        let a_content = Self::one_line(&content.assistant_message_content);
        Loggers::agent().info(&format!(
            "[BARGE-PLACEHOLDER] callId={}, toolName={}, hostTaskId={}, \
             T:toolCallId={},content={},rail=in_flight_t, \
             A:{},rail=in_flight_a",
            call_id, tool_name, host_task_id, call_id, t_content, a_content
        ));
    }

    fn one_line(text: &str) -> String {
        text.replace('\r', " ").replace('\n', " ").trim().to_string()
    }

    fn has_tool_response_for_call_id(messages: &[BaseMessage], call_id: &str) -> bool {
        if call_id.is_empty() {
            return false;
        }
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
                        let Some(id) = tool_call.id.as_deref() else {
                            continue;
                        };
                        if id.is_empty() {
                            continue;
                        }
                        let query =
                            InFlightDelegationToolCallFilter::extract_query_from_tool_args(&tool_call.arguments);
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
                if let Some(tc_id) = message.tool_call_id.as_deref() {
                    if !tc_id.is_empty() {
                        pending.remove(tc_id);
                    }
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
        let trimmed = task_ref.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context_engine_config::ContextEngineConfig;
    use crate::foundation::llm::tool_call::ToolCall;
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

    fn assistant_with_call(call_id: &str, tool_name: &str, args: &str, task_ref: Option<&str>) -> BaseMessage {
        let tc = ToolCall {
            id: Some(call_id.to_string()),
            type_: "function".to_string(),
            name: tool_name.to_string(),
            arguments: args.to_string(),
            index: None,
        };
        let metadata = task_ref.map(|t| {
            let mut m = Map::new();
            m.insert(MessageMetadataKeys::TASK_REF_KEY.to_string(), Value::String(t.to_string()));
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
        let msgs = vec![
            assistant_with_call("c1", "navi_search", r#"{"query":"x"}"#, Some("host-1")),
        ];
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
    fn find_dangling_ignores_blank_ids() {
        let msgs = vec![assistant_with_call("", "navi_search", r#"{"query":"x"}"#, None)];
        assert!(InFlightPlaceholderService::find_dangling_tool_calls(&msgs).is_empty());
    }

    #[test]
    fn has_tool_response_for_call_id_detects_tool_message() {
        let msgs = vec![tool_response("c1", "r")];
        assert!(InFlightPlaceholderService::has_tool_response_for_call_id(&msgs, "c1"));
        assert!(!InFlightPlaceholderService::has_tool_response_for_call_id(&msgs, "c2"));
        assert!(!InFlightPlaceholderService::has_tool_response_for_call_id(&msgs, ""));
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

    #[tokio::test]
    async fn commit_placeholders_no_context_returns_empty() {
        let session = fresh_session();
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let result =
            InFlightPlaceholderService::commit_placeholders_for_new_user_turn(&mut engine, &session, 1).await;
        assert_eq!(result, CommitResult::empty());
    }

    #[tokio::test]
    async fn commit_placeholders_synthesizes_for_dangling_call() {
        let session = fresh_session();
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        // Seed a context with an assistant tool_call that has no tool response.
        let mut mc = engine.create_context(session.session_id());
        let call_id = unique("call");
        mc.add_messages(vec![assistant_with_call(&call_id, "navi_search", r#"{"query":"去哪"}"#, None)])
            .await;
        engine.update_context(session.session_id(), mc);

        let result =
            InFlightPlaceholderService::commit_placeholders_for_new_user_turn(&mut engine, &session, 1).await;
        // A dangling call with a blank host_task_id is not superseded (placeholder
        // host id is excluded), so no superseded hosts; the call is marked committed.
        assert!(InFlightDelegationRegistry::had_placeholder(&session, &call_id));
        let _ = result;
    }

    #[tokio::test]
    async fn commit_placeholders_skips_when_tool_response_exists() {
        let session = fresh_session();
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
        let result =
            InFlightPlaceholderService::commit_placeholders_for_new_user_turn(&mut engine, &session, 1).await;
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
}
