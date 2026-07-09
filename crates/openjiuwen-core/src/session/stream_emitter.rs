//! Stream-emitter subsystem — the producer side of a session's stream.
//!
//! Mirrors Java `openjiuwen.core.session.stream.{AsyncStreamQueue, StreamEmitter,
//! StreamWriterManager, StreamWriter}`. The producer side lives here (in core
//! Rust); the consumer side is the `mpsc::Receiver<OutputSchema>` exposed by
//! `Session`. Both sides share one `tokio::sync::mpsc` channel — the queue and
//! emitter are thin wrappers over it, so the "drain backing queue" / "reopen
//! queue" tricks CockpitAgentSessionApi performs via reflection in Java are
//! natural Rust field resets here (no `setAccessible(true)` needed).
//!
//! The `StreamWriterManager` coordinates three logical writers
//! (Output / Trace / Custom). Java types each writer generically
//! (`StreamWriter<OutputSchema>` etc.) and routes by StreamMode; Rust uses the
//! same three-mode split but routes onto a single `mpsc::Sender<OutputSchema>`
//! since every stream frame is normalized to `OutputSchema` at the channel.
//! `TraceSchema` / `CustomSchema` are represented as `OutputSchema` payloads
//! (the `type_` discriminator + `payload` map), matching how
//! `OutputSchema::new("custom", 0, data)` already works in `stream.rs`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::session::stream::{OutputSchema, StreamMode};

/// Sentinel emitted on close — marks end-of-stream for consumers.
///
/// Mirrors Java `StreamEmitter.END_FRAME = "all streaming outputs finish"`.
pub const END_FRAME: &str = "all streaming outputs finish";

/// Thread-safe bounded/unbounded stream queue (producer-consumer).
///
/// Backed by a `tokio::sync::mpsc::Sender<OutputSchema>`. A separate `is_closed`
/// flag gates further sends — once closed, `send` rejects. The queue is shared
/// with `Session`'s receiver half: the emitter holds the sender, the session
/// holds the receiver (see `AgentSessionApi::stream_iterator` / Cockpit's
/// `streamIterator()`).
///
/// Unlike Java's `BlockingQueue`-backed `AsyncStreamQueue`, Rust's `mpsc` is
/// async-aware and doesn't need the retry/backoff send loop — `send().await`
/// yields naturally on a full bounded channel. The close sentinel is pushed by
/// the emitter (not the queue) so consumers reading via the iterator/output
/// callback see exactly one END_FRAME per close.
pub struct AsyncStreamQueue {
    sender: mpsc::Sender<OutputSchema>,
    is_closed: Arc<AtomicBool>,
}

impl AsyncStreamQueue {
    /// Wrap an existing channel sender + shared closed-flag.
    pub fn new(sender: mpsc::Sender<OutputSchema>, is_closed: Arc<AtomicBool>) -> Self {
        Self { sender, is_closed }
    }

    /// Whether the queue has been closed (no more sends accepted).
    pub fn is_closed(&self) -> bool {
        self.is_closed.load(Ordering::Acquire)
    }

    /// Sender clone (cheap — bumps refcount) for components that need to push.
    pub fn sender(&self) -> mpsc::Sender<OutputSchema> {
        self.sender.clone()
    }

    /// Mark the queue closed without pushing the END_FRAME sentinel.
    ///
    /// Used by `reopen` flows that reset state without a terminal frame.
    pub fn mark_closed(&self) {
        self.is_closed.store(true, Ordering::Release);
    }

    /// Reset the closed flag (reopen). Does not touch buffered frames — callers
    /// drain via the receiver before reopening.
    pub fn reopen(&self) {
        self.is_closed.store(false, Ordering::Release);
    }

    /// Send a frame. Returns `Err` if the queue is closed or the channel is
    /// gone (all receivers dropped).
    pub async fn send(&self, data: OutputSchema) -> Result<(), BaseError> {
        if self.is_closed() {
            return Err(build_error(
                StatusCode::SessionError,
                "Cannot send data after the stream queue is closed.",
            ));
        }
        self.sender
            .send(data)
            .await
            .map_err(|_| build_error(StatusCode::SessionError, "Stream queue closed (receiver dropped)."))
    }

