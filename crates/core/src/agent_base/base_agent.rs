use async_trait::async_trait;
use futures::Stream;
use std::pin::Pin;
use std::sync::Arc;

use crate::common::exception::BaseError;
use crate::session::session::Session;
use crate::session::stream::OutputSchema;
use crate::agent_base::ability::BaseAbilityManager;
use crate::agent_base::agent_callback_manager::{AgentCallback, AgentCallbackManager};
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::prompt_builder::SystemPromptBuilder;
use crate::agent_base::rail::{
    AgentCallbackContext, AgentCallbackEvent, AgentCallbackFirer, AgentRail,
};
#[cfg(feature = "skills")]
use crate::skills::GitHubTree;

/// Factory that produces a fresh agent instance (mirrors Java
/// `Supplier<Agent>` / Python `AgentProvider`, i.e. the zero-arg callable
/// convention the registries actually store).
///
/// Lives here — next to [`BaseAgent`] and [`AgentCard`] — rather than in
/// `runner::resource` where it was first needed: the only types it names are
/// this layer's, and the `GlobalAgentRegistry` port (a lower layer) has to
/// spell the factory type without naming `crate::runner`.
pub type AgentFactory = Arc<dyn Fn() -> Box<dyn BaseAgent> + Send + Sync>;

/// Base agent trait — the core interface for all agents.
///
/// Rust port of Java `com.openjiuwen.core.singleagent.BaseAgent` (abstract
/// class). Required methods (no default — every impl MUST provide): card /
/// ability_manager / ability_manager_mut / prompt_builder / prompt_builder_mut
/// / register_rail / invoke / stream. These mirror the java abstract methods
/// + the field accessors a subclass cannot skip.
///
/// Methods WITH default impls (java concrete methods on the abstract class):
/// `agent_callback_manager[_mut]`, `register_skill`,
/// `register_remote_skills`, `register_callback`, `unregister_rail`,
/// `configure`, `get_config`, `fire_callback_event`. The defaults are no-ops
/// (or panic-stubs for the accessors, matching the existing
/// `ControllerAgent` accessor stubs that no caller reaches) so the trait
/// remains backward-compatible with the existing test dummies
/// (`DummyAgent`, `EchoAgent`) that only implement the required set. Real
/// agents (`ReActAgent`, `ControllerAgent`) override the ones they support.
#[async_trait]
pub trait BaseAgent: Send + Sync {
    fn card(&self) -> &AgentCard;
    fn ability_manager(&self) -> &BaseAbilityManager;
    fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager;
    fn prompt_builder(&self) -> &SystemPromptBuilder;
    fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder;

    /// Register a rail (lifecycle hook). Delegates to the agent's
    /// [`AgentCallbackManager`] for storage; the impl is also responsible for
    /// `rail.init(self as &dyn AgentRef)` and adding `rail.tools()` to
    /// `self.ability_manager_mut()` (mirrors Java `BaseAgent.registerRail` →
    /// `agentCallbackManager.registerRail(rail, this)`).
    async fn register_rail(&mut self, rail: Box<dyn AgentRail>) -> Result<(), BaseError>;

