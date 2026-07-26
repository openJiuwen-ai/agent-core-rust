use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use futures::Stream;
use tokio::sync::RwLock;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::runner::base::{Error as RError, Ok as ROk, Result as RResult};
use crate::runner::callback::CallbackFramework;
use crate::runner::config::{RunnerConfig, get_runner_config, set_runner_config};
use crate::runner::mq::LocalMessageQueue;
use crate::runner::resource::ResourceMgr;
use crate::session::checkpointer::get_default_checkpointer;
use crate::session::session::Session;
use crate::session::stream::OutputSchema;
use crate::single_agent::base::BaseAgent;

/// Runner - the global runtime facade.
///
/// Mirrors Java `com.openjiuwen.core.runner.Runner`: a static facade over a
/// process-global `ResourceMgr`, a `CallbackFramework`, lifecycle state, the
/// global `RunnerConfig`, and the keystone dispatch (`run_agent` /
/// `run_agent_streaming`).
///
/// Dispatch path: resolve the agent (`AgentRef` -> `Box<dyn BaseAgent>` via
/// `ResourceMgr::get_agent_by_id` + factory, or a supplied instance), prepare a
/// `Session` (reuse the supplied one or build a fresh agent-bound session), then
/// call `BaseAgent::invoke` / `BaseAgent::stream`. Agents consume the primitive
/// `Session` (not the `AgentSessionApi` facade): the ReAct loop self-persists
/// via its `ContextEngine` + checkpointer, so this path intentionally does NOT
/// additionally drive `AgentSessionApi` pre_run/post_run - that would
/// double-checkpoint against the loop's own save.
pub struct Runner;

/// How a `run_agent*` call identifies the agent to run.
///
/// Mirrors Java `Runner.runAgent(...)` overloads: by registered agent id, or by
/// a pre-built agent instance. `Id` resolves through
/// `ResourceMgr::get_agent_by_id` and builds a fresh instance via the
/// registered factory; `Instance` runs the supplied agent directly (the Runner
/// takes ownership for the invocation).
pub enum AgentRef {
    /// Registered agent id (resolved via `ResourceMgr`).
    Id(String),
    /// A pre-built agent instance (owned).
    Instance(Box<dyn BaseAgent>),
}

impl AgentRef {
    /// The agent id this ref carries (from the id, or the instance's card).
    pub fn agent_id(&self) -> String {
        match self {
            AgentRef::Id(id) => id.clone(),
            AgentRef::Instance(a) => a.card().id().to_string(),
        }
    }

    /// Build/extract the agent to run against `mgr`'s registry.
    ///
    /// Returns a plain `Result<Box<dyn BaseAgent>, BaseError>` rather than
    /// `Arc<dyn Result<...>>` because the agent handle is `Box<dyn BaseAgent>`
    /// (not `Clone`) and this is a private helper consumed immediately at the
    /// single call site — the trait-object shape is reserved for the public
    /// batch/return boundaries (`run_agent` results, `ResourceMgr` batches).
    fn into_agent(self, mgr: &ResourceMgr) -> Result<Box<dyn BaseAgent>, BaseError> {
        match self {
            AgentRef::Id(id) => match mgr.get_agent_by_id(&id) {
                Some(entry) => Ok(entry.build()),
                None => Err(build_error(
                    StatusCode::RunnerRunAgentError,
                    format!("run_agent: agent not registered: {}", id),
                )),
            },
            AgentRef::Instance(agent) => Ok(agent),
        }
    }
}

impl Runner {
    /// The process-global resource manager (mirrors `Runner.resourceMgr()`).
    pub fn global() -> Arc<RwLock<ResourceMgr>> {
        static RESOURCE_MGR: OnceLock<Arc<RwLock<ResourceMgr>>> = OnceLock::new();
        RESOURCE_MGR
            .get_or_init(|| Arc::new(RwLock::new(ResourceMgr::new())))
            .clone()
    }

    /// Accessor alias for `global()` - mirrors Java `Runner.resourceMgr()`.
    pub fn resource_mgr() -> Arc<RwLock<ResourceMgr>> {
        Self::global()
    }

