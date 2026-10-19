use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::tools::{with_tool_timeout, Tool, ToolCard, ToolSessionChannel};

use crate::abi::{
    take_owned_json, OpenJiuwenError, OpenJiuwenJsonView, OpenJiuwenOwnedJson,
    OpenJiuwenToolCallbacks, STATUS_OK,
};

struct CallbackState {
    userdata: *mut c_void,
    invoke: crate::abi::OpenJiuwenToolInvokeFn,
    destroy: Option<crate::abi::OpenJiuwenUserdataDestroyFn>,
}

unsafe impl Send for CallbackState {}
unsafe impl Sync for CallbackState {}

impl Drop for CallbackState {
    fn drop(&mut self) {
        if let Some(destroy) = self.destroy {
            unsafe { destroy(self.userdata) };
        }
    }
}

// ============================================================
// Session channel slot for C tool callbacks (thread-local)
//
// `invoke_with_channel` runs the C callback on a `spawn_blocking` thread and
// stores an *owned* channel bridge in this TLS slot. When the C callback
// calls back into the library (`openjiuwen_tool_wait_for_user_input`) the
// wait entry point reads the slot on the same thread.
//
// The slot holds no reference (raw or shared) into the async dispatch
// context: the borrowed `&dyn ToolSessionChannel` stays on the async side,
// and the blocking thread only ever sees the session id, an owned stream
// sender and a cancellation flag. When the async side is dropped (agent run
// cancelled), the sender fails and the pending interaction wait resolves as
// CANCELLED — nothing can dangle (check.md P1).
// ============================================================

/// One stream chunk forwarded from the C callback thread to the session
/// channel on the async side.
struct StreamChunk {
    chunk_type: String,
    index: u32,
    payload: serde_json::Value,
}

/// State shared between the async dispatch (`invoke_with_channel`) and the
/// blocking C callback thread.
struct InvokeShared {
    /// Set when the async side has been dropped: the tool invocation is
    /// cancelled and any in-flight wait must stop.
    cancelled: AtomicBool,
    /// Broker request id of the interaction currently being waited for on
    /// the blocking thread, so the async drop path can wake it (a broker
    /// cancel drops the oneshot sender and the wait resolves as CANCELLED).
    pending_request: Mutex<Option<String>>,
}

thread_local! {
    static CHANNEL_SLOT: RefCell<Option<ChannelSlot>> = const { RefCell::new(None) };
}

/// Owned bridge visible to the C callback thread. Everything here is owned
/// (no borrows from the agent run), so the slot can outlive an async-side
/// cancellation without dangling.
#[derive(Clone)]
struct ChannelSlot {
    session_id: String,
    agent_id: String,
    handle: tokio::runtime::Handle,
    tx: tokio::sync::mpsc::UnboundedSender<StreamChunk>,
    shared: Arc<InvokeShared>,
}

/// Restores the previous slot (nested invocations stay correct) on scope
/// exit.
struct ChannelSlotGuard {
    previous: Option<ChannelSlot>,
}

fn enter_channel_slot(slot: ChannelSlot) -> ChannelSlotGuard {
    let previous = CHANNEL_SLOT.with(|cell| cell.borrow_mut().replace(slot));
    ChannelSlotGuard { previous }
}

impl Drop for ChannelSlotGuard {
    fn drop(&mut self) {
        CHANNEL_SLOT.with(|cell| {
            *cell.borrow_mut() = self.previous.take();
        });
    }
}

pub struct CallbackTool {
    card: ToolCard,
    state: Arc<CallbackState>,
}

impl CallbackTool {
    pub fn new(card: ToolCard, callbacks: OpenJiuwenToolCallbacks) -> Result<Self, String> {
        let invoke = callbacks
            .invoke
            .ok_or_else(|| "tool callback invoke function is null".to_string())?;
        Ok(Self {
            card,
            state: Arc::new(CallbackState {
                userdata: callbacks.userdata,
                invoke,
                destroy: callbacks.destroy,
            }),
        })
    }
}

