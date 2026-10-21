//! Long-term memory lifecycle for the Python-compatible application agent.
//!
//! Recall happens in `BeforeInvoke`, once per invocation. The controller consumes
//! the resulting template fields and reuses them throughout the tool loop.
//! After invoke callbacks are resolved, the controller asks this rail to schedule
//! just the user question and final answer; the explicit
//! durability barrier preserves write errors without replacing a normal answer.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use async_trait::async_trait;
use futures::FutureExt;
use serde_json::{Map, Value};
use tokio::task::{JoinError, JoinHandle};

use super::{AgentCallbackContext, AgentRail};
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::memory::long_term::LongTermMemory;
use crate::memory::long_term_memory_contract::AgentMemoryConfig;
use crate::single_agent::llm_agent_memory::LLMAgentMemory;

/// Dedicated memory rail for `LLMAgent` and `LLMController`.
///
/// Registering this rail replaces the controller's existing memory rail. Clones
/// share the engine and write tracker, but never an invocation's user or recall
/// snapshot. It needs `llm_agent`, without requiring `memory-external`.
#[derive(Clone)]
pub struct LLMAgentMemoryRail {
    inner: Arc<MemoryRailInner>,
}

impl From<Arc<LongTermMemory>> for LLMAgentMemoryRail {
    fn from(engine: Arc<LongTermMemory>) -> Self {
        Self::new(engine)
    }
}

impl From<Arc<LLMAgentMemory>> for LLMAgentMemoryRail {
    fn from(memory: Arc<LLMAgentMemory>) -> Self {
        Self::from_memory(memory)
    }
}

struct MemoryRailInner {
    memory: Arc<LLMAgentMemory>,
    writes: Mutex<MemoryWrites>,
    barrier: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct MemoryWrites {
    tasks: Vec<JoinHandle<Result<(), BaseError>>>,
    error: Option<BaseError>,
    waiter: Option<Waker>,
}

/// This state belongs to one controller invocation, never to the rail itself.
pub(crate) struct LLMAgentMemoryInvocation {
    rail: LLMAgentMemoryRail,
    query: String,
    write_query: Option<String>,
    user_id: String,
    scope_id: String,
    session_id: String,
    config: AgentMemoryConfig,
    state: Mutex<InvocationState>,
}

#[derive(Default)]
struct InvocationState {
    recall_started: bool,
    recall_result: Option<Result<Map<String, Value>, BaseError>>,
    write_started: bool,
}

impl LLMAgentMemoryRail {
    /// Use an already initialized engine; no stores or models are recreated.
    pub fn new(engine: Arc<LongTermMemory>) -> Self {
        Self::from_memory(Arc::new(LLMAgentMemory::new(engine)))
    }

    pub fn from_memory(memory: Arc<LLMAgentMemory>) -> Self {
        Self {
            inner: Arc::new(MemoryRailInner {
                memory,
                writes: Mutex::new(MemoryWrites::default()),
                barrier: tokio::sync::Mutex::new(()),
            }),
        }
    }

    pub fn memory(&self) -> &Arc<LLMAgentMemory> {
        &self.inner.memory
    }

    pub fn engine(&self) -> &Arc<LongTermMemory> {
        self.memory().engine()
    }

    /// Wait for pending writes and report the first failure. Cancelling this
    /// future leaves handles and errors available to the next barrier. Waiting
    /// never holds the write-list lock across I/O or blocks new invocations.
    pub async fn wait_for_memory(&self) -> Result<(), BaseError> {
        let _barrier = self.inner.barrier.lock().await;
        futures::future::poll_fn(|cx| {
            let mut writes = self.inner.writes.lock().expect("memory writes lock");
            // Register under the same lock used to append tasks. A concurrent
            // writer can neither miss this waiter nor append an unobserved
            // task without waking it. This barrier exclusively polls pending
            // JoinHandles; nonblocking cleanup holds the same barrier lock.
            writes.waiter = Some(cx.waker().clone());
            let mut index = 0;
            while index < writes.tasks.len() {
                match Pin::new(&mut writes.tasks[index]).poll(cx) {
                    Poll::Pending => index += 1,
                    Poll::Ready(result) => {
                        drop(writes.tasks.swap_remove(index));
                        writes.record(result);
                    }
                }
            }
            if writes.tasks.is_empty() {
                writes.waiter = None;
                Poll::Ready(writes.error.take().map_or(Ok(()), Err))
            } else {
                Poll::Pending
            }
        })
        .await
    }

    pub(crate) fn has_pending_memory(&self) -> bool {
        self.reap_finished_writes();
        let writes = self.inner.writes.lock().expect("memory writes lock");
        !writes.tasks.is_empty() || writes.error.is_some()
    }

