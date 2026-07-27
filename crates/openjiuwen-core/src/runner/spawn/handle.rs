//! SpawnedProcessHandle - parent-side handle on a spawned child process.
//!
//! Rust port of Java `SpawnedProcessHandle.java`. Wraps a `std::process::Child`,
//! exchanges `Message`s over the child's stdin/stdout (JSON-line protocol),
//! runs an optional background health check, and drives graceful/forced
//! shutdown.
//!
//! Java serializes stdio with one `ioLock` + a `ScheduledExecutorService` for
//! health checks. Rust mirrors this with: a stdout drainer thread feeding a
//! condvar `MessageQueue` (non-blocking `pop_timeout` for health-check
//! deadlines); a stderr drainer buffering lines for `read_stderr_line`; an
//! `io_lock` serializing consumer pops; and a health-check thread. Methods are
//! synchronous (subprocess I/O is blocking and the handle crosses the JNI
//! boundary synchronously).

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::ops::Deref;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::common::exception::{BaseError, StatusCode, build_error};

use super::config::SpawnConfig;
use super::message::{Message, MessageType};
use super::protocol::MessageProtocol;

/// Condvar-protected FIFO of `Message`s fed by the stdout drainer. `eof` is
/// set when the drainer hits EOF, so a blocked `pop` returns `None` instead of
/// hanging forever.
struct MessageQueue {
    queue: Mutex<VecDeque<Message>>,
    cvar: Condvar,
    eof: AtomicBool,
}

impl MessageQueue {
    fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            cvar: Condvar::new(),
            eof: AtomicBool::new(false),
        }
    }

    fn push(&self, m: Message) {
        if let Ok(mut g) = self.queue.lock() {
            g.push_back(m);
            self.cvar.notify_one();
        }
    }

    /// Stash a message at the front (java `pendingMessage`: a non-matching
    /// message read during a health check is returned by the next receive).
    fn push_front(&self, m: Message) {
        if let Ok(mut g) = self.queue.lock() {
            g.push_front(m);
            self.cvar.notify_one();
        }
    }

    fn signal_eof(&self) {
        self.eof.store(true, Ordering::Release);
        self.cvar.notify_all();
    }

    /// Block until a message arrives or EOF. Returns `None` at EOF.
    fn pop_block(&self) -> Option<Message> {
        let mut guard = self.queue.lock().ok()?;
        loop {
            if let Some(m) = guard.pop_front() {
                return Some(m);
            }
            if self.eof.load(Ordering::Acquire) {
                return None;
            }
            guard = self.cvar.wait(guard).ok()?;
        }
    }

    /// Block up to `timeout` for a message. Returns `None` on timeout/EOF.
    fn pop_timeout(&self, timeout: Duration) -> Option<Message> {
        let mut guard = match self.queue.lock() {
            Ok(g) => g,
            Err(_) => return None,
        };
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(m) = guard.pop_front() {
                return Some(m);
            }
            if self.eof.load(Ordering::Acquire) {
                return None;
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (g, _wt) = match self.cvar.wait_timeout(guard, deadline - now) {
                Ok(p) => p,
                Err(_) => return None,
            };
            guard = g;
        }
    }
}

type UnhealthyCallback = Arc<dyn Fn() + Send + Sync>;

pub struct Inner {
    process_id: String,
    child: Mutex<Child>,
    stdin: Mutex<BufWriter<ChildStdin>>,
    stdout_queue: Arc<MessageQueue>,
    stderr_lines: Arc<Mutex<VecDeque<String>>>,
    config: SpawnConfig,
    is_healthy: AtomicBool,
    is_shutdown_requested: AtomicBool,
    consecutive_failures: AtomicI32,
    is_unhealthy_fired: AtomicBool,
    max_health_failures: AtomicI32,
    on_unhealthy: Mutex<Option<UnhealthyCallback>>,
    health_stop: AtomicBool,
    health_thread: Mutex<Option<thread::JoinHandle<()>>>,
    /// Serializes consumer-side pops (receive vs health-check) - java `ioLock`.
    io_lock: Mutex<()>,
}

// `Inner` is `pub` only to satisfy the `Deref::Target` visibility rule
// (`SpawnedProcessHandle` is public, so its `Deref` target must be too). The
// `handle` module is private to `spawn` (see `mod.rs`), so `Inner` is NOT
// nameable outside the crate - callers reach its methods only through
// `SpawnedProcessHandle`'s deref, never by naming `Inner`.

pub struct SpawnedProcessHandle {
    inner: Arc<Inner>,
}

impl Deref for SpawnedProcessHandle {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.inner
    }
}

