//! Context passed to `TaskMatcher` during matching and tool-call assembly.
//! Mirrors Java `MatchContext`.
//!
//! Rust holds the session as `Option<Arc<AgentSessionApi>>` (Java holds a
//! reference to `AgentSessionApi`); `AgentSessionApi` owns a `Mutex` so it is
//! not `Clone`, but an `Arc` lets the matcher and caller share one instance.
//! `ModelContext` is owned (Java holds a reference); `from_session` clones the
//! engine's owned `ModelContext` (which is `Clone`) into the context.

use std::sync::Arc;

use serde_json::Value;

use crate::context_engine::context::ModelContext;
use crate::context_engine::engine::ContextEngine;
use crate::foundation::llm::BaseMessage;
use crate::session::agent_session::AgentSessionApi;

/// Limit mirrored from Java `DEFAULT_HISTORY_MESSAGE_LIMIT`.
const DEFAULT_HISTORY_MESSAGE_LIMIT: usize = 50;

#[derive(Clone)]
pub struct MatchContext {
    session: Option<Arc<AgentSessionApi>>,
    model_context: Option<ModelContext>,
    history_queries: Vec<String>,
    history_messages: Vec<BaseMessage>,
    extra: std::collections::HashMap<String, Value>,
    session_ua_atomicity_enabled: bool,
}

impl MatchContext {
    /// Mirror Java `MatchContext(AgentSessionApi session)`.
    pub fn new(session: Arc<AgentSessionApi>) -> Self {
        Self {
            session: Some(session),
            model_context: None,
            history_queries: Vec::new(),
            history_messages: Vec::new(),
            extra: std::collections::HashMap::new(),
            session_ua_atomicity_enabled: false,
        }
    }

    /// Build a match context from session state and the context engine.
    /// Mirrors Java `fromSession(AgentSessionApi, ContextEngine)`.
    ///
    /// Java's `contextEngine.getContext(null, sessionId)` returns `null` when
    /// absent; rust's `get_context` returns `Option<&ModelContext>`, so the
    /// "modelContext == null" early-return maps to `None` here. The rust context
    /// is cloned into the `MatchContext` (Java holds the reference).
    pub fn from_session(session: Arc<AgentSessionApi>, context_engine: &ContextEngine) -> Self {
        let mut context = Self::new(session);
        let session_id = context.session_id().unwrap_or_default().to_string();
        let model_context = context_engine.get_context(&session_id).cloned();
        context.model_context = model_context;
        let Some(model_context) = context.model_context.as_ref() else {
            return context;
        };
        let messages = model_context.get_messages_with(Some(DEFAULT_HISTORY_MESSAGE_LIMIT), true);
        context.set_history_messages(messages.clone());
        for message in &messages {
            if message.role == "user" {
                // Java `if (content != null)` — only null content is skipped;
                // an empty-string content is added as "" (`String.valueOf`).
                if !message.content.is_null() {
                    context.add_history_query(content_to_string(&message.content));
                }
            }
        }
        context
    }

    pub fn session(&self) -> Option<&Arc<AgentSessionApi>> {
        self.session.as_ref()
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session.as_ref().map(|s| s.session_id())
    }

    pub fn model_context(&self) -> Option<&ModelContext> {
        self.model_context.as_ref()
    }

    pub fn set_model_context(&mut self, model_context: ModelContext) {
        self.model_context = Some(model_context);
    }

    pub fn history_queries(&self) -> &[String] {
        &self.history_queries
    }

    pub fn add_history_query(&mut self, query: impl Into<String>) {
        // Java `addHistoryQuery` only guards null (`if (query != null)`), an
        // empty string is stored as-is; rust has no null so every caller-side
        // value is pushed (callers gate on null content themselves).
        self.history_queries.push(query.into());
    }

    pub fn history_messages(&self) -> &[BaseMessage] {
        &self.history_messages
    }

    pub fn set_history_messages(&mut self, messages: Vec<BaseMessage>) {
        self.history_messages = messages;
    }

    pub fn extra(&self) -> &std::collections::HashMap<String, Value> {
        &self.extra
    }

    pub fn put_extra(&mut self, key: impl Into<String>, value: Value) {
        self.extra.insert(key.into(), value);
    }

    /// When UA atomicity is enabled, matcher input mirrors speculative LLM
    /// history assembly. Mirrors Java `configureSessionUaAtomicity`.
    pub fn configure_session_ua_atomicity(&mut self, enabled: bool) {
        self.session_ua_atomicity_enabled = enabled;
    }

