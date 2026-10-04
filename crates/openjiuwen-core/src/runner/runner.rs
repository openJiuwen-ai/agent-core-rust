use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use futures::Stream;
use tokio::sync::RwLock;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::common::result::{Error as RError, Ok as ROk, Result as RResult};
use crate::runner::callback::CallbackFramework;
use crate::common::message_queue::LocalMessageQueue;
use super::resource::ResourceMgr;
#[cfg(test)]
use super::resource::AgentFactory;
use crate::common::runner_config::{get_runner_config, set_runner_config, RunnerConfig};
use crate::store::checkpoint::{
    get_default_checkpointer, set_default_checkpointer, CheckpointerFactory,
};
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
            .get_or_init(|| {
                let mgr = Arc::new(RwLock::new(ResourceMgr::new()));
                // 单次三槽：global_resource_registry 的 tools/models/agents 视图与
                // 本函数持同一 Arc，端口读路径与 runner 写路径看到同一份注册表。
                crate::global_resource_registry::init(mgr.clone());
                // 端口族 B 类（跑 agent + team 事件）也在此一并安装：multi_agent
                // 起 runner 之前不该被调用，而 runner 一被用到就必然先经本函数。
                super::agent_team_bridge::install();
                mgr
            })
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
    pub(crate) fn pubsub() -> LocalMessageQueue {
        static PUBSUB: OnceLock<LocalMessageQueue> = OnceLock::new();
        PUBSUB.get_or_init(LocalMessageQueue::new).clone()
    }

    // ---- Lifecycle (mirrors Runner.start / stop / isStarted / isStopped) ----

    fn started_flag() -> &'static AtomicBool {
        static STARTED: OnceLock<AtomicBool> = OnceLock::new();
        STARTED.get_or_init(|| AtomicBool::new(false))
    }

    /// Mark the Runner as started (mirrors `Runner.start()`). Idempotent.
    ///
    /// Initializes the process-default checkpointer from
    /// `RunnerConfig.checkpointer_config` (java reads `type` defaulting to
    /// `"in_memory"` + `conf` defaulting to an empty map, then
    /// `CheckpointerFactory.create` + `setDefaultCheckpointer`). On failure the
    /// default in-memory checkpointer remains (java rethrows; rust `start` is
    /// infallible and logs instead - a bad checkpointer must not prevent the
    /// runner from coming up).
    ///
    /// The distributed-mode branch (java `isDistributedMode()` -> start a
    /// distributed `MessageQueue` + `ReplyTopicSubscription`) is NOT sunk to
    /// the rust core: the distributed runner lives in `drunner/` (Step 2). The
    /// local `pubsub()` facade is a no-op whose start/stop are implicitly true.
    pub fn start() {
        Self::started_flag().store(true, Ordering::SeqCst);

        // Initialize the resource manager (java start() builds resourceMgr):
        // also installs the global_resource_registry port slots, so port
        // consumers are safe even when the host never calls `Runner::global()`
        // directly.
        Self::global();

        // Register the built-in checkpointer providers once per process, so
        // `CheckpointerFactory::create("in_memory" | "persistence", &conf)`
        // resolves without requiring every host (JNI, PyO3) to register them
        // first. Idempotent — a `OnceLock` flag means the registry insert runs
        // exactly once even if `start()` is called repeatedly. Hosts that
        // register their own provider for the same type before `start()` win
        // (first registration sets the slot; `register` doesn't overwrite).
        Self::ensure_default_checkpointer_providers_registered();

        // Initialize checkpointer if configured (mirrors java start()).
        let config = Self::get_config();
        if let Some(cc) = config.checkpointer_config.as_ref() {
            let type_ = cc
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("in_memory");
            let conf: HashMap<String, serde_json::Value> = cc
                .get("conf")
                .and_then(|v| v.as_object())
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default();
            log::info!("Runner::start: initializing checkpointer (type={})", type_);
            match CheckpointerFactory::create(type_, &conf) {
                Ok(cp) => {
                    set_default_checkpointer(cp);
                    log::info!(
                        "Runner::start: default checkpointer installed (type={})",
                        type_
                    );
                }
                Err(e) => {
                    // java rethrows; rust keeps the default in-memory checkpointer
                    // so a misconfigured persistence backend doesn't block startup.
                    log::error!(
                        "Runner::start: failed to init checkpointer (type={}): {}",
                        type_,
                        e.message()
                    );
                }
            }
        }
        // Distributed message-queue branch (java start() under
        // isDistributedMode()) is deferred to Step 2 (drunner/).
    }

    /// Register the built-in checkpointer providers (`in_memory` +
    /// `persistence`) into the global `CheckpointerFactory` registry once per
    /// process. Idempotent — guarded by a `OnceLock` flag. Hosts may register
    /// their own providers (or a `with_kv_store`-injected persistence
    /// provider) before `start()`; those win because `CheckpointerFactory::
    /// register` does not overwrite an existing slot. This default
    /// registration makes the declarative config path (the demo's
    /// `checkpointer_config = {type: persistence, conf: {db_type: sqlite,
    /// db_path}}`) resolve without host-side glue.
    fn ensure_default_checkpointer_providers_registered() {
        static REGISTERED: OnceLock<()> = OnceLock::new();
        if REGISTERED.get().is_some() {
            return;
        }
        use crate::store::checkpoint::inmemory::InMemoryCheckpointerProvider;
        use crate::store::checkpoint::persistence::PersistenceCheckpointerProvider;
        use crate::store::checkpoint::{TYPE_IN_MEMORY, TYPE_PERSISTENCE};
        // `register` is "first wins" — only insert if the slot is empty so a
        // host-registered provider (e.g. an injected persistence provider with
        // a real KV store) isn't clobbered.
        let reg = CheckpointerFactory::registry();
        if let Ok(mut reg) = reg.lock() {
            if !reg.contains_key(TYPE_IN_MEMORY) {
                reg.insert(
                    TYPE_IN_MEMORY.to_string(),
                    Arc::new(InMemoryCheckpointerProvider::new()),
                );
            }
            if !reg.contains_key(TYPE_PERSISTENCE) {
                reg.insert(
                    TYPE_PERSISTENCE.to_string(),
                    Arc::new(PersistenceCheckpointerProvider::new()),
                );
            }
        }
        let _ = REGISTERED.set(());
    }

    /// Mark the Runner as stopped (mirrors `Runner.stop()`). Idempotent.
    ///
    /// Java `stop()` deactivates the distributed reply subscription + stops the
    /// distributed message queue (under `isDistributedMode()`) and calls
    /// `resourceManager.release()` in a `finally`. The distributed branch is
    /// deferred to Step 2 (`drunner/`); the rust core has no distributed MQ to
    /// stop, and `ResourceMgr::release()` is exposed separately (clearing the
    /// in-memory registries is the caller's responsibility - the process-global
    /// `ResourceMgr` outlives any single `stop()`).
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

    // ---- Workflow key (mirrors RunnerImpl.generateWorkflowKey) ----

    /// Build the workflow cache key (mirrors Java
    /// `RunnerImpl.generateWorkflowKey(workflowId, workflowVersion)`).
    ///
    /// `workflowId + "_" + (workflowVersion ?: "")` - a `None` version
    /// collapses to the id with a trailing underscore (matching Java's
    /// `null`-handling exactly, e.g. `("wf", None) -> "wf_"`).
    pub fn generate_workflow_key(workflow_id: &str, workflow_version: Option<&str>) -> String {
        format!("{}_{}", workflow_id, workflow_version.unwrap_or(""))
    }

    // ---- Workflow / agent-group (BLOCKED stubs) ---------------------------
    //
    // The workflow execution engine (sysop/workflow) is intentionally retained
    // as a java thin-shell per the core-rust-sink proposal (R-2/R-3), and the
    // agentteams group runtime is not yet sunk. These rust stubs are the single
    // source of truth for the capability: they report it as not-yet-sunk via
    // `ConfigError` so the JNI/PyO3 wrappers surface a uniform error rather
    // than silently no-op'ing. Signatures mirror the dispatch methods
    // (`run_agent` / `run_agent_streaming`) so a future sink drops in without
    // reshaping the call sites.

    /// Run a workflow (BLOCKED - workflow engine retained in java per R-2/R-3).
    pub async fn run_workflow(
        _workflow: &serde_json::Value,
        _inputs: &serde_json::Value,
        _session: Option<&str>,
    ) -> Result<serde_json::Value, BaseError> {
        Err(build_error(
            StatusCode::ConfigError,
            "workflow engine retained in java per R-2/R-3 (not sunk to rust core)",
        ))
    }

    /// Run a workflow with streaming output (BLOCKED - workflow engine
    /// retained in java per R-2/R-3).
    pub async fn run_workflow_streaming(
        _workflow: &serde_json::Value,
        _inputs: &serde_json::Value,
        _session: Option<&str>,
    ) -> Result<Pin<Box<dyn Stream<Item = OutputSchema> + Send>>, BaseError> {
        Err(build_error(
            StatusCode::ConfigError,
            "workflow streaming retained in java per R-2/R-3 (not sunk to rust core)",
        ))
    }

    /// Run an agent group (BLOCKED - agentteams not yet sunk).
    pub async fn run_agent_group(
        _agent_group: &serde_json::Value,
        _inputs: &serde_json::Value,
        _session: Option<&str>,
    ) -> Result<serde_json::Value, BaseError> {
        Err(build_error(
            StatusCode::ConfigError,
            "agentteams agent-group runtime not yet sunk to rust core",
        ))
    }

    /// Run an agent group with streaming output (BLOCKED - agentteams not yet
    /// sunk).
    pub async fn run_agent_group_streaming(
        _agent_group: &serde_json::Value,
        _inputs: &serde_json::Value,
        _session: Option<&str>,
    ) -> Result<Pin<Box<dyn Stream<Item = OutputSchema> + Send>>, BaseError> {
        Err(build_error(
            StatusCode::ConfigError,
            "agentteams agent-group streaming not yet sunk to rust core",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::runner_config::MessageQueueType;
    use crate::single_agent::ability::BaseAbilityManager;
    use crate::single_agent::agent_card::AgentCard;
    use crate::single_agent::prompt_builder::SystemPromptBuilder;
    use crate::single_agent::rail::AgentRail;
    use async_trait::async_trait;
    use futures::StreamExt;

    /// Minimal `BaseAgent` impl for dispatch tests: echoes its inputs back on
    /// `invoke`, and yields a single answer chunk on `stream`. Owns the
    /// ability/prompt fields the trait requires accessors for.
    struct EchoAgent {
        card: AgentCard,
        ability: BaseAbilityManager,
        prompt: SystemPromptBuilder,
    }

    impl EchoAgent {
        fn new(id: &str) -> Self {
            Self {
                card: AgentCard::new(id, "Echo", "echo agent"),
                ability: BaseAbilityManager::new(),
                prompt: SystemPromptBuilder::new(),
            }
        }
    }

    #[async_trait]
    impl BaseAgent for EchoAgent {
        fn card(&self) -> &AgentCard {
            &self.card
        }
        fn ability_manager(&self) -> &BaseAbilityManager {
            &self.ability
        }
        fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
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
    fn generate_workflow_key_matches_java() {
        // Java: workflowId + "_" + (workflowVersion != null ? workflowVersion : "")
        assert_eq!(Runner::generate_workflow_key("wf", Some("1")), "wf_1");
        assert_eq!(Runner::generate_workflow_key("wf", None), "wf_");
        assert_eq!(Runner::generate_workflow_key("wf", Some("")), "wf_");
        assert_eq!(
            Runner::generate_workflow_key("order-flow", Some("v2")),
            "order-flow_v2"
        );
    }

    #[tokio::test]
    async fn blocked_workflow_stubs_return_config_error() {
        // The workflow engine + agentteams are not sunk; rust is the single
        // source of truth and reports ConfigError so wrappers surface it.
        let v = serde_json::Value::Null;
        let err = Runner::run_workflow(&v, &v, None).await.unwrap_err();
        assert_eq!(err.status(), StatusCode::ConfigError);
        let err = Runner::run_agent_group(&v, &v, None).await.unwrap_err();
        assert_eq!(err.status(), StatusCode::ConfigError);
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
            crate::common::runner_config::MessageQueueConfig::new(MessageQueueType::Fake);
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
                g.add_agent(AgentCard::new(id, "Echo", "echo"), echo_factory(id), "test");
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
        let res = Runner::run_agent(
            AgentRef::Id("runner-echo-ghost".to_string()),
            serde_json::json!({}),
            None,
        )
        .await;
        assert!(res.is_error());
        assert_eq!(
            res.get_error().unwrap().status(),
            StatusCode::RunnerRunAgentError
        );
    }

    #[tokio::test]
    async fn runner_run_agent_streaming_drains_chunks() {
        let agent = Box::new(EchoAgent::new("runner-echo-stream"));
        let inputs = serde_json::json!({"query": "x"});
        let res = Runner::run_agent_streaming(AgentRef::Instance(agent), inputs, None).await;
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
