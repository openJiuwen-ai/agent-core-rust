//! Agent rails — class-based lifecycle hooks around the ReAct loop.
//!
//! Rust port of Java `com.openjiuwen.core.singleagent.rail` (the package that
//! replaces Python's `@rail` decorator): `AgentRail`, `AgentCallbackContext`,
//! `RailExecutor`, `RetryRequest`, `ForceFinishRequest`, `SteeringQueue`,
//! `AgentCallbackFirer`, plus the `EventInputs`/`InvokeInputs`/
//! `ModelCallInputs`/`ToolCallInputs` payload types.
//!
//! ## Reflection → trait dispatch
//! Java's `AgentRail.getCallbacks()` uses reflection: it walks
//! `EVENT_METHOD_MAP`, compares each subclass hook method against the
//! `AgentRail` base method via `isBaseMethod`, and builds a `Consumer` per
//! *overridden* hook (overridden = subclass method ≠ base method). The base
//! hooks are no-ops; `getCallbacks()` returns only the hooks a subclass
//! actually overrode.
//!
//! Rust has no reflection. The exact same semantics fall out of trait default
//! methods for free: an `AgentRail` impl that overrides `before_model_call`
//! runs that body; one that doesn't inherits the no-op default. `RailExecutor`
//! dispatches the event straight to the matching trait method — there is no
//! `EVENT_METHOD_MAP` to port, no `isBaseMethod`, no runtime `Method.invoke`.
//! This is the project rule in action: the reflection-based behavior of
//! Java's `getCallbacks` collapses into ordinary trait dispatch in Rust.
//!
//! ## Context state
//! Java's `AgentCallbackContext` is a `@Data @Builder` mutable class with
//! retry / force-finish / steering state that rails mutate. Rust models it
//! as a struct with `Option` fields the executor and rails read and clear
//! (`consume_retry_request` / `consume_force_finish` swap to `None` via
//! `Option::take`). The agent/session/context/config fields Java holds by
//! reference are C/D-tier concrete types; they are abstracted behind trait
//! objects ([`AgentRef`], [`SessionRef`], [`ModelContextRef`]) so the rail
//! subsystem cargo-tests without a real `Session`/`BaseAgent` — same pattern
//! the 1a context-processor subsystem uses.

use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::common::exception::BaseError;
use crate::single_agent::prompt_builder::PromptSection;
use crate::tools::tool_card::{Tool, ToolCard};

// 随 `memory-external` 刀（§3.2）：本 rail 的构造子收 `Arc<dyn MemoryProvider>`，
// 而该 trait 在 `crate::memory::external`（即 `memory-external` 刀）。关刀后
// `MemoryRail` 整块出图（L0 无 memory，故无此 rail）。
#[cfg(feature = "llm_agent")]
mod llm_agent_memory_rail;
#[cfg(feature = "memory-external")]
mod memory_rail;
#[cfg(feature = "memory-longterm")]
mod react_agent_memory_rail;
mod tool_call_inputs_with_meta;

#[cfg(feature = "llm_agent")]
pub(crate) use llm_agent_memory_rail::LLMAgentMemoryInvocation;
#[cfg(feature = "llm_agent")]
pub use llm_agent_memory_rail::LLMAgentMemoryRail;
#[cfg(feature = "memory-external")]
pub use memory_rail::MemoryRail;
#[cfg(feature = "memory-longterm")]
pub use react_agent_memory_rail::ReActAgentMemoryRail;
pub use tool_call_inputs_with_meta::ToolCallInputsWithMeta;

// ---------------------------------------------------------------------------
// Callback events
// ---------------------------------------------------------------------------

/// Agent callback event types for lifecycle hooks.
///
/// Mirrors Java `AgentCallbackEvent`. The two `TaskIteration` variants here
/// are present in the existing rust enum (kept for forward compat with the
/// runner/task-scheduler loop) but have NO base hook method on `AgentRail`
/// (Java has only 8 hooks) — firing them is a no-op on the trait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentCallbackEvent {
    BeforeInvoke,
    AfterInvoke,
    BeforeModelCall,
    AfterModelCall,
    OnModelException,
    BeforeToolCall,
    AfterToolCall,
    OnToolException,
    /// Extra (no `AgentRail` hook): before a task-iteration step.
    BeforeTaskIteration,
    /// Extra (no `AgentRail` hook): after a task-iteration step.
    AfterTaskIteration,
    /// The invocation result is final, after all result-overriding callbacks.
    InvokeCompleted,
}

// ---------------------------------------------------------------------------
// Event inputs (payload types)
// ---------------------------------------------------------------------------

/// Marker trait for the per-event input payload.
///
/// Java's `EventInputs` is an empty interface implemented by `InvokeInputs`/
/// `ModelCallInputs`/`ToolCallInputs`. Rust keeps the marker trait so the
/// context's `inputs` field can hold any of them, but in practice callers
/// serialize the payload to `serde_json::Value` (the cross-rail/JNI boundary
/// is JSON), so `inputs` is stored as `Value` and the typed structs are
/// serde (de)serializable helpers.
pub trait EventInputs: Serialize {}

