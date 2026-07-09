//! Base `ContextProcessor` trait, `ProcessResult`, and the offload helpers.
//!
//! Rust port of agent-core-java's `com.openjiuwen.core.context.processor.ContextProcessor`.
//!
//! A context processor can intervene at two lifecycle points:
//! 1. Before new messages are appended → `on_add_messages` (gated by `trigger_add_messages`)
//! 2. Before the context window is materialized → `on_get_context_window`
//!    (gated by `trigger_get_context_window`)
//!
//! The Java abstract class's offload helpers (`offload_messages`, etc.) live
//! here as free functions operating on a `ProcessorContext` + the shared
//! `OffloadMessageBuffer`.

use std::collections::HashMap;

use serde_json::Value;

use crate::context_engine::schema::{ContextEvent, ContextWindow};
use crate::foundation::llm::message::BaseMessage;

/// Result from a processor hook. Contains processed messages and/or a modified
/// context window. Mirrors Java `ContextProcessor.ProcessResult`.
///
/// `messages` is `Some` when the hook wants to replace the message batch;
/// `context_window` is `Some` when it wants to replace the window. Both `None`
/// means pass-through (the Java `ofMessages(null, original)` default).
#[derive(Debug, Clone)]
pub struct ProcessResult {
    pub event: Option<ContextEvent>,
    pub messages: Option<Vec<BaseMessage>>,
    pub context_window: Option<ContextWindow>,
}

impl ProcessResult {
    pub fn of_messages(event: Option<ContextEvent>, messages: Vec<BaseMessage>) -> Self {
        Self {
            event,
            messages: Some(messages),
            context_window: None,
        }
    }

    pub fn of_context_window(event: Option<ContextEvent>, window: ContextWindow) -> Self {
        Self {
            event,
            messages: None,
            context_window: Some(window),
        }
    }
}

/// Minimal view of a `ModelContext` that processors need.
///
/// Decouples processors from the concrete `SessionModelContext` (a C/D-tier
/// behavior class). The concrete context implements this trait; processors
/// read/replace the message list and, when supported, offload messages to an
/// in-memory buffer.
pub trait ProcessorContext {
    /// Current messages (in order).
    fn messages(&self) -> &[BaseMessage];

    /// Replace the entire message list (mirrors `ModelContext.setMessages`).
    fn set_messages(&mut self, messages: Vec<BaseMessage>);

    /// Number of messages currently held (mirrors `ModelContext.size()`).
    fn size(&self) -> usize {
        self.messages().len()
    }

    /// Session id (used for filesystem offload path generation).
    fn session_id(&self) -> &str;

    /// Workspace dir (used for filesystem offload path generation). Empty when
    /// no workspace.
    fn workspace_dir(&self) -> &str;

    /// Optional token counter — counts tokens for a message batch. Returns
    /// `None` when no counter is configured (processors fall back to
    /// `estimate_message_tokens`). Mirrors `ModelContext.tokenCounter()`.
    fn count_messages_tokens(&self, _messages: &[BaseMessage]) -> Option<u32> {
        None
    }

    /// Downcast to `&mut dyn OffloadCapableContext` when supported. Processors
    /// use this for in-memory offload. Returns `None` for contexts that don't
    /// implement `OffloadCapableContext`.
    fn as_offload_capable(&mut self) -> Option<&mut dyn crate::context_engine::schema::OffloadCapableContext>;
}

/// The ContextProcessor contract. Mirrors Java's abstract `ContextProcessor`.
///
/// Default implementations are no-op pass-throughs, exactly like Java.
/// `processor_type` returns the registered type string (Java's simple class name).
pub trait ContextProcessor {
    /// Registered processor type string (simple name).
    fn processor_type(&self) -> &str;

    /// Whether to intervene before messages are appended. Default: false.
    fn trigger_add_messages(
        &mut self,
        _context: &dyn ProcessorContext,
        _messages_to_add: &[BaseMessage],
    ) -> bool {
        false
    }

