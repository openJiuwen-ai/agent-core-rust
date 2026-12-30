//! 回调上下文：`InvocationContext`（单次调用的元数据与扩展槽）与
//! `AgentCallbackContext`（rail 读写 retry / force-finish / steering 的载体）。
//!
//! Java 的 `AgentCallbackContext` 是 `@Data @Builder` 可变类；Rust 用 `Option`
//! 字段 + `Option::take` 表达"读取并清空"（`consume_retry_request` /
//! `consume_force_finish`）。agent/session/context 这些 C/D 层具体类型经
//! trait 对象（[`AgentRef`] / [`SessionRef`] / [`ModelContextRef`]）抽象，
//! 使 rail 子系统无需真实 `Session`/`BaseAgent` 即可 cargo-test。

use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;

use crate::common::exception::BaseError;

use super::agent_callback_event::AgentCallbackEvent;
use super::agent_callback_firer::{AgentCallbackFirer, SteeringQueue};
use super::agent_ref::{AgentRef, ModelContextRef, SessionRef};
use super::rail_directives::{ForceFinishRequest, RetryRequest};

// ---------------------------------------------------------------------------
// AgentCallbackContext
// ---------------------------------------------------------------------------

/// 共享会话入口的 `InvocationContext` 扩展键，提供本轮可写的 `ModelContext` 句柄
///（`Arc<tokio::sync::Mutex<crate::context::ModelContext>>`）。
///
/// 原生普通入口和 `_with_context` 入口只查询宿主扩展。共享会话入口中，
/// 同名同类型的宿主扩展优先。`InvocationContext` 仅持有本轮句柄的弱引用。
/// 调用其他回调或模型前必须释放锁。
pub const SHARED_MODEL_CONTEXT_KEY: &str = "openjiuwen.shared_model_context";

/// Stable request metadata and independent extension state for one invocation.
///
/// Clones share extension values through `Arc`, while new invocations start
/// with empty state. Extension keys should be namespaced by their owner.
#[derive(Clone, Default)]
pub struct InvocationContext {
    pub query: Option<String>,
    pub conversation_id: Option<String>,
    pub query_payload: Option<serde_json::Value>,
    extensions: HashMap<String, Arc<dyn Any + Send + Sync>>,
    // 内部信号不占用宿主的字符串键。克隆调用元数据也不应延长整段对话的生命周期。
    cancellation: Option<tokio_util::sync::CancellationToken>,
    pub(crate) model_context: std::sync::Weak<tokio::sync::Mutex<crate::context::ModelContext>>,
}

impl InvocationContext {
    /// 获取本次 ReAct 执行的协作式取消令牌。宿主应在分发或克隆上下文前获取令牌。
    ///
    /// 调用 `cancel()` 会中断在途的模型或工具等待，并保留调用级收尾回调。
    /// 宿主仍需等待执行返回。令牌不负责停止已交给外部设备的工作。
    /// 取消后若收尾回调需异步等待，Tokio 运行时须启用时间驱动。
    pub fn cancellation_token(&mut self) -> tokio_util::sync::CancellationToken {
        self.cancellation
            .get_or_insert_with(Default::default)
            .clone()
    }

    /// 按键写入宿主扩展。同名扩展会被替换，内部取消令牌和模型上下文不受影响。
    pub fn insert<T: Any + Send + Sync>(&mut self, key: impl Into<String>, value: Arc<T>) {
        self.extensions.insert(key.into(), value);
    }

    /// 按键和类型读取宿主扩展。仅在共享会话入口，找不到匹配的扩展时再查本轮句柄。
    pub fn get<T: Any + Send + Sync>(&self, key: &str) -> Option<Arc<T>> {
        if let Some(value) = self
            .extensions
            .get(key)
            .and_then(|v| v.clone().downcast().ok())
        {
            return Some(value);
        }
        if key == SHARED_MODEL_CONTEXT_KEY {
            let shared: Arc<dyn Any + Send + Sync> = self.model_context.upgrade()?;
            return shared.downcast().ok();
        }
        None
    }
}

/// Unified context object passed to rail/callback hooks. Rust port of Java
/// `AgentCallbackContext`.
///
/// Mutable rails can update event inputs, invocation extensions, retry and
/// force-finish requests. Existing observational hooks receive a shared view.
/// The lifetime `'a` borrows the agent/session/context/steering references.
/// `Debug` is implemented manually because those trait objects are opaque.
#[derive(Default)]
pub struct AgentCallbackContext<'a> {
    pub agent: Option<&'a dyn AgentRef>,
    pub event: Option<AgentCallbackEvent>,
    /// Current event input data (changes per event). Serialized to JSON at
    /// the boundary — Java's `EventInputs` polymorphism is preserved as a
    /// `Value` so any `InvokeInputs`/`ModelCallInputs`/`ToolCallInputs`
    /// round-trips through serde.
    pub inputs: serde_json::Value,
    pub config: Option<serde_json::Value>,
    pub session: Option<&'a dyn SessionRef>,
    pub context: Option<&'a dyn ModelContextRef>,
    /// Cross-rail communication map.
    pub extra: HashMap<String, serde_json::Value>,
    /// Stable metadata and rail-owned state, separate from per-event inputs.
    pub invocation: InvocationContext,
    /// Typed state owned by one invocation. Hosts may share this across that
    /// invocation's callbacks; it is never a process-wide or per-user cache.
    pub invocation_state: Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
    /// First callback failure awaiting consumption by the invoking host.
    pub callback_error: Option<BaseError>,
    pub exception: Option<String>,
    pub retry_attempt: u32,
    /// Pending retry request (set by `request_retry`, cleared by
    /// `consume_retry_request`).
    pub retry_request: Option<RetryRequest>,
    /// Pending force-finish request (set by `request_force_finish`,
    /// cleared by `consume_force_finish`).
    pub force_finish_request: Option<ForceFinishRequest>,
    /// Bound steering queue (optional). `pub` so the `Default`-spread struct
    /// literal in other modules can construct the context; callers should
    /// prefer `bind_steering_queue` to bind/unbind it.
    pub steering: Option<&'a dyn SteeringQueue>,
}