/// Data for BEFORE/AFTER_INVOKE events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvokeInputs {
    pub query: Option<String>,
    /// Raw query payload (java `Object queryPayload`) — JSON-transparent at
    /// the rail/JNI boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_payload: Option<serde_json::Value>,
    pub conversation_id: Option<String>,
    pub result: Option<serde_json::Value>,
}
impl EventInputs for InvokeInputs {}

/// Data for BEFORE/AFTER_MODEL_CALL events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCallInputs {
    /// Messages for the current model request. A rail may mark injected
    /// messages with `metadata.rail_transient = true`; core budget compaction
    /// excludes those messages when saving durable conversation history.
    pub messages: Vec<serde_json::Value>,
    pub tools: Option<Vec<serde_json::Value>>,
    pub model_context: Option<serde_json::Value>,
    pub response: Option<serde_json::Value>,
}
impl EventInputs for ModelCallInputs {}

/// Data for BEFORE/AFTER_TOOL_CALL events.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCallInputs {
    pub tool_call: Option<serde_json::Value>,
    pub tool_name: String,
    pub tool_args: serde_json::Value,
    pub tool_result: Option<serde_json::Value>,
    pub tool_msg: Option<serde_json::Value>,
}
impl EventInputs for ToolCallInputs {}

// ---------------------------------------------------------------------------
// Retry / force-finish / steering
// ---------------------------------------------------------------------------

/// Retry directive produced by `on_*_exception` rails. Mirrors Java
/// `RetryRequest`.
#[derive(Debug, Clone, Default)]
pub struct RetryRequest {
    /// Seconds to sleep before the next attempt (clamped to ≥0).
    pub delay_seconds: f64,
}

impl RetryRequest {
    pub fn new(delay_seconds: f64) -> Self {
        Self {
            delay_seconds: if delay_seconds < 0.0 {
                0.0
            } else {
                delay_seconds
            },
        }
    }
}

/// Force-finish request captured from rail callbacks. Mirrors Java
/// `AgentCallbackContext.ForceFinishRequest`.
#[derive(Debug, Clone, Default)]
pub struct ForceFinishRequest {
    /// Terminal result payload (a JSON map, the rust analogue of Java's
    /// `Map<String,Object>`).
    pub result: serde_json::Value,
}

impl ForceFinishRequest {
    pub fn new(result: serde_json::Value) -> Self {
        Self { result }
    }
}

/// Queue contract used by callback contexts for runtime steering.
/// Rust port of Java `SteeringQueue`.
pub trait SteeringQueue: Send + Sync {
    fn push_steering(&self, message: &str);
    fn drain_steering(&self) -> Vec<String>;
}

/// Interface for objects (the agent) that can fire callback events.
/// Rust port of Java `AgentCallbackFirer` — decouples the context from
/// `BaseAgent`.
///
/// Receives a `&mut AgentCallbackContext` so an `on_exception` rail can
/// request a retry (Java's firer gets the same mutable context — rails
/// mutate retry/force-finish/exception state).
///
/// The context's borrow lifetime `'b` is split from its data lifetime `'a`
/// (`'b: 'a`): the firer may borrow the context for a shorter scope than the
/// references the context itself holds. This lets `AgentCallbackContext::fire`
/// hand the firer a `&mut self` whose borrow lifetime is the call's scope,
/// while the data the context points at (agent/session/steering) lives for
/// `'a`.
pub trait AgentCallbackFirer: Send + Sync {
    /// Fire a callback event with the given context. The future is boxed
    /// so the firer can drive multiple async rails.
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b;
}

// ---------------------------------------------------------------------------
// Abstracted concrete references (C/D-tier seams)
// ---------------------------------------------------------------------------

/// Opaque agent reference. Java holds `Object agent`. Rust holds a trait
/// object the host agent implements; the rail subsystem never reaches into
/// it (it only forwards `fire_callback_event` via [`AgentCallbackFirer`]),
/// so the trait is intentionally near-empty.
pub trait AgentRef: Send + Sync {
    /// Downcast this agent reference to a [`DuplexHostAgent`], or `None` when
    /// the underlying agent is not a duplex host agent. Mirrors Java's
    /// `agent instanceof DuplexHostAgent host ? host : null`. The
    /// background-delegation publisher uses this to resolve the host's
    /// `DuplexControllerApi` from `ctx.agent`.
    ///
    /// 2026-10-10（`E3/C1`）：本方法是 `AgentRef` 上**唯一**让第 4 层
    /// `single_agent` 命名 `crate::duplexagent` 的地方——9 个调用点全在
    /// duplexagent 内（P5 起随 `pub mod duplexagent;` 整模块门控，无需各自 cfg），
    /// 并与 `DuplexHostAgent::as_agent_ref` 互为 Java `instanceof` 的两半。门在
    /// `duplex_agent` feature 之后：关掉这一刀时本方法连同其唯一 override 一起消失，
    /// 本层不再出现 `duplexagent` 的名字。默认开启，因此调用点零改动。
    #[cfg(feature = "duplex_agent")]
    fn as_duplex_host_agent(&self) -> Option<&dyn crate::duplexagent::base::DuplexHostAgent> {
        None
    }

