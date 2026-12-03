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

use async_trait::async_trait;
use serde_json::Value;

use crate::context::schema::{ContextEvent, ContextWindow};
use crate::models::message::BaseMessage;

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
pub trait ProcessorContext: Send {
    /// Product/runtime state copied into this context; implementations may be stateless.
    fn session_state(&self) -> HashMap<String, Value> {
        HashMap::new()
    }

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

    /// Context id. Empty when the host context has no separate context id.
    fn context_id(&self) -> &str {
        ""
    }

    /// Workspace dir (used for filesystem offload path generation). Empty when
    /// no workspace.
    fn workspace_dir(&self) -> &str;

    /// Optional token counter — counts tokens for a message batch. Returns
    /// `None` when no counter is configured (processors fall back to
    /// `estimate_message_tokens`). Mirrors `ModelContext.tokenCounter()`.
    fn count_messages_tokens(&self, _messages: &[BaseMessage]) -> Option<u32> {
        None
    }

    /// Report a provider/model failure that a processor swallowed internally
    /// (A0004 C-11). The compression-chain executor reads these reports to
    /// distinguish "no work to do" from "provider failed". Default: no-op, so
    /// existing contexts and test mocks are unaffected.
    fn record_error(&mut self, _error: &crate::common::exception::BaseError) {}

    /// Downcast to `&mut dyn OffloadCapableContext` when supported. Processors
    /// use this for in-memory offload. Returns `None` for contexts that don't
    /// implement `OffloadCapableContext`.
    fn as_offload_capable(
        &mut self,
    ) -> Option<&mut dyn crate::context::schema::OffloadCapableContext>;

    /// Optional `SysOperationRuntime` for filesystem offload (mirrors Java
    /// `ModelContext.sysOperation()`). Returns `None` when no sysop is
    /// attached; the Filesystem offload branch then falls back to direct
    /// `std::fs::write` for absolute paths (matching Java's null-sysOperation
    /// `Files.writeString` fallback).
    fn sys_operation(&self) -> Option<&crate::sys_operation::runtime::SysOperationRuntime> {
        None
    }
}

