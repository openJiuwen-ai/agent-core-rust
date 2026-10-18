use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use futures::{Stream, StreamExt};
use tokio::sync::RwLock;

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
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
#[cfg(feature = "multi_agent")]
use crate::multi_agent::team::BaseTeam;
#[cfg(feature = "multi_agent")]
use crate::multi_agent::team_runtime::TeamRuntime;
#[cfg(feature = "multi_agent")]
use crate::session::agent_team::TeamSession;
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
                        "Runner::start: default checkpointer installed (type={}, conf={:?})",
                        type_,
                        conf
                    );
                }
                Err(e) => {
                    // java rethrows; rust keeps the default in-memory checkpointer
                    // so a misconfigured persistence backend doesn't block startup.
                    log::error!(
                        "Runner::start: failed to init checkpointer (type={}): {} - \
                         falling back to the in-process InMemory checkpointer; \
                         conversation state will NOT survive a restart",
                        type_,
                        e.message()
                    );
                }
            }
        }

        // The remaining SPI slots are declared but unconsumed — say so once per
        // start rather than letting an operator believe they took effect.
        // (Implementing the kv / vector / object-storage consumers is a separate
        // piece of work; only `checkpointer_config` is wired today.)
        for (name, slot) in [
            ("kvStoreConfig", config.kv_store_config.as_ref()),
            ("vectorStoreConfig", config.vector_store_config.as_ref()),
            ("objectStorageConfig", config.object_storage_config.as_ref()),
        ] {
            if slot.is_some() {
                log::warn!(
                    "Runner::start: RunnerConfig.{name} has no consumer yet and is ignored \
                     (only checkpointerConfig is wired)"
                );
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
        // Register through the factory (not by poking the registry map) so the
        // alias slots come along — `redis` / `redis_checkpointer_cluster` are
        // names for the same store type as the persistence provider, and a
        // config that uses them must resolve. `register_if_absent` keeps the
        // "first wins" rule: a host-registered provider (e.g. an injected
        // persistence provider with a real KV store) registered before
        // `start()` is left alone.
        CheckpointerFactory::register_if_absent(
            TYPE_IN_MEMORY,
            Arc::new(InMemoryCheckpointerProvider::new()),
        );
        CheckpointerFactory::register_if_absent(
            TYPE_PERSISTENCE,
            Arc::new(PersistenceCheckpointerProvider::new()),
        );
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

    // ---- Workflow (BLOCKED stubs) -----------------------------------------
    //
    // The workflow execution engine (sysop/workflow) is intentionally retained
    // as a java thin-shell per the core-rust-sink proposal (R-2/R-3). These
    // rust stubs are the single source of truth for the capability: they report
    // it as not-yet-sunk via `ConfigError` so the JNI/PyO3 wrappers surface a
    // uniform error rather than silently no-op'ing.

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

}

// ---- Team dispatch — 整块随 `multi_agent` 刀（§4.1）------------------------
//
// 单独 `impl` 块以便一次性 cfg（同 `resource.rs` 的团队面与 MCP 面）。关刀后
// `Runner` 不再有团队面，L0/L1 出图；FFI 与集成测试走 `l2`/`full`，不受影响。
#[cfg(feature = "multi_agent")]
impl Runner {
    // ---- Team dispatch (mirrors Runner.runAgentTeam(base=True)) -----------
    //
    // Replaces the two `ConfigError` stubs (plan §9.2). The names stay
    // `run_agent_group*` because "agent group" is the Java facade's word for a
    // team (plan §9.3, D8) - the Rust method is the BaseTeam path of Python
    // `Runner.run_agent_team(base=True)` → `_run_base_team[_streaming]`.
    //
    // The agent_teams facade routes (`member=True`, `TeamAgentSpec` /
    // team_name via `TeamRuntimeManager.activate`) are **not** part of this
    // batch (plan §1.4); only the `BaseTeam` path is surfaced here.

    /// Run a team (non-streaming). Mirrors Python
    /// `Runner.run_agent_team(team, inputs, base=True)` → `_run_base_team`.
    ///
    /// Resolves the team (by id through the agent-group registry, or an
    /// instance as-is), opens/reuses its team session, drives the
    /// `pre_run` → bind → `BaseTeam::invoke` → `finally(unbind, post_run)`
    /// lifecycle, and returns whatever the team returned. State written by the
    /// team (and by its members through the team session) is committed by the
    /// closing `post_run`, so a second call on the same session id recovers it.
    ///
    /// Returns `Arc<dyn RResult<..>>` (not a plain `Result`) to mirror
    /// [`Runner::run_agent`] — the Java/PyO3 bridges unwrap this shape.
    pub async fn run_agent_group(
        team_ref: TeamRef,
        inputs: serde_json::Value,
        session: Option<TeamSessionRef>,
    ) -> Arc<dyn RResult<serde_json::Value>> {
        let outcome: Result<serde_json::Value, BaseError> = async {
            let mgr = Self::resource_mgr();
            let mgr_guard = mgr.read().await;
            let mut team = team_ref.into_team(&mgr_guard)?;
            drop(mgr_guard);

            let team_session = runner_team_session(session);
            let runtime = team.runtime().clone();
            start_team_session(&runtime, &team_session, &inputs).await?;

            let result = team.invoke(inputs, Some(team_session.clone())).await;
            // Python `finally:` — unbind, then `post_run` (close stream +
            // commit). A `post_run` failure replaces the body result, exactly
            // as a raising `finally` does in Python.
            runtime.unbind_team_session(team_session.get_session_id());
            match team_session.post_run().await {
                Err(error) => Err(error),
                Ok(()) => result,
            }
        }
        .await;
        match outcome {
            Ok(v) => Arc::new(ROk::new(v)),
            Err(e) => Arc::new(RError::new(e)),
        }
    }

    /// Run a team with streaming output. Mirrors Python
    /// `Runner.run_agent_team_streaming(team, inputs, base=True)` →
    /// `_run_base_team_streaming`.
    ///
    /// Same lifecycle as [`Runner::run_agent_group`], except the team's own
    /// stream is drained instead of collected: the returned stream yields the
    /// team's `Value` frames and, as its **last** item, an `Err` if the closing
    /// `post_run` (i.e. the state commit) failed. Setup errors (unknown team,
    /// `pre_run`) come back from this function itself.
    ///
    /// Divergence from the old stub signature: the item type is
    /// `Result<Value, BaseError>` rather than `OutputSchema`, matching the team
    /// stream's native `Value` frames (plan §7.4 / M13) and the sibling
    /// `teams::utils` stream helper — and giving the commit failure a place to
    /// surface.
    pub async fn run_agent_group_streaming(
        team_ref: TeamRef,
        inputs: serde_json::Value,
        session: Option<TeamSessionRef>,
    ) -> Result<Pin<Box<dyn Stream<Item = Result<serde_json::Value, BaseError>> + Send>>, BaseError>
    {
        let mgr = Self::resource_mgr();
        let mgr_guard = mgr.read().await;
        let team = team_ref.into_team(&mgr_guard)?;
        drop(mgr_guard);

        let team_session = runner_team_session(session);
        let runtime = team.runtime().clone();
        start_team_session(&runtime, &team_session, &inputs).await?;

        let mut inner = team.stream(inputs, Some(team_session.clone()));
        let sid = team_session.get_session_id().to_string();
        Ok(Box::pin(async_stream::stream! {
            while let Some(chunk) = inner.next().await {
                yield Ok(chunk);
            }
            // Python's async-generator `finally:` — runs when the iteration
            // completes. (Rust cannot run it on an early drop; same structural
            // divergence as `teams::utils`, recorded there as 差异 4.)
            runtime.unbind_team_session(&sid);
            if let Err(error) = team_session.post_run().await {
                yield Err(error);
            }
        }))
    }
}

/// How a `run_agent_group*` call identifies the team to run (Python
/// `Union[str, BaseTeam]`, mirrors [`AgentRef`]).
#[cfg(feature = "multi_agent")]
pub enum TeamRef {
    /// Registered team id (resolved via the `ResourceMgr` agent-group slot).
    Id(String),
    /// A pre-built team instance (owned).
    Instance(Box<dyn BaseTeam>),
}

#[cfg(feature = "multi_agent")]
impl TeamRef {
    /// Python `_prepare_base_team`: a `str` resolves through the resource
    /// manager, a `BaseTeam` is returned as-is, anything else raises
    /// `AGENT_TEAM_CONFIG_INVALID` (`Union[str, BaseTeam]` is the type system's
    /// job in Rust, so the third branch has no counterpart).
    fn into_team(self, mgr: &ResourceMgr) -> Result<Box<dyn BaseTeam>, BaseError> {
        match self {
            TeamRef::Id(id) => match mgr.get_agent_group_by_id(&id) {
                Some(entry) => Ok(entry.build()),
                None => Err(build_error_with_kv(
                    StatusCode::AgentGroupConfigInvalid,
                    "",
                    &[(
                        "reason",
                        serde_json::Value::from(format!(
                            "run_agent_group: team not registered: {id}"
                        )),
                    )],
                )),
            },
            TeamRef::Instance(team) => Ok(team),
        }
    }
}

/// How a `run_agent_group*` call identifies the session to run under (Python
/// `_create_agent_team_session`'s `None | str | AgentTeamSession | AgentSession`
/// union,提成显式枚举).
#[cfg(feature = "multi_agent")]
pub enum TeamSessionRef {
    /// A caller-owned team session, reused as-is.
    Team(Arc<TeamSession>),
    /// A plain agent session: its id + envs are carried into a fresh team
    /// session (Python's `AgentSession` branch).
    Agent(Session),
    /// A session id: a fresh team session under that id (Python's `str` branch).
    Id(String),
}

/// Python `_create_agent_team_session`.
///
/// Faithful in the two places that matter: it hands back the **caller's** team
/// session when one is passed, and it does **not** pass a `team_id` — Python
/// leaves it at `create_agent_team_session`'s default (`"agent_team"`), unlike
/// the standalone helper in `teams::utils`, which passes the card id.
///
/// Divergence: Python's `AgentTeamSession` branch also flips
/// `source_metadata_enabled` to `true` on the reused session. Rust's field is a
/// plain `bool` behind an `Arc` (no `&mut` access without unique ownership), so
/// the reused session keeps whatever flag it was built with; the default from
/// [`create_agent_team_session`](crate::session::create_agent_team_session) is
/// already `true`, so this only differs for a caller-built `false` session.
#[cfg(feature = "multi_agent")]
fn runner_team_session(session: Option<TeamSessionRef>) -> Arc<TeamSession> {
    match session {
        Some(TeamSessionRef::Team(session)) => session,
        Some(TeamSessionRef::Agent(session)) => {
            Arc::new(crate::session::create_agent_team_session(
                Some(session.get_session_id()),
                Some(&session.config().get_envs()),
                None,
                true,
            ))
        }
        Some(TeamSessionRef::Id(id)) => Arc::new(crate::session::create_agent_team_session(
            Some(&id),
            None,
            None,
            true,
        )),
        None => Arc::new(crate::session::create_agent_team_session(
            None, None, None, true,
        )),
    }
}

/// Python `_run_base_team`'s prologue: `pre_run` the team session, then bind it
/// to the team runtime (the router reads it back by session id).
///
/// Python guards both with `getattr(team, "runtime", None)`; a Rust team always
/// owns a `TeamCore` and therefore always has a runtime, so the guard has no
/// counterpart.
#[cfg(feature = "multi_agent")]
async fn start_team_session(
    runtime: &Arc<TeamRuntime>,
    session: &Arc<TeamSession>,
    inputs: &serde_json::Value,
) -> Result<(), BaseError> {
    session
        .pre_run(crate::multi_agent::teams::utils::pre_run_inputs(inputs))
        .await?;
    runtime.bind_team_session(session.clone());
    Ok(())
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
    use serde_json::Value;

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
        // The workflow engine is not sunk; rust is the single source of truth
        // and reports ConfigError so wrappers surface it. (The agent-group
        // stubs became the real BaseTeam path with M21 - see the tests below.)
        let v = serde_json::Value::Null;
        let err = Runner::run_workflow(&v, &v, None).await.unwrap_err();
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

    // ------------------------------------------------------------------
    // M21 — `Runner::run_agent_group*`（Python `_run_base_team*`）
    // ------------------------------------------------------------------

    /// 会被派发的成员替身：对象是 Python `Runner.run_agent`（与 M12 的
    /// `StubExecutor` 同款定位），但**碰会话状态** —— 读子会话的
    /// `worker_count`、+1 写回、`post_run` 提交。
    ///
    /// 差异：Python 的 `Runner.run_agent` 在 `invoke` 之后会
    /// `await agent_session.post_run()`，Rust 的 [`Runner::run_agent`] **不**驱动
    /// 会话生命周期（ReAct 循环自持久化，见其文档）。故"被派发 agent 的状态续上"
    /// 由这个替身按 Python 语义自己提交；M21 自身要见证的是**团队会话**状态
    /// （`team_count`）经 `run_agent_group` 的 `pre_run`/`post_run` 续上。
    struct CountingExecutor;

    #[async_trait]
    impl crate::multi_agent_bridge::TeamAgentExecutor for CountingExecutor {
        async fn run_agent(
            &self,
            _agent_id: &str,
            _inputs: Value,
            session: Option<Session>,
        ) -> Result<Value, BaseError> {
            let session = session.expect("router hands the child session over");
            session.pre_run(None).await?; // Python `_prepare_agent`
            let count = session
                .get_state("worker_count")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
                + 1;
            let mut state = serde_json::Map::new();
            state.insert("worker_count".to_string(), Value::from(count));
            crate::store::checkpoint::CheckpointSession::update_state(&session, state)?;
            session.post_run().await?; // Python `Runner.run_agent`'s tail
            Ok(serde_json::json!({ "worker_count": count }))
        }
    }

    /// Python `CountingTeam`：`invoke` 先记一笔 `team_count`，再经
    /// `self.runtime.send` 把活派给成员，最后把成员结果摊平进自己的返回值。
    struct CountingTeam {
        core: crate::multi_agent::TeamCore,
        worker_card: AgentCard,
    }

    impl CountingTeam {
        /// 同步构造（`TeamFactory` 是 `Fn() -> Box<dyn BaseTeam>`）。
        fn with_runtime(team_id: &str, runtime: Arc<TeamRuntime>) -> Self {
            Self {
                core: crate::multi_agent::TeamCore::with_parts(
                    crate::multi_agent::schema::TeamCard::new(team_id, team_id, "counting team"),
                    Some(crate::multi_agent::TeamConfig::new().configure_max_agents(4)),
                    Some(runtime),
                ),
                worker_card: AgentCard::new(&format!("{team_id}_worker"), "worker", "worker"),
            }
        }
    }

    #[async_trait]
    impl BaseTeam for CountingTeam {
        fn core(&self) -> &crate::multi_agent::TeamCore {
            &self.core
        }

        fn core_mut(&mut self) -> &mut crate::multi_agent::TeamCore {
            &mut self.core
        }

        async fn invoke(
            &mut self,
            message: Value,
            session: Option<Arc<TeamSession>>,
        ) -> Result<Value, BaseError> {
            let session = session.expect("Runner hands the team session over");
            let count = session
                .get_state("team_count")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
                + 1;
            let mut state = HashMap::new();
            state.insert("team_count".to_string(), Value::from(count));
            session.update_state(&state);
            session
                .write_stream(serde_json::json!({ "kind": "agent", "count": count }))
                .await
                .expect("write_stream");

            self.runtime().start().await;
            let worker = self
                .runtime()
                .send(
                    message,
                    self.worker_card.id(),
                    self.worker_card.id(),
                    Some(session.get_session_id()),
                    None,
                )
                .await?;

            let mut out = serde_json::Map::new();
            out.insert("team_count".to_string(), Value::from(count));
            if let Some(extra) = worker.as_object() {
                for (key, value) in extra {
                    out.insert(key.clone(), value.clone());
                }
            }
            Ok(Value::Object(out))
        }

        fn stream(
            self: Box<Self>,
            message: Value,
            session: Option<Arc<TeamSession>>,
        ) -> Pin<Box<dyn Stream<Item = Value> + Send>> {
            Box::pin(async_stream::stream! {
                let mut team = self;
                // Python `CountingTeam.stream` 就是 `yield await self.invoke(...)`。
                match team.invoke(message, session).await {
                    Ok(result) => yield result,
                    Err(error) => yield serde_json::json!({ "error": error.message() }),
                }
            })
        }
    }

    /// 起运行时 + 把 worker 注册进去（`add_agent` 是异步的，故与构造分开），
    /// 返回两个团队实例共用的运行时 —— Python 侧两次调用用的是**同一个** team
    /// 对象，共享运行时正是它的等价物。
    async fn counting_runtime(team_id: &str) -> Arc<TeamRuntime> {
        let runtime = TeamRuntime::new_with_ports(
            Some(crate::multi_agent::team_runtime::RuntimeConfig {
                team_id: team_id.to_string(),
                ..Default::default()
            }),
            Some(Arc::new(CountingExecutor)),
            None,
        );
        let mut team = CountingTeam::with_runtime(team_id, runtime.clone());
        let card = team.worker_card.clone();
        team.add_agent(
            card,
            Arc::new(|| Box::new(EchoAgent::new("counting-worker")) as Box<dyn BaseAgent>),
        )
        .await
        .expect("worker registers");
        runtime
    }

    /// Port of `tests/unit_tests/multi_agent/team/test_team_runner_session.py::`
    /// `test_runneder_run_agent_team_recovers_team_and_child_state`（M06 顺延，
    /// M21 接收）：同一 session 跑两遍，团队与成员的状态都续上。
    ///
    /// 与 Python 的两处形态差异：团队**经注册表**取（Python 直接传对象，
    /// Rust 用 [`TeamRef::Id`] —— 顺带见证 §9.1 的注册表），会话是裸 id
    /// （[`TeamSessionRef::Id`]）。
    #[tokio::test]
    async fn runner_run_agent_group_recovers_team_and_child_state() {
        let _ = Runner::global(); // A 类注册表装上，`add_agent` 才能落卡
        let team_id = format!("runner-counting-{}", uuid::Uuid::new_v4().simple());
        let session_id = format!("runner-session-{}", uuid::Uuid::new_v4().simple());

        let runtime = counting_runtime(&team_id).await;
        {
            let mgr = Runner::resource_mgr();
            let mut guard = mgr.write().await;
            let factory: crate::runner::resource::TeamFactory = {
                let team_id = team_id.clone();
                let runtime = runtime.clone();
                Arc::new(move || {
                    Box::new(CountingTeam::with_runtime(&team_id, runtime.clone()))
                        as Box<dyn BaseTeam>
                })
            };
            guard.add_agent_group(
                crate::multi_agent::schema::TeamCard::new(&team_id, &team_id, "counting team"),
                factory,
                "",
            );
        }

        let first = Runner::run_agent_group(
            TeamRef::Id(team_id.clone()),
            serde_json::json!({ "payload": "first" }),
            Some(TeamSessionRef::Id(session_id.clone())),
        )
        .await;
        let second = Runner::run_agent_group(
            TeamRef::Id(team_id.clone()),
            serde_json::json!({ "payload": "second" }),
            Some(TeamSessionRef::Id(session_id.clone())),
        )
        .await;

        let first = first
            .get_value()
            .unwrap_or_else(|| panic!("first run failed: {:?}", first.get_error()));
        assert_eq!(first["team_count"], serde_json::json!(1));
        assert_eq!(first["worker_count"], serde_json::json!(1));

        let second = second
            .get_value()
            .unwrap_or_else(|| panic!("second run failed: {:?}", second.get_error()));
        assert_eq!(second["team_count"], serde_json::json!(2));
        assert_eq!(second["worker_count"], serde_json::json!(2));

        // Python 的收尾：`await team.runtime.stop()`。
        runtime.stop().await;
    }

    /// §9.2：`str` 形态的团队 id 经注册表解析；未注册的 id 是
    /// `AGENT_GROUP_CONFIG_INVALID`（Python `_prepare_base_team` 的
    /// `Union[str, BaseTeam]` 之外那支没有 Rust 对应物，见 [`TeamRef::into_team`]）。
    #[tokio::test]
    async fn runner_run_agent_group_unknown_team_is_a_config_error() {
        let _ = Runner::global();
        let outcome = Runner::run_agent_group(
            TeamRef::Id("runner-team-ghost".to_string()),
            serde_json::json!({}),
            None,
        )
        .await;
        assert!(outcome.is_error());
        assert_eq!(
            outcome.get_error().unwrap().status(),
            StatusCode::AgentGroupConfigInvalid
        );
    }

    /// 流式路径：帧透传 + 收尾（摘绑 + `post_run` 提交）。团队流的 item 是
    /// `Result<Value, BaseError>`（收尾提交失败作**最后一项** `Err`）。
    #[tokio::test]
    async fn runner_run_agent_group_streaming_yields_frames_and_cleans_up() {
        let _ = Runner::global();
        let team_id = format!("runner-stream-{}", uuid::Uuid::new_v4().simple());
        let session_id = format!("runner-stream-session-{}", uuid::Uuid::new_v4().simple());
        let runtime = counting_runtime(&team_id).await;

        let mut stream = Runner::run_agent_group_streaming(
            TeamRef::Instance(Box::new(CountingTeam::with_runtime(
                &team_id,
                runtime.clone(),
            ))),
            serde_json::json!({ "payload": "first" }),
            Some(TeamSessionRef::Id(session_id.clone())),
        )
        .await
        .expect("setup succeeds");

        let chunk = stream
            .next()
            .await
            .expect("one frame")
            .expect("frame is Ok");
        assert_eq!(chunk["team_count"], serde_json::json!(1));
        assert_eq!(chunk["worker_count"], serde_json::json!(1));
        assert!(stream.next().await.is_none(), "流在团队结果后结束");

        assert!(
            runtime.get_team_session(Some(&session_id)).is_none(),
            "收尾要摘绑团队会话"
        );
        runtime.stop().await;
    }

    /// [`TeamSessionRef`] 的三个分支：`Team` 原样交回；`Agent` 带上裸会话的
    /// id 与 envs；`Id` 起一个该 id 的新团队会话。
    #[tokio::test]
    async fn runner_team_session_ref_branches() {
        let owned = Arc::new(TeamSession::new(Some("owned-session"), None, None, true));
        assert!(Arc::ptr_eq(
            &runner_team_session(Some(TeamSessionRef::Team(owned.clone()))),
            &owned
        ));

        let mut agent_session = Session::with_agent(Some("agent-session"), "a1");
        let mut envs = HashMap::new();
        envs.insert("region".to_string(), serde_json::json!("cn"));
        agent_session.config_mut().set_envs(&envs);
        let from_agent = runner_team_session(Some(TeamSessionRef::Agent(agent_session)));
        assert_eq!(from_agent.get_session_id(), "agent-session");
        assert_eq!(
            from_agent.get_envs().get("region"),
            Some(&serde_json::json!("cn"))
        );

        let from_id = runner_team_session(Some(TeamSessionRef::Id("plain-id".to_string())));
        assert_eq!(from_id.get_session_id(), "plain-id");
        assert_ne!(runner_team_session(None).get_session_id(), "");
    }
}