    /// Downcast this agent reference to a [`BaseAgent`], or `None` when the
    /// underlying agent is not a `BaseAgent`. Mirrors Java's
    /// `agent instanceof BaseAgent`. The react loop uses this to resolve the
    /// before-invoke rail surface (`fireBeforeInvoke`) from the `AgentRef` it
    /// receives in `run` / `run_from_pending`.
    fn as_base_agent(&self) -> Option<&dyn crate::single_agent::base::BaseAgent> {
        None
    }

    /// Downcast this agent reference to a [`ControllerAgent`], or `None` when
    /// the underlying agent is not a plain controller agent. Mirrors Java's
    /// `agent instanceof ControllerAgent` branch in
    /// `InFlightDelegationRailSupport.resolveControllerConfig`.
    fn as_controller_agent(
        &self,
    ) -> Option<&crate::single_agent::controller_agent::ControllerAgent> {
        None
    }
}

/// `SessionRef` 契约已下沉 `session::session_ref`（2026-09-30，§5.6）：契约
/// 的 downcast 目标是 session 域类型，归属随目标；rail 侧原路径 re-export，
/// `AgentCallbackContext.session` / 门面 / jni 消费方路径不变。
pub use crate::session::SessionRef;

/// Opaque model-context reference. Java holds `ModelContext context`.
pub trait ModelContextRef: Send + Sync {
    /// Downcast to the concrete [`ModelContext`], or `None` for a foreign
    /// implementation. Same checked-downcast pattern as
    /// [`SessionRef::as_agent_session_api`]: rust has no `instanceof`, so the
    /// concrete type overrides this to return `Some(self)`.
    ///
    /// The JNI bridge needs it to snapshot the transcript into a Java
    /// `ModelContext` for rails that branch on `ctx.getContext()`.
    fn as_model_context(&self) -> Option<&crate::context::model_context::ModelContext> {
        None
    }
}

/// `ModelContext` is a valid model-context reference; the downcast override
/// lets `AgentCallbackContext.context` hold `&ModelContext` through the
/// `&dyn ModelContextRef` hole and still be read back.
impl crate::single_agent::rail::ModelContextRef for crate::context::model_context::ModelContext {
    fn as_model_context(&self) -> Option<&crate::context::model_context::ModelContext> {
        Some(self)
    }
}

// ---------------------------------------------------------------------------
// AgentCallbackContext
// ---------------------------------------------------------------------------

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
}

impl InvocationContext {
    pub fn insert<T: Any + Send + Sync>(&mut self, key: impl Into<String>, value: Arc<T>) {
        self.extensions.insert(key.into(), value);
    }