    /// Bound retained handles even when batch callers never await a barrier.
    /// Never replace an active barrier's wakers: cleanup requires exclusive
    /// barrier ownership and only polls handles already known to be finished.
    fn reap_finished_writes(&self) {
        let Ok(_barrier) = self.inner.barrier.try_lock() else {
            return;
        };
        let mut writes = self.inner.writes.lock().expect("memory writes lock");
        let mut index = 0;
        while index < writes.tasks.len() {
            if !writes.tasks[index].is_finished() {
                index += 1;
                continue;
            }
            if let Some(result) = (&mut writes.tasks[index]).now_or_never() {
                drop(writes.tasks.swap_remove(index));
                writes.record(result);
            } else {
                index += 1;
            }
        }
    }

    pub(crate) fn invocation(
        &self,
        query: String,
        write_query: Option<String>,
        user_id: String,
        scope_id: String,
        session_id: String,
        config: AgentMemoryConfig,
    ) -> Arc<LLMAgentMemoryInvocation> {
        Arc::new(LLMAgentMemoryInvocation {
            rail: self.clone(),
            query,
            write_query,
            user_id,
            scope_id,
            session_id,
            config,
            state: Mutex::new(InvocationState::default()),
        })
    }

    fn invocation_from<'a>(
        &self,
        ctx: &'a AgentCallbackContext<'_>,
    ) -> Option<&'a LLMAgentMemoryInvocation> {
        let invocation = ctx
            .invocation_state
            .as_ref()?
            .downcast_ref::<LLMAgentMemoryInvocation>()?;
        Arc::ptr_eq(&self.inner, &invocation.rail.inner).then_some(invocation)
    }

    fn schedule_write(&self, invocation: &LLMAgentMemoryInvocation, answer: Option<String>) {
        self.reap_finished_writes();
        let memory = self.memory().clone();
        let query = invocation.write_query.clone();
        let user_id = invocation.user_id.clone();
        let scope_id = invocation.scope_id.clone();
        let session_id = invocation.session_id.clone();
        let config = invocation.config.clone();
        let mut writes = self.inner.writes.lock().expect("memory writes lock");
        // The active barrier owns pending handles and their registered wakers.
        writes.tasks.push(tokio::spawn(async move {
            let result = memory
                .write_messages(
                    query.as_deref(),
                    answer.as_deref(),
                    &user_id,
                    &scope_id,
                    &session_id,
                    &config,
                )
                .await;
            if let Err(error) = &result {
                log::error!("Add memory failed: {error}");
            }
            result
        }));
        // A shared rail can schedule another turn while a clone is waiting.
        // Wake that barrier so it also polls the new handle with its own waker.
        let waiter = writes.waiter.take();
        drop(writes);
        if let Some(waiter) = waiter {
            waiter.wake();
        }
    }
}

impl MemoryWrites {
    fn record(&mut self, result: Result<Result<(), BaseError>, JoinError>) {
        let result = result.unwrap_or_else(|error| {
            Err(build_error(
                StatusCode::AgentControllerExecutionCallFailed,
                format!("memory task failed: {error}"),
            ))
        });
        if self.error.is_none() {
            self.error = result.err();
        }
    }
}

impl LLMAgentMemoryInvocation {
    pub(crate) fn take_fields(&self) -> Result<Map<String, Value>, BaseError> {
        self.state
            .lock()
            .expect("memory invocation lock")
            .recall_result
            .take()
            .unwrap_or_else(|| Ok(Map::new()))
    }

    /// Called by the controller after all result overrides, including an early
    /// force-finish. An invocation can schedule at most one memory write.
    pub(crate) fn commit_result(&self, result: &Value) {
        if result.is_null()
            || self.user_id.is_empty()
            || !LLMAgentMemory::enabled(&self.scope_id, &self.config)
        {
            return;
        }
        {
            let mut state = self.state.lock().expect("memory invocation lock");
            if state.write_started {
                return;
            }
            state.write_started = true;
        }
        self.rail
            .schedule_write(self, answer_text(result).map(str::to_owned));
    }
}

#[async_trait]
impl AgentRail for LLMAgentMemoryRail {
    fn as_llm_agent_memory_rail(&self) -> Option<&LLMAgentMemoryRail> {
        Some(self)
    }

    async fn before_invoke(&self, ctx: &AgentCallbackContext<'_>) {
        let Some(invocation) = self.invocation_from(ctx) else {
            return;
        };
        {
            let mut state = invocation.state.lock().expect("memory invocation lock");
            if state.recall_started {
                return;
            }
            state.recall_started = true;
        }
        let result = self
            .memory()
            .recall(
                &invocation.query,
                &invocation.user_id,
                &invocation.scope_id,
                &invocation.config,
            )
            .await;
        invocation
            .state
            .lock()
            .expect("memory invocation lock")
            .recall_result = Some(result);
    }
}

fn answer_text(result: &Value) -> Option<&str> {
    if let Some(text) = result.as_str() {
        return Some(text);
    }
    if result.get("result_type").and_then(Value::as_str) == Some("answer") {
        return result.get("output").and_then(Value::as_str);
    }
    if result.get("type").and_then(Value::as_str) == Some("answer") {
        return result.get("payload")?.get("output").and_then(Value::as_str);
    }
    None
}