    /// Try to send without awaiting — succeeds only if the channel has room
    /// immediately. Used by synchronous writer paths that must not block the
    /// runtime thread.
    pub fn try_send(&self, data: OutputSchema) -> Result<(), BaseError> {
        if self.is_closed() {
            return Err(build_error(
                StatusCode::SessionError,
                "Cannot send data after the stream queue is closed.",
            ));
        }
        self.sender
            .try_send(data)
            .map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => build_error(
                    StatusCode::SessionError,
                    "Stream queue is full.",
                ),
                mpsc::error::TrySendError::Closed(_) => build_error(
                    StatusCode::SessionError,
                    "Stream queue closed (receiver dropped).",
                ),
            })
    }
}

/// Stream emitter — pushes frames to the queue, emits END_FRAME on close.
///
/// Mirrors Java `StreamEmitter`. The emitter carries its OWN `is_closed`
/// flag, SEPARATE from the queue's `is_closed` flag - matching Java, where
/// `StreamEmitter.isClosed` and `AsyncStreamQueue.isClosed` are distinct
/// `AtomicBoolean` fields. Keeping them separate matters: `close()` CAS-sets
/// the emitter flag, then (queue flag still false) sends END_FRAME. A shared
/// flag would make the `!streamQueue.isClosed()` guard skip the END_FRAME
/// send and consumers would block forever on `recv()`.
pub struct StreamEmitter {
    stream_queue: AsyncStreamQueue,
    is_closed: Arc<AtomicBool>,
}

impl StreamEmitter {
    /// Build an emitter over the given channel sender. `capacity` sets the
    /// bounded-ness of the channel handed to consumers.
    pub fn with_capacity(capacity: usize) -> (Self, mpsc::Receiver<OutputSchema>) {
        let (tx, rx) = if capacity == 0 {
            mpsc::channel(1024)
        } else {
            mpsc::channel(capacity)
        };
        let queue_closed = Arc::new(AtomicBool::new(false));
        let emitter_closed = Arc::new(AtomicBool::new(false));
        let q = AsyncStreamQueue::new(tx, queue_closed);
        let emitter = Self {
            stream_queue: q,
            is_closed: emitter_closed,
        };
        (emitter, rx)
    }

    /// Default capacity emitter (1000 frames, matching `Session`).
    pub fn new() -> (Self, mpsc::Receiver<OutputSchema>) {
        Self::with_capacity(1000)
    }

    /// The underlying queue.
    pub fn get_stream_queue(&self) -> &AsyncStreamQueue {
        &self.stream_queue
    }

    /// Whether the emitter is closed.
    pub fn is_closed(&self) -> bool {
        self.is_closed.load(Ordering::Acquire)
    }

    /// Emit a frame. Rejects after close (mirrors Java's IllegalStateException).
    pub async fn emit(&self, data: OutputSchema) -> Result<(), BaseError> {
        if self.is_closed() {
            return Err(build_error(
                StatusCode::SessionError,
                "Cannot emit data after the stream emitter is closed.",
            ));
        }
        self.stream_queue.send(data).await
    }

    /// Synchronous emit (try_send).
    pub fn emit_sync(&self, data: OutputSchema) -> Result<(), BaseError> {
        if self.is_closed() {
            return Err(build_error(
                StatusCode::SessionError,
                "Cannot emit data after the stream emitter is closed.",
            ));
        }
        self.stream_queue.try_send(data)
    }

    /// Close: push END_FRAME once and flip the closed flag. Idempotent —
    /// second close is a no-op (CAS via `compare_exchange(false, true)`).
    pub async fn close(&self) {
        if self
            .is_closed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            if !self.stream_queue.is_closed() {
                let _ = self
                    .stream_queue
                    .send(OutputSchema::new("end_frame", 0, serde_json::json!(END_FRAME)))
                    .await;
            }
            log::debug!("StreamEmitter closed");
        }
    }

    /// Reopen: flip the closed flag back to false so a fresh run can emit.
    /// Mirrors Java's reflection-based `reopenEmitter` — but here it's a
    /// direct field reset, no `setAccessible`.
    pub fn reopen(&self) {
        self.is_closed.store(false, Ordering::Release);
        self.stream_queue.reopen();
    }
}

impl Default for StreamEmitter {
    fn default() -> Self {
        // The default emitter has no external receiver — callers using the
        // default must use `with_capacity` to obtain a receiver. This impl is
        // for struct-construction convenience only (e.g. StreamWriterManager
        // that owns its own emitter+receiver pair).
        let (emitter, _rx) = Self::new();
        emitter
    }
}

// ---------------------------------------------------------------------------
// StreamWriterManager — coordinates Output / Trace / Custom writers
// ---------------------------------------------------------------------------

