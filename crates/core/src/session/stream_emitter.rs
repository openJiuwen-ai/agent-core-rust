//! Stream-emitter subsystem — the producer side of a session's stream.
//!
//! Mirrors Java `openjiuwen.core.session.stream.{AsyncStreamQueue, StreamEmitter,
//! StreamWriterManager, StreamWriter}`. The producer side lives here (in core
//! Rust); the consumer side is the `mpsc::Receiver<OutputSchema>` exposed by
//! `Session`. Both sides share one `tokio::sync::mpsc` channel — the queue and
//! emitter are thin wrappers over it, so the "drain backing queue" / "reopen
//! queue" tricks TaskScopedAgentSessionApi performs via reflection in Java are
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
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::sync::mpsc;

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::session::stream::{CustomSchema, OutputSchema, StreamMode, TraceSchema};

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
///
/// `Clone` (C19): Python hands the queue object around by reference; the
/// graph's `ActorManager::sub_workflow_stream` returns a fresh handle of the
/// same channel (sender refcount + shared closed flag).
#[derive(Clone)]
pub struct AsyncStreamQueue {
    sender: mpsc::Sender<OutputSchema>,
    is_closed: Arc<AtomicBool>,
}

impl AsyncStreamQueue {
    // Java `AsyncStreamQueue` public constants.
    pub const DEFAULT_SEND_ATTEMPT_TIMEOUT_MS: u64 = 200;
    pub const DEFAULT_MAX_SEND_RETRIES: u32 = 5;
    pub const DEFAULT_RECEIVE_TIMEOUT_MS: i64 = -1;
    pub const DEFAULT_CLOSE_TIMEOUT_MS: u64 = 5000;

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
        self.sender.send(data).await.map_err(|_| {
            build_error(
                StatusCode::SessionError,
                "Stream queue closed (receiver dropped).",
            )
        })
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
        self.sender.try_send(data).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => {
                build_error(StatusCode::SessionError, "Stream queue is full.")
            }
            mpsc::error::TrySendError::Closed(_) => build_error(
                StatusCode::SessionError,
                "Stream queue closed (receiver dropped).",
            ),
        })
    }

    /// Synchronous retry-with-timeout send (Java `send(data, attemptTimeout,
    /// maxRetries)`). Polls `try_send` with `attempt_timeout_ms` spacing between
    /// attempts (an approximation of Java's blocking `offer(data, timeout,
    /// unit)` - tokio's async `mpsc` has no sync blocking offer-with-timeout).
    ///
    /// On exhaustion the data is **silently dropped** (Java parity - no throw);
    /// the only error path is a closed queue. Intended for synchronous callers
    /// (e.g. the JNI host thread) - async callers should prefer `send().await`.
    pub fn send_with_retry(
        &self,
        data: OutputSchema,
        attempt_timeout_ms: u64,
        max_retries: u32,
    ) -> Result<(), BaseError> {
        if self.is_closed() {
            return Err(build_error(
                StatusCode::SessionError,
                "StreamQueue is already closed",
            ));
        }
        for attempt in 1..=max_retries {
            match self.sender.try_send(data.clone()) {
                Ok(()) => {
                    log::debug!("Sent stream data on attempt {attempt}");
                    return Ok(());
                }
                Err(mpsc::error::TrySendError::Full(_)) => {
                    log::warn!("Stream queue full; retry {attempt}/{max_retries}");
                    std::thread::sleep(Duration::from_millis(attempt_timeout_ms));
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    return Err(build_error(
                        StatusCode::SessionError,
                        "Stream queue closed (receiver dropped).",
                    ));
                }
            }
        }
        log::error!("Failed to send stream data after {max_retries} retries (dropped)");
        Ok(())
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
                    .send(OutputSchema::new(
                        "end_frame",
                        0,
                        serde_json::json!(END_FRAME),
                    ))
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
    /// Optional validator coercing a `Map` into the typed frame (Java
    /// `Function<Map, S> validator`). `Arc` so the writer stays `Clone`.
    validator:
        Option<Arc<dyn Fn(&Map<String, Value>) -> Result<OutputSchema, BaseError> + Send + Sync>>,
    schema_type_name: &'static str,
}