fn call_c(state: &CallbackState, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
    let bytes = serde_json::to_vec(&inputs)
        .map_err(|e| build_error(StatusCode::ToolExecutionError, e.to_string()))?;
    let input = OpenJiuwenJsonView {
        data: bytes.as_ptr(),
        size: bytes.len(),
    };
    let mut output = OpenJiuwenOwnedJson::default();
    let mut error = OpenJiuwenError::default();
    let status = unsafe { (state.invoke)(state.userdata, input, &mut output, &mut error) };

    if status != STATUS_OK {
        let message = unsafe {
            if error.message.data.is_null() {
                format!("C/C++ tool callback failed with status {status}")
            } else {
                let slice = std::slice::from_raw_parts(error.message.data, error.message.size);
                String::from_utf8_lossy(slice).into_owned()
            }
        };
        unsafe { crate::abi::clear_error(&mut error) };
        unsafe { crate::abi::free_owned_json(&mut output) };
        return Err(build_error(StatusCode::ToolExecutionError, message));
    }

    let output = unsafe { take_owned_json(&mut output) };
    unsafe { crate::abi::clear_error(&mut error) };
    if output.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_slice(&output).map_err(|e| {
        build_error(
            StatusCode::ToolExecutionError,
            format!("C/C++ tool callback returned invalid JSON: {e}"),
        )
    })
}

/// Wakes an in-flight interaction wait when the async dispatch side goes
/// away (agent run cancelled / future dropped before the blocking task
/// finished).
struct InvokeGuard(Arc<InvokeShared>);

impl Drop for InvokeGuard {
    fn drop(&mut self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
        if let Some(request_id) = self
            .0
            .pending_request
            .lock()
            .ok()
            .and_then(|mut pending| pending.take())
        {
            crate::agent::interaction_broker().cancel(&request_id);
        }
    }
}

#[async_trait]
impl Tool for CallbackTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        let state = Arc::clone(&self.state);
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => handle
                .spawn_blocking(move || call_c(&state, inputs))
                .await
                .map_err(|error| {
                    build_error(
                        StatusCode::ToolExecutionError,
                        format!("C tool callback join failed: {error}"),
                    )
                })?,
            Err(_) => call_c(&self.state, inputs),
        }
    }

    async fn invoke_with_channel(
        &self,
        channel: &dyn ToolSessionChannel,
        inputs: serde_json::Value,
    ) -> Result<serde_json::Value, BaseError> {
        let state = self.state.clone();
        with_tool_timeout(self.invoke_timeout(), self.card().name(), async move {
            run_blocking_with_channel(channel, move || call_c(&state, inputs)).await
        })
        .await
    }
}

/// Shared dispatch for C-implemented streaming callers: runs `task` on a
/// dedicated blocking thread with the owned channel bridge installed (so C
/// callbacks on that thread can emit stream chunks / wait for user input),
/// and forwards every emitted chunk to the session channel until the task
/// finishes. Used by the C tool callbacks and the agent-delegate trampoline
/// (check.md P6).
///
/// The `&dyn ToolSessionChannel` borrow never leaves the async side; the
/// blocking thread only sees the owned slot, so a dropped (cancelled)
/// future cannot leave a dangling pointer behind (check.md P1).
pub(crate) async fn run_blocking_with_channel<T, F>(
    channel: &dyn ToolSessionChannel,
    task: F,
) -> Result<T, BaseError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, BaseError> + Send + 'static,
{
    // The C callback may block for a long time (waiting for a user reply
    // through wait_for_user_input), so it must not run on a tokio worker.
    // spawn_blocking gives it a dedicated thread; the TLS slot set inside
    // makes the *owned* channel bridge visible to the wait / emit entry
    // points on that thread.
    let handle = tokio::runtime::Handle::try_current().map_err(|_| {
        build_error(
            StatusCode::ToolExecutionError,
            "C tool callback requires a tokio runtime",
        )
    })?;
    let session_id = channel.channel_session_id().to_string();
    let agent_id = channel.channel_agent_id().unwrap_or_default().to_string();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<StreamChunk>();
    let shared = Arc::new(InvokeShared {
        cancelled: AtomicBool::new(false),
        pending_request: Mutex::new(None),
    });
    let slot_shared = Arc::clone(&shared);
    let mut join = tokio::task::spawn_blocking(move || {
        let _slot = enter_channel_slot(ChannelSlot {
            session_id,
            agent_id,
            handle,
            tx,
            shared: slot_shared,
        });
        task()
    });
    // When this future is dropped (agent run cancelled), wake any in-flight
    // wait: the blocking task then observes failed sends / a resolved broker
    // wait and finishes on its own.
    let _guard = InvokeGuard(Arc::clone(&shared));

    // Forward chunks the C callback emits to the session channel while the
    // callback runs.
    let output = loop {
        let chunk = tokio::select! {
            result = &mut join => break result,
            chunk = rx.recv() => chunk,
        };
        let chunk = match chunk {
            Some(chunk) => chunk,
            // All senders dropped: the blocking task is finishing. Its
            // JoinHandle may resolve a moment later — await it here.
            None => break join.await,
        };
        channel
            .emit_stream_chunk(&chunk.chunk_type, chunk.index, chunk.payload)
            .await
            .map_err(|message| {
                build_error(
                    StatusCode::ToolExecutionError,
                    format!("session stream emit failed: {message}"),
                )
            })?;
    };
    // Join may become ready while deltas are still queued. Flush them before
    // returning the tool result, otherwise a fast host can lose its last events.
    while let Ok(chunk) = rx.try_recv() {
        channel.emit_stream_chunk(&chunk.chunk_type, chunk.index, chunk.payload)
            .await.map_err(|message| build_error(StatusCode::ToolExecutionError, message))?;
    }
    match output {
        Ok(result) => result,
        Err(e) => Err(build_error(
            StatusCode::ToolExecutionError,
            format!("C tool callback task failed: {e}"),
        )),
    }
}

