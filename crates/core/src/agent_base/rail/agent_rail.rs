//! `AgentRail` 契约与事件派发（`fire_rail_event`）。
//!
//! Java 的 `AgentRail` 是带 8 个空钩子方法的抽象类，子类覆写即生效；
//! `getCallbacks()` 靠反射只收集"不等于基类实现"的方法。Rust 无反射，同一语义
//! 由 trait 默认方法天然给出：覆写即执行，未覆写走空实现——`RailExecutor` 直接
//! 把事件派发到对应方法，无需 `EVENT_METHOD_MAP` / `isBaseMethod` / `Method.invoke`。

use async_trait::async_trait;

use crate::agent_base::prompt_builder::PromptSection;
use crate::common::exception::BaseError;
use crate::tools::tool_card::{Tool, ToolCard};

use super::agent_callback_context::AgentCallbackContext;
use super::agent_callback_event::AgentCallbackEvent;
use super::agent_ref::AgentRef;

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

    /// 调用前钩子。收到 `&mut` 上下文，可原地改写 `ctx.inputs`：
    /// 写 `inputs.response` 即跳过真实模型调用（见 `step_shortcut`）。
    async fn before_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {}
    async fn after_invoke(&self, _ctx: &mut AgentCallbackContext<'_>) {}
    async fn before_model_call(&self, _ctx: &mut AgentCallbackContext<'_>) {}
    async fn after_model_call(&self, _ctx: &mut AgentCallbackContext<'_>) {}
    async fn on_model_exception(&self, _ctx: &mut AgentCallbackContext<'_>) {}
    async fn before_tool_call(&self, _ctx: &mut AgentCallbackContext<'_>) {}
    async fn after_tool_call(&self, _ctx: &mut AgentCallbackContext<'_>) {}
    async fn on_tool_exception(&self, _ctx: &mut AgentCallbackContext<'_>) {}
    async fn on_invoke_completed(&self, _ctx: &mut AgentCallbackContext<'_>) {}
}

/// Dispatch a callback event to the matching rail hook.
///
/// Rust's analogue of Java's reflective `getCallbacks()` + `Consumer.accept`
/// chain: instead of building a `Map<Event, Consumer>` via reflection, the
/// event is matched directly to the trait method. `TaskIteration` events
/// have no hook (Java `EVENT_METHOD_MAP` omits them) → no-op.
///
/// Takes `&mut` so a hook can write `ctx.inputs` in place; that is the write
/// channel step-level shortcuts rely on (see `step_shortcut`). Foreign rails
/// across an FFI boundary cannot share a mutable object and keep using the
/// `stash_*` write-back channel instead.
pub async fn fire_rail_event<R: AgentRail + ?Sized>(
    rail: &R,
    event: AgentCallbackEvent,
    ctx: &mut AgentCallbackContext<'_>,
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