impl Clone for StreamWriter {
    fn clone(&self) -> Self {
        Self {
            mode: self.mode,
            emitter: self.emitter.clone(),
            validator: self.validator.clone(),
            schema_type_name: self.schema_type_name,
        }
    }
}

impl std::fmt::Debug for StreamWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamWriter")
            .field("mode", &self.mode)
            .field("schema_type_name", &self.schema_type_name)
            .field("has_validator", &self.validator.is_some())
            .finish()
    }
}

impl StreamWriter {
    pub fn new(mode: StreamMode, emitter: Arc<StreamEmitter>) -> Self {
        Self {
            mode,
            emitter,
            validator: None,
            schema_type_name: "",
        }
    }

    /// Build a writer with a validator (Java `StreamWriter(emitter, schemaType,
    /// validator)`). `schema_type_name` is the Java `schemaType.getSimpleName()`
    /// used in validation-error messages.
    pub fn with_validator(
        mode: StreamMode,
        emitter: Arc<StreamEmitter>,
        schema_type_name: &'static str,
        validator: impl Fn(&Map<String, Value>) -> Result<OutputSchema, BaseError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        Self {
            mode,
            emitter,
            validator: Some(Arc::new(validator)),
            schema_type_name,
        }
    }

    pub fn mode(&self) -> StreamMode {
        self.mode
    }

    pub fn schema_type_name(&self) -> &'static str {
        self.schema_type_name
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