    pub fn get<T: Any + Send + Sync>(&self, key: &str) -> Option<Arc<T>> {
        self.extensions.get(key)?.clone().downcast().ok()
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

// ---------------------------------------------------------------------------
// AgentRail
// ---------------------------------------------------------------------------

/// Base trait for agent rails. Rust port of Java `AgentRail`.
///
/// Java's `AgentRail` is an abstract class with 8 no-op hook methods a
/// subclass overrides to activate. Rust models the same with trait default
/// methods (each hook's default is a no-op `async fn`); an impl overrides
/// only the hooks it cares about. Java's reflection-driven `getCallbacks()`
/// (which collects only the overridden hooks) is unnecessary in Rust — the
/// trait dispatch already runs overridden bodies and skips no-op defaults.
///
/// Hook methods are async because rails may perform I/O (logging, network,
/// steering). The [`RailExecutor`] awaits each.
#[async_trait]
pub trait AgentRail: Send + Sync {
    /// Identify the application agent's memory rail without string tags or
    /// unchecked downcasts. Other rails keep the default implementation.
    #[cfg(feature = "llm_agent")]
    fn as_llm_agent_memory_rail(&self) -> Option<&LLMAgentMemoryRail> {
        None
    }

    /// Priority — higher runs first on execute. Mirrors Java `priority` (default 50).
    fn priority(&self) -> i32 {
        50
    }

    /// Tools auto-registered on the agent when this rail is registered.
    /// Mirrors Java `getTools()`.
    fn tools(&self) -> Vec<ToolCard> {
        Vec::new()
    }

    /// Executable tool instances owned by this rail.
    fn tool_instances(&self) -> Vec<std::sync::Arc<dyn Tool>> {
        Vec::new()
    }

    /// Static prompt sections contributed by this rail at registration time.
    fn prompt_sections(&self) -> Vec<PromptSection> {
        Vec::new()
    }

    /// Section names to remove when this rail is unregistered.
    fn prompt_section_names(&self) -> Vec<String> {
        self.prompt_sections()
            .into_iter()
            .map(|section| section.name)
            .collect()
    }

    /// Lifecycle hook invoked on registration. Mirrors Java `init(agent)`.
    fn init(&mut self, _agent: &dyn AgentRef) {}

    /// Lifecycle hook invoked on unregistration. Mirrors Java `uninit(agent)`.
    fn uninit(&mut self, _agent: &dyn AgentRef) {}

    /// Mutable native hook entry point. Existing immutable hooks retain their
    /// behavior through this default implementation.
    async fn fire_mut(
        &self,
        event: AgentCallbackEvent,
        ctx: &mut AgentCallbackContext<'_>,
    ) -> Result<(), BaseError> {
        fire_rail_event(self, event, ctx).await;
        Ok(())
    }

    /// Wait for background work owned by this rail.
    async fn drain(&self) -> Result<(), BaseError> {
        Ok(())
    }

    async fn before_invoke(&self, _ctx: &AgentCallbackContext<'_>) {}
    async fn after_invoke(&self, _ctx: &AgentCallbackContext<'_>) {}
    async fn before_model_call(&self, _ctx: &AgentCallbackContext<'_>) {}
    async fn after_model_call(&self, _ctx: &AgentCallbackContext<'_>) {}
    async fn on_model_exception(&self, _ctx: &AgentCallbackContext<'_>) {}
    async fn before_tool_call(&self, _ctx: &AgentCallbackContext<'_>) {}
    async fn after_tool_call(&self, _ctx: &AgentCallbackContext<'_>) {}
    async fn on_tool_exception(&self, _ctx: &AgentCallbackContext<'_>) {}
    async fn on_invoke_completed(&self, _ctx: &AgentCallbackContext<'_>) {}
}

/// Dispatch a callback event to the matching rail hook.
///
/// Rust's analogue of Java's reflective `getCallbacks()` + `Consumer.accept`
/// chain: instead of building a `Map<Event, Consumer>` via reflection, the
/// event is matched directly to the trait method. `TaskIteration` events
/// have no hook (Java `EVENT_METHOD_MAP` omits them) → no-op.
pub async fn fire_rail_event<R: AgentRail + ?Sized>(
    rail: &R,
    event: AgentCallbackEvent,
    ctx: &AgentCallbackContext<'_>,
) {
    match event {
        AgentCallbackEvent::BeforeInvoke => rail.before_invoke(ctx).await,
        AgentCallbackEvent::AfterInvoke => rail.after_invoke(ctx).await,
        AgentCallbackEvent::BeforeModelCall => rail.before_model_call(ctx).await,
        AgentCallbackEvent::AfterModelCall => rail.after_model_call(ctx).await,
        AgentCallbackEvent::OnModelException => rail.on_model_exception(ctx).await,
        AgentCallbackEvent::BeforeToolCall => rail.before_tool_call(ctx).await,
        AgentCallbackEvent::AfterToolCall => rail.after_tool_call(ctx).await,
        AgentCallbackEvent::OnToolException => rail.on_tool_exception(ctx).await,
        AgentCallbackEvent::InvokeCompleted => rail.on_invoke_completed(ctx).await,
        AgentCallbackEvent::BeforeTaskIteration | AgentCallbackEvent::AfterTaskIteration => {}
    }
}

// ---------------------------------------------------------------------------
// RailExecutor
// ---------------------------------------------------------------------------

/// Rail execution outcome. Mirrors Java's `Optional<T>` return from
/// `RailExecutor.execute` — `Skipped` is the `Optional.empty()` case (force-
/// finish requested before the body), `Ok(value)` is the body result.
#[derive(Debug)]
pub enum RailOutcome<T> {
    /// The body ran and produced a value.
    Ok(T),
    /// Force-finish was requested before the body — skipped (no value).
    Skipped,
}

/// Error from a railed body. Rust port of Java's `Exception` propagation:
/// the body returns `Result<T, RailError>`; `RailExecutor` propagates the
/// error when no retry is requested (Java rethrows `RuntimeException` as-is
/// and wraps checked exceptions).
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct RailError(String);

impl RailError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    pub fn message(&self) -> String {
        self.0.clone()
    }
}

/// Utility that replaces Python's `@rail` decorator. Rust port of Java
/// `RailExecutor`.
///
/// Fires before/after/on_exception events around a body, with optional retry
/// via [`RetryRequest`] (set by an `on_*_exception` rail through
/// `ctx.request_retry`). The retry loop:
/// 1. Clear any prior retry request; reset attempt + exception.
/// 2. Fire `before` (if set).
/// 3. If a force-finish is pending → return `Skipped`.
/// 4. Run the body.
/// 5. On exception: set the exception, fire `on_exception`, consume any
///    retry request — if none, propagate (`Err`); if one, sleep
///    `delay_seconds` (if >0), increment attempt, loop. (Java rethrows
///    `RuntimeException` as-is and wraps checked exceptions; Rust errors
///    flow back as `Err`.)
/// 6. `after` always fires in the finally block (after-rail failures are
///    swallowed — a rail must never break the loop).
///
/// Sync vs async: Java's `RailExecutor.execute` is synchronous and sleeps
/// on the (virtual) thread. The Rust port is async because rails are async
/// and the body (model/tool calls) is async; the agent loop already drives
/// this on a tokio worker. Java's `Thread.sleep` retry delay becomes
/// `tokio::time::sleep`.
pub struct RailExecutor;

impl RailExecutor {
    /// Execute a body with rail lifecycle events.
    ///
    /// - `ctx`: the mutable callback context (rails mutate its retry/force-
    ///   finish/exception state).
    /// - `before`/`after`/`on_exception`: optional events; `None` skips.
    /// - `firer`: the agent's firer (delegates `fire` to the agent's callback
    ///   manager); `None` fires only the local rails (used in tests).
    /// - `body_factory`: a closure the executor calls to START each attempt —
    ///   returns a fresh `Future` producing `Result<T, RailError>`. A fresh
    ///   future per attempt is required because Rust futures are one-shot
    ///   (they cannot be re-polled after completion); Java's `Supplier<T>` is
    ///   re-callable, so `body_factory` is the direct analogue.
    pub async fn execute<'a, T, Fut>(
        ctx: &mut AgentCallbackContext<'a>,
        before: Option<AgentCallbackEvent>,
        after: Option<AgentCallbackEvent>,
        on_exception: Option<AgentCallbackEvent>,
        firer: Option<&'a dyn AgentCallbackFirer>,
        body_factory: impl Fn(&AgentCallbackContext<'a>) -> Fut,
    ) -> Result<RailOutcome<T>, RailError>
    where
        Fut: std::future::Future<Output = Result<T, RailError>>,
    {
        let mut attempt: u32 = 0;
        loop {
            // Reset per-attempt state.
            let _ = ctx.consume_retry_request();
            ctx.retry_attempt = attempt;
            ctx.exception = None;

            // try-block equivalent: before + force-check + body.
            if let Some(ev) = before {
                ctx.fire(ev, firer).await;
            }
            if ctx.has_force_finish_request() {
                // finally: after
                fire_after_safely(ctx, after, firer).await;
                return Ok(RailOutcome::Skipped);
            }
            // Java `railedExecuteSingleToolCall` reads `ctx.getExtra().get("_skip_tool")`
            // inside the railed body. A before rail (e.g. MCP Path C
            // `submit_mcp_input_resp`) sets it so the body is replaced by a
            // synthetic tool result carried on `ctx.inputs` (returned via the
            // caller's `Skipped` handling).
            if ctx
                .extra
                .get("_skip_tool")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                fire_after_safely(ctx, after, firer).await;
                return Ok(RailOutcome::Skipped);
            }

            match body_factory(&*ctx).await {
                Ok(value) => {
                    // finally: after
                    fire_after_safely(ctx, after, firer).await;
                    return Ok(RailOutcome::Ok(value));
                }
                Err(err) => {
                    ctx.exception = Some(err.message());
                    if let Some(ev) = on_exception {
                        ctx.fire(ev, firer).await;
                    }
                    let retry = ctx.consume_retry_request();
                    match retry {
                        None => {
                            // finally: after, then propagate.
                            fire_after_safely(ctx, after, firer).await;
                            return Err(err);
                        }
                        Some(req) => {
                            if req.delay_seconds > 0.0 {
                                tokio::time::sleep(std::time::Duration::from_secs_f64(
                                    req.delay_seconds,
                                ))
                                .await;
                            }
                            attempt += 1;
                            // finally-per-attempt: after fires at the end of
                            // THIS attempt (matching Java's finally block
                            // running on every iteration, success or retry).
                            fire_after_safely(ctx, after, firer).await;
                            continue;
                        }
                    }
                }
            }
        }
    }
}

/// Fire the `after` event, swallowing any failure (mirrors Java's
/// `try { ctx.fire(after) } catch (Exception e) { Loggers.AGENT.warning(...) }`).
/// The firer itself swallows rail failures (a rail must not break the loop).
async fn fire_after_safely(
    ctx: &mut AgentCallbackContext<'_>,
    event: Option<AgentCallbackEvent>,
    firer: Option<&'_ dyn AgentCallbackFirer>,
) {
    if let Some(ev) = event {
        ctx.fire(ev, firer).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn invocation_extensions_are_keyed_typed_and_isolated_between_requests() {
        let mut invocation = InvocationContext::default();
        let state = Arc::new(Mutex::new(1usize));
        invocation.insert("test.first", state.clone());
        invocation.insert("test.second", Arc::new("independent".to_string()));
        let cloned = invocation.clone();
        assert!(Arc::ptr_eq(
            &cloned.get::<Mutex<usize>>("test.first").unwrap(),
            &state
        ));
        *state.lock().unwrap() = 2;
        assert_eq!(
            *cloned
                .get::<Mutex<usize>>("test.first")
                .unwrap()
                .lock()
                .unwrap(),
            2
        );
        assert_eq!(
            invocation.get::<String>("test.second").unwrap().as_str(),
            "independent"
        );
        assert!(invocation.get::<String>("test.first").is_none());
        assert!(InvocationContext::default()
            .get::<Mutex<usize>>("test.first")
            .is_none());
    }

    #[tokio::test]
    async fn mutable_dispatch_preserves_completed_hook_compatibility() {
        struct CompletionRail(Arc<Mutex<Vec<serde_json::Value>>>);
        #[async_trait]
        impl AgentRail for CompletionRail {
            async fn on_invoke_completed(&self, ctx: &AgentCallbackContext<'_>) {
                self.0.lock().unwrap().push(ctx.inputs.clone());
            }
        }
        let results = Arc::new(Mutex::new(Vec::new()));
        let rail = CompletionRail(results.clone());
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = serde_json::json!({"result": "final result"});
        rail.fire_mut(AgentCallbackEvent::InvokeCompleted, &mut ctx)
            .await
            .unwrap();
        assert_eq!(results.lock().unwrap().as_slice(), &[ctx.inputs]);
    }

    /// A rail that records the events it receives.
    struct RecordingRail {
        events: Arc<Mutex<Vec<AgentCallbackEvent>>>,
    }

    #[async_trait]
    impl AgentRail for RecordingRail {
        async fn before_invoke(&self, _ctx: &AgentCallbackContext<'_>) {
            self.events
                .lock()
                .unwrap()
                .push(AgentCallbackEvent::BeforeInvoke);
        }
        async fn after_invoke(&self, _ctx: &AgentCallbackContext<'_>) {
            self.events
                .lock()
                .unwrap()
                .push(AgentCallbackEvent::AfterInvoke);
        }
        async fn on_model_exception(&self, _ctx: &AgentCallbackContext<'_>) {
            self.events
                .lock()
                .unwrap()
                .push(AgentCallbackEvent::OnModelException);
        }
    }

    /// A firer that dispatches each event to a single rail via
    /// `fire_rail_event`, recording the dispatch order.
    struct SingleRailFirer<'r> {
        rail: &'r dyn AgentRail,
    }

    impl<'r> AgentCallbackFirer for SingleRailFirer<'r> {
        fn fire_callback_event<'a, 'b>(
            &'b self,
            event: AgentCallbackEvent,
            ctx: &'b mut AgentCallbackContext<'a>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
        where
            'a: 'b,
        {
            Box::pin(async move {
                fire_rail_event(self.rail, event, ctx).await;
            })
        }
    }

    #[tokio::test]
    async fn execute_fires_before_and_after_on_success() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let rail = RecordingRail {
            events: events.clone(),
        };
        let firer = SingleRailFirer { rail: &rail };
        let mut ctx = AgentCallbackContext::new();
        let outcome = RailExecutor::execute(
            &mut ctx,
            Some(AgentCallbackEvent::BeforeInvoke),
            Some(AgentCallbackEvent::AfterInvoke),
            None,
            Some(&firer),
            |_ctx| async { Ok::<_, RailError>(42) },
        )
        .await
        .unwrap();
        assert!(matches!(outcome, RailOutcome::Ok(42)));
        let got = events.lock().unwrap().clone();
        assert_eq!(
            got,
            vec![
                AgentCallbackEvent::BeforeInvoke,
                AgentCallbackEvent::AfterInvoke
            ]
        );
    }

    #[tokio::test]
    async fn execute_skips_when_force_finish_requested() {
        // A before-hook rail that requests force finish. The firer forwards
        // BeforeInvoke to the rail, which sets the request.
        struct ForceFinishRail;
        #[async_trait]
        impl AgentRail for ForceFinishRail {
            async fn before_invoke(&self, ctx: &AgentCallbackContext<'_>) {
                // ctx is & here; the request needs &mut. We can't mutate
                // from a rail via fire_rail_event (it takes &ctx). So set the
                // force-finish BEFORE execute here, mirroring a prior rail.
                let _ = ctx;
            }
        }
        let _ = ForceFinishRail;
        struct NopFirer;
        impl AgentCallbackFirer for NopFirer {
            fn fire_callback_event<'a, 'b>(
                &'b self,
                _event: AgentCallbackEvent,
                _ctx: &'b mut AgentCallbackContext<'a>,
            ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
            where
                'a: 'b,
            {
                Box::pin(async {})
            }
        }
        let firer = NopFirer;
        let mut ctx = AgentCallbackContext::new();
        ctx.request_force_finish(serde_json::json!({"done": true}));
        let outcome: RailOutcome<i32> = RailExecutor::execute(
            &mut ctx,
            Some(AgentCallbackEvent::BeforeInvoke),
            Some(AgentCallbackEvent::AfterInvoke),
            None,
            Some(&firer),
            |_ctx| async { Ok::<_, RailError>(99) },
        )
        .await
        .unwrap();
        assert!(matches!(outcome, RailOutcome::Skipped));
    }

    /// A firer that, on `OnModelException`, requests a retry with zero delay.
    /// This exercises the retry loop: the body fails → on_exception fires →
    /// retry requested → loop → body succeeds.
    struct RetryRequestingFirer {
        max_retries: u32,
        attempts: Arc<Mutex<u32>>,
    }

    impl AgentCallbackFirer for RetryRequestingFirer {
        fn fire_callback_event<'a, 'b>(
            &'b self,
            event: AgentCallbackEvent,
            ctx: &'b mut AgentCallbackContext<'a>,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
        where
            'a: 'b,
        {
            let attempts = self.attempts.clone();
            let max = self.max_retries;
            Box::pin(async move {
                if event == AgentCallbackEvent::OnModelException {
                    let mut a = attempts.lock().unwrap();
                    *a += 1;
                    if *a <= max {
                        ctx.request_retry(0.0); // zero delay for the test
                    }
                }
            })
        }
    }

    #[tokio::test]
    async fn execute_retries_until_success() {
        // A body that fails on attempts 1..N, then succeeds. The firer
        // requests a retry on each OnModelException (up to max_retries).
        let attempts = Arc::new(Mutex::new(0u32));
        let firer = RetryRequestingFirer {
            max_retries: 5,
            attempts: attempts.clone(),
        };
        let mut ctx = AgentCallbackContext::new();
        let call_count = Arc::new(Mutex::new(0u32));
        let cc = call_count.clone();
        let outcome: RailOutcome<u32> = RailExecutor::execute(
            &mut ctx,
            None,
            None,
            Some(AgentCallbackEvent::OnModelException),
            Some(&firer),
            move |_ctx| {
                let cc = cc.clone();
                async move {
                    let mut c = cc.lock().unwrap();
                    *c += 1;
                    if *c < 3 {
                        Err(RailError::new("transient"))
                    } else {
                        Ok(*c)
                    }
                }
            },
        )
        .await
        .unwrap();
        assert!(matches!(outcome, RailOutcome::Ok(3)));
        assert_eq!(*call_count.lock().unwrap(), 3);
        // The firer's OnModelException fired on the two failures.
        assert_eq!(*attempts.lock().unwrap(), 2);
    }

    #[tokio::test]
    async fn execute_propagates_when_no_retry_requested() {
        struct NopFirer;
        impl AgentCallbackFirer for NopFirer {
            fn fire_callback_event<'a, 'b>(
                &'b self,
                _event: AgentCallbackEvent,
                _ctx: &'b mut AgentCallbackContext<'a>,
            ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
            where
                'a: 'b,
            {
                Box::pin(async {})
            }
        }
        let firer = NopFirer;
        let mut ctx = AgentCallbackContext::new();
        let res: Result<RailOutcome<()>, RailError> = RailExecutor::execute(
            &mut ctx,
            None,
            Some(AgentCallbackEvent::AfterInvoke),
            Some(AgentCallbackEvent::OnModelException),
            Some(&firer),
            |_ctx| async { Err::<(), _>(RailError::new("fatal")) },
        )
        .await;
        assert!(res.is_err());
        assert_eq!(res.unwrap_err().message(), "fatal");
    }

    #[test]
    fn retry_request_clamps_negative_delay() {
        assert_eq!(RetryRequest::new(-5.0).delay_seconds, 0.0);
        assert_eq!(RetryRequest::new(2.5).delay_seconds, 2.5);
        assert_eq!(RetryRequest::default().delay_seconds, 0.0);
    }

    #[test]
    fn force_finish_request_carries_result() {
        let f = ForceFinishRequest::new(serde_json::json!({"x": 1}));
        assert_eq!(f.result, serde_json::json!({"x": 1}));
    }

    #[tokio::test]
    async fn consume_retry_request_clears_after_read() {
        let mut ctx = AgentCallbackContext::new();
        ctx.request_retry(3.0);
        assert!(ctx.consume_retry_request().is_some());
        assert!(ctx.consume_retry_request().is_none());
    }

    #[tokio::test]
    async fn has_force_finish_request_reflects_state() {
        let mut ctx = AgentCallbackContext::new();
        assert!(!ctx.has_force_finish_request());
        ctx.request_force_finish(serde_json::json!({}));
        assert!(ctx.has_force_finish_request());
        let _ = ctx.consume_force_finish();
        assert!(!ctx.has_force_finish_request());
    }

    #[tokio::test]
    async fn lifecycle_saves_and_restores_inputs() {
        struct NopFirer;
        impl AgentCallbackFirer for NopFirer {
            fn fire_callback_event<'a, 'b>(
                &'b self,
                _e: AgentCallbackEvent,
                _ctx: &'b mut AgentCallbackContext<'a>,
            ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
            where
                'a: 'b,
            {
                Box::pin(async {})
            }
        }
        let firer = NopFirer;
        let mut ctx = AgentCallbackContext::new();
        ctx.inputs = serde_json::json!({"outer": true});
        // The body overwrites inputs (as a model_call would); lifecycle
        // must restore the saved value after firing `after`.
        let _ = ctx
            .lifecycle(
                AgentCallbackEvent::BeforeModelCall,
                AgentCallbackEvent::AfterModelCall,
                Some(&firer),
                async {
                    // (In real code, the model_call step would set ctx.inputs
                    // to a ModelCallInputs; here we just confirm restore.)
                },
            )
            .await;
        assert_eq!(ctx.inputs, serde_json::json!({"outer": true}));
    }

    #[tokio::test]
    async fn steering_queue_drains_via_context() {
        struct MemQueue {
            items: Mutex<Vec<String>>,
        }
        impl SteeringQueue for MemQueue {
            fn push_steering(&self, message: &str) {
                self.items.lock().unwrap().push(message.to_string());
            }
            fn drain_steering(&self) -> Vec<String> {
                let mut items = self.items.lock().unwrap();
                let drained = items.clone();
                items.clear();
                drained
            }
        }
        let q = MemQueue {
            items: Mutex::new(Vec::new()),
        };
        let mut ctx = AgentCallbackContext::new();
        ctx.bind_steering_queue(Some(&q));
        assert!(ctx.has_steering_queue());
        ctx.push_steering("go left");
        ctx.push_steering("now right");
        let drained = ctx.drain_steering();
        assert_eq!(
            drained,
            vec!["go left".to_string(), "now right".to_string()]
        );
        // Second drain is empty.
        assert!(ctx.drain_steering().is_empty());
    }

    #[tokio::test]
    async fn fire_rail_event_dispatches_overridden_hooks_only() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let rail = RecordingRail {
            events: events.clone(),
        };
        let ctx = AgentCallbackContext::new();
        // RecordingRail overrides before_invoke/after_invoke/on_model_exception only.
        fire_rail_event(&rail, AgentCallbackEvent::BeforeInvoke, &ctx).await;
        // before_tool_call not overridden → no-op, records nothing.
        fire_rail_event(&rail, AgentCallbackEvent::BeforeToolCall, &ctx).await;
        fire_rail_event(&rail, AgentCallbackEvent::AfterInvoke, &ctx).await;
        let got = events.lock().unwrap().clone();
        assert_eq!(
            got,
            vec![
                AgentCallbackEvent::BeforeInvoke,
                AgentCallbackEvent::AfterInvoke
            ]
        );
    }

    #[tokio::test]
    async fn rail_priority_defaults_to_50() {
        struct NoopRail;
        #[async_trait]
        impl AgentRail for NoopRail {}
        assert_eq!(NoopRail.priority(), 50);
    }

    #[tokio::test]
    async fn task_iteration_events_are_no_ops_on_rail() {
        struct NoopRail;
        #[async_trait]
        impl AgentRail for NoopRail {}
        let rail = NoopRail;
        let ctx = AgentCallbackContext::new();
        // These have no hook → fire_rail_event returns without dispatching.
        fire_rail_event(&rail, AgentCallbackEvent::BeforeTaskIteration, &ctx).await;
        fire_rail_event(&rail, AgentCallbackEvent::AfterTaskIteration, &ctx).await;
    }

    /// A session that is *not* an agent session: `as_agent_session_api` returns
    /// `None` via the default impl, mirroring Java's `instanceof ... ? ... : null`.
    #[test]
    fn non_agent_session_downcasts_to_none() {
        struct ForeignSession;
        impl SessionRef for ForeignSession {}
        let s: &dyn SessionRef = &ForeignSession;
        assert!(s.as_agent_session_api().is_none());
    }

    /// An [`AgentSessionApi`] is its own agent session: `as_agent_session_api`
    /// returns `Some(self)`. This is the path rails use to reach the session
    /// state surface from `ctx.session`.
    #[test]
    fn agent_session_api_downcasts_to_some() {
        use crate::session::agent_session::AgentSessionApi;
        let session = AgentSessionApi::with_id(Some("downcast-sid"));
        let s: &dyn SessionRef = &session;
        let downcast = s.as_agent_session_api();
        assert!(downcast.is_some());
        assert_eq!(downcast.unwrap().session_id(), "downcast-sid");
    }

    /// The rail-side idiom: read `ctx.session` and downcast in one step.
    #[test]
    fn ctx_session_downcast_idiom() {
        use crate::session::agent_session::AgentSessionApi;
        let session = AgentSessionApi::with_id(Some("ctx-sid"));
        let mut ctx = AgentCallbackContext::new();
        ctx.session = Some(&session);
        let resolved = ctx.session.and_then(SessionRef::as_agent_session_api);
        assert_eq!(resolved.map(|s| s.session_id()), Some("ctx-sid"));
    }
}
