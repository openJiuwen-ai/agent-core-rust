//! True streaming bridge: Rust calls back into Java on each stream chunk
//! instead of collecting all chunks and returning them at once.
//!
//! Pattern mirrors `jni_callback_tool.rs`: store a `GlobalRef` to the Java
//! callback object, and on each chunk (delivered on a tokio worker thread)
//! attach to the JVM via `JVM_RAW` + `attach_current_thread_permanently`
//! and invoke `JniStreamCallback.onChunk(type, payloadJson)`.
//!
//! Also installs an [`AgentStreamLiveDrainHandler`] so `AgentStreamEvent`s
//! written during a blocked A2A/tool invoke can push straight into the
//! **owning** `streamCb` (matched by `reply_id`) without waiting for
//! `ParallelControllerStream::next`.
//!
//! Active callbacks are tracked by identity (unique id), not blind stack pop:
//! barge / overlapping chats must not clear a newer stream's callback when an
//! older `streamCb` unwinds, and late turn-1 POI must not drain into turn-2.
//!
//! **Barge bind race:** Guard is pushed on the JNI thread, then React runs in a
//! spawned future. Turn-2 can push its Guard before turn-1's emitter is created.
//! Binding via `stack.last()` would attach `reply-0` to turn-2. The spawn scopes
//! [`ACTIVE_STREAM_CB_ID`] so emitter creation binds to **this** stream's id.

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
use std::collections::HashMap;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::Arc;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
use std::sync::{Mutex, OnceLock};

use jni::objects::JValue;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
use openjiuwen_core::controller::ControllerOutputChunk;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
use openjiuwen_core::duplexagent::stream::agent_stream_session_support as stream_support;
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
use openjiuwen_core::duplexagent::stream::AgentStreamEvent;
use openjiuwen_core::session::OutputSchema;

// 当前 Duplex stream future 对应的 Tokio task-local callback id。
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
tokio::task_local! {
    pub static ACTIVE_STREAM_CB_ID: u64;
}

/// Wraps a Java `JniStreamCallback` object so Rust can push stream chunks
/// to it incrementally as the ReAct loop produces them.
#[derive(Clone)]
pub struct JniStreamCallback {
    callback_ref: Arc<jni::objects::GlobalRef>,
}

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
static NEXT_STREAM_CB_ID: AtomicU64 = AtomicU64::new(1);

/// Pure routing table: streamCb identity + reply_id / stream_task ownership.
/// Separated so unit tests can cover barge routing without a JVM.
#[derive(Default)]
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
struct ReplyStreamRouter {
    /// Nested / overlapping active streamCbs (order = push order; not used for drain).
    stack: Vec<u64>,
    /// `reply_id` → owning streamCb id (bound when the emitter is created).
    reply_owners: HashMap<String, u64>,
    /// `stream_task_id` (== React task id) → streamCb, stamped while
    /// [`ACTIVE_STREAM_CB_ID`] is still scoped in `stream_parallel`.
    task_owners: HashMap<String, u64>,
}

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
impl ReplyStreamRouter {
    fn push(&mut self, id: u64) {
        self.stack.push(id);
    }

    /// Remove by identity — never blind `pop()` (barge end order may differ).
    fn remove(&mut self, id: u64) {
        self.stack.retain(|x| *x != id);
        self.reply_owners.retain(|_, owner| *owner != id);
        self.task_owners.retain(|_, owner| *owner != id);
    }

    fn bind_task(&mut self, stream_task_id: &str, owner: u64) {
        if stream_task_id.is_empty() {
            return;
        }
        self.task_owners.insert(stream_task_id.to_string(), owner);
    }

    fn owner_for_task(&self, stream_task_id: &str) -> Option<u64> {
        self.task_owners.get(stream_task_id).copied()
    }

    /// Bind `reply_id` to an explicit owner. No `stack.last()` fallback —
    /// that steals turn-1 onto turn-2 under barge.
    fn bind_reply(&mut self, reply_id: &str, owner: Option<u64>) {
        if reply_id.is_empty() {
            return;
        }
        let Some(id) = owner else {
            return;
        };
        self.reply_owners.insert(reply_id.to_string(), id);
    }