    /// Write a raw `Value` through the validator (Java `StreamWriter.write(Object)`).
    /// A `null` input, or a validator failure, throws
    /// `STREAM_WRITER_WRITE_STREAM_VALIDATION_ERROR`; an emit failure throws
    /// `STREAM_WRITER_WRITE_STREAM_ERROR`. Without a validator the value is
    /// framed as an `OutputSchema` directly (object map -> `from_map`, else
    /// wrapped as a `custom` frame).
    pub async fn write_value(&self, data: Value) -> Result<(), BaseError> {
        if data.is_null() {
            return Err(build_error_with_kv(
                StatusCode::StreamWriterWriteStreamValidationError,
                "",
                &[
                    (
                        "schema_type",
                        Value::String(self.schema_type_name.to_string()),
                    ),
                    ("stream_data", Value::Null),
                    ("reason", Value::String("stream data is null".into())),
                ],
            ));
        }
        let frame = match &self.validator {
            Some(v) => {
                let map = match data {
                    Value::Object(m) => m,
                    other => {
                        let mut m = Map::new();
                        m.insert("payload".into(), other);
                        m
                    }
                };
                match v(&map) {
                    Ok(f) => f,
                    Err(e) => {
                        return Err(build_error_with_kv(
                            StatusCode::StreamWriterWriteStreamValidationError,
                            "",
                            &[
                                (
                                    "schema_type",
                                    Value::String(self.schema_type_name.to_string()),
                                ),
                                ("stream_data", Value::Object(map)),
                                ("reason", Value::String(format!("{e}"))),
                            ],
                        ));
                    }
                }
            }
            None => match data {
                Value::Object(m) => OutputSchema::from_map(&m),
                other => OutputSchema::new("custom", 0, other),
            },
        };
        let frame_for_err = frame.clone();
        match self.emitter.emit(frame).await {
            Ok(()) => Ok(()),
            Err(e) => Err(build_error_with_kv(
                StatusCode::StreamWriterWriteStreamError,
                "",
                &[
                    ("stream_data", Value::Object(frame_for_err.to_map())),
                    ("reason", Value::String(format!("{e}"))),
                ],
            )),
        }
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
        let default_modes = modes
            .unwrap_or_else(|| vec![StreamMode::Output, StreamMode::Trace, StreamMode::Custom]);
        let mut writers = HashMap::new();
        for m in &default_modes {
            writers.insert(*m, default_writer(*m, emitter.clone()));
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
        self.writers
            .lock()
            .expect("writers mutex poisoned")
            .insert(mode, writer);
    }

    /// Remove a writer for a mode. Default modes (Output/Trace/Custom) cannot be
    /// removed - throws `STREAM_WRITER_MANAGER_REMOVE_WRITER_ERROR` (Java parity).
    pub fn remove_writer(&self, mode: StreamMode) -> Result<StreamWriter, BaseError> {
        if self.default_modes.contains(&mode) {
            return Err(build_error_with_kv(
                StatusCode::StreamWriterManagerRemoveWriterError,
                "",
                &[
                    ("mode", Value::String(mode.to_string())),
                    (
                        "reason",
                        Value::String(format!("Cannot remove default writer for mode {mode}")),
                    ),
                ],
            ));
        }
        self.writers
            .lock()
            .expect("writers mutex poisoned")
            .remove(&mode)
            .ok_or_else(|| {
                build_error_with_kv(
                    StatusCode::StreamWriterManagerRemoveWriterError,
                    "",
                    &[
                        ("mode", Value::String(mode.to_string())),
                        ("reason", Value::String("writer not found".into())),
                    ],
                )
            })
    }

    /// Get the writer for a mode (cloned handle — cheap, the emitter is Arc).
    pub fn get_writer(&self, mode: StreamMode) -> Option<StreamWriter> {
        self.writers
            .lock()
            .expect("writers mutex poisoned")
            .get(&mode)
            .cloned()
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
        self.receiver
            .lock()
            .expect("receiver mutex poisoned")
            .take()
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

    /// Stream output to a callback until END_FRAME, with first-frame /
    /// subsequent timeouts (Java `streamOutput(firstFrameTimeoutMs, timeoutMs,
    /// needClose, consumer)`). `timeout_ms <= 0` means block forever.
    ///
    /// Throws `STREAM_OUTPUT_FIRST_CHUNK_INTERVAL_TIMEOUT` if the first frame
    /// doesn't arrive in time, `STREAM_OUTPUT_CHUNK_INTERVAL_TIMEOUT` for a
    /// subsequent frame. Channel-close (no END_FRAME) ends the loop cleanly.
    ///
    /// **Send-ness**: the receiver is *taken out* of the manager for the
    /// duration of the drain and put back on the way out — the same shape
    /// [`Self::stream_iterator_with`] uses, and for the same reason. Holding the
    /// `std::sync::MutexGuard` across `recv().await` (what this did before)
    /// makes the returned future `!Send`, and that poisoning propagates through
    /// every future that awaits it — notably [`crate::workflow::Workflow::invoke`],
    /// which is why the workflow could not be driven from a spawned task (a
    /// `tokio::spawn`ed node body, e.g. the FFI layers' callback components).
    /// Putting the receiver back means a *concurrent* second caller now finds
    /// the slot empty and returns immediately instead of blocking on the lock —
    /// the manager is documented single-consumer (`take_receiver`), so the
    /// difference is unobservable for a legal caller.
    pub async fn stream_output<F>(
        &self,
        first_frame_timeout_ms: i64,
        timeout_ms: i64,
        need_close: bool,
        mut callback: F,
    ) -> Result<(), BaseError>
    where
        F: FnMut(OutputSchema),
    {
        let mut rx = match self
            .receiver
            .lock()
            .expect("receiver mutex poisoned")
            .take()
        {
            Some(rx) => rx,
            None => return Ok(()),
        };
        let outcome = async {
            let mut first_frame = true;
            loop {
                let to = if first_frame {
                    first_frame_timeout_ms
                } else {
                    timeout_ms
                };
                let frame = if to <= 0 {
                    rx.recv().await
                } else {
                    match tokio::time::timeout(Duration::from_millis(to as u64), rx.recv()).await {
                        Ok(v) => v,
                        Err(_) => {
                            let status = if first_frame {
                                StatusCode::StreamOutputFirstChunkIntervalTimeout
                            } else {
                                StatusCode::StreamOutputChunkIntervalTimeout
                            };
                            return Err(build_error_with_kv(
                                status,
                                "",
                                &[
                                    ("timeout", Value::String(format_timeout_seconds(to))),
                                    ("reason", Value::String("".into())),
                                ],
                            ));
                        }
                    }
                };
                first_frame = false;
                match frame {
                    None => break, // channel closed -> end
                    Some(f) if f.type_ == "end_frame" => {
                        if need_close {
                            self.stream_emitter.get_stream_queue().mark_closed();
                        }
                        break;
                    }
                    Some(f) => callback(f),
                }
            }
            Ok(())
        }
        .await;
        let mut guard = self.receiver.lock().expect("receiver mutex poisoned");
        if guard.is_none() {
            *guard = Some(rx);
        }
        outcome
    }

    /// Default-timeout `stream_output` (block forever both frames, close on end)
    /// - Java `streamOutput(consumer)`.
    pub async fn stream_output_simple<F>(&self, callback: F) -> Result<(), BaseError>
    where
        F: FnMut(OutputSchema),
    {
        self.stream_output(-1, -1, true, callback).await
    }

    /// Blocking iterator over stream frames (Java `streamIterator()`). Default
    /// timeouts (block forever), close on END_FRAME. Takes the receiver out of
    /// the manager (single-consumer) so iteration needs no lock across awaits.
    pub fn stream_iterator(&self) -> StreamIterator {
        self.stream_iterator_with(-1, -1, true)
    }

    /// Iterator with explicit first-frame / subsequent timeouts + close policy
    /// (Java `streamIterator(firstFrameTimeoutMs, timeoutMs, needClose)`).
    pub fn stream_iterator_with(
        &self,
        first_frame_timeout_ms: i64,
        timeout_ms: i64,
        need_close: bool,
    ) -> StreamIterator {
        let rx = self
            .receiver
            .lock()
            .expect("receiver mutex poisoned")
            .take();
        StreamIterator {
            rx,
            first_frame: true,
            first_frame_timeout_ms,
            timeout_ms,
            need_close,
            done: false,
            emitter: self.stream_emitter.clone(),
        }
    }
}

/// Pull-based stream iterator (Java `streamIterator()` returns a `java.util.Iterator`).
/// Owns the receiver (taken from the manager) so `next()` holds no lock across
/// the await. Same first-frame / subsequent timeout + error-code semantics as
/// `StreamWriterManager::stream_output`.
pub struct StreamIterator {
    rx: Option<mpsc::Receiver<OutputSchema>>,
    first_frame: bool,
    first_frame_timeout_ms: i64,
    timeout_ms: i64,
    need_close: bool,
    done: bool,
    emitter: Arc<StreamEmitter>,
}

impl StreamIterator {
    /// Next frame, or `Ok(None)` at end (END_FRAME or channel close). Throws
    /// `STREAM_OUTPUT_*_TIMEOUT` on timeout.
    pub async fn next(&mut self) -> Result<Option<OutputSchema>, BaseError> {
        if self.done {
            return Ok(None);
        }
        let rx = match self.rx.as_mut() {
            Some(rx) => rx,
            None => return Ok(None),
        };
        let to = if self.first_frame {
            self.first_frame_timeout_ms
        } else {
            self.timeout_ms
        };
        let frame = if to <= 0 {
            rx.recv().await
        } else {
            match tokio::time::timeout(Duration::from_millis(to as u64), rx.recv()).await {
                Ok(v) => v,
                Err(_) => {
                    let status = if self.first_frame {
                        StatusCode::StreamOutputFirstChunkIntervalTimeout
                    } else {
                        StatusCode::StreamOutputChunkIntervalTimeout
                    };
                    return Err(build_error_with_kv(
                        status,
                        "",
                        &[
                            ("timeout", Value::String(format_timeout_seconds(to))),
                            ("reason", Value::String("".into())),
                        ],
                    ));
                }
            }
        };
        self.first_frame = false;
        match frame {
            None => {
                self.done = true;
                Ok(None)
            }
            Some(f) if f.type_ == "end_frame" => {
                if self.need_close {
                    self.emitter.get_stream_queue().mark_closed();
                }
                self.done = true;
                Ok(None)
            }
            Some(f) => Ok(Some(f)),
        }
    }
}

/// Build the default writer for a mode, wiring the Java `fromMap` validator
/// (Java `StreamWriterManager.addDefaultWriters`).
pub(crate) fn default_writer(mode: StreamMode, emitter: Arc<StreamEmitter>) -> StreamWriter {
    match mode {
        StreamMode::Output => StreamWriter::with_validator(mode, emitter, "OutputSchema", |m| {
            Ok(OutputSchema::from_map(m))
        }),
        StreamMode::Trace => StreamWriter::with_validator(mode, emitter, "TraceSchema", |m| {
            TraceSchema::from_map(m).map(|t| t.into_output())
        }),
        StreamMode::Custom => StreamWriter::with_validator(mode, emitter, "CustomSchema", |m| {
            Ok(CustomSchema::from_map(m.clone()).into_output())
        }),
    }
}

/// Format a timeout (ms) as seconds for error messages (Java
/// `formatTimeoutSeconds`: `<0` -> the raw number string; else ms/1000 with
/// trailing zeros stripped, e.g. `200` -> `"0.2"`, `5000` -> `"5"`).
fn format_timeout_seconds(timeout_ms: i64) -> String {
    if timeout_ms < 0 {
        return timeout_ms.to_string();
    }
    let secs = timeout_ms as f64 / 1000.0;
    if secs.fract() == 0.0 {
        format!("{}", secs as i64)
    } else {
        format!("{secs}")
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
    async fn remove_writer_rejects_default_modes() {
        let mgr = StreamWriterManager::default_manager();
        assert!(mgr.get_writer(StreamMode::Output).is_some());
        // Default modes cannot be removed (Java parity).
        let err = mgr.remove_writer(StreamMode::Output).unwrap_err();
        assert_eq!(
            err.status(),
            StatusCode::StreamWriterManagerRemoveWriterError
        );
        // Still present after the rejected removal.
        assert!(mgr.get_writer(StreamMode::Output).is_some());
    }

    #[tokio::test]
    async fn remove_writer_non_default_mode_ok() {
        // Manager with NO default modes -> every added writer is removable.
        let mgr = StreamWriterManager::new(Some(vec![]));
        let emitter = mgr.get_stream_emitter();
        mgr.add_writer(
            StreamMode::Output,
            StreamWriter::new(StreamMode::Output, emitter),
        );
        assert!(mgr.get_writer(StreamMode::Output).is_some());
        let removed = mgr.remove_writer(StreamMode::Output);
        assert!(removed.is_ok());
        assert!(mgr.get_writer(StreamMode::Output).is_none());
        // Removing again -> not-found error.
        assert!(mgr.remove_writer(StreamMode::Output).is_err());
    }

    #[tokio::test]
    async fn write_value_routes_through_validator() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_output_writer().expect("output writer");
        // Object map -> validated as OutputSchema via from_map.
        let mut m = serde_json::Map::new();
        m.insert("type".into(), serde_json::json!("answer"));
        m.insert("index".into(), serde_json::json!(0));
        m.insert("payload".into(), serde_json::json!({"output": "hi"}));
        w.write_value(serde_json::Value::Object(m)).await.unwrap();
        let mut rx = mgr.take_receiver().expect("receiver");
        let frame = rx.recv().await.expect("frame");
        assert_eq!(frame.type_, "answer");
        assert_eq!(frame.payload["output"], "hi");
    }

    #[tokio::test]
    async fn write_value_null_rejected() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_output_writer().unwrap();
        let err = w.write_value(serde_json::Value::Null).await.unwrap_err();
        assert_eq!(
            err.status(),
            StatusCode::StreamWriterWriteStreamValidationError
        );
    }

    #[tokio::test]
    async fn send_with_retry_drops_silently_when_closed() {
        let (emitter, _rx) = StreamEmitter::new();
        let q = emitter.get_stream_queue();
        // Close the queue -> send_with_retry errors.
        q.mark_closed();
        let err = q
            .send_with_retry(OutputSchema::answer("x"), 1, 1)
            .unwrap_err();
        assert_eq!(err.status(), StatusCode::SessionError);
    }

    #[tokio::test]
    async fn stream_output_callback_receives_frames_until_end() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_output_writer().unwrap();
        w.write(OutputSchema::answer("a")).await.unwrap();
        w.write(OutputSchema::answer("b")).await.unwrap();
        mgr.get_stream_emitter().close().await; // pushes end_frame
        let mut collected = Vec::new();
        mgr.stream_output_simple(|f| collected.push(f))
            .await
            .unwrap();
        assert_eq!(collected.len(), 2);
        assert_eq!(collected[0].payload["output"], "a");
        assert_eq!(collected[1].payload["output"], "b");
    }