    pub fn is_session_ua_atomicity_enabled(&self) -> bool {
        self.session_ua_atomicity_enabled
    }

    /// Mirror Java `resolveMatchQuery`.
    pub fn resolve_match_query(&self, current_query: Option<&str>) -> Option<String> {
        let current = match current_query {
            Some(c) if !c.trim().is_empty() => c,
            _ => return current_query.map(str::to_string),
        };
        if !self.session_ua_atomicity_enabled || self.history_messages.is_empty() {
            return Some(current.to_string());
        }
        let mut input = String::new();
        for message in &self.history_messages {
            append_match_history_line(&mut input, message);
        }
        input.push_str("User: ");
        input.push_str(current);
        input.push('\n');
        Some(input)
    }

    /// Mirror Java `getLastUserMessage`.
    pub fn last_user_message(&self) -> Option<String> {
        for message in self.history_messages.iter().rev() {
            if message.role == "user" {
                // Java `userMessage.getContent() != null` — null content is
                // skipped, but an empty-string content returns Some("").
                if message.content.is_null() {
                    continue;
                }
                return Some(content_to_string(&message.content));
            }
        }
        None
    }

    /// Build a short conversation summary for matcher parameter assembly.
    /// Mirrors Java `getConversationSummary(int maxMessages)`.
    pub fn conversation_summary(&self, max_messages: i32) -> String {
        if max_messages <= 0 || self.history_messages.is_empty() {
            return String::new();
        }
        let mut summary = String::new();
        let mut count = 0usize;
        for message in &self.history_messages {
            if count as i32 >= max_messages {
                break;
            }
            if message.role == "user" {
                summary.push_str("User: ");
                summary.push_str(&content_to_string(&message.content));
                summary.push('\n');
            } else if message.role == "assistant" {
                summary.push_str("Assistant: ");
                summary.push_str(&content_to_string(&message.content));
                summary.push('\n');
            }
            count += 1;
        }
        summary
    }
}

/// Append a single history line. Mirrors Java `appendMatchHistoryLine`:
/// User/Assistant/Tool each prefix their content. Rust dispatches on `role`
/// (java used `instanceof`).
fn append_match_history_line(sb: &mut String, message: &BaseMessage) {
    let content = content_to_string(&message.content);
    match message.role.as_str() {
        "user" => {
            sb.push_str("User: ");
            sb.push_str(&content);
            sb.push('\n');
        }
        "assistant" => {
            sb.push_str("Assistant: ");
            sb.push_str(&content);
            sb.push('\n');
        }
        "tool" => {
            sb.push_str("Tool: ");
            sb.push_str(&content);
            sb.push('\n');
        }
        _ => {}
    }
}