    fn owner_of(&self, reply_id: &str) -> Option<u64> {
        self.reply_owners.get(reply_id).copied()
    }
}

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
struct StreamCbRegistry {
    router: ReplyStreamRouter,
    callbacks: HashMap<u64, JniStreamCallback>,
}

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
impl StreamCbRegistry {
    fn new() -> Self {
        Self {
            router: ReplyStreamRouter::default(),
            callbacks: HashMap::new(),
        }
    }
}

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
fn stream_cb_registry() -> &'static Mutex<StreamCbRegistry> {
    static CELL: OnceLock<Mutex<StreamCbRegistry>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(StreamCbRegistry::new()))
}

/// Push the current stream's callback (call from `duplex_native_stream_cb`).
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
pub fn push_active_stream_callback(cb: JniStreamCallback) -> u64 {
    let id = NEXT_STREAM_CB_ID.fetch_add(1, Ordering::Relaxed);
    let mut guard = stream_cb_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard.router.push(id);
    guard.callbacks.insert(id, cb);
    id
}

/// Remove a stream callback by identity (RAII drop).
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
pub fn remove_active_stream_callback(id: u64) {
    let mut guard = stream_cb_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard.router.remove(id);
    guard.callbacks.remove(&id);
}

/// Bind `stream_task_id` → current [`ACTIVE_STREAM_CB_ID`] (call from
/// `stream_parallel` while the JNI stream future still holds the task-local).
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
pub fn bind_stream_task_to_current_stream(stream_task_id: &str) {
    let Some(owner) = ACTIVE_STREAM_CB_ID.try_with(|id| *id).ok() else {
        log::info!(
            "[BARGE-ATTR] bind_stream_task miss reason=no_task_local streamTaskId={}",
            stream_task_id
        );
        return;
    };
    let mut guard = stream_cb_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard.router.bind_task(stream_task_id, owner);
    log::info!(
        "[BARGE-ATTR] bind_stream_task streamTaskId={} streamCbId={}",
        stream_task_id,
        owner
    );
}

/// Bind `reply_id` to this stream's callback (emitter creation hook).
/// Prefers [`ACTIVE_STREAM_CB_ID`], then `stream_task_id` ownership map.
/// Never falls back to `stack.last()` (barge steal).
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
pub fn bind_reply_id_to_current_stream(reply_id: &str, react_task_id: Option<&str>) {
    let task_local = ACTIVE_STREAM_CB_ID.try_with(|id| *id).ok();
    let mut guard = stream_cb_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let from_task = react_task_id.and_then(|t| guard.router.owner_for_task(t));
    let (owner, source) = if task_local.is_some() {
        (task_local, "task_local")
    } else if from_task.is_some() {
        (from_task, "stream_task")
    } else {
        (None, "none")
    };
    guard.router.bind_reply(reply_id, owner);
    let bound = guard.router.owner_of(reply_id);
    log::info!(
        "[BARGE-ATTR] bind_reply replyId={} streamCbId={:?} source={} taskLocal={:?} reactTaskId={:?}",
        reply_id,
        bound,
        source,
        task_local,
        react_task_id
    );
}

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
fn lookup_stream_callback_for_reply(reply_id: &str) -> Option<JniStreamCallback> {
    let guard = stream_cb_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let owner = guard.router.owner_of(reply_id)?;
    guard.callbacks.get(&owner).cloned()
}

/// RAII: push on create, remove-by-identity on drop.
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
pub struct ActiveStreamCbGuard {
    id: u64,
}

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
impl ActiveStreamCbGuard {
    pub fn new(cb: JniStreamCallback) -> Self {
        let id = push_active_stream_callback(cb);
        Self { id }
    }

    /// Owning streamCb id for task-local reply_id bind (barge-safe).
    pub fn id(&self) -> u64 {
        self.id
    }
}

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
impl Drop for ActiveStreamCbGuard {
    fn drop(&mut self) {
        remove_active_stream_callback(self.id);
    }
}

/// Install the process-wide agent-stream live drain + reply_id bind (JNI OnLoad).
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
pub fn install_agent_stream_live_drain() {
    stream_support::set_agent_stream_live_drain_handler(Some(Arc::new(|event| {
        push_agent_stream_event_live(event)
    })));
    stream_support::set_reply_id_bind_handler(Some(Arc::new(|reply_id, react_task_id| {
        bind_reply_id_to_current_stream(reply_id, react_task_id);
    })));
    stream_support::set_stream_task_bind_handler(Some(Arc::new(|stream_task_id| {
        bind_stream_task_to_current_stream(stream_task_id);
    })));
}

