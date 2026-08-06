//! Reasoner utility methods for legacy controllers. Mirrors Java
//! `com.openjiuwen.core.controller.legacy.utils.ReasonerUtils` (itself a mirror
//! of Python's `ReasonerUtils`).
//!
//! Same divergences as [`crate::controller::legacy::utils::MessageHandlerUtils`]:
//! takes `session_id: &str` instead of a `Session`, and the single-arg
//! `ContextEngine::get_context`.

use crate::context_engine::engine::ContextEngine;
use crate::foundation::llm::message::BaseMessage;

/// Reasoner utility methods (Java final utility class port).
pub struct ReasonerUtils;

impl ReasonerUtils {
    /// Get history by max conversation rounds. Mirrors Java
    /// `ReasonerUtils.get_chat_history` - returns the most recent
    /// `2 * chat_history_max_turn` messages (or all when fewer exist).
    pub fn get_chat_history(
        context_engine: &ContextEngine,
        session_id: &str,
        chat_history_max_turn: usize,
    ) -> Vec<BaseMessage> {
        let Some(agent_context) = context_engine.get_context(session_id) else {
            return Vec::new();
        };
        let chat_history = agent_context.get_messages();
        if chat_history.is_empty() {
            return Vec::new();
        }
        let limit = 2 * chat_history_max_turn;
        if chat_history.len() <= limit {
            return chat_history.to_vec();
        }
        chat_history[chat_history.len() - limit..].to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_engine::context_engine_config::ContextEngineConfig;
    use crate::foundation::llm::message::{BaseMessage, UserMessage};
    use serde_json::Value;

    #[tokio::test]
    async fn get_chat_history_limits_by_turns() {
        let mut ce = ContextEngine::new(ContextEngineConfig::default());
        ce.create_context("s1");
        let mut ctx = ce.get_context("s1").cloned().unwrap();
        for i in 0..10 {
            ctx.add_messages(vec![BaseMessage {
                role: "user".into(),
                content: Value::String(format!("msg-{}", i)),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            }])
            .await;
        }
        ce.update_context("s1", ctx);

        // max_turn=3 -> last 6 messages.
        let history = ReasonerUtils::get_chat_history(&ce, "s1", 3);
        assert_eq!(history.len(), 6);
        assert_eq!(history[0].content_str(), "msg-4");
        assert_eq!(history[5].content_str(), "msg-9");
    }

    #[tokio::test]
    async fn get_chat_history_returns_all_when_under_limit() {
        let mut ce = ContextEngine::new(ContextEngineConfig::default());
        ce.create_context("s2");
        let mut ctx = ce.get_context("s2").cloned().unwrap();
        ctx.add_messages(vec![BaseMessage {
            role: "user".into(),
            content: Value::String("only".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }])
        .await;
        ce.update_context("s2", ctx);
        let history = ReasonerUtils::get_chat_history(&ce, "s2", 100);
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn get_chat_history_missing_context_empty() {
        let ce = ContextEngine::new(ContextEngineConfig::default());
        assert!(ReasonerUtils::get_chat_history(&ce, "nope", 10).is_empty());
    }
}