    /// The process-global callback framework (mirrors `Runner.callbackFramework()`).
    ///
    /// Holds a process-global `Arc<CallbackFramework>` (initialized lazily via
    /// a `OnceLock`) so that all callers — including the JNI/PyO3 bindings and
    /// the runtime dispatch path — share a single callback registry. Java's
    /// `Runner.callbackFramework()` returns the shared singleton instance.
    pub fn callback_framework() -> Arc<CallbackFramework> {
        static CALLBACK_FRAMEWORK: OnceLock<Arc<CallbackFramework>> = OnceLock::new();
        CALLBACK_FRAMEWORK
            .get_or_init(|| Arc::new(CallbackFramework::new()))
            .clone()
    }

    /// The process-global local pub-sub queue (mirrors `Runner.pubsub()`).
    ///
    /// Java's `pubsub()` returns the singleton `LocalMessageQueue` (a no-op
    /// stub used as the local-channel facade). In rust we hold a process-global
    /// `LocalMessageQueue` in a `OnceLock`; `start()`/`stop()` are no-ops that
    /// return `true`. The distributed variant (`Runner.distPubsub()`) is wired
    /// at the JNI/PyO3 layer per `RunnerConfig.distributed_config` (the rust
    /// core exposes [`MessageQueueInMemory`] for in-memory pub-sub).
    pub fn pubsub() -> LocalMessageQueue {
        static PUBSUB: OnceLock<LocalMessageQueue> = OnceLock::new();
        PUBSUB.get_or_init(LocalMessageQueue::new).clone()
    }

    // ---- Lifecycle (mirrors Runner.start / stop / isStarted / isStopped) ----

