use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::context_engine::processor::base::{ContextProcessor, ProcessorContext};
use crate::context_engine::schema::OffloadCapableContext;
use crate::foundation::llm::message::BaseMessage;
use crate::foundation::tool::schema::ToolInfo;

/// Model context — holds conversation history and manages context window.
///
/// Supports:
/// - Adding messages (user, assistant, tool)
/// - Getting all messages for LLM input
/// - Truncation based on max_context_message_num
/// A processor held by a `ModelContext`, shared via `Arc<Mutex<>>` so cloning
/// the context (the engine keeps a copy, the ReAct loop mutates another)
/// shares processor state rather than forking it. `std::sync::Mutex` because
/// `add_message`/the pipeline run synchronously.
pub(crate) type SharedProcessor = Arc<Mutex<Box<dyn ContextProcessor + Send>>>;

/// Model context - holds conversation history and manages context window.
///
/// Supports:
/// - Adding messages (user, assistant, tool) - routed through registered
///   `ContextProcessor`s' `trigger_add_messages`/`on_add_messages` hooks.
/// - Getting all messages for LLM input
/// - Truncation based on max_context_message_num
pub struct ModelContext {
    session_id: String,
    messages: Vec<BaseMessage>,
    tools: Vec<ToolInfo>,
    max_messages: u32,
    processors: Vec<SharedProcessor>,
    workspace_dir: String,
}

impl ModelContext {
    pub fn new(session_id: &str, max_messages: u32) -> Self {
        Self {
            session_id: session_id.to_string(),
            messages: Vec::new(),
            tools: Vec::new(),
            max_messages: max_messages,
            processors: Vec::new(),
            workspace_dir: String::new(),
        }
    }

    pub fn add_message(&mut self, message: BaseMessage) {
        // Route the incoming batch through the processor pipeline before
        // appending. A processor's `trigger_add_messages` decides whether it
        // intervenes; if so, `on_add_messages` may transform/replace the
        // batch (mirrors Java `ModelContext.addMessage` -> processor chain).
        // Pass-through processors (trigger=false) leave the batch untouched.
        let mut batch = vec![message];
        batch = self.run_add_messages_processors(batch);
        for m in batch {
            self.messages.push(m);
        }
        // Truncate if exceeds limit
        if self.messages.len() > self.max_messages as usize {
            let excess = self.messages.len() - self.max_messages as usize;
            self.messages.drain(0..excess);
        }
    }

    /// Run the `on_add_messages` processor pipeline over `batch`.
    ///
    /// Arcs are cloned out first so the loop body can borrow `self` (as the
    /// `&mut dyn ProcessorContext` the hooks read/replace messages through)
    /// without holding a borrow of `self.processors` simultaneously.
    fn run_add_messages_processors(&mut self, mut batch: Vec<BaseMessage>) -> Vec<BaseMessage> {
        if self.processors.is_empty() {
            return batch;
        }
        let procs: Vec<SharedProcessor> = self.processors.clone();
        for proc_arc in procs {
            let mut proc = match proc_arc.lock() {
                Ok(g) => g,
                Err(p) => {
                    log::warn!("context processor poisoned, skipping: {}", p);
                    continue;
                }
            };
            if proc.trigger_add_messages(self as &dyn ProcessorContext, &batch) {
                // Clone the batch into the hook: if the processor returns
                // `messages: None` (pass-through / only a context_window), the
                // original batch is retained; if `Some`, it's replaced.
                let result = proc.on_add_messages(self as &mut dyn ProcessorContext, batch.clone());
                if let Some(msgs) = result.messages {
                    batch = msgs;
                }
            }
        }
        batch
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
}

/// Clone-like interface for context sharing.
impl Clone for ModelContext {
    fn clone(&self) -> Self {
        Self {
            session_id: self.session_id.clone(),
            messages: self.messages.clone(),
            tools: self.tools.clone(),
            max_messages: self.max_messages,
            // Arc clones - processor state is shared, not forked.
            processors: self.processors.clone(),
            workspace_dir: self.workspace_dir.clone(),
        }
    }
}

/// `ModelContext` as a `ProcessorContext` - the view context processors
/// read/replace messages through. `ModelContext` does not support in-memory
/// offload (no offload buffer), so `as_offload_capable` returns `None`;
/// offload-capable processors fall back to their non-offload path. This mirrors
/// Java `SessionModelContext implements ModelContext` (the processor-facing
/// interface) - the rust `ModelContext` is both the concrete context and its
/// processor-facing view, unified.
impl ProcessorContext for ModelContext {
    fn messages(&self) -> &[BaseMessage] {
        &self.messages
    }

    fn set_messages(&mut self, messages: Vec<BaseMessage>) {
        self.messages = messages;
    }

    fn size(&self) -> usize {
        self.messages.len()
    }

    fn session_id(&self) -> &str {
        &self.session_id
    }

    fn workspace_dir(&self) -> &str {
        &self.workspace_dir
    }

    fn count_messages_tokens(&self, _messages: &[BaseMessage]) -> Option<u32> {
        None
    }

    fn as_offload_capable(&mut self) -> Option<&mut dyn OffloadCapableContext> {
        None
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

    #[test]
    fn add_message_runs_processor_pipeline() {
        use crate::context_engine::processor::base::{ContextProcessor, ProcessResult};
        use std::sync::{Arc, Mutex};

        // A processor that uppercases every incoming message's content.
        struct UppercaseProcessor;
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
            fn on_add_messages(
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
        });
        assert_eq!(ctx.get_messages().len(), 1);
        assert_eq!(
            ctx.get_messages()[0].content,
            serde_json::Value::String("HELLO".into())
        );
    }

    #[test]
    fn passthrough_processor_leaves_batch_untouched() {
        use crate::context_engine::processor::base::ContextProcessor;
        use std::sync::{Arc, Mutex};

        // trigger_add_messages defaults to false -> on_add_messages never
        // called, the batch passes through unchanged.
        struct NoOpProcessor;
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
        });
        assert_eq!(
            ctx.get_messages()[0].content,
            serde_json::Value::String("hello".into())
        );
    }
}