#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
fn push_agent_stream_event_live(event: &AgentStreamEvent) -> bool {
    let event_label = format!("{:?}", event.event_type());
    let tool_call_id = event.payload().get("tool_call_id").and_then(|v| v.as_str());
    let display_style = event
        .payload()
        .get("display_style")
        .and_then(|v| v.as_str());
    let Some(reply_id) = event.reply_id() else {
        // No reply_id → cannot safely attribute; fall through to session mpsc.
        // Never drain to stack.last() (that caused barge POI mis-attribution).
        log::info!(
            "[BARGE-ATTR] live_drain miss reason=no_reply_id event={}",
            event_label
        );
        return false;
    };
    let owner = {
        let guard = stream_cb_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.router.owner_of(reply_id)
    };
    let Some(cb) = lookup_stream_callback_for_reply(reply_id) else {
        log::info!(
            "[BARGE-ATTR] live_drain miss reason=no_streamCb replyId={} event={} toolCallId={:?}",
            reply_id,
            event_label,
            tool_call_id
        );
        return false;
    };
    // Send the raw `OutputSchema` (`{type:"agent_stream_event", index, payload}`),
    // NOT a `ControllerOutputChunk` wrap. Java's `hydrateFrame` dispatches on the
    // outer `type`: `agent_stream_event` → `maybeHydrateAgentStreamEvent` → a real
    // `AgentStreamEvent`, which is the only shape
    // `SystemAgentService.extractClientStreamEvent` turns into an SSE bubble.
    // Wrapping it made the outer type `controller_output`, so the frame fell to
    // `hydrateControllerChunk` and `extractTextFromStreamChunk` looked for
    // `output`/`content` keys the event map does not have — every delta was
    // dropped (`rawChunks=63, emitted=0`). This matches the mpsc path, where
    // `next_frame` keeps these frames as `StreamFrame::Raw`.
    let schema = event.to_output_schema();
    match cb.send_output_schema(&schema) {
        Ok(()) => {
            log::info!(
                "[BARGE-ATTR] live_drain hit replyId={} streamCbId={:?} event={} toolCallId={:?} displayStyle={:?}",
                reply_id,
                owner,
                event_label,
                tool_call_id,
                display_style
            );
            true
        }
        Err(e) => {
            log::warn!(
                "[BARGE-ATTR] live_drain fail replyId={} streamCbId={:?} err={}",
                reply_id,
                owner,
                e
            );
            false
        }
    }
}

impl JniStreamCallback {
    pub fn new(callback_ref: jni::objects::GlobalRef) -> Self {
        Self {
            callback_ref: Arc::new(callback_ref),
        }
    }

    /// Called from a tokio worker thread for each OutputSchema chunk.
    /// Attaches to the JVM and invokes `onChunk(String type, String payloadJson)`.
    pub fn send_chunk(&self, schema: &OutputSchema) -> Result<(), BaseError> {
        self.send_raw(&schema.type_, schema.payload.to_string().as_str())
    }

    /// Generic push for bridges whose frames are already `{type, payload}`
    /// pairs (e.g. the multi-agent team stream).
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    pub fn send_event(&self, type_: &str, payload_json: &str) -> Result<(), BaseError> {
        self.send_raw(type_, payload_json)
    }