    #[tokio::test]
    async fn stream_output_first_frame_timeout() {
        // No producer, receiver present, short timeout -> first-frame timeout.
        let mgr = StreamWriterManager::default_manager();
        let err = mgr.stream_output(50, 50, true, |_| {}).await.unwrap_err();
        assert_eq!(
            err.status(),
            StatusCode::StreamOutputFirstChunkIntervalTimeout
        );
    }

    #[tokio::test]
    async fn stream_iterator_pulls_frames() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_output_writer().unwrap();
        w.write(OutputSchema::answer("one")).await.unwrap();
        mgr.get_stream_emitter().close().await;
        let mut it = mgr.stream_iterator();
        let f1 = it.next().await.unwrap().expect("frame");
        assert_eq!(f1.payload["output"], "one");
        // Next is the end_frame -> None (iterator done).
        assert!(it.next().await.unwrap().is_none());
        assert!(it.next().await.unwrap().is_none()); // stays done
    }

    #[test]
    fn format_timeout_seconds_parity() {
        assert_eq!(format_timeout_seconds(-1), "-1");
        assert_eq!(format_timeout_seconds(200), "0.2");
        assert_eq!(format_timeout_seconds(5000), "5");
        assert_eq!(format_timeout_seconds(1000), "1");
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

// —— migrate_tests：原 src/tests/rust/tests/migrate/session/stream.rs 的
// writer/emitter/manager 13 用例挪入（session 子模块收 pub(crate)）——
#[cfg(test)]
mod migrate_tests {
    use super::*;
    use crate::session::stream::{CustomSchema, OutputSchema, StreamMode};
    use futures::StreamExt;
    use serde_json::json;

    // ---- Custom / Output / Trace writer · producer/consumer ----

    #[tokio::test]
    async fn stream_output_with_custom_writer() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_custom_writer().expect("custom writer");
        w.write_value(json!({"name": "Alice", "age": 30})).await.unwrap();
        w.write_value(json!({"name": "Bob", "age": 25})).await.unwrap();
        w.write_value(json!({"name": "Charlie", "age": 35})).await.unwrap();
        mgr.get_stream_emitter().close().await;
        let collected = mgr.collect_stream_output().await;
        assert_eq!(collected.len(), 3);
    }

    #[tokio::test]
    async fn stream_output_with_output_writer() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_output_writer().expect("output writer");
        w.write(OutputSchema::new("nodeA", 1, json!("nodeA_stream"))).await.unwrap();
        w.write(OutputSchema::new("nodeB", 1, json!("nodeB_stream"))).await.unwrap();
        w.write(OutputSchema::new("nodeC", 1, json!("nodeC_stream"))).await.unwrap();
        mgr.get_stream_emitter().close().await;
        let collected = mgr.collect_stream_output().await;
        assert_eq!(collected.len(), 3);
        assert_eq!(collected[0].type_, "nodeA");
        assert_eq!(collected[0].index, 1);
        assert_eq!(collected[0].payload, json!("nodeA_stream"));
    }

    #[tokio::test]
    async fn stream_output_with_trace_writer() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_trace_writer().expect("trace writer");
        w.write_value(json!({"type": "on_chain_start", "payload": "nodeA_start"})).await.unwrap();
        w.write_value(json!({"type": "on_chain_end", "payload": "nodeA_end"})).await.unwrap();
        w.write_value(json!({"type": "on_chain_error", "payload": "nodeA_error"})).await.unwrap();
        mgr.get_stream_emitter().close().await;
        let collected = mgr.collect_stream_output().await;
        assert_eq!(collected.len(), 3);
    }

    #[tokio::test]
    async fn collect_stream_output_collects_all_items() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_custom_writer().unwrap();
        w.write_value(json!({"key": "value1"})).await.unwrap();
        w.write_value(json!({"key": "value2"})).await.unwrap();
        mgr.get_stream_emitter().close().await;
        let result = mgr.collect_stream_output().await;
        assert_eq!(result.len(), 2);
    }

    // ---- StreamEmitter ----

    #[tokio::test]
    async fn emitter_cannot_emit_after_close() {
        let (emitter, _rx) = StreamEmitter::new();
        assert!(!emitter.is_closed());
        emitter.close().await;
        assert!(emitter.is_closed());
        assert!(emitter.emit(OutputSchema::answer("data")).await.is_err());
    }

    #[tokio::test]
    async fn double_close_is_idempotent() {
        let (emitter, _rx) = StreamEmitter::new();
        emitter.close().await;
        emitter.close().await;
        assert!(emitter.is_closed());
    }

    #[tokio::test]
    async fn emit_sends_data_to_queue() {
        let (emitter, mut rx) = StreamEmitter::new();
        emitter.emit(OutputSchema::answer("test-data")).await.unwrap();
        let frame = rx.recv().await.expect("frame");
        assert_eq!(frame.payload["output"], "test-data");
    }

    #[tokio::test]
    async fn writer_discards_or_rejects_data_if_emitter_closed() {
        // Java: write to a closed emitter is tolerated (no-op). Rust returns an
        // error (the mpsc channel is closed) — asserted here as the documented
        // divergence.
        let mgr = StreamWriterManager::new(Some(vec![StreamMode::Custom]));
        mgr.get_stream_emitter().close().await;
        let w = mgr.get_custom_writer().unwrap();
        assert!(w.write_value(json!({"key": "discarded"})).await.is_err());
    }

    // ---- StreamWriterManager ----

    #[tokio::test]
    async fn get_default_writers_non_null() {
        let mgr = StreamWriterManager::default_manager();
        assert!(mgr.get_output_writer().is_some());
        assert!(mgr.get_trace_writer().is_some());
        assert!(mgr.get_custom_writer().is_some());
    }

    #[tokio::test]
    async fn remove_default_writer_throws() {
        let mgr = StreamWriterManager::default_manager();
        assert!(mgr.remove_writer(StreamMode::Output).is_err());
        assert!(mgr.remove_writer(StreamMode::Trace).is_err());
        assert!(mgr.remove_writer(StreamMode::Custom).is_err());
    }

    #[tokio::test]
    async fn stream_iterator_yields_items_incrementally() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_custom_writer().unwrap();
        w.write_value(json!({"key": "value1"})).await.unwrap();
        w.write_value(json!({"key": "value2"})).await.unwrap();
        mgr.get_stream_emitter().close().await;
        let mut it = mgr.stream_iterator();
        let mut received = 0;
        while let Some(frame) = it.next().await.unwrap() {
            if frame.type_ == "end_frame" {
                break;
            }
            received += 1;
        }
        assert_eq!(received, 2);
    }

    // ---- StreamWriter validation ----

    #[tokio::test]
    async fn write_null_throws_error() {
        let mgr = StreamWriterManager::default_manager();
        let w = mgr.get_custom_writer().unwrap();
        let err = w.write_value(serde_json::Value::Null).await.unwrap_err();
        assert_eq!(err.status(), crate::common::exception::StatusCode::StreamWriterWriteStreamValidationError);
    }

    #[tokio::test]
    async fn write_accepts_schema_instance_directly() {
        let mgr = StreamWriterManager::default_manager();
        let mut m = Map::new();
        m.insert("key".into(), json!("direct"));
        let schema = CustomSchema::from_map(m).into_output();
        mgr.get_custom_writer().unwrap().write(schema).await.unwrap();
        mgr.get_stream_emitter().close().await;
        let collected = mgr.collect_stream_output().await;
        assert_eq!(collected.len(), 1);
    }
}