    /// Transform/filter the incoming message batch. Default: pass-through.
    fn on_add_messages(
        &mut self,
        _context: &mut dyn ProcessorContext,
        messages_to_add: Vec<BaseMessage>,
    ) -> ProcessResult {
        ProcessResult::of_messages(None, messages_to_add)
    }

    /// Whether to intervene before the context window is returned. Default: false.
    fn trigger_get_context_window(
        &mut self,
        _context: &dyn ProcessorContext,
        _window: &ContextWindow,
    ) -> bool {
        false
    }

    /// Mutate the outgoing context window. Default: pass-through.
    fn on_get_context_window(
        &mut self,
        _context: &mut dyn ProcessorContext,
        window: ContextWindow,
    ) -> ProcessResult {
        ProcessResult::of_context_window(None, window)
    }

    /// Restore internal state from a map. Default: stateless.
    fn load_state(&mut self, _state: &HashMap<String, Value>) {}

    /// Export internal state. Default: stateless (empty map).
    fn save_state(&self) -> HashMap<String, Value> {
        HashMap::new()
    }
}

// ---------------------------------------------------------------------------
// Offload helpers — port of Java ContextProcessor's `offloadMessages` family.
// ---------------------------------------------------------------------------

pub const OFFLOAD_MESSAGE_HANDLE: &str = "[[OFFLOAD: handle={}, type={}]]";
pub const OFFLOAD_MESSAGE_HANDLE_WITH_PATH: &str = "[[OFFLOAD: type={}, path={}]]";

/// Storage type for an offload. `InMemory` keeps messages in the context's
/// buffer; `Filesystem` writes them to disk.
#[derive(Debug, Clone)]
pub enum OffloadType {
    InMemory,
    Filesystem { path: Option<String> },
}

/// Offload `messages` and return a replacement marker message.
///
/// Mirrors Java `ContextProcessor.offloadMessages`. When `offload_type` is
/// `InMemory`, the messages are stored on the context's offload buffer (via
/// `ProcessorContext::as_offload_capable`) and the replacement message's
/// metadata carries `offload_handle` + `offload_type`. When `Filesystem`,
/// the messages are written to `path` (the writing itself happens on the
/// concrete `SysOperation` — not yet wired in step 1a; callers that pass
/// `Filesystem` should fall back to `InMemory` until SysOperation lands).
///
/// Returns `None` when `messages` is empty or the context doesn't support
/// offload.
#[allow(clippy::too_many_arguments)]
pub fn offload_messages(
    role: &str,
    content: &str,
    messages: &[BaseMessage],
    context: &mut dyn ProcessorContext,
    offload_handle: Option<&str>,
    offload_type: &OffloadType,
    extra_fields: &HashMap<String, Value>,
) -> Option<BaseMessage> {
    if messages.is_empty() {
        return None;
    }
    let handle = offload_handle
        .filter(|h| !h.is_empty())
        .map(|h| h.to_string())
        .unwrap_or_else(|| crate::context_engine::context_utils::uuid_like_id());

    match offload_type {
        OffloadType::InMemory => {
            offload_messages_to_memory(role, content, messages, context, &handle, extra_fields)
        }
        OffloadType::Filesystem { path } => {
            // Filesystem offload needs SysOperation (step 1c) to actually write.
            // Until then, fall back to in-memory offload — same behavior as Java's
            // `writeOffloadToFile` returning false on missing SysOperation.
            let _ = path;
            offload_messages_to_memory(role, content, messages, context, &handle, extra_fields)
        }
    }
}

/// Offload messages to the in-memory buffer (when supported) and return the
/// marked replacement message.
fn offload_messages_to_memory(
    role: &str,
    content: &str,
    messages: &[BaseMessage],
    context: &mut dyn ProcessorContext,
    offload_handle: &str,
    extra_fields: &HashMap<String, Value>,
) -> Option<BaseMessage> {
    // Java format: "[[OFFLOAD: handle=%s, type=%s]]" → handle + type=in_memory.
    let marked = format!("{}[[OFFLOAD: handle={}, type=in_memory]]", content, offload_handle);

    if let Some(offload_capable) = context.as_offload_capable() {
        offload_capable.offload_messages(offload_handle, messages.to_vec());
        let msg = create_offload_message(role, &marked, offload_handle, "in_memory", extra_fields);
        Some(msg)
    } else {
        None
    }
}