    /// Duplex variant of [`Self::send_chunk`]: sends the *whole* `OutputSchema`
    /// (`{type, index, payload}`) as `payloadJson` rather than just its inner
    /// payload.
    ///
    /// Java's `ParallelControllerStreamIterator` yields non-controller frames
    /// as the raw `OutputSchema` object, and consumers branch on that runtime
    /// type — `SystemAgentService.extractClientStreamEvent` drops raw
    /// `llm_output` frames via `rawChunk instanceof OutputSchema`. Sending the
    /// full envelope lets `ControllerStreamHydrator` rebuild a real
    /// `OutputSchema` on the far side instead of a look-alike map or a
    /// synthetic `ControllerOutputChunk`.
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    pub fn send_output_schema(&self, schema: &OutputSchema) -> Result<(), BaseError> {
        let payload = serde_json::to_string(schema).map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!(
                    "Failed to serialize OutputSchema for stream callback: {}",
                    e
                ),
            )
        })?;
        self.send_raw(&schema.type_, payload.as_str())
    }

    /// Called from a tokio worker thread for each duplex `ControllerOutputChunk`.
    /// The whole chunk is serialized as `payloadJson` (same shape the java
    /// `parseStreamChunks`/`hydrateControllerChunk` path expects: `{index, type,
    /// payload, last_chunk}`), and `type` is the chunk's wire `type` field.
    /// This is the streaming analogue of `duplex_native_stream`'s collect-all
    /// `serde_json::to_value(c)` — the java hydrator handles both shapes.
    #[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
    pub fn send_controller_chunk(&self, chunk: &ControllerOutputChunk) -> Result<(), BaseError> {
        let payload = serde_json::to_string(chunk).map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!(
                    "Failed to serialize ControllerOutputChunk for stream callback: {}",
                    e
                ),
            )
        })?;
        self.send_raw(&chunk.type_, payload.as_str())
    }

    /// Generic push: attach to the JVM and invoke
    /// `JniStreamCallback.onChunk(String type, String payloadJson)`.
    /// Both `send_chunk` (OutputSchema) and `send_controller_chunk`
    /// (ControllerOutputChunk) funnel through here.
    ///
    /// Avoid `block_in_place` here: live drain often runs on the A2A poll /
    /// `spawn_blocking` thread (not a tokio worker). `block_in_place` is a
    /// no-op off-runtime, but on a worker it can interact badly with nested
    /// `Runtime::block_on` from `a2a_native_poll_event`. Plain JNI attach is
    /// enough from both contexts.
    fn send_raw(&self, type_: &str, payload_json: &str) -> Result<(), BaseError> {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "JVM not initialized for stream callback",
            ));
        }

        let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Failed to reconstruct JavaVM: {}", e),
            )
        })?;

        let mut env = vm.attach_current_thread_permanently().map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Failed to attach to JVM: {}", e),
            )
        })?;

        let type_jstr = env.new_string(type_).map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Failed to create type jstring: {}", e),
            )
        })?;
        let payload_jstr = env.new_string(payload_json).map_err(|e| {
            build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Failed to create payload jstring: {}", e),
            )
        })?;

        let result = env.call_method(
            self.callback_ref.as_ref(),
            "onChunk",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&type_jstr.into()),
                JValue::Object(&payload_jstr.into()),
            ],
        );

        match result {
            Ok(_) => Ok(()),
            Err(e) => Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                format!("Java onChunk callback failed: {}", e),
            )),
        }
    }
}

#[cfg(test)]
#[cfg(any(feature = "cockipt_device", feature = "cockipt_device_no_mcp", feature = "l2", feature = "full"))]
mod tests {
    use super::ReplyStreamRouter;

    #[test]
    fn reply_routes_to_owning_stream_not_newest() {
        let mut router = ReplyStreamRouter::default();
        router.push(1);
        router.bind_reply("reply-1", Some(1));
        router.push(2);
        router.bind_reply("reply-2", Some(2));

        assert_eq!(router.owner_of("reply-1"), Some(1));
        assert_eq!(router.owner_of("reply-2"), Some(2));
        // Newest on stack must not steal turn-1 ownership.
        assert_ne!(router.owner_of("reply-1"), router.stack.last().copied());
    }

    #[test]
    fn bind_with_explicit_owner_ignores_newer_stack_top() {
        let mut router = ReplyStreamRouter::default();
        router.push(1);
        router.push(2);
        router.bind_reply("reply-0", Some(1));
        router.bind_reply("reply-1", Some(2));
        assert_eq!(router.owner_of("reply-0"), Some(1));
        assert_eq!(router.owner_of("reply-1"), Some(2));
    }

    #[test]
    fn remove_by_identity_not_blind_pop() {
        let mut router = ReplyStreamRouter::default();
        router.push(1);
        router.bind_reply("reply-1", Some(1));
        router.push(2);
        router.bind_reply("reply-2", Some(2));

        // Older stream ends first (barge end order).
        router.remove(1);
        assert_eq!(router.owner_of("reply-1"), None);
        assert_eq!(router.owner_of("reply-2"), Some(2));
        assert_eq!(router.stack, vec![2]);

        router.remove(2);
        assert!(router.stack.is_empty());
        assert_eq!(router.owner_of("reply-2"), None);
    }

    #[test]
    fn unknown_reply_has_no_owner() {
        let mut router = ReplyStreamRouter::default();
        router.push(1);
        router.bind_reply("reply-1", Some(1));
        assert_eq!(router.owner_of("reply-missing"), None);
    }
}