/// Cross-thread host callbacks retain only owned identity/channel state.
pub struct OwnedInvocationChannel { slot: ChannelSlot }

#[no_mangle]
pub extern "C" fn openjiuwen_tool_channel_capture() -> *mut OwnedInvocationChannel {
    CHANNEL_SLOT.with(|cell| cell.borrow().as_ref().map(|slot|
        Box::into_raw(Box::new(OwnedInvocationChannel { slot: slot.clone() }))
    ).unwrap_or(std::ptr::null_mut()))
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_tool_channel_free(channel: *mut OwnedInvocationChannel) {
    if !channel.is_null() { drop(Box::from_raw(channel)); }
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_tool_channel_cancelled(channel: *const OwnedInvocationChannel) -> bool {
    channel.as_ref().map(|c| c.slot.shared.cancelled.load(Ordering::SeqCst) || c.slot.tx.is_closed()).unwrap_or(true)
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_tool_channel_identity(
    channel: *const OwnedInvocationChannel, output: *mut OpenJiuwenOwnedJson, error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let channel = channel.as_ref().ok_or_else(|| crate::invalid("channel is null"))?;
        if output.is_null() { return Err(crate::invalid("output is null")); }
        *output = crate::abi::owned_json(&serde_json::json!({
            "session_id": channel.slot.session_id, "agent_id": channel.slot.agent_id,
        })).map_err(crate::invalid)?;
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_tool_channel_emit(
    channel: *const OwnedInvocationChannel, payload: OpenJiuwenJsonView, error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let channel = channel.as_ref().ok_or_else(|| crate::invalid("channel is null"))?;
        let payload = crate::abi::json_from_view(payload).map_err(crate::invalid)?;
        if openjiuwen_tool_channel_cancelled(channel) { return Err((crate::abi::STATUS_CLOSED, "channel closed".into())); }
        channel.slot.tx.send(StreamChunk { chunk_type: "host_stream".into(), index: 0, payload })
            .map_err(|_| (crate::abi::STATUS_CLOSED, "channel closed".into()))?;
        Ok(STATUS_OK)
    })
}

/// Why a chunk emit failed — the distinction matters to the C++ caller: a
/// closed channel means the parent agent run is gone (cancel the
/// sub-agent), a missing slot just means the invocation is not
/// session-scoped (nothing to forward, nothing to cancel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmitChunkError {
    /// No session-scoped invocation is running on this thread.
    NoInvocation,
    /// The async dispatch side is gone (agent run cancelled).
    Closed,
}

/// Emit one stream chunk on the session channel of the tool invocation
/// running on this thread — the agent-delegate trampoline forwards sub-agent
/// stream events through it (check.md P6).
pub(crate) fn emit_stream_chunk(
    chunk_type: &str,
    index: u32,
    payload: serde_json::Value,
) -> Result<(), EmitChunkError> {
    let sent = CHANNEL_SLOT.with(|cell| {
        let slot = cell.borrow();
        match slot.as_ref() {
            Some(slot) => Some(
                slot.tx
                    .send(StreamChunk {
                        chunk_type: chunk_type.to_string(),
                        index,
                        payload,
                    })
                    .map_err(|_| EmitChunkError::Closed),
            ),
            None => None,
        }
    });
    match sent {
        Some(result) => result,
        None => Err(EmitChunkError::NoInvocation),
    }
}

/// Session id of the tool invocation running on this thread — the C++
/// agent-delegate trampoline registers its cancellation entry under it
/// (check.md P6).
pub(crate) fn current_invocation_session() -> Option<String> {
    CHANNEL_SLOT.with(|cell| cell.borrow().as_ref().map(|slot| slot.session_id.clone()))
}

// ============================================================
// Host-side user input wait (called from inside a C tool callback)
// ============================================================

struct ToolInteractionGuard {
    request_id: String,
    armed: bool,
}

impl ToolInteractionGuard {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ToolInteractionGuard {
    fn drop(&mut self) {
        if self.armed {
            crate::agent::interaction_broker().cancel(&self.request_id);
        }
    }
}

/// Blocking wait for a host-side user reply; mirrors
/// `InteractionTool::invoke_with_channel` for tools implemented in C/C++.
///
/// Must be called from the C tool callback thread (the TLS slot set by
/// `invoke_with_channel`): registers with the process-global broker, emits
/// an interaction event on the session stream, then waits for
/// `openjiuwen_react_agent_submit_user_input_response`.
///
/// `request`: `{"feedback": string, "inputType": int (0 TEXT/1 CHOICE/2
/// NUMERIC/3 PHOTO), "timeoutMs": int, "options": [string], "agentId"?
/// : string}` — returns `{"responseType": int (0 SUCCESS/1 TIMEOUT/2
/// CANCELLED/3 ERROR), "userInput": string, "errorMessage": string}`.
pub fn wait_for_user_input(request: serde_json::Value) -> Result<serde_json::Value, String> {
    let (session_id, handle, tx, shared) = CHANNEL_SLOT
        .with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|slot| {
                    (
                        slot.session_id.clone(),
                        slot.handle.clone(),
                        slot.tx.clone(),
                        Arc::clone(&slot.shared),
                    )
                })
        })
        .ok_or_else(|| {
            "wait_for_user_input requires a session-scoped tool invocation \
             (not called from a C tool callback, or the agent run has no session)"
                .to_string()
        })?;

    let agent_id = request
        .get("agentId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    static NEXT_TOOL_INTERACTION_ID: AtomicU64 = AtomicU64::new(1);
    let request_id = format!(
        "{}-tool-interaction-{}",
        session_id,
        NEXT_TOOL_INTERACTION_ID.fetch_add(1, Ordering::Relaxed)
    );
    wait_core(
        &handle,
        request_id,
        &session_id,
        &agent_id,
        &request,
        Some(shared),
        |event| {
            // Forward through the owned sender: the async side holds the
            // real channel and calls `emit_stream_chunk`. A failed send
            // means the dispatch side is gone (agent run cancelled).
            tx.send(StreamChunk {
                chunk_type: "interaction".to_string(),
                index: 0,
                payload: event,
            })
            .map_err(|_| "session stream closed (agent run cancelled?)".to_string())
        },
    )
}