impl<'a> std::fmt::Debug for AgentCallbackContext<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentCallbackContext")
            .field("event", &self.event)
            .field("inputs", &self.inputs)
            .field("extra", &self.extra)
            .field("exception", &self.exception)
            .field("retry_attempt", &self.retry_attempt)
            .field("has_retry_request", &self.retry_request.is_some())
            .field(
                "has_force_finish_request",
                &self.force_finish_request.is_some(),
            )
            .field("has_steering_queue", &self.steering.is_some())
            .finish()
    }
}

impl<'a> AgentCallbackContext<'a> {
    /// Builder-style constructor mirroring Java's `@Builder` with `inputs`
    /// defaulting to null (`Value::Null`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the current event. (The agent-firer delegation is done by
    /// [`fire`], which sets the event first then forwards to the agent.)
    pub fn set_event(&mut self, event: AgentCallbackEvent) {
        self.event = Some(event);
    }

    /// Trigger all registered callbacks for an event. Sets `self.event` then
    /// delegates to the bound agent's firer (if any). Mirrors Java `fire`.
    ///
    /// Async because rails are async — the agent's firer awaits each rail.
    pub async fn fire(
        &mut self,
        event: AgentCallbackEvent,
        firer: Option<&dyn AgentCallbackFirer>,
    ) {
        self.event = Some(event);
        if let Some(f) = firer {
            f.fire_callback_event(event, self).await;
        }
    }

    /// Dispatch an event and propagate a rail failure to the invoking host.
    pub async fn fire_checked(
        &mut self,
        event: AgentCallbackEvent,
        firer: Option<&dyn AgentCallbackFirer>,
    ) -> Result<(), BaseError> {
        self.fire(event, firer).await;
        self.callback_error.take().map_or(Ok(()), Err)
    }

    /// Request the wrapped rail method to retry once more.
    /// `delay_seconds` is clamped to ≥0.
    pub fn request_retry(&mut self, delay_seconds: f64) {
        self.retry_request = Some(RetryRequest::new(delay_seconds));
    }

    /// Read and clear the pending retry request.
    pub fn consume_retry_request(&mut self) -> Option<RetryRequest> {
        self.retry_request.take()
    }

    /// Request that the enclosing agent loop terminate immediately and return
    /// the provided result.
    pub fn request_force_finish(&mut self, result: serde_json::Value) {
        self.force_finish_request = Some(ForceFinishRequest::new(result));
    }

    /// Read and clear the pending force-finish request.
    pub fn consume_force_finish(&mut self) -> Option<ForceFinishRequest> {
        self.force_finish_request.take()
    }

    /// Whether a force-finish request is pending.
    pub fn has_force_finish_request(&self) -> bool {
        self.force_finish_request.is_some()
    }

    /// Bind a steering queue (None clears).
    pub fn bind_steering_queue(&mut self, queue: Option<&'a dyn SteeringQueue>) {
        self.steering = queue;
    }

    /// Push a steering instruction to the bound queue (no-op if none bound).
    pub fn push_steering(&self, message: &str) {
        if let Some(q) = self.steering {
            q.push_steering(message);
        }
    }

    /// Drain all pending steering instructions from the bound queue
    /// (empty vec when no queue is bound).
    pub fn drain_steering(&self) -> Vec<String> {
        match self.steering {
            Some(q) => q.drain_steering(),
            None => Vec::new(),
        }
    }

    /// Whether the context is bound to a steering queue.
    pub fn has_steering_queue(&self) -> bool {
        self.steering.is_some()
    }

    /// Execute a body wrapped in before/after lifecycle events. Fires `before`
    /// on entry, runs `body`, fires `after` in the finally block (always).
    /// Saves and restores `inputs` so inner steps can overwrite it without
    /// affecting the after event. Mirrors Java `lifecycle`.
    pub async fn lifecycle<F, T>(
        &mut self,
        before: AgentCallbackEvent,
        after: AgentCallbackEvent,
        firer: Option<&dyn AgentCallbackFirer>,
        body: F,
    ) -> T
    where
        F: std::future::Future<Output = T>,
    {
        let saved_inputs = self.inputs.clone();
        self.fire(before, firer).await;
        let result = body.await;
        self.inputs = saved_inputs;
        self.fire(after, firer).await;
        result
    }
}