/// The ContextProcessor contract. Mirrors Java's abstract `ContextProcessor`.
///
/// Default implementations are no-op pass-throughs, exactly like Java.
/// `processor_type` returns the registered type string (Java's simple class name).
///
/// `on_add_messages`/`on_get_context_window` are `async` because compression /
/// offload processors may invoke an LLM (`Model::invoke`) to summarize or
/// compress messages. `trigger_*`/`processor_type`/`load_state`/`save_state`
/// stay sync - they only inspect sizes/state, never doing I/O. `ProcessorContext`
/// (the view processors read/replace messages through) also stays sync: it is
/// pure data access.
#[async_trait]
pub trait ContextProcessor: Send + Sync {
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
    async fn on_add_messages(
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
    async fn on_get_context_window(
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
        .unwrap_or_else(|| crate::context::context_utils::uuid_like_id());

    match offload_type {
        OffloadType::InMemory => {
            offload_messages_to_memory(role, content, messages, context, &handle, extra_fields)
        }
        OffloadType::Filesystem { path } => {
            // Filesystem offload writes the messages to `path` as JSON, then
            // replaces them with a marker message (mirrors Java
            // `ContextProcessor.writeOffloadToFile` + `offloadMessages`).
            // Resolution/write honors the context's `SysOperationRuntime`
            // (when attached) for `work_dir` resolution + error shape;
            // otherwise falls back to direct `std::fs::write` for absolute
            // paths (matching Java's `sysOperation == null` →
            // `Files.writeString` fallback, which also requires an absolute
            // path). On any write failure, degrades to in-memory offload
            // (same as Java returning false).
            if let Some(path_str) = path.as_deref().filter(|p| !p.is_empty()) {
                let payload = build_offload_payload(&handle, messages);
                let content_json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());
                let written = write_offload_file(context, path_str, content_json);
                if written {
                    let marked =
                        format!("{}[[OFFLOAD: handle={}, type=filesystem]]", content, handle);
                    return Some(create_offload_message(
                        role,
                        &marked,
                        &handle,
                        "filesystem",
                        extra_fields,
                    ));
                }
            }
            // No path / write failed → degrade to in-memory (Java false path).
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
    let marked = format!(
        "{}[[OFFLOAD: handle={}, type=in_memory]]",
        content, offload_handle
    );

    if let Some(offload_capable) = context.as_offload_capable() {
        offload_capable.offload_messages(offload_handle, messages.to_vec());
        let msg = create_offload_message(role, &marked, offload_handle, "in_memory", extra_fields);
        Some(msg)
    } else {
        None
    }
}

/// Build the on-disk offload payload: `{ offload_handle, messages: [...] }`,
/// mirroring Java `writeOffloadToFile`'s payload (where each message is
/// `messageToMap`). Rust's `BaseMessage` serializes directly via serde, so
/// no per-message map conversion is needed.
fn build_offload_payload(offload_handle: &str, messages: &[BaseMessage]) -> Value {
    let mut map = serde_json::Map::new();
    map.insert(
        "offload_handle".into(),
        Value::String(offload_handle.to_string()),
    );
    let msgs: Vec<Value> = messages
        .iter()
        .map(|m| serde_json::to_value(m).unwrap_or(Value::Null))
        .collect();
    map.insert("messages".into(), Value::Array(msgs));
    Value::Object(map)
}

/// Write the offload payload to `path`. When the context carries a
/// `SysOperationRuntime`, route through `write_file_sync` (honors `work_dir`
/// resolution, creates parent dirs). Otherwise fall back to direct
/// `std::fs::write` for absolute paths only — matching Java's
/// `sysOperation == null` branch, which returns false for relative paths.
/// Returns `true` on success, `false` on any error (caller degrades to
/// in-memory offload, same as Java's false return).
fn write_offload_file(context: &dyn ProcessorContext, path: &str, content_json: String) -> bool {
    if let Some(sysop) = context.sys_operation() {
        return sysop.write_file_sync(path, content_json).is_ok();
    }
    // Java null-sysOperation fallback: absolute path only.
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return false;
    }
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            if std::fs::create_dir_all(parent).is_err() {
                return false;
            }
        }
    }
    std::fs::write(p, content_json).is_ok()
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
    metadata.insert(
        "offload_handle".into(),
        Value::String(offload_handle.to_string()),
    );
    metadata.insert(
        "offload_type".into(),
        Value::String(offload_type.to_string()),
    );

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
        extra_fields
            .get("tool_calls")
            .cloned()
            .filter(|v| !v.is_null())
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
        tool_calls: tool_calls.and_then(|v| {
            serde_json::from_value::<Vec<crate::models::tool_call::ToolCall>>(v).ok()
        }),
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
            extra.insert(
                "reasoning_content".to_string(),
                Value::String(reasoning.clone()),
            );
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
        fn as_offload_capable(
            &mut self,
        ) -> Option<&mut dyn crate::context::schema::OffloadCapableContext> {
            Some(
                &mut self.offloaded
                    as &mut dyn crate::context::schema::OffloadCapableContext,
            )
        }
    }

    impl crate::context::schema::OffloadCapableContext
        for RefCell<HashMap<String, Vec<BaseMessage>>>
    {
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
        assert_eq!(
            obj.get("offload_handle").and_then(|v| v.as_str()),
            Some("h1")
        );
        assert_eq!(
            obj.get("offload_type").and_then(|v| v.as_str()),
            Some("in_memory")
        );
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
        assert!(offload_messages(
            "user",
            "x",
            &[],
            &mut ctx,
            None,
            &OffloadType::InMemory,
            &extra
        )
        .is_none());
    }

    /// A `MockContext` variant that carries a `SysOperationRuntime`, to exercise
    /// the `write_file_sync` path of filesystem offload.
    struct MockContextWithSysop {
        inner: MockContext,
        sysop: crate::sys_operation::runtime::SysOperationRuntime,
    }

    impl ProcessorContext for MockContextWithSysop {
        fn messages(&self) -> &[BaseMessage] {
            self.inner.messages()
        }
        fn set_messages(&mut self, messages: Vec<BaseMessage>) {
            self.inner.set_messages(messages);
        }
        fn session_id(&self) -> &str {
            self.inner.session_id()
        }
        fn workspace_dir(&self) -> &str {
            self.inner.workspace_dir()
        }
        fn as_offload_capable(
            &mut self,
        ) -> Option<&mut dyn crate::context::schema::OffloadCapableContext> {
            self.inner.as_offload_capable()
        }
        fn sys_operation(&self) -> Option<&crate::sys_operation::runtime::SysOperationRuntime> {
            Some(&self.sysop)
        }
    }

    fn temp_offload_path() -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let mut p = std::env::temp_dir();
        p.push(format!("offload_test_{}_{}.json", std::process::id(), n));
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn filesystem_offload_writes_file_and_marks_filesystem_type() {
        // No sysop attached → direct std::fs::write for absolute paths.
        let mut ctx = MockContext {
            session_id: "s1".into(),
            workspace_dir: "".into(),
            messages: vec![],
            offloaded: RefCell::new(HashMap::new()),
        };
        let path = temp_offload_path();
        let _ = std::fs::remove_file(&path);
        let to_offload = vec![msg("tool", "big result payload")];
        let extra = HashMap::new();
        let replacement = offload_messages(
            "tool",
            "trimmed",
            &to_offload,
            &mut ctx,
            None,
            &OffloadType::Filesystem {
                path: Some(path.clone()),
            },
            &extra,
        )
        .expect("filesystem offload returns a marker");
        // File written
        assert!(
            std::path::Path::new(&path).exists(),
            "offload file should exist"
        );
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(
            written.contains("offload_handle"),
            "payload should carry handle"
        );
        assert!(
            written.contains("big result payload"),
            "payload should carry message content"
        );
        // Marker marked filesystem
        assert!(replacement.content_str().contains("type=filesystem"));
        let meta = replacement.metadata.expect("metadata set");
        let obj = meta.as_object().expect("metadata object");
        assert_eq!(
            obj.get("offload_type").and_then(|v| v.as_str()),
            Some("filesystem")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn filesystem_offload_relative_path_no_sysop_falls_back_to_memory() {
        // Without a sysop, a relative path can't be resolved → fall back to
        // in-memory offload (mirrors Java's `sysOperation == null` returning
        // false for non-absolute paths).
        let mut ctx = MockContext {
            session_id: "s1".into(),
            workspace_dir: "".into(),
            messages: vec![],
            offloaded: RefCell::new(HashMap::new()),
        };
        let to_offload = vec![msg("tool", "result")];
        let extra = HashMap::new();
        let replacement = offload_messages(
            "tool",
            "trimmed",
            &to_offload,
            &mut ctx,
            None,
            &OffloadType::Filesystem {
                path: Some("relative/no/abs.json".into()),
            },
            &extra,
        )
        .expect("fallback produced an in-memory marker");
        // Degraded to in-memory: buffer has the messages + marker says in_memory.
        assert_eq!(ctx.offloaded.borrow().len(), 1);
        assert!(replacement.content_str().contains("type=in_memory"));
    }

    #[test]
    fn filesystem_offload_with_sysop_uses_work_dir_resolution() {
        // sysop with work_dir=/tmp resolves a relative path against /tmp.
        let card = crate::sys_operation::card::SysOperationCard::new(
            crate::sys_operation::card::OperationMode::Local,
            serde_json::json!({ "work_dir": std::env::temp_dir().to_string_lossy().to_string() }),
        );
        let sysop = crate::sys_operation::runtime::SysOperationRuntime::new(card);
        let mut ctx = MockContextWithSysop {
            inner: MockContext {
                session_id: "s1".into(),
                workspace_dir: "".into(),
                messages: vec![],
                offloaded: RefCell::new(HashMap::new()),
            },
            sysop,
        };
        // Relative path — sysop resolves against work_dir (temp dir).
        let rel = format!("offload_sysop_test_{}.json", std::process::id());
        let to_offload = vec![msg("tool", "sysop-resolved payload")];
        let extra = HashMap::new();
        let replacement = offload_messages(
            "tool",
            "trimmed",
            &to_offload,
            &mut ctx,
            None,
            &OffloadType::Filesystem {
                path: Some(rel.clone()),
            },
            &extra,
        )
        .expect("sysop offload returns a marker");
        assert!(replacement.content_str().contains("type=filesystem"));
        // File landed under temp dir.
        let resolved = std::env::temp_dir().join(&rel);
        assert!(resolved.exists(), "file should exist at {:?}", resolved);
        let written = std::fs::read_to_string(&resolved).unwrap();
        assert!(written.contains("sysop-resolved payload"));
        let _ = std::fs::remove_file(&resolved);
    }
}

// —— migrate_tests（offload 部分）：原
// src/tests/rust/tests/migrate/context_engine/schema.rs 的 OffloadMessages
// 3 用例挪入（context_engine 收私有化；迁移自 Java OffloadMessagesTest）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

    #[test]
    fn create_offload_message_marks_user_offload_metadata() {
        let extra = HashMap::new();
        let msg = create_offload_message("user", "test content", "handle1", "in_memory", &extra);
        assert_eq!(msg.role, "user");
        assert_eq!(msg.content_str(), "test content");
        assert!(is_offload_message(&msg));
        let meta = msg.metadata.as_ref().unwrap().as_object().unwrap();
        assert_eq!(meta.get("offload_handle").and_then(|v| v.as_str()), Some("handle1"));
        assert_eq!(meta.get("offload_type").and_then(|v| v.as_str()), Some("in_memory"));
    }

    #[test]
    fn create_offload_message_preserves_role_for_unknown() {
        let extra = HashMap::new();
        let msg = create_offload_message("tool", "tool result", "handle4", "in_memory", &extra);
        assert_eq!(msg.role, "tool");
        assert!(is_offload_message(&msg));
    }

    #[test]
    fn create_offload_message_carries_metadata_map() {
        let extra = HashMap::new();
        let msg = create_offload_message("assistant", "summarized", "handle2", "in_memory", &extra);
        assert!(msg.metadata.is_some());
        assert_eq!(msg.role, "assistant");
    }
}