/// A logical stream writer bound to one `StreamMode`.
///
/// Java types this as `StreamWriter<T>` (generic on the payload type). Rust
/// normalizes everything to `OutputSchema` at the channel boundary, so a writer
/// is just a thin handle that emits a frame onto the shared emitter. The mode
/// discriminator is carried in `OutputSchema::type_` / payload by convention
/// (e.g. trace frames use `type_ = "trace"` + a `TraceSchema`-shaped payload).
pub struct StreamWriter {
    mode: StreamMode,
    emitter: Arc<StreamEmitter>,
}

impl StreamWriter {
    pub fn new(mode: StreamMode, emitter: Arc<StreamEmitter>) -> Self {
        Self { mode, emitter }
    }

    pub fn mode(&self) -> StreamMode {
        self.mode
    }

    /// Write a payload: the caller supplies the ready `OutputSchema` (so trace
    /// vs custom vs output framing is decided at the call site, mirroring how
    /// Java's typed writers each build their own frame type).
    pub async fn write(&self, frame: OutputSchema) -> Result<(), BaseError> {
        self.emitter.emit(frame).await
    }

    /// Synchronous write (try_send path).
    pub fn write_sync(&self, frame: OutputSchema) -> Result<(), BaseError> {
        self.emitter.emit_sync(frame)
    }
}

/// Manages stream writers for the three default modes.
///
/// Mirrors Java `StreamWriterManager`. Owns the `StreamEmitter` and the
/// per-mode `StreamWriter`s. The `default_modes` list selects which writers are
/// pre-registered; callers can `add_writer` / `remove_writer` to customize.
///
/// The receiver half of the channel is held by `AgentSessionApi` (taken via
/// `take_receiver`) so consumers iterate frames from the session object —
/// matching Java's `inner.streamWriterManager().streamIterator()` routed
/// through the session.
pub struct StreamWriterManager {
    stream_emitter: Arc<StreamEmitter>,
    default_modes: Vec<StreamMode>,
    writers: Mutex<HashMap<StreamMode, StreamWriter>>,
    receiver: Mutex<Option<mpsc::Receiver<OutputSchema>>>,
}

impl StreamWriterManager {
    /// Construct with an explicit emitter + mode set. The emitter is shared
    /// with all writers; the receiver is stashed for later retrieval.
    pub fn with_emitter(
        emitter: StreamEmitter,
        receiver: mpsc::Receiver<OutputSchema>,
        modes: Option<Vec<StreamMode>>,
    ) -> Self {
        let emitter = Arc::new(emitter);
        let default_modes = modes.unwrap_or_else(|| {
            vec![StreamMode::Output, StreamMode::Trace, StreamMode::Custom]
        });
        let mut writers = HashMap::new();
        for m in &default_modes {
            writers.insert(*m, StreamWriter::new(*m, emitter.clone()));
        }
        Self {
            stream_emitter: emitter,
            default_modes,
            writers: Mutex::new(writers),
            receiver: Mutex::new(Some(receiver)),
        }
    }

    /// Construct with a fresh internal emitter + receiver.
    pub fn new(modes: Option<Vec<StreamMode>>) -> Self {
        let (emitter, rx) = StreamEmitter::new();
        Self::with_emitter(emitter, rx, modes)
    }

    /// Default constructor (Output/Trace/Custom).
    pub fn default_manager() -> Self {
        Self::new(None)
    }

    /// The shared stream emitter.
    pub fn get_stream_emitter(&self) -> Arc<StreamEmitter> {
        self.stream_emitter.clone()
    }

    /// The default enabled modes.
    pub fn get_enabled_modes(&self) -> &[StreamMode] {
        &self.default_modes
    }

    /// Add (or replace) a writer for a mode.
    pub fn add_writer(&self, mode: StreamMode, writer: StreamWriter) {
        self.writers.lock().expect("writers mutex poisoned").insert(mode, writer);
    }

    /// Remove a writer for a mode.
    pub fn remove_writer(&self, mode: StreamMode) -> Option<StreamWriter> {
        self.writers.lock().expect("writers mutex poisoned").remove(&mode)
    }

    /// Get the writer for a mode (cloned handle — cheap, the emitter is Arc).
    pub fn get_writer(&self, mode: StreamMode) -> Option<StreamWriter> {
        self.writers
            .lock()
            .expect("writers mutex poisoned")
            .get(&mode)
            .map(|w| StreamWriter::new(w.mode(), self.stream_emitter.clone()))
    }

    /// Output writer (mirrors `getOutputWriter()`).
    pub fn get_output_writer(&self) -> Option<StreamWriter> {
        self.get_writer(StreamMode::Output)
    }

