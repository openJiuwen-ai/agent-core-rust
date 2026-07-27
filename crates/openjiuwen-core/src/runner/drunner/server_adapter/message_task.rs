//! Associates a distributed request message with its in-flight execution task.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.server_adapter.MessageTask`.
//! Java carries a `Future<?>`; rust carries a `tokio::task::JoinHandle<()>`
//! (the spawned worker that drives `process_message`).

use tokio::task::JoinHandle;

use crate::runner::drunner::dmessage_queue::message::DmqRequestMessage;

/// A distributed request + its in-flight worker task.
pub struct MessageTask {
    message: DmqRequestMessage,
    task: JoinHandle<()>,
}

impl MessageTask {
    pub fn new(message: DmqRequestMessage, task: JoinHandle<()>) -> Self {
        Self { message, task }
    }

    pub fn message(&self) -> &DmqRequestMessage {
        &self.message
    }

    pub fn task(&self) -> &JoinHandle<()> {
        &self.task
    }
}

impl MessageTask {
    /// Abort the worker task (java `Future.cancel(true)` → `JoinHandle::abort`).
    pub fn abort(&self) {
        self.task.abort();
    }

    /// Whether the worker has finished (java `Future.isDone()` →
    /// `JoinHandle::is_finished`).
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }
}