/// Component-side wait: the session/agent ids come from the C++ host's
/// `RuntimeContext` (no tool TLS slot on this path) and the interaction
/// event is delivered through the host-supplied `emit` closure (typically
/// forwarding to the workflow stream callback).
///
/// `emit` is invoked exactly once, after the broker registration succeeds
/// and before the wait starts. Safe from any thread (including tokio
/// workers — the timed wait rides a dedicated OS thread).
pub fn wait_for_user_input_with_emit(
    handle: &tokio::runtime::Handle,
    session_id: &str,
    agent_id: &str,
    request: serde_json::Value,
    emit: impl FnOnce(serde_json::Value) -> Result<(), String>,
) -> Result<serde_json::Value, String> {
    static NEXT_COMPONENT_INTERACTION_ID: AtomicU64 = AtomicU64::new(1);
    let request_id = format!(
        "{}-component-interaction-{}",
        session_id,
        NEXT_COMPONENT_INTERACTION_ID.fetch_add(1, Ordering::Relaxed)
    );
    wait_core(handle, request_id, session_id, agent_id, &request, None, emit)
}

/// Shared broker round-trip: validate the request, register, emit the
/// interaction event, then block until the reply / timeout / cancel.
///
/// `shared` is present on the tool path (so the async dispatch side can
/// wake this wait on cancellation) and absent on the component path (the
/// component wait is tied to the workflow run itself).
fn wait_core(
    handle: &tokio::runtime::Handle,
    request_id: String,
    session_id: &str,
    agent_id: &str,
    request: &serde_json::Value,
    shared: Option<Arc<InvokeShared>>,
    emit: impl FnOnce(serde_json::Value) -> Result<(), String>,
) -> Result<serde_json::Value, String> {
    if session_id.is_empty() {
        return Err("wait_for_user_input requires a session id".to_string());
    }
    let feedback = request
        .get("feedback")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if feedback.is_empty() {
        return Err("wait_for_user_input requires feedback".to_string());
    }
    // Legacy protocol: inputType is a digit string on the wire.
    let input_type = match request.get("inputType").and_then(|v| v.as_i64()) {
        Some(1) => "1",
        Some(2) => "2",
        Some(3) => "3",
        _ => "0",
    };
    let timeout_ms = request
        .get("timeoutMs")
        .and_then(|v| v.as_u64())
        .filter(|v| *v > 0)
        .unwrap_or(30_000);
    let options = request
        .get("options")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    let event = serde_json::json!({
        "interactionId": request_id,
        "feedback": feedback,
        "inputType": input_type,
        "options": options,
        "timeoutMs": timeout_ms,
    });
    let receiver = crate::agent::interaction_broker().register(
        request_id.clone(),
        session_id.to_string(),
        agent_id.to_string(),
    )?;
    let mut guard = ToolInteractionGuard {
        request_id: request_id.clone(),
        armed: true,
    };
    // Publish the pending id so a concurrent async-side cancel can wake
    // this wait, then re-check the cancel flag (the cancel may have fired
    // between the registration and the publish — in that window it missed
    // our id, so we self-cancel here).
    if let Some(shared) = &shared {
        if let Ok(mut pending) = shared.pending_request.lock() {
            *pending = Some(request_id.clone());
        }
        if shared.cancelled.load(Ordering::SeqCst) {
            crate::agent::interaction_broker().cancel(&request_id);
            guard.disarm();
            return Ok(serde_json::json!({
                "responseType": 2,
                "userInput": "",
                "errorMessage": "interaction request cancelled",
            }));
        }
    }
    emit(event)?;
    // The timed wait rides a dedicated OS thread: this function may be
    // called from a tokio worker (workflow component callbacks run inside
    // the engine's async node execution), where `Handle::block_on` would
    // panic with "cannot block the current thread from within a runtime".
    // A fresh thread has no such constraint; the timeout future must be
    // built inside it so the timer registers on that thread's context.
    let wait_thread = {
        let handle = handle.clone();
        std::thread::Builder::new()
            .name("jiuwen-interaction-wait".to_string())
            .spawn(move || {
                handle.block_on(async {
                    tokio::time::timeout(Duration::from_millis(timeout_ms), receiver).await
                })
            })
            .map_err(|e| format!("failed to spawn interaction wait thread: {e}"))?
    };
    let response = wait_thread
        .join()
        .map_err(|_| "interaction wait thread panicked".to_string())?;
    match response {
        Ok(Ok(value)) => {
            guard.disarm();
            if let Some(shared) = &shared {
                if let Ok(mut pending) = shared.pending_request.lock() {
                    *pending = None;
                }
            }
            Ok(serde_json::json!({
                "responseType": value.get("responseType").and_then(|v| v.as_i64()).unwrap_or(3),
                "userInput": value.get("userInput").and_then(|v| v.as_str()).unwrap_or(""),
                "errorMessage": value.get("errorMessage").and_then(|v| v.as_str()).unwrap_or(""),
            }))
        }
        // The broker entry was removed (cancelled) without a reply.
        Ok(Err(_)) => {
            guard.disarm();
            if let Some(shared) = &shared {
                if let Ok(mut pending) = shared.pending_request.lock() {
                    *pending = None;
                }
            }
            Ok(serde_json::json!({
                "responseType": 2,
                "userInput": "",
                "errorMessage": "interaction request cancelled",
            }))
        }
        Err(_) => Ok(serde_json::json!({
            "responseType": 1,
            "userInput": "",
            "errorMessage": "user input timed out",
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestState {
        calls: Arc<AtomicUsize>,
        drops: Arc<AtomicUsize>,
    }

    unsafe extern "C" fn invoke(
        userdata: *mut c_void,
        inputs: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let state = &*(userdata as *const TestState);
        state.calls.fetch_add(1, Ordering::SeqCst);
        let input = std::slice::from_raw_parts(inputs.data, inputs.size);
        let input: serde_json::Value = serde_json::from_slice(input).unwrap();
        *output = crate::abi::owned_json(&serde_json::json!({"echo": input})).unwrap();
        STATUS_OK
    }

    unsafe extern "C" fn destroy(userdata: *mut c_void) {
        let state = Box::from_raw(userdata as *mut TestState);
        state.drops.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn callback_tool_roundtrip_and_destroy() {
        let calls = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let userdata = Box::into_raw(Box::new(TestState {
            calls: calls.clone(),
            drops: drops.clone(),
        })) as *mut c_void;
        let callbacks = OpenJiuwenToolCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenToolCallbacks>() as u32,
            userdata,
            invoke: Some(invoke),
            destroy: Some(destroy),
        };
        let tool = CallbackTool::new(ToolCard::new("echo", "echo", "echo"), callbacks).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime
            .block_on(tool.invoke(serde_json::json!({"value": 7})))
            .unwrap();
        assert_eq!(result, serde_json::json!({"echo": {"value": 7}}));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        drop(tool);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    // ---- wait_for_user_input (tool-mediated interaction) ----

    struct MockChannel;

    #[tokio::test]
    async fn owned_channel_forwards_every_queued_chunk_from_a_host_worker() {
        struct Collector(Mutex<Vec<serde_json::Value>>);
        #[async_trait]
        impl ToolSessionChannel for Collector {
            fn channel_session_id(&self) -> &str { "owned-channel-session" }
            async fn emit_stream_chunk(&self, _: &str, _: u32, payload: serde_json::Value) -> Result<(), String> {
                self.0.lock().unwrap().push(payload);
                Ok(())
            }
        }
        let collector = Collector(Mutex::new(Vec::new()));
        let retained = run_blocking_with_channel(&collector, || {
            let channel = openjiuwen_tool_channel_capture() as usize;
            assert_ne!(channel, 0);
            std::thread::spawn(move || {
                for n in 0..512 {
                    let bytes = serde_json::to_vec(&serde_json::json!({"n": n})).unwrap();
                    let mut error = OpenJiuwenError::default();
                    assert_eq!(unsafe { openjiuwen_tool_channel_emit(channel as *const _,
                        OpenJiuwenJsonView { data: bytes.as_ptr(), size: bytes.len() }, &mut error) }, STATUS_OK);
                }
            }).join().unwrap();
            Ok(channel)
        }).await.unwrap();
        let chunks = collector.0.lock().unwrap();
        assert_eq!(chunks.len(), 512);
        assert_eq!(chunks.last().unwrap()["n"], 511);
        // The handle outlives the invoking future, without borrowing its Session.
        assert!(unsafe { openjiuwen_tool_channel_cancelled(retained as *const _) });
        unsafe { openjiuwen_tool_channel_free(retained as *mut _) };
    }

    #[async_trait]
    impl ToolSessionChannel for MockChannel {
        fn channel_session_id(&self) -> &str {
            "wait-test-session"
        }

        async fn emit_stream_chunk(
            &self,
            _chunk_type: &str,
            _index: u32,
            payload: serde_json::Value,
        ) -> Result<(), String> {
            // Host side: see the interaction event and reply through the
            // broker (as SubmitUserInputResponse would).
            let interaction_id = payload
                .get("interactionId")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            crate::agent::interaction_broker()
                .submit(
                    &interaction_id,
                    "wait-test-session",
                    None,
                    serde_json::json!({
                        "responseType": 0,
                        "userInput": "host reply",
                    }),
                )
                .map_err(|e| e.to_string())
        }
    }

    unsafe extern "C" fn invoke_waits_for_user(
        _userdata: *mut c_void,
        _inputs: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        // Mirrors the C++ shim: call the C ABI wait entry point from the
        // callback thread.
        let request = serde_json::json!({
            "feedback": "pick one",
            "inputType": 1,
            "timeoutMs": 5000,
            "options": ["a", "b"],
        });
        let request_text = request.to_string();
        let mut reply = OpenJiuwenOwnedJson::default();
        let mut error = OpenJiuwenError::default();
        let status = crate::openjiuwen_tool_wait_for_user_input(
            OpenJiuwenJsonView {
                data: request_text.as_ptr(),
                size: request_text.len(),
            },
            &mut reply,
            &mut error,
        );
        if status != STATUS_OK {
            return status;
        }
        *output = reply;
        STATUS_OK
    }

    #[test]
    fn callback_tool_wait_for_user_input_roundtrip() {
        let callbacks = OpenJiuwenToolCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenToolCallbacks>() as u32,
            userdata: std::ptr::null_mut(),
            invoke: Some(invoke_waits_for_user),
            destroy: None,
        };
        let tool = CallbackTool::new(ToolCard::new("asker", "asker", "asker"), callbacks).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime.block_on(tool.invoke_with_channel(&MockChannel, serde_json::json!({})));
        let result = result.unwrap();
        assert_eq!(
            result,
            serde_json::json!({
                "responseType": 0,
                "userInput": "host reply",
                "errorMessage": "",
            })
        );
    }

    #[test]
    fn wait_for_user_input_times_out_when_no_reply() {
        struct SilentChannel;
        #[async_trait]
        impl ToolSessionChannel for SilentChannel {
            fn channel_session_id(&self) -> &str {
                "wait-timeout-session"
            }
            async fn emit_stream_chunk(
                &self,
                _chunk_type: &str,
                _index: u32,
                _payload: serde_json::Value,
            ) -> Result<(), String> {
                Ok(()) // host never replies
            }
        }

        let callbacks = OpenJiuwenToolCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenToolCallbacks>() as u32,
            userdata: std::ptr::null_mut(),
            invoke: Some(invoke_waits_for_user_short_timeout),
            destroy: None,
        };
        let tool = CallbackTool::new(ToolCard::new("asker", "asker", "asker"), callbacks).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime.block_on(tool.invoke_with_channel(&SilentChannel, serde_json::json!({})));
        let result = result.unwrap();
        assert_eq!(result["responseType"], 1); // TIMEOUT
    }

    unsafe extern "C" fn invoke_waits_for_user_short_timeout(
        _userdata: *mut c_void,
        _inputs: OpenJiuwenJsonView,
        output: *mut OpenJiuwenOwnedJson,
        _error: *mut OpenJiuwenError,
    ) -> i32 {
        let request = serde_json::json!({
            "feedback": "pick one",
            "inputType": 0,
            "timeoutMs": 50,
        });
        let request_text = request.to_string();
        let mut reply = OpenJiuwenOwnedJson::default();
        let mut error = OpenJiuwenError::default();
        let status = crate::openjiuwen_tool_wait_for_user_input(
            OpenJiuwenJsonView {
                data: request_text.as_ptr(),
                size: request_text.len(),
            },
            &mut reply,
            &mut error,
        );
        if status != STATUS_OK {
            return status;
        }
        *output = reply;
        STATUS_OK
    }

    #[test]
    fn wait_for_user_input_rejects_missing_session_channel() {
        // Called on a plain test thread: no TLS slot is set.
        let error = wait_for_user_input(serde_json::json!({"feedback": "hi"}));
        assert!(error.is_err());
    }

    #[test]
    fn cancelled_dispatch_resolves_the_wait_as_cancelled() {
        // P1 回归：父 future 在 C 回调等待期间被取消（drop），等待必须被
        // 唤醒并以 CANCELLED 结束，而不是悬空/崩溃或等满 10s 超时。
        struct SlowChannel;
        #[async_trait]
        impl ToolSessionChannel for SlowChannel {
            fn channel_session_id(&self) -> &str {
                "wait-cancel-session"
            }
            async fn emit_stream_chunk(
                &self,
                _chunk_type: &str,
                _index: u32,
                _payload: serde_json::Value,
            ) -> Result<(), String> {
                Ok(()) // 模拟 UI 慢速：不回复，等取消唤醒。
            }
        }

        // C 回调把实际收到的 wait 回复记录下来（取消路径下这条记录
        // 就是"等待被唤醒"的证据）。
        static RECORDED: std::sync::Mutex<Option<serde_json::Value>> = std::sync::Mutex::new(None);
        unsafe extern "C" fn invoke_record_cancel(
            _userdata: *mut c_void,
            _inputs: OpenJiuwenJsonView,
            _output: *mut OpenJiuwenOwnedJson,
            _error: *mut OpenJiuwenError,
        ) -> i32 {
            let request = serde_json::json!({
                "feedback": "pick one",
                "inputType": 0,
                "timeoutMs": 10_000,
            });
            let request_text = request.to_string();
            let mut reply = OpenJiuwenOwnedJson::default();
            let mut error = OpenJiuwenError::default();
            let status = crate::openjiuwen_tool_wait_for_user_input(
                OpenJiuwenJsonView {
                    data: request_text.as_ptr(),
                    size: request_text.len(),
                },
                &mut reply,
                &mut error,
            );
            if status != STATUS_OK {
                return status;
            }
            let bytes = unsafe { take_owned_json(&mut reply) };
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                *RECORDED.lock().unwrap() = Some(value);
            }
            STATUS_OK
        }

        let callbacks = OpenJiuwenToolCallbacks {
            struct_size: std::mem::size_of::<OpenJiuwenToolCallbacks>() as u32,
            userdata: std::ptr::null_mut(),
            invoke: Some(invoke_record_cancel),
            destroy: None,
        };
        let tool = CallbackTool::new(ToolCard::new("asker", "asker", "asker"), callbacks).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        {
            let tool = tool;
            let invoke = runtime.spawn(async move {
                let _ = tool
                    .invoke_with_channel(&SlowChannel, serde_json::json!({}))
                    .await;
            });
            // 等一小会让 C 回调进入等待，然后放弃 future（模拟 Agent 取消）。
            std::thread::sleep(Duration::from_millis(200));
            invoke.abort();
            let _ = runtime.block_on(invoke);
        }
        // 阻塞任务必须在远小于 timeoutMs（10s）的时间内被唤醒并以
        // CANCELLED 收尾 —— 2 秒内应观察到 responseType == 2。
        let mut observed = None;
        for _ in 0..40 {
            if let Some(value) = RECORDED.lock().unwrap().take() {
                observed = Some(value);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let observed =
            observed.expect("cancelled dispatch must wake the in-flight wait");
        assert_eq!(observed["responseType"], 2, "expected CANCELLED, got {observed}");
    }

    #[test]
    fn component_wait_with_emit_roundtrip() {
        // Component path: no TLS slot, session id + emit closure supplied by
        // the host. The "UI" side replies through the broker once the
        // interaction event has been emitted.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let handle = runtime.handle().clone();
        let (tx, rx) = std::sync::mpsc::channel::<serde_json::Value>();
        let waiter = std::thread::spawn(move || {
            wait_for_user_input_with_emit(
                &handle,
                "sess-comp",
                "agent-comp",
                serde_json::json!({
                    "feedback": "pick one",
                    "inputType": 1,
                    "timeoutMs": 10_000,
                    "options": ["a", "b"],
                }),
                |event| tx.send(event).map_err(|e| e.to_string()),
            )
        });
        let event = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("interaction event emitted");
        let interaction_id = event["interactionId"].as_str().unwrap().to_string();
        assert_eq!(event["feedback"], "pick one");
        crate::agent::interaction_broker()
            .submit(
                &interaction_id,
                "sess-comp",
                Some("agent-comp"),
                serde_json::json!({
                    "responseType": 0,
                    "userInput": "a",
                    "errorMessage": "",
                }),
            )
            .expect("submit succeeds");
        let reply = waiter.join().expect("waiter thread").expect("wait result");
        assert_eq!(reply["responseType"], 0);
        assert_eq!(reply["userInput"], "a");
    }

    #[test]
    fn component_wait_with_emit_works_inside_a_tokio_worker() {
        // P2(a) 回归：组件回调可能运行在 tokio worker 上（引擎的异步节点
        // 执行），等待不能再走调用线程的 block_on（嵌套运行时错误）。
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let handle = runtime.handle().clone();
        let (tx, rx) = std::sync::mpsc::channel::<serde_json::Value>();
        let reply = runtime.spawn(async move {
            wait_for_user_input_with_emit(
                &handle,
                "sess-worker",
                "agent-worker",
                serde_json::json!({
                    "feedback": "pick one",
                    "inputType": 0,
                    "timeoutMs": 10_000,
                }),
                |event| tx.send(event).map_err(|e| e.to_string()),
            )
        });
        let event = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("interaction event emitted");
        let interaction_id = event["interactionId"].as_str().unwrap().to_string();
        crate::agent::interaction_broker()
            .submit(
                &interaction_id,
                "sess-worker",
                Some("agent-worker"),
                serde_json::json!({
                    "responseType": 0,
                    "userInput": "ok",
                    "errorMessage": "",
                }),
            )
            .expect("submit succeeds");
        let reply = runtime
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(10), reply).await
            })
            .expect("wait future")
            .expect("join")
            .expect("wait result");
        assert_eq!(reply["responseType"], 0);
        assert_eq!(reply["userInput"], "ok");
    }

    #[test]
    fn component_wait_with_emit_requires_session() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let error = wait_for_user_input_with_emit(
            runtime.handle(),
            "",
            "",
            serde_json::json!({"feedback": "hi"}),
            |_| Ok(()),
        );
        assert!(error.is_err());
    }
}