/// Create an offloaded message of the appropriate role, marking it with
/// `offload_handle` + `offload_type` in its metadata and preserving extra
/// fields from the original message.
///
/// Rust's unified `BaseMessage` already carries every field the Java offload
/// subclasses did (role/content/name/tool_call_id/tool_calls/reasoning_content/
/// metadata/usage_metadata/finish_reason/parser_content), so we don't need 4
/// separate subclasses — one `BaseMessage` with offload metadata suffices.
pub fn create_offload_message(
    role: &str,
    content: &str,
    offload_handle: &str,
    offload_type: &str,
    extra_fields: &HashMap<String, Value>,
) -> BaseMessage {
    let mut metadata = serde_json::Map::new();
    metadata.insert("offload_handle".into(), Value::String(offload_handle.to_string()));
    metadata.insert("offload_type".into(), Value::String(offload_type.to_string()));

    let name = match extra_fields.get("name") {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };

    let tool_call_id = if role == "tool" {
        match extra_fields.get("tool_call_id") {
            Some(Value::String(s)) => Some(s.clone()),
            _ => None,
        }
    } else {
        None
    };

    let tool_calls = if role == "assistant" {
        extra_fields.get("tool_calls").cloned().filter(|v| !v.is_null())
    } else {
        None
    };

    let reasoning_content = if role == "assistant" {
        match extra_fields.get("reasoning_content") {
            Some(Value::String(s)) => Some(s.clone()),
            _ => None,
        }
    } else {
        None
    };

    // Merge any caller-supplied metadata too.
    if let Some(Value::Object(extra_meta)) = extra_fields.get("metadata") {
        for (k, v) in extra_meta {
            metadata.insert(k.clone(), v.clone());
        }
    }

    BaseMessage {
        role: role.to_string(),
        content: Value::String(content.to_string()),
        name,
        tool_call_id,
        tool_calls: tool_calls.and_then(|v| serde_json::from_value::<Vec<crate::foundation::llm::tool_call::ToolCall>>(v).ok()),
        reasoning_content,
        metadata: Some(Value::Object(metadata)),
    }
}

/// True if `msg`'s metadata marks it as an offloaded message (has `offload_type`).
/// Replaces Java's `instanceof OffloadMixin` / `instanceof OffloadToolMessage` checks.
pub fn is_offload_message(msg: &BaseMessage) -> bool {
    matches!(&msg.metadata, Some(Value::Object(map)) if map.contains_key("offload_type"))
}

/// Extract the offload handle from an offloaded message's metadata (None when
/// not offloaded or no handle). Mirrors `OffloadMixin.getOffloadHandle()`.
pub fn offload_handle(msg: &BaseMessage) -> Option<String> {
    match &msg.metadata {
        Some(Value::Object(map)) => map
            .get("offload_handle")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        _ => None,
    }
}

/// Extract the offload type from an offloaded message's metadata (None when
/// not offloaded or no type). Mirrors `OffloadMixin.getOffloadType()`.
pub fn offload_type(msg: &BaseMessage) -> Option<String> {
    match &msg.metadata {
        Some(Value::Object(map)) => map
            .get("offload_type")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        _ => None,
    }
}