    fn started_flag() -> &'static AtomicBool {
        static STARTED: OnceLock<AtomicBool> = OnceLock::new();
        STARTED.get_or_init(|| AtomicBool::new(false))
    }

    /// Mark the Runner as started (mirrors `Runner.start()`). Idempotent.
    pub fn start() {
        Self::started_flag().store(true, Ordering::SeqCst);
    }

    /// Mark the Runner as stopped (mirrors `Runner.stop()`). Idempotent.
    pub fn stop() {
        Self::started_flag().store(false, Ordering::SeqCst);
    }

    /// Whether the Runner is currently started (mirrors `Runner.isStarted()`).
    pub fn is_started() -> bool {
        Self::started_flag().load(Ordering::SeqCst)
    }

    /// Whether the Runner is currently stopped (mirrors `Runner.isStopped()`).
    pub fn is_stopped() -> bool {
        !Self::is_started()
    }

    // ---- Config (mirrors Runner.setConfig / getConfig) ----

    /// Set the global runner config (delegates to `config::set_runner_config`).
    pub fn set_config(config: RunnerConfig) {
        set_runner_config(config);
    }

    /// Get the global runner config (delegates to `config::get_runner_config`).
    pub fn get_config() -> RunnerConfig {
        get_runner_config()
    }

    // ---- Dispatch (mirrors Runner.runAgent / runAgentStreaming) ----

    /// Run an agent (non-streaming). Mirrors Java `Runner.runAgent(agent, inputs)`.
    ///
    /// Resolves the agent (by id or instance), prepares a `Session` (reusing the
    /// supplied one, or creating a fresh one bound to the agent), and invokes
    /// `BaseAgent::invoke`. The ReAct loop self-persists via its `ContextEngine`
    /// + checkpointer; this path does NOT additionally drive
    /// `AgentSessionApi` pre_run/post_run (that would double-checkpoint against
    /// the loop's own save).
    pub async fn run_agent(
        agent_ref: AgentRef,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Arc<dyn RResult<serde_json::Value>> {
        let outcome: Result<serde_json::Value, BaseError> = async {
            let agent_id = agent_ref.agent_id();

            let mgr = Self::resource_mgr();
            let mgr_guard = mgr.read().await;
            let mut agent = agent_ref.into_agent(&mgr_guard)?;
            drop(mgr_guard);

            let session = match session {
                Some(s) => s,
                None => Session::with_agent(None, &agent_id),
            };

            agent.invoke(inputs, Some(session)).await
        }
        .await;
        match outcome {
            Ok(v) => Arc::new(ROk::new(v)),
            Err(e) => Arc::new(RError::new(e)),
        }
    }

    /// Run an agent with streaming output. Mirrors Java
    /// `Runner.runAgentStreaming(agent, inputs)`.
    ///
    /// Returns a `Stream` of `OutputSchema` chunks (LLM tokens, tool calls/
    /// results, reasoning, usage, final answer). For a `ReActAgent` the ReAct
    /// streaming loop runs on a spawned worker task that writes into the
    /// session's stream channel; the caller drains the returned stream.
    ///
    /// MUST be polled from within a tokio runtime context (the agent's `stream`
    /// impl spawns its worker via `tokio::spawn`). The JNI/PyO3 bindings already
    /// drive this inside their runtime; pure-Rust callers should do likewise.
    pub async fn run_agent_streaming(
        agent_ref: AgentRef,
        inputs: serde_json::Value,
        session: Option<Session>,
    ) -> Result<Pin<Box<dyn Stream<Item = OutputSchema> + Send>>, BaseError> {
        // Returns a plain `Result<..., BaseError>` (not `Arc<dyn Result<T>>`)
        // because the stream handle `Pin<Box<dyn Stream + Send>>` is `Send` but
        // not `Sync`, so it cannot sit behind the `Send + Sync`-bound
        // `Ok<T>`/`Error<T>` structs. This is the single-result, immediate-
        // consume path (not a batch collection), so the trait-object shape is
        // unnecessary here anyway.
        async {
            let agent_id = agent_ref.agent_id();

            let mgr = Self::resource_mgr();
            let mgr_guard = mgr.read().await;
            let agent = agent_ref.into_agent(&mgr_guard)?;
            drop(mgr_guard);

            let session = match session {
                Some(s) => s,
                None => Session::with_agent(None, &agent_id),
            };

            Ok(agent.stream(inputs, Some(session)))
        }
        .await
    }

    // ---- Release (mirrors Runner.release) ----

    /// Release session resources (mirrors Java `Runner.release(sessionId)`).
    ///
    /// Clears the session's persisted state from the process-default
    /// checkpointer (both the agent-message channel and any workflow
    /// snapshots), matching the `Checkpointer.release` semantics. Idempotent -
    /// an unknown session is a no-op.
    pub async fn release(session_id: &str) {
        let cp = get_default_checkpointer();
        if let Err(e) = cp.release(session_id).await {
            log::warn!(
                "Runner::release({}): checkpointer release failed: {}",
                session_id,
                e.message()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::config::MessageQueueType;
    use crate::runner::resource::AgentFactory;
    use crate::single_agent::ability::AbilityManager;
    use crate::single_agent::card::AgentCard;
    use crate::single_agent::prompt_builder::SystemPromptBuilder;
    use crate::single_agent::rail::AgentRail;
    use async_trait::async_trait;
    use futures::StreamExt;

    /// Minimal `BaseAgent` impl for dispatch tests: echoes its inputs back on
    /// `invoke`, and yields a single answer chunk on `stream`. Owns the
    /// ability/prompt fields the trait requires accessors for.
    struct EchoAgent {
        card: AgentCard,
        ability: AbilityManager,
        prompt: SystemPromptBuilder,
    }

    impl EchoAgent {
        fn new(id: &str) -> Self {
            Self {
                card: AgentCard::new(id, "Echo", "echo agent"),
                ability: AbilityManager::new(),
                prompt: SystemPromptBuilder::new(),
            }
        }
    }

    #[async_trait]
    impl BaseAgent for EchoAgent {
        fn card(&self) -> &AgentCard {
            &self.card
        }
        fn ability_manager(&self) -> &AbilityManager {
            &self.ability
        }
        fn ability_manager_mut(&mut self) -> &mut AbilityManager {
            &mut self.ability
        }
        fn prompt_builder(&self) -> &SystemPromptBuilder {
            &self.prompt
        }
        fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
            &mut self.prompt
        }
        async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
            Ok(())
        }
        async fn invoke(
            &mut self,
            inputs: serde_json::Value,
            _session: Option<Session>,
        ) -> Result<serde_json::Value, BaseError> {
            Ok(inputs)
        }
        fn stream(
            self: Box<Self>,
            _inputs: serde_json::Value,
            _session: Option<Session>,
        ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
            Box::pin(futures::stream::iter(vec![OutputSchema::answer("echo")]))
        }
    }

    fn echo_factory(id: &str) -> AgentFactory {
        let id = id.to_string();
        Arc::new(move || Box::new(EchoAgent::new(&id)) as Box<dyn BaseAgent>)
    }

    #[test]
    fn runner_lifecycle_start_stop() {
        // Tests share a global flag; reset to a known state and assert the
        // transitions hold regardless of prior test order.
        Runner::stop();
        assert!(Runner::is_stopped());
        assert!(!Runner::is_started());
        Runner::start();
        assert!(Runner::is_started());
        assert!(!Runner::is_stopped());
        Runner::stop();
        assert!(Runner::is_stopped());
    }

    #[test]
    fn runner_config_set_get_roundtrip() {
        let mut cfg = RunnerConfig::default_config();
        cfg.env_prefix = "runner-test".to_string();
        cfg.distributed_config.message_queue_config =
            crate::runner::config::MessageQueueConfig::new(MessageQueueType::Fake);
        Runner::set_config(cfg);
        let got = Runner::get_config();
        assert_eq!(got.env_prefix, "runner-test");
        assert_eq!(
            got.distributed_config.message_queue_config.mq_type(),
            MessageQueueType::Fake
        );
    }

    #[tokio::test]
    async fn runner_resource_mgr_global_is_singleton() {
        let a = Runner::resource_mgr();
        let b = Runner::resource_mgr();
        // Same underlying allocation (Arc pointer equality).
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[tokio::test]
    async fn runner_run_agent_by_id_invokes_registered_agent() {
        let id = "runner-echo-by-id";
        let mgr = Runner::resource_mgr();
        // Register once (other tests may share the global mgr).
        {
            let mut g = mgr.write().await;
            if g.get_agent_by_id(id).is_none() {
                g.add_agent(
                    AgentCard::new(id, "Echo", "echo"),
                    echo_factory(id),
                    "test",
                );
            }
        }
        let inputs = serde_json::json!({"query": "hello"});
        let res = Runner::run_agent(AgentRef::Id(id.to_string()), inputs, None).await;
        assert!(res.is_ok(), "expected ok, got {:?}", res.get_error());
        let v = res.get_value().unwrap();
        assert_eq!(v["query"], "hello");
    }

    #[tokio::test]
    async fn runner_run_agent_instance_invokes_directly() {
        let agent = Box::new(EchoAgent::new("runner-echo-instance"));
        let inputs = serde_json::json!({"query": "world"});
        let res = Runner::run_agent(AgentRef::Instance(agent), inputs, None).await;
        assert!(res.is_ok(), "expected ok, got {:?}", res.get_error());
        assert_eq!(res.get_value().unwrap()["query"], "world");
    }

    #[tokio::test]
    async fn runner_run_agent_unknown_id_errors() {
        let res =
            Runner::run_agent(AgentRef::Id("runner-echo-ghost".to_string()), serde_json::json!({}), None)
                .await;
        assert!(res.is_error());
        assert_eq!(res.get_error().unwrap().status(), StatusCode::RunnerRunAgentError);
    }

    #[tokio::test]
    async fn runner_run_agent_streaming_drains_chunks() {
        let agent = Box::new(EchoAgent::new("runner-echo-stream"));
        let inputs = serde_json::json!({"query": "x"});
        let res =
            Runner::run_agent_streaming(AgentRef::Instance(agent), inputs, None).await;
        let stream = res.expect("streaming should succeed");
        let chunks: Vec<OutputSchema> = stream.collect().await;
        assert!(!chunks.is_empty(), "stream should yield the echo chunk");
    }

    #[tokio::test]
    async fn runner_release_is_idempotent_on_unknown_session() {
        // No panic; unknown session is a no-op on the default checkpointer.
        Runner::release("runner-release-unknown-session").await;
        Runner::release("runner-release-unknown-session").await;
    }
}