    /// Batch execution — invoke the agent.
    async fn invoke(
        &mut self,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Result<serde_json::Value, BaseError>;

    /// Streaming execution - stream agent output.
    ///
    /// Consumes the agent (`self: Box<Self>`) so the implementation can move
    /// the owned agent into a worker task that drives the streaming loop. This
    /// mirrors how the JNI/PyO3 bindings stream: they own the agent (there via
    /// `Arc<Mutex<>>`; here via `Box`) and spawn a task that runs the
    /// type-specific streaming loop, writing `OutputSchema` chunks into the
    /// session's stream channel while the caller drains the receiver. The
    /// receiver type `Box<Self>` is object-safe, so this remains callable on a
    /// `Box<dyn BaseAgent>`.
    fn stream(
        self: Box<Self>,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>>;

    // -----------------------------------------------------------------------
    // Default-impl methods (java concrete methods on the abstract class).
    // Defaults are no-ops / panic-stubs so existing impls keep compiling.
    // -----------------------------------------------------------------------

    /// Accessor for the agent's callback manager. Default panics (like the
    /// existing ControllerAgent accessor stubs); real agents with a manager
    /// field override this.
    fn agent_callback_manager(&self) -> &AgentCallbackManager {
        unimplemented!("agent_callback_manager not backed by this agent")
    }

    /// Mutable accessor for the agent's callback manager. Default panics.
    fn agent_callback_manager_mut(&mut self) -> &mut AgentCallbackManager {
        unimplemented!("agent_callback_manager not backed by this agent")
    }

    /// Set the configuration. Mirrors Java `configure(Object config)`.
    ///
    /// Takes `serde_json::Value` (not a generic `C`) to preserve object safety
    /// for `Box<dyn BaseAgent>` / `Arc<dyn BaseAgent>` — Java's `Object`
    /// parameter is the same erasure. Real agents (`ReActAgent`,
    /// `ControllerAgent`) override this to deserialize into their concrete
    /// config type and rebuild dependent state (LLM, context engine,
    /// controller). Default is a no-op.
    async fn configure(&mut self, _config: serde_json::Value) -> Result<(), BaseError> {
        Ok(())
    }

    /// Get the current configuration as JSON. Mirrors Java `getConfig()`.
    /// Default returns `Value::Null`; real agents override to serialize their
    /// config struct.
    fn get_config(&self) -> serde_json::Value {
        serde_json::Value::Null
    }

    /// Register skills from a path holder. Mirrors Java
    /// `registerSkill(Object skillPath)`. Default is a no-op; `ReActAgent`
    /// overrides to lazy-init its `SkillUtil` and delegate.
    ///
    /// Present only with the `skills` feature (L2 / `full`).
    #[cfg(feature = "skills")]
    fn register_skill(&mut self, _skill_path: &serde_json::Value) {}

    /// Register remote skills from GitHub. Mirrors Java
    /// `registerRemoteSkills(skillsDir, githubTree, token)`. Default is a
    /// no-op; `ReActAgent` overrides.
    ///
    /// Present only with the `skills` feature (L2 / `full`).
    #[cfg(feature = "skills")]
    async fn register_remote_skills(
        &mut self,
        _skills_dir: &str,
        _github_tree: &GitHubTree,
        _token: Option<&str>,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    /// Register a standalone callback for an event. Mirrors Java
    /// `registerCallback(event, callback, priority)`. Default is a no-op;
    /// real agents override to forward to `self.agent_callback_manager_mut()`.
    fn register_callback(
        &mut self,
        _event: AgentCallbackEvent,
        _callback: Arc<dyn AgentCallback>,
        _priority: i32,
    ) {
    }

    /// Unregister a rail. Mirrors Java `unregisterRail(rail)`. Default is a
    /// no-op; real agents override to delegate to their manager + perform
    /// `uninit` and tool removal.
    async fn unregister_rail(&mut self, _rail: &dyn AgentRail) -> Result<(), BaseError> {
        Ok(())
    }

    /// 取回本 agent 内嵌的**混入状态对象**（默认无）。
    ///
    /// 给带内下游（`multi_agent`）一个类型擦除的下行口：Python 侧 agent 用多重
    /// 继承拿到的混入状态（`class MyAgent(CommunicableAgent, BaseAgent)` 的
    /// `_runtime` / `_agent_id` 字段）在 Rust 里是 agent 结构体的一个字段，只有
    /// agent 自己知道它在哪。实现者若有该字段就返回 `Some(&mut self.<字段>)`，
    /// 由调用方 `downcast_mut` 回具体类型。
    ///
    /// 返回 `dyn Any` 而不是具体类型，是为了不把这个口的唯一消费方的类型反向
    /// name 进第 4 层的 `react_agent`（架构门禁 §3.3 断言 4 的反向约束）。
    /// 默认 `None`：普通 agent 没有混入状态。
    fn mixin_state_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        None
    }

    /// Dispatch a callback event to all registered rails/callbacks. Mirrors
    /// Java `fireCallbackEvent(event, ctx)` → `agentCallbackManager.execute`.
    /// Implements [`AgentCallbackFirer`] so an `AgentCallbackContext::fire`
    /// dispatches through the agent. Default is a no-op (no manager wired);
    /// real agents override to delegate to their manager.
    fn fire_callback_event<'a, 'b>(
        &'b self,
        _event: AgentCallbackEvent,
        _ctx: &'b mut AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        Box::pin(async {})
    }
}

impl AgentCallbackFirer for dyn BaseAgent {
    /// Forward to the agent's `fire_callback_event` so an
    /// `AgentCallbackContext::fire(event, Some(&agent))` dispatches through
    /// the agent's callback manager (the same path Java's
    /// `BaseAgent.fireCallbackEvent` → `AgentCallbackManager.execute` takes).
    fn fire_callback_event<'a, 'b>(
        &'b self,
        event: AgentCallbackEvent,
        ctx: &'b mut AgentCallbackContext<'a>,
    ) -> Pin<Box<dyn std::future::Future<Output = ()> + Send + 'b>>
    where
        'a: 'b,
    {
        BaseAgent::fire_callback_event(self, event, ctx)
    }
}