/// Extract the "extra fields" from a message for preservation during offload.
///
/// Mirrors Java `MessageOffloader.extractExtraFields`: a map of the message's
/// non-role/content fields (name, tool_call_id, tool_calls, reasoning_content)
/// suitable for passing to `create_offload_message`'s `extra_fields`.
pub fn extract_extra_fields(message: &BaseMessage) -> HashMap<String, Value> {
    let mut extra = HashMap::new();
    if let Some(name) = &message.name {
        extra.insert("name".to_string(), Value::String(name.clone()));
    }
    if let Some(id) = &message.tool_call_id {
        extra.insert("tool_call_id".to_string(), Value::String(id.clone()));
    }
    if message.role == "assistant" {
        if let Some(tool_calls) = &message.tool_calls {
            if !tool_calls.is_empty() {
                extra.insert(
                    "tool_calls".to_string(),
                    serde_json::to_value(tool_calls).unwrap_or(Value::Null),
                );
            }
        }
        if let Some(reasoning) = &message.reasoning_content {
            extra.insert("reasoning_content".to_string(), Value::String(reasoning.clone()));
        }
    }
    extra
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A minimal ProcessorContext with an offload buffer, for testing.
    struct MockContext {
        session_id: String,
        workspace_dir: String,
        messages: Vec<BaseMessage>,
        offloaded: RefCell<HashMap<String, Vec<BaseMessage>>>,
    }

    impl ProcessorContext for MockContext {
        fn messages(&self) -> &[BaseMessage] {
            &self.messages
        }
        fn set_messages(&mut self, messages: Vec<BaseMessage>) {
            self.messages = messages;
        }
        fn session_id(&self) -> &str {
            &self.session_id
        }
        fn workspace_dir(&self) -> &str {
            &self.workspace_dir
        }
        fn as_offload_capable(&mut self) -> Option<&mut dyn crate::context_engine::schema::OffloadCapableContext> {
            Some(&mut self.offloaded as &mut dyn crate::context_engine::schema::OffloadCapableContext)
        }
    }

    impl crate::context_engine::schema::OffloadCapableContext for RefCell<HashMap<String, Vec<BaseMessage>>> {
        fn offload_messages(&mut self, offload_handle: &str, messages: Vec<BaseMessage>) {
            self.get_mut().insert(offload_handle.to_string(), messages);
        }
    }

    fn msg(role: &str, content: &str) -> BaseMessage {
        BaseMessage {
            role: role.into(),
            content: Value::String(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[test]
    fn create_offload_message_marks_metadata() {
        let extra = HashMap::new();
        let m = create_offload_message("user", "trimmed", "h1", "in_memory", &extra);
        assert_eq!(m.role, "user");
        let meta = m.metadata.expect("metadata set");
        let obj = meta.as_object().expect("metadata object");
        assert_eq!(obj.get("offload_handle").and_then(|v| v.as_str()), Some("h1"));
        assert_eq!(obj.get("offload_type").and_then(|v| v.as_str()), Some("in_memory"));
    }

    #[test]
    fn offload_messages_to_memory_stores_and_marks() {
        let mut ctx = MockContext {
            session_id: "s1".into(),
            workspace_dir: "".into(),
            messages: vec![],
            offloaded: RefCell::new(HashMap::new()),
        };
        let to_offload = vec![msg("tool", "result1"), msg("tool", "result2")];
        let extra = HashMap::new();
        let replacement = offload_messages(
            "tool",
            "cleared",
            &to_offload,
            &mut ctx,
            None,
            &OffloadType::InMemory,
            &extra,
        )
        .expect("offload produced a replacement");
        // messages stored in buffer
        assert_eq!(ctx.offloaded.borrow().len(), 1);
        let stored_len = ctx
            .offloaded
            .borrow()
            .values()
            .next()
            .map(|v| v.len())
            .expect("one buffer entry");
        assert_eq!(stored_len, 2);
        // replacement marked
        assert!(replacement.metadata.is_some());
        let content = replacement.content_str();
        assert!(content.contains("[[OFFLOAD:"));
    }

    #[test]
    fn offload_returns_none_for_empty_messages() {
        let mut ctx = MockContext {
            session_id: "s1".into(),
            workspace_dir: "".into(),
            messages: vec![],
            offloaded: RefCell::new(HashMap::new()),
        };
        let extra = HashMap::new();
        assert!(offload_messages("user", "x", &[], &mut ctx, None, &OffloadType::InMemory, &extra).is_none());
    }
}