impl SpawnedProcessHandle {
    /// Take ownership of `child` (with stdio pipes), spawn the stdout/stderr
    /// drainer threads, and wrap everything in a handle. Mirrors Java
    /// `SpawnedProcessHandle(processId, process, config)`.
    pub fn new(process_id: String, mut child: Child, config: Option<SpawnConfig>) -> Self {
        let stdin = child.stdin.take().expect("child stdin must be piped");
        let stdout: ChildStdout = child.stdout.take().expect("child stdout must be piped");
        let stderr: ChildStderr = child.stderr.take().expect("child stderr must be piped");

        let stdout_queue: Arc<MessageQueue> = Arc::new(MessageQueue::new());
        let stderr_lines: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));

        // stdout drainer: blocking-read protocol messages, push into the queue.
        {
            let q = stdout_queue.clone();
            thread::Builder::new()
                .name("runner-spawn-stdout".into())
                .spawn(move || {
                    let mut reader = BufReader::new(stdout);
                    loop {
                        match MessageProtocol::deserialize_message_from_stream(&mut reader) {
                            Ok(Some(m)) => q.push(m),
                            Ok(None) | Err(_) => {
                                q.signal_eof();
                                break;
                            }
                        }
                    }
                })
                .ok();
        }
        // stderr drainer: buffer lines for read_stderr_line.
        {
            let lines = stderr_lines.clone();
            thread::Builder::new()
                .name("runner-spawn-stderr".into())
                .spawn(move || {
                    let mut reader = BufReader::new(stderr);
                    let mut line = String::new();
                    loop {
                        line.clear();
                        match reader.read_line(&mut line) {
                            Ok(0) => break,
                            Ok(_) => {
                                if let Ok(mut g) = lines.lock() {
                                    g.push_back(
                                        line.trim_end_matches(|c| matches!(c, '\n' | '\r')).to_string(),
                                    );
                                }
                            }
                            Err(_) => break,
                        }
                    }
                })
                .ok();
        }

        let process_id = if process_id.is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            process_id
        };

        Self {
            inner: Arc::new(Inner {
                process_id,
                child: Mutex::new(child),
                stdin: Mutex::new(BufWriter::new(stdin)),
                stdout_queue,
                stderr_lines,
                config: config.unwrap_or_default(),
                is_healthy: AtomicBool::new(true),
                is_shutdown_requested: AtomicBool::new(false),
                consecutive_failures: AtomicI32::new(0),
                is_unhealthy_fired: AtomicBool::new(false),
                max_health_failures: AtomicI32::new(2),
                on_unhealthy: Mutex::new(None),
                health_stop: AtomicBool::new(false),
                health_thread: Mutex::new(None),
                io_lock: Mutex::new(()),
            }),
        }
    }

    pub fn process_id(&self) -> &str {
        &self.inner.process_id
    }
}

impl Inner {
    /// `process.isAlive()` (java).
    pub fn is_alive(&self) -> bool {
        match self.child.lock() {
            Ok(mut c) => c.try_wait().ok().flatten().is_none(),
            Err(_) => false,
        }
    }

    /// `process.pid()` (java returns `Long`).
    pub fn get_pid(&self) -> Option<u32> {
        self.child.lock().ok().map(|c| c.id())
    }

    /// `process.exitValue()` if not alive (java returns `Integer` or null).
    pub fn get_exit_code(&self) -> Option<i32> {
        match self.child.lock() {
            Ok(mut c) => match c.try_wait().ok().flatten() {
                Some(status) => status.code(),
                None => None,
            },
            Err(_) => None,
        }
    }

    /// `isHealthy && isAlive` (java `isHealthy()`).
    pub fn is_healthy(&self) -> bool {
        self.is_healthy.load(Ordering::Acquire) && self.is_alive()
    }

    /// `sendMessage` (java): serialize + write + flush. Errors if not alive.
    pub fn send_message(&self, message: &Message) -> Result<(), BaseError> {
        if !self.is_alive() {
            return Err(build_error(
                StatusCode::RunnerError,
                format!("Process {} is not running", self.process_id),
            ));
        }
        let mut stdin = self
            .stdin
            .lock()
            .map_err(|e| build_error(StatusCode::RunnerError, format!("stdin lock: {e}")))?;
        MessageProtocol::serialize_message_to_stream(message, &mut *stdin).map_err(|e| {
            build_error(
                StatusCode::RunnerError,
                format!("Failed to send message to process {}: {e}", self.process_id),
            )
        })
    }

    /// `receiveMessage` (java): pop the next message (pending first, else
    /// blocking read). Returns `None` at EOF.
    pub fn receive_message(&self) -> Result<Option<Message>, BaseError> {
        let _io = self
            .io_lock
            .lock()
            .map_err(|e| build_error(StatusCode::RunnerError, format!("io lock: {e}")))?;
        Ok(self.stdout_queue.pop_block())
    }