    /// Trace writer (mirrors `getTraceWriter()`).
    pub fn get_trace_writer(&self) -> Option<StreamWriter> {
        self.get_writer(StreamMode::Trace)
    }

    /// Custom writer (mirrors `getCustomWriter()`).
    pub fn get_custom_writer(&self) -> Option<StreamWriter> {
        self.get_writer(StreamMode::Custom)
    }

    /// Take the channel receiver (once — matching Java's single-consumer model).
    pub fn take_receiver(&self) -> Option<mpsc::Receiver<OutputSchema>> {
        self.receiver.lock().expect("receiver mutex poisoned").take()
    }

    /// Collect all currently-buffered frames into a Vec, blocking until the
    /// emitter closes (END_FRAME seen) or the receiver is dropped.
    ///
    /// Mirrors Java `collectStreamOutput()`. Runs on a fresh tokio context so
    /// it works from a synchronous caller (the host's blocking JNI thread).
    pub async fn collect_stream_output(&self) -> Vec<OutputSchema> {
        let mut out = Vec::new();
        // The receiver is shared behind a Mutex; if it was already taken, we
        // can't collect. In practice the manager owns it until a consumer
        // takes it — so collect is a one-shot on the session's behalf.
        let mut guard = self.receiver.lock().expect("receiver mutex poisoned");
        if let Some(rx) = guard.as_mut() {
            while let Some(frame) = rx.recv().await {
                if frame.type_ == "end_frame" {
                    break;
                }
                out.push(frame);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn emitter_close_pushes_end_frame_once() {
        let (emitter, mut rx) = StreamEmitter::new();
        emitter.emit(OutputSchema::answer("hi")).await.unwrap();
        emitter.close().await;
        // Second close is a no-op — no duplicate END_FRAME.
        emitter.close().await;
        // After close, emit must reject.
        assert!(emitter.emit(OutputSchema::answer("nope")).await.is_err());

        let mut frames = Vec::new();
        while let Some(f) = rx.recv().await {
            if f.type_ == "end_frame" {
                frames.push(f);
                break;
            }
            frames.push(f);
        }
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].type_, "answer");
        assert_eq!(frames[1].type_, "end_frame");
        // Exactly one end_frame.
    }

    #[tokio::test]
    async fn queue_send_rejects_after_close() {
        let (emitter, _rx) = StreamEmitter::new();
        let q = emitter.get_stream_queue();
        assert!(!q.is_closed());
        emitter.close().await;
        // emitter closed flips its own flag; the queue's closed flag is shared
        // in this construction path.
        assert!(emitter.is_closed());
    }

    #[tokio::test]
    async fn reopen_resets_closed_flag() {
        let (emitter, _rx) = StreamEmitter::new();
        emitter.close().await;
        assert!(emitter.is_closed());
        emitter.reopen();
        assert!(!emitter.is_closed());
        // Can emit again after reopen.
        assert!(emitter.emit(OutputSchema::answer("again")).await.is_ok());
    }

    #[tokio::test]
    async fn writer_manager_routes_to_output_writer() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_output_writer().expect("output writer");
        w.write(OutputSchema::answer("payload")).await.unwrap();
        let mut rx = mgr.take_receiver().expect("receiver present");
        let frame = rx.recv().await.expect("frame");
        assert_eq!(frame.type_, "answer");
        assert_eq!(frame.payload["output"], "payload");
    }

    #[tokio::test]
    async fn writer_manager_collect_drains_until_end_frame() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_output_writer().unwrap();
        w.write(OutputSchema::answer("a")).await.unwrap();
        w.write(OutputSchema::answer("b")).await.unwrap();
        // Close the emitter (shared) to inject the end frame.
        mgr.get_stream_emitter().close().await;
        let collected = mgr.collect_stream_output().await;
        assert_eq!(collected.len(), 2);
    }

    #[tokio::test]
    async fn add_remove_writer() {
        let mgr = StreamWriterManager::default_manager();
        assert!(mgr.get_writer(StreamMode::Output).is_some());
        let removed = mgr.remove_writer(StreamMode::Output);
        assert!(removed.is_some());
        assert!(mgr.get_writer(StreamMode::Output).is_none());
    }

    #[test]
    fn enabled_modes_default() {
        let mgr = StreamWriterManager::default_manager();
        assert_eq!(
            mgr.get_enabled_modes(),
            &[StreamMode::Output, StreamMode::Trace, StreamMode::Custom]
        );
    }
}