/// Stringify a message content value the way Java `String.valueOf(content)`
/// does: strings pass through, everything else stringifies. A null content
/// stringifies to the literal `"null"` (Java `StringBuilder.append(Object)`
/// and `String.valueOf((Object) null)` both print `null`; call sites that
/// Java guards with `getContent() != null` gate on `Value::Null` first).
fn content_to_string(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(content: &str) -> BaseMessage {
        BaseMessage {
            role: "user".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }
    fn assistant(content: &str) -> BaseMessage {
        BaseMessage {
            role: "assistant".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }
    fn tool(content: &str) -> BaseMessage {
        BaseMessage {
            role: "tool".into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn new_is_empty_with_session_id() {
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let ctx = MatchContext::new(session);
        assert_eq!(ctx.session_id(), Some("s1"));
        assert!(ctx.history_queries().is_empty());
        assert!(ctx.history_messages().is_empty());
        assert!(!ctx.is_session_ua_atomicity_enabled());
    }

    #[test]
    fn add_history_query_keeps_empty_like_java() {
        // Java `addHistoryQuery` only guards null — an empty string is stored.
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut ctx = MatchContext::new(session);
        ctx.add_history_query("q1");
        ctx.add_history_query("");
        assert_eq!(ctx.history_queries(), &["q1", ""]);
    }

    #[test]
    fn resolve_match_query_without_atomicity_returns_current() {
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut ctx = MatchContext::new(session);
        ctx.set_history_messages(vec![user("past"), assistant("reply")]);
        assert_eq!(
            ctx.resolve_match_query(Some("now")),
            Some("now".to_string())
        );
        assert_eq!(ctx.resolve_match_query(None), None);
    }

    #[test]
    fn resolve_match_query_with_atomicity_inlines_history() {
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut ctx = MatchContext::new(session);
        ctx.set_history_messages(vec![user("past"), assistant("reply")]);
        ctx.configure_session_ua_atomicity(true);
        let resolved = ctx.resolve_match_query(Some("now")).unwrap();
        assert!(resolved.contains("User: past"));
        assert!(resolved.contains("Assistant: reply"));
        assert!(resolved.contains("User: now"));
    }

    #[test]
    fn last_user_message_finds_latest() {
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut ctx = MatchContext::new(session);
        ctx.set_history_messages(vec![user("first"), assistant("r"), user("second")]);
        assert_eq!(ctx.last_user_message().as_deref(), Some("second"));
    }

    #[test]
    fn last_user_message_none_when_no_user() {
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut ctx = MatchContext::new(session);
        ctx.set_history_messages(vec![assistant("only")]);
        assert_eq!(ctx.last_user_message(), None);
    }

    #[test]
    fn last_user_message_empty_content_returns_empty_like_java() {
        // Java `getContent() != null` — an empty-string content is returned,
        // only null content is skipped.
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let empty_user = user("");
        let mut ctx = MatchContext::new(session.clone());
        ctx.set_history_messages(vec![empty_user.clone()]);
        assert_eq!(ctx.last_user_message().as_deref(), Some(""));
        // Null content is skipped; fall through to the previous user.
        let mut null_user = user("real");
        null_user.content = Value::Null;
        let mut ctx = MatchContext::new(session);
        ctx.set_history_messages(vec![null_user, empty_user]);
        assert_eq!(ctx.last_user_message().as_deref(), Some(""));
    }

    #[test]
    fn null_content_stringifies_like_java() {
        // Java `StringBuilder.append(Object)` prints `null` for a null content
        // in history lines and the conversation summary.
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut null_user = user("x");
        null_user.content = Value::Null;
        let mut ctx = MatchContext::new(session);
        ctx.set_history_messages(vec![null_user]);
        ctx.configure_session_ua_atomicity(true);
        let resolved = ctx.resolve_match_query(Some("now")).unwrap();
        assert!(resolved.contains("User: null"), "got {resolved}");
        assert!(ctx.conversation_summary(1).contains("User: null"));
    }

    #[test]
    fn conversation_summary_caps_count_and_skips_tool() {
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut ctx = MatchContext::new(session);
        ctx.set_history_messages(vec![user("u1"), assistant("a1"), tool("t1"), user("u2")]);
        let s = ctx.conversation_summary(2);
        assert!(s.contains("User: u1"));
        assert!(s.contains("Assistant: a1"));
        assert!(!s.contains("u2"));
        assert!(!s.contains("Tool"));
    }

    #[test]
    fn conversation_summary_zero_or_empty_returns_empty() {
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut ctx = MatchContext::new(session);
        ctx.set_history_messages(vec![user("u1")]);
        assert_eq!(ctx.conversation_summary(0), "");
        // empty history
        let session2 = Arc::new(AgentSessionApi::with_id(Some("s2")));
        let ctx2 = MatchContext::new(session2);
        assert_eq!(ctx2.conversation_summary(5), "");
    }

    #[test]
    fn extra_round_trips() {
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut ctx = MatchContext::new(session);
        ctx.put_extra("k", Value::String("v".into()));
        assert_eq!(ctx.extra().get("k"), Some(&Value::String("v".into())));
    }

    #[test]
    fn from_session_populates_model_context_and_history() {
        use crate::context_engine::context_engine_config::ContextEngineConfig;
        let session = Arc::new(AgentSessionApi::with_id(Some("s1")));
        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        // create_context returns a clone; mutate it, then write it back so
        // from_session's get_context sees the seeded messages.
        let mut mc = engine.create_context("s1");
        mc.set_messages(vec![user("hello"), assistant("world")]);
        engine.update_context("s1", mc);
        let match_ctx = MatchContext::from_session(session, &engine);
        assert!(match_ctx.model_context().is_some());
        assert_eq!(match_ctx.history_messages().len(), 2);
        assert_eq!(match_ctx.history_queries(), &["hello"]);
    }

    #[test]
    fn from_session_with_no_context_leaves_model_context_none() {
        use crate::context_engine::context_engine_config::ContextEngineConfig;
        let session = Arc::new(AgentSessionApi::with_id(Some("no-such-session")));
        let engine = ContextEngine::new(ContextEngineConfig::default());
        let match_ctx = MatchContext::from_session(session, &engine);
        assert!(match_ctx.model_context().is_none());
        assert!(match_ctx.history_messages().is_empty());
    }
}