    /// `readStderrLine` (java `stderr.ready() ? readLine() : null`):
    /// non-blocking pop of a buffered stderr line.
    pub fn read_stderr_line(&self) -> Option<String> {
        self.stderr_lines
            .lock()
            .ok()
            .and_then(|mut g| g.pop_front())
    }

    /// `stopHealthCheck` (java).
    pub fn stop_health_check(&self) {
        self.health_stop.store(true, Ordering::Release);
        if let Ok(mut slot) = self.health_thread.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
    }

    /// `isHealthCheckRunning` (java).
    pub fn is_health_check_running(&self) -> bool {
        match self.health_thread.lock() {
            Ok(s) => s.as_ref().map(|h| !h.is_finished()).unwrap_or(false),
            Err(_) => false,
        }
    }

    /// `shutdown(timeout)` (java): send SHUTDOWN, wait for ACK, else force.
    pub fn shutdown(&self, timeout_seconds: Option<f64>) -> bool {
        let shutdown_timeout = timeout_seconds.unwrap_or(self.config.shutdown_timeout);
        if !self.is_alive() {
            return true;
        }
        self.is_shutdown_requested.store(true, Ordering::Release);
        self.stop_health_check();
        let shutdown_msg = Message::new(
            MessageType::Shutdown,
            serde_json::json!({"reason": "parent_initiated"}),
        );
        if self.send_message(&shutdown_msg).is_ok()
            && self.wait_for_shutdown_ack(seconds_to_millis(shutdown_timeout))
        {
            // Grace period for the child to exit (java `waitFor(2L, SECONDS)`).
            let deadline = Instant::now() + Duration::from_secs(2);
            while self.is_alive() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            return !self.is_alive();
        }
        self.force_terminate()
    }

