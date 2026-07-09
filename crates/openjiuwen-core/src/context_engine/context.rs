use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::foundation::llm::message::BaseMessage;
use crate::foundation::tool::schema::ToolInfo;

/// Model context — holds conversation history and manages context window.
///
/// Supports:
/// - Adding messages (user, assistant, tool)
/// - Getting all messages for LLM input
/// - Truncation based on max_context_message_num
pub struct ModelContext {
    session_id: String,
    messages: Vec<BaseMessage>,
    tools: Vec<ToolInfo>,
    max_messages: u32,
}

impl ModelContext {
    pub fn new(session_id: &str, max_messages: u32) -> Self {
        Self {
            session_id: session_id.to_string(),
            messages: Vec::new(),
            tools: Vec::new(),
            max_messages: max_messages,
        }
    }

    pub fn add_message(&mut self, message: BaseMessage) {
        self.messages.push(message);
        // Truncate if exceeds limit
        if self.messages.len() > self.max_messages as usize {
            let excess = self.messages.len() - self.max_messages as usize;
            self.messages.drain(0..excess);
        }
    }

    pub fn get_messages(&self) -> &[BaseMessage] {
        &self.messages
    }

    /// Replace all messages at once (bypasses max_messages truncation).
    ///
    /// Used by checkpointer recover to restore the full conversation history
    /// — `add_message` would truncate a long history to `max_messages`, which
    /// is wrong for restore. This replaces wholesale.
    pub fn set_messages(&mut self, messages: Vec<BaseMessage>) {
        self.messages = messages;
    }

    pub fn set_tools(&mut self, tools: Vec<ToolInfo>) {
        self.tools = tools;
    }

    pub fn get_tools(&self) -> &[ToolInfo] {
        &self.tools
    }

    pub fn clear_messages(&mut self) {
        self.messages.clear();
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }
}

/// Clone-like interface for context sharing.
impl Clone for ModelContext {
    fn clone(&self) -> Self {
        Self {
            session_id: self.session_id.clone(),
            messages: self.messages.clone(),
            tools: self.tools.clone(),
            max_messages: self.max_messages,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::message::BaseMessage;

    #[test]
    fn model_context_new() {
        let ctx = ModelContext::new("s1", 200);
        assert_eq!(ctx.session_id(), "s1");
        assert!(ctx.get_messages().is_empty());
    }

    #[test]
    fn model_context_add_message() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("hello".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        });
        assert_eq!(ctx.get_messages().len(), 1);
    }

    #[test]
    fn model_context_truncation() {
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
            });
        }
        assert_eq!(ctx.get_messages().len(), 3);
        // Oldest messages should be dropped
        assert_eq!(ctx.get_messages()[0].content, serde_json::Value::String("msg 2".into()));
    }

    #[test]
    fn model_context_clear() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("hello".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        });
        ctx.clear_messages();
        assert!(ctx.get_messages().is_empty());
    }

    #[test]
    fn model_context_clone() {
        let mut ctx = ModelContext::new("s1", 200);
        ctx.add_message(BaseMessage {
            role: "user".into(),
            content: serde_json::Value::String("hello".into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        });
        let cloned = ctx.clone();
        assert_eq!(cloned.get_messages().len(), 1);
    }
}