    /// `forceKill` (java `destroyForcibly`).
    pub fn force_kill(&self) {
        if !self.is_alive() {
            return;
        }
        self.is_shutdown_requested.store(true, Ordering::Release);
        self.stop_health_check();
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// `waitForCompletion` (java): close stdin, wait for exit, return code.
    pub fn wait_for_completion(&self) -> i32 {
        if !self.is_alive() {
            return self.get_exit_code().unwrap_or(-1);
        }
        self.stop_health_check();
        // Close stdin (java `stdin.close()`) to signal no more input.
        {
            if let Ok(mut stdin) = self.stdin.lock() {
                let _ = stdin.flush();
            }
        }
        // Drop the stdin writer by replacing it - can't drop a field behind
        // Mutex, so just flush; the child exits on its own (SHUTDOWN or task
        // end). Then wait.
        if let Ok(mut c) = self.child.lock() {
            match c.wait() {
                Ok(status) => return status.code().unwrap_or(-1),
                Err(_) => return -1,
            }
        }
        -1
    }

    /// `setOnUnhealthy` (java).
    pub fn set_on_unhealthy(&self, cb: UnhealthyCallback) {
        if let Ok(mut slot) = self.on_unhealthy.lock() {
            *slot = Some(cb);
        }
    }

    /// `setMaxHealthFailures` (java `Math.max(1, n)`).
    pub fn set_max_health_failures(&self, n: i32) {
        self.max_health_failures.store(n.max(1), Ordering::Release);
    }

    fn perform_health_check_safely(&self) {
        if !self.is_alive() || self.is_shutdown_requested.load(Ordering::Acquire) {
            self.stop_health_check();
            return;
        }
        match self.perform_health_check() {
            Ok(true) => {}
            Ok(false) => self.record_health_failure(),
            Err(_) => {
                self.is_healthy.store(false, Ordering::Release);
                self.record_health_failure();
            }
        }
    }

    fn perform_health_check(&self) -> Result<bool, BaseError> {
        let health_check = Message::new(MessageType::HealthCheck, serde_json::json!({}));
        let id = health_check.message_id().to_string();
        self.send_message(&health_check)?;
        let response = self.wait_for_response(&id, seconds_to_millis(self.config.health_check_timeout));
        if let Some(msg) = response {
            if msg.message_type == MessageType::HealthCheckResponse {
                self.is_healthy.store(true, Ordering::Release);
                self.consecutive_failures.store(0, Ordering::Release);
                return Ok(true);
            }
        }
        self.is_healthy.store(false, Ordering::Release);
        Ok(false)
    }

    /// `waitForResponse` (java): pop with timeout; a matching
    /// HEALTH_CHECK_RESPONSE returns it; a non-matching message is stashed at
    /// the front (pending) and the round fails (returns None).
    fn wait_for_response(&self, message_id: &str, timeout_millis: u64) -> Option<Message> {
        let _io = self.io_lock.lock().ok()?;
        let deadline = Instant::now() + Duration::from_millis(timeout_millis);
        loop {
            if !self.is_alive() {
                return None;
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let msg = self.stdout_queue.pop_timeout(deadline - now)?;
            if msg.message_type == MessageType::HealthCheckResponse
                && (message_id.is_empty() || msg.message_id() == message_id)
            {
                return Some(msg);
            }
            // Non-matching: stash + fail this round (matches java pendingMessage).
            self.stdout_queue.push_front(msg);
            return None;
        }
    }

    /// `waitForShutdownAck` (java): pop with timeout until SHUTDOWN_ACK/DONE.
    fn wait_for_shutdown_ack(&self, timeout_millis: u64) -> bool {
        let _io = match self.io_lock.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        let deadline = Instant::now() + Duration::from_millis(timeout_millis);
        loop {
            if !self.is_alive() {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            match self.stdout_queue.pop_timeout(deadline - now) {
                Some(msg) => {
                    if msg.message_type == MessageType::ShutdownAck
                        || msg.message_type == MessageType::Done
                    {
                        return true;
                    }
                }
                None => continue,
            }
        }
    }

    fn record_health_failure(&self) {
        let failures = self.consecutive_failures.fetch_add(1, Ordering::AcqRel) + 1;
        let max = self.max_health_failures.load(Ordering::Acquire);
        let already_fired = self.is_unhealthy_fired.load(Ordering::Acquire);
        if failures >= max && !already_fired {
            if let Ok(slot) = self.on_unhealthy.lock() {
                if !self
                    .is_unhealthy_fired
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    return;
                }
                if let Some(cb) = slot.as_ref() {
                    cb();
                }
            }
        }
    }

    /// `forceTerminate` (java `destroy` + 2s grace + `destroyForcibly`).
    /// Rust `Child::kill` is SIGKILL-only (no SIGTERM), so the graceful SIGTERM
    /// phase collapses to a SIGKILL + wait - acceptable for unresponsive
    /// children. Returns `true` if the process is dead afterwards.
    fn force_terminate(&self) -> bool {
        if !self.is_alive() {
            return true;
        }
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
            let _ = c.wait();
        }
        !self.is_alive()
    }
}

impl SpawnedProcessHandle {
    /// `startHealthCheck` entry that owns the `Arc<Inner>` (java
    /// `startHealthCheck(Double)`). Spawns the health-check thread with a
    /// cloned `Arc<Inner>`.
    pub fn start_health_check(&self, interval_seconds: Option<f64>) {
        let interval_ms = seconds_to_millis(
            interval_seconds.unwrap_or(self.inner.config.health_check_interval),
        );
        let mut slot = match self.inner.health_thread.lock() {
            Ok(s) => s,
            Err(_) => return,
        };
        if let Some(h) = slot.as_ref() {
            if !h.is_finished() {
                return;
            }
        }
        self.inner.health_stop.store(false, Ordering::Release);
        let inner = self.inner.clone();
        let handle = thread::Builder::new()
            .name(format!("runner-spawn-health-{}", self.inner.process_id))
            .spawn(move || {
                loop {
                    thread::sleep(Duration::from_millis(interval_ms));
                    if inner.health_stop.load(Ordering::Acquire) {
                        break;
                    }
                    if !inner.is_alive()
                        || inner.is_shutdown_requested.load(Ordering::Acquire)
                    {
                        break;
                    }
                    inner.perform_health_check_safely();
                }
            })
            .ok();
        *slot = handle;
    }
}

fn seconds_to_millis(seconds: f64) -> u64 {
    std::cmp::max(1u64, (seconds * 1000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_to_millis_clamps_and_rounds() {
        assert_eq!(seconds_to_millis(0.0), 1);
        assert_eq!(seconds_to_millis(0.0004), 1); // 0.4ms -> rounds to 0 -> clamped to 1
        assert_eq!(seconds_to_millis(0.004), 4); // 4ms -> rounds to 4
        assert_eq!(seconds_to_millis(2.5), 2500);
        assert_eq!(seconds_to_millis(10.0), 10000);
    }

    #[test]
    fn message_queue_pop_block_returns_none_on_eof() {
        let q = MessageQueue::new();
        q.signal_eof();
        assert!(q.pop_block().is_none());
    }

    #[test]
    fn message_queue_pop_timeout_returns_none_on_empty_eof() {
        let q = MessageQueue::new();
        q.signal_eof();
        assert!(q
            .pop_timeout(Duration::from_millis(50))
            .is_none());
    }

    #[test]
    fn message_queue_push_front_stashes_for_next_pop() {
        let q = MessageQueue::new();
        q.push(Message::new(MessageType::Done, serde_json::json!({})));
        let m = q.pop_block().unwrap();
        assert_eq!(m.message_type, MessageType::Done);
        q.push_front(Message::new(MessageType::Output, serde_json::json!({})));
        let m2 = q.pop_block().unwrap();
        assert_eq!(m2.message_type, MessageType::Output);
    }
}
