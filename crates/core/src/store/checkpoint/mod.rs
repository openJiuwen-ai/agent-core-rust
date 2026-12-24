//! Checkpointer — session state persistence for ReAct agents.
//!
//! Mirrors Python openjiuwen's `core.session.checkpointer` architecture:
//! - `Checkpointer` trait: lifecycle hooks (`pre_agent_execute` recover,
//!   `interrupt_agent_execute` / `post_agent_execute` save).
//! - `InMemoryCheckpointer`: default no-persistence impl (process-lifetime).
//! - Storage layer is pluggable: a `Checkpointer` may own a KV store
//!   (rusqlite, in-memory) or bridge to a host KV store via JNI/napi (the
//!   "dual-track" decision — see docs/ffi_route_and_phase_plan.md).
//!
//! MVP scope (decided 2026-07-05): persist ONLY the conversation messages
//! (`Vec<BaseMessage>`). Covers multi-turn history + process-restart resume.
//! session.state() misc, workflow interrupt state, tool internal state are
//! NOT persisted yet.

pub mod graph_store;
pub mod inmemory;
pub mod persistence;

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
use crate::models::message::BaseMessage;

// The graph-store face — sunk from `graph::store` on 2026-10-08 (§7.2
// 「归属跟机制走」). Re-exported so the seam stays `store::checkpoint::GraphStore`.
pub use graph_store::GraphStore;

// ---- Namespace constants + key builders (Java `Checkpointer`) ----

/// Namespace for agent state under a session (Java `SESSION_NAMESPACE_AGENT`).
pub const SESSION_NAMESPACE_AGENT: &str = "agent";

/// Namespace for agent **team** global state under a session (Python
/// `SESSION_NAMESPACE_AGENT_TEAM`, `checkpointer/base.py:82`). Note the
/// hyphen — the namespace literals are wire-visible in KV keys.
pub const SESSION_NAMESPACE_AGENT_TEAM: &str = "agent-team";

/// Namespace for workflow state under a session (Java `SESSION_NAMESPACE_WORKFLOW`).
pub const SESSION_NAMESPACE_WORKFLOW: &str = "workflow";

/// Namespace for graph state under a workflow (Java `WORKFLOW_NAMESPACE_GRAPH`).
pub const WORKFLOW_NAMESPACE_GRAPH: &str = "workflow-graph";

/// Result-map key carrying a graph interrupt payload — the checkpointer reads
/// it to decide "checkpoint, do not clear" (`interruptAgentExecute`).
///
/// **Deliberate duplicate** of `graph::pregel::constants::TASK_STATUS_INTERRUPT`
/// (identical literal `"__interrupt__"`, both from Python `TASK_STATUS_INTERRUPT`):
/// naming the graph constant here would be an `L1 → L3` edge, and the rules'
/// standing remedy is "duplicate rather than reach up" (precedent:
/// `store/index/simple.rs`). `graph` asserts the two stay in step — see the
/// equivalence test in `graph/pregel/constants.rs`.
pub const TASK_STATUS_INTERRUPT: &str = "__interrupt__";

/// Join key parts with `:` (Java `Checkpointer.buildKey`).
pub fn build_key(parts: &[&str]) -> String {
    parts.join(":")
}

/// Build a namespaced key `session_id:namespace:entity_id[:suffix...]`
/// (Java `Checkpointer.buildKeyWithNamespace`). The leading three parts are
/// mandatory; suffixes are optional.
pub fn build_key_with_namespace(
    session_id: &str,
    namespace: &str,
    entity_id: &str,
    suffixes: &[&str],
) -> String {
    let mut s = String::with_capacity(
        session_id.len()
            + namespace.len()
            + entity_id.len()
            + suffixes.iter().map(|x| x.len() + 1).sum::<usize>()
            + 2,
    );
    s.push_str(session_id);
    s.push(':');
    s.push_str(namespace);
    s.push(':');
    s.push_str(entity_id);
    for suf in suffixes {
        s.push(':');
        s.push_str(suf);
    }
    s
}

/// Minimal session view the checkpointer lifecycle hooks need (Java
/// `BaseSession`, narrowed to a pure storage-primitive view: every member is a
/// `Value` / bool / `&str` - no session-domain type crosses the seam).
///
/// The hooks call `session.sessionId()`, the state-map trio (`state_map` /
/// `set_state_map` / `update_state` - Java `state().getState()` / `setState()`
/// / `update()`), `force_delete_workflow_state()` (Java
/// `config().getEnv(FORCE_DEL_WORKFLOW_STATE_KEY)`, key name confined to the
/// session domain), plus `getWorkflowId(session)` / `getAgentId(session)`
/// (which fall back to `session_id` when the session is not a workflow/node
/// session). Those fallbacks are encoded as default trait methods here so a
/// plain agent session only has to implement the five members above.
///
/// The interactive-resume half of `WorkflowStorage.save`/`recover` adds three
/// more members (restore pending-commit updates, read them back for `save`,
/// route a resumed `InteractiveInput`) - all `Value` shaped, same reasoning.
pub trait CheckpointSession: Send + Sync {
    /// Session id (Java `BaseSession.sessionId()`).
    fn session_id(&self) -> &str;

    /// Full session state map snapshot (Java `state().getState()`), uniform
    /// across `SessionState` (agent) and `WorkflowCommitState` (workflow).
    fn state_map(&self) -> Map<String, Value>;

    /// Replace the full session state map (Java `state().setState(...)`).
    fn set_state_map(&self, state: Map<String, Value>);

    /// Merge `data` into the session state map (Java `state().update(...)`).
    fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError>;

    // ---- interactive-resume primitives (Python `WorkflowStorage.recover`) ----
    //
    // `WorkflowStorage.save`/`recover` (checkpointer/inmemory.py:460-497) round
    // trips three things: the assembled state map (above), the per-node
    // interaction queues an `InteractiveInput` feeds, and the pending-commit
    // buffers. The latter two need partition-level access, which the Value-only
    // seam encodes as the four methods below rather than by widening the seam to
    // session-domain types.

    /// Pending commit updates across the four `WorkflowCommitState` partitions
    /// (Java `stateUpdatesBlobs`; Python `WorkflowCommitState.get_updates()`,
    /// `state/workflow_state.py:170-176`). `None` when the session's state has
    /// no commit buffers (agent sessions, test doubles) - Python's `save`
    /// skips a falsy blob, so `None` and an empty map agree.
    fn state_updates_map(&self) -> Option<Map<String, Value>> {
        None
    }

    /// Replace the pending commit updates (Python
    /// `WorkflowCommitState.set_updates`, `workflow_state.py:178-185`).
    fn set_state_updates_map(&self, _updates: Map<String, Value>) {}

    /// Route a resumed `InteractiveInput` back into the session's state
    /// (Python `WorkflowStorage.recover`'s input half, `inmemory.py:475-488`):
    /// `raw_inputs` is merged into the **workflow partition** and committed;
    /// otherwise every `user_inputs` entry is appended to its node's
    /// `INTERACTIVE_INPUT` queue and the state is committed once at the end.
    ///
    /// `inputs` is the `{user_inputs, raw_inputs}` wire shape. The decode stays
    /// on the session side (`session::interaction::InteractiveInput`) so no
    /// session-domain type crosses this seam - `store` must not depend on
    /// `session` (`store.rs`'s dependency note). Default: unsupported - Python
    /// would `AttributeError` on a session whose state lacks the method, so the
    /// seam errors rather than silently dropping the caller's input.
    fn seed_interactive_inputs(&self, _inputs: &Value) -> Result<(), BaseError> {
        Err(build_error(
            StatusCode::SessionError,
            "session does not support interactive-input resume",
        ))
    }

    /// Whether lingering workflow checkpoints may be force-cleared on
    /// non-interactive re-entry (Java
    /// `config.getEnv(FORCE_DEL_WORKFLOW_STATE_KEY)`, narrowed to a bool - the
    /// env key stays session-internal).
    fn force_delete_workflow_state(&self) -> bool;

    /// Workflow id for thread-id keying. Java `getWorkflowId` returns the
    /// workflow id for `WorkflowSession` / `NodeSession`, else `session_id`.
    /// Default: `session_id` (agent sessions have no workflow id).
    fn workflow_id(&self) -> &str {
        self.session_id()
    }

    /// Agent id for agent-storage keying. Java `getAgentId` reflectively reads
    /// `session.agentId()`, falling back to `session_id`. Default: `session_id`.
    fn agent_id(&self) -> &str {
        self.session_id()
    }

    /// Team id for agent-team storage keying (Python
    /// `session.team_id()`, `checkpointer/persistence.py:315`). Only
    /// `TeamSession` has a team id of its own; every other session type falls
    /// back to `session_id` - the same shape as `workflow_id()` / `agent_id()`
    /// above, and the reason Python's `pre_agent_team_execute` guards with
    /// `hasattr(session, "team_id")` (`inmemory.py:191`).
    fn team_id(&self) -> &str {
        self.session_id()
    }
}

/// 将本轮输入写入 Agent 的交互输入队列，保留宿主已准备好的其他状态。
///
/// # Errors
/// 会话拒绝更新状态时返回对应错误。
pub(crate) fn seed_agent_input(
    session: &dyn CheckpointSession,
    inputs: Option<&Value>,
) -> Result<(), BaseError> {
    if let Some(inputs) = inputs {
        let mut update = Map::new();
        update.insert(
            crate::common::constants::INTERACTIVE_INPUT.to_owned(),
            Value::Array(vec![inputs.clone()]),
        );
        session.update_state(update)?;
    }
    Ok(())
}

/// Snapshot of session state to persist.
///
/// MVP: only conversation messages. Add fields here as scope grows
/// (session.state(), workflow interrupt, ...) — a version tag is included
/// so a future schema change can be detected on recover.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SessionSnapshot {
    /// Schema version — bump when fields change; reject mismatched versions on recover.
    pub version: u32,
    /// Conversation messages in order (user/assistant/tool).
    pub messages: Vec<BaseMessage>,
}

impl SessionSnapshot {
    /// Current snapshot schema version.
    pub const VERSION: u32 = 1;

    /// Build a snapshot from the given messages.
    pub fn from_messages(messages: &[BaseMessage]) -> Self {
        Self {
            version: Self::VERSION,
            messages: messages.to_vec(),
        }
    }
}

/// Snapshot of workflow state to persist.
///
/// Mirrors Java `InMemoryWorkflowStorage` (keyed by `(session_id, workflow_id)`):
/// the assembled workflow state plus optional pending commit updates. Workflow
/// storage is a separate channel from the agent message snapshot - a session
/// may have multiple concurrent workflows, each checkpointed independently.
///
/// Deepcopy is free in Rust: `Clone` on `serde_json::Value` is already a deep
/// copy (no shared mutable interior), so Java's manual `deepCopyMap`/`copyValue`
/// recursion is unnecessary here.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WorkflowSnapshot {
    /// Schema version - bump when fields change.
    pub version: u32,
    /// Assembled workflow state (io/global/comp/workflow/trace partitions).
    pub state: serde_json::Value,
    /// Pending commit updates (None if this snapshot is not a `WorkflowCommitState`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates: Option<serde_json::Value>,
}

impl WorkflowSnapshot {
    /// Current workflow snapshot schema version.
    pub const VERSION: u32 = 1;

    /// Build a workflow snapshot from assembled state.
    pub fn new(state: serde_json::Value) -> Self {
        Self {
            version: Self::VERSION,
            state,
            updates: None,
        }
    }

    /// Build a workflow snapshot with pending commit updates.
    pub fn with_updates(state: serde_json::Value, updates: serde_json::Value) -> Self {
        Self {
            version: Self::VERSION,
            state,
            updates: Some(updates),
        }
    }
}

/// Checkpointer — persists and restores session snapshots.
///
/// Mirrors Python `openjiuwen.core.session.checkpointer.base.Checkpointer`.
/// The trait is `Send + Sync` so it can live behind an `Arc<dyn Checkpointer>`
/// shared across tokio workers / JNI threads.
///
/// Implementations:
/// - [`InMemoryCheckpointer`] — default, no persistence (process-lifetime).
/// - future: `SqliteCheckpointer` (rusqlite, optional feature),
///   `JniKvStoreCheckpointer` (callbacks Java `BaseKVStore` via JNI).
#[async_trait]
pub trait Checkpointer: Send + Sync {
    /// Save the snapshot for `session_id`. Called at interrupt / post-execute.
    async fn save(&self, session_id: &str, snapshot: &SessionSnapshot) -> Result<(), BaseError>;

    /// Recover the snapshot for `session_id`. Called at pre-execute (loop start).
    /// Returns `None` if no prior snapshot exists (fresh session).
    async fn recover(&self, session_id: &str) -> Result<Option<SessionSnapshot>, BaseError>;

    /// Clear the snapshot for `session_id` (session teardown / explicit reset).
    async fn clear(&self, session_id: &str) -> Result<(), BaseError>;

    /// Save a workflow snapshot keyed by `(session_id, workflow_id)`.
    /// Default: no-op (backends that don't support workflow storage silently skip).
    async fn save_workflow(
        &self,
        _session_id: &str,
        _workflow_id: &str,
        _snapshot: &WorkflowSnapshot,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    /// Recover a workflow snapshot keyed by `(session_id, workflow_id)`.
    /// Default: `Ok(None)` (no workflow state on backends that don't support it).
    async fn recover_workflow(
        &self,
        _session_id: &str,
        _workflow_id: &str,
    ) -> Result<Option<WorkflowSnapshot>, BaseError> {
        Ok(None)
    }

    /// Clear a workflow snapshot keyed by `(session_id, workflow_id)`.
    /// Default: no-op.
    async fn clear_workflow(&self, _session_id: &str, _workflow_id: &str) -> Result<(), BaseError> {
        Ok(())
    }

    /// Whether any checkpointed state exists for `session_id` (agent or
    /// workflow channel). Default: checks the agent channel via `recover`.
    async fn session_exists(&self, session_id: &str) -> Result<bool, BaseError> {
        Ok(self.recover(session_id).await?.is_some())
    }

    /// Release all checkpointed state for `session_id` - clears the agent
    /// snapshot AND every workflow snapshot for the session. Mirrors Java
    /// `Checkpointer.release(sessionId)` walking `sessionToWorkflowIds`.
    /// Default: clears only the agent channel; backends with workflow
    /// storage should override to clear workflows too.
    async fn release(&self, session_id: &str) -> Result<(), BaseError> {
        self.clear(session_id).await
    }

    // ---- Lifecycle hooks (Java `Checkpointer` abstract methods) ----
    //
    // Default no-op (Java's abstract methods have no default; the no-op default
    // here is the non-breaking extension so existing impls keep compiling).
    // `InMemoryCheckpointer` / `PersistenceCheckpointer` override these to
    // save/restore the full session state map (a parallel channel to the
    // message `save`/`recover` above).

    /// Pre-workflow execution hook (Java `preWorkflowExecute`). Recovers
    /// workflow state when `inputs` is `Some` (interactive resume); otherwise
    /// either force-clears (config `FORCE_DEL_WORKFLOW_STATE_KEY`) or errors.
    fn pre_workflow_execute(
        &self,
        _session: &dyn CheckpointSession,
        _inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    /// Post-workflow execution hook (Java `postWorkflowExecute`). On exception
    /// or interrupt-result, saves the workflow checkpoint; on normal completion,
    /// clears it.
    fn post_workflow_execute(
        &self,
        _session: &dyn CheckpointSession,
        _result: Option<&Value>,
        _exception: Option<&BaseError>,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    /// Pre-agent execution hook (Java `preAgentExecute`). Recovers agent state;
    /// when `inputs` is `Some`, seeds `INTERACTIVE_INPUT` into state.
    fn pre_agent_execute(
        &self,
        _session: &dyn CheckpointSession,
        _inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    /// Pre-agent-**team** execution hook (Python `pre_agent_team_execute`,
    /// `checkpointer/base.py:32`). Recovers the team's global state; when
    /// `inputs` is `Some`, seeds `INTERACTIVE_INPUT` into that global state.
    ///
    /// Additive in Python too (the ABC declares it abstract alongside
    /// `pre_agent_execute`), but a default no-op here keeps every pre-existing
    /// `Checkpointer` impl compiling - the same non-breaking-extension
    /// rationale as the hooks above.
    fn pre_agent_team_execute(
        &self,
        _session: &dyn CheckpointSession,
        _inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        Ok(())
    }

    /// Interrupt agent execution for interaction (Java `interruptAgentExecute`).
    /// Saves the agent checkpoint so a later `pre_agent_execute` can resume.
    fn interrupt_agent_execute(&self, _session: &dyn CheckpointSession) -> Result<(), BaseError> {
        Ok(())
    }

    /// Post-agent execution hook (Java `postAgentExecute`). Saves the agent
    /// checkpoint on completion.
    fn post_agent_execute(&self, _session: &dyn CheckpointSession) -> Result<(), BaseError> {
        Ok(())
    }

    /// Post-agent-**team** execution hook (Python `post_agent_team_execute`,
    /// `checkpointer/base.py:44`). Saves the team's global state on completion.
    /// Default: no-op (see `pre_agent_team_execute`).
    fn post_agent_team_execute(&self, _session: &dyn CheckpointSession) -> Result<(), BaseError> {
        Ok(())
    }

    /// Graph store for workflow-graph checkpoints (Java `graphStore()`). Default
    /// `None` (backends without graph storage return no store); `InMemory` /
    /// `Persistence` override to return their graph store.
    ///
    /// Returns an owned `Arc` (C22): the graph compile path wraps the store in
    /// a `SyncStoreAdapter` that the engine holds across awaits — a borrow
    /// cannot survive that. Python hands the store object to
    /// `GraphStore(saver)` the same way (graph.py:261); a checkpointer
    /// without graph storage maps to `None` there too (Python's built-ins all
    /// carry one, so the `None` case is Rust-typed only).
    fn graph_store(&self) -> Option<Arc<dyn GraphStore>> {
        None
    }
}

/// Type alias for the shared checkpointer reference held by `Session`.
pub type SharedCheckpointer = Arc<dyn Checkpointer>;

/// Construct the default in-memory checkpointer (no persistence).
///
/// Convenience for callers that want a process-lifetime checkpointer without
/// wiring a real KV store. Production deployments should inject a persistent
/// impl (`SqliteCheckpointer` on pure-Rust hosts, `JniKvStoreCheckpointer`
/// on Java hosts).
pub fn default_inmemory() -> SharedCheckpointer {
    Arc::new(inmemory::InMemoryCheckpointer::new())
}

// ---------------------------------------------------------------------------
// Process-global default checkpointer
// ---------------------------------------------------------------------------

/// Mirrors Java `CheckpointerFactory.setDefaultCheckpointer` / Python
/// `CheckpointerFactory.set_default_checkpointer`: a process-wide checkpointer
/// used by `Session::new` when no per-session checkpointer is set.
///
/// Binding hosts (e.g. Java via JNI) call `set_default_checkpointer`
/// once at startup to inject a host-backed KV store; pure-Rust hosts can
/// inject a `SqliteCheckpointer` instead. If never set, sessions fall back to
/// `default_inmemory()` (no persistence — contexts live only for the process
/// lifetime).
static DEFAULT_CHECKPOINTER: std::sync::OnceLock<SharedCheckpointer> = std::sync::OnceLock::new();

/// Set the process-default checkpointer. Idempotent after first call —
/// subsequent calls are logged and ignored (matching Java's volatile-field
/// overwrite semantics would surprise long-lived holders of the prior Arc).
/// Pass a persistent impl at startup; `Session::new` picks it up automatically.
pub fn set_default_checkpointer(cp: SharedCheckpointer) {
    if let Some(existing) = DEFAULT_CHECKPOINTER.get() {
        // Already set — keep the first one. Replacing mid-flight would break
        // sessions already holding the prior Arc; a restart is the safe way
        // to switch backends.
        log::debug!(
            "set_default_checkpointer: already set to {}, ignoring new {}",
            std::any::type_name_of_val(existing.as_ref()),
            std::any::type_name_of_val(cp.as_ref()),
        );
        return;
    }
    let _ = DEFAULT_CHECKPOINTER.set(cp);
    log::debug!("set_default_checkpointer: default checkpointer installed");
}

/// Get the process-default checkpointer. Falls back to `default_inmemory()`
/// if `set_default_checkpointer` was never called.
///
/// The fallback is itself a process-singleton (cached in `FALLBACK_INMEMORY`)
/// — `default_inmemory()` returns a fresh `InMemoryCheckpointer` each call, so
/// calling `unwrap_or_else(default_inmemory)` directly would hand every
/// `Session::new` a DIFFERENT empty checkpointer. save/recover would then
/// cross wires: a save on one instance is invisible to the next session's
/// recover → history never resumes → (when a persistent backend is later
/// wired) the "snowballing duplicates" pattern surfaces because recover picks
/// up stale/partial state. Caching the fallback once keeps all sessions on the
/// same in-memory store when no host-backed checkpointer is installed.
pub fn get_default_checkpointer() -> SharedCheckpointer {
    if let Some(cp) = DEFAULT_CHECKPOINTER.get() {
        return cp.clone();
    }
    static FALLBACK_INMEMORY: std::sync::OnceLock<SharedCheckpointer> = std::sync::OnceLock::new();
    FALLBACK_INMEMORY.get_or_init(default_inmemory).clone()
}

/// Check whether a real (non-in-memory) default checkpointer was installed.
/// Useful for diagnostics ("persistence: enabled/disabled").
pub fn has_persistent_default() -> bool {
    DEFAULT_CHECKPOINTER.get().is_some()
}

// ---------------------------------------------------------------------------
// Config / Provider / Factory (Java `CheckpointerConfig` + `CheckpointerProvider`
// + `CheckpointerFactory`)
// ---------------------------------------------------------------------------

/// Checkpointer configuration (Java `CheckpointerConfig`). `type` selects the
/// provider (default `"in_memory"`); `conf` is the provider-specific config map
/// (e.g. `{"kv_store": <BaseKVStore>}` for the persistence provider).
#[derive(Debug, Clone)]
pub struct CheckpointerConfig {
    type_: String,
    conf: HashMap<String, Value>,
}

impl Default for CheckpointerConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl CheckpointerConfig {
    /// Default config: type `"in_memory"`, empty conf.
    pub fn new() -> Self {
        Self {
            type_: TYPE_IN_MEMORY.to_string(),
            conf: HashMap::new(),
        }
    }

    /// Build a config with an explicit type + conf (both null-coalesce:
    /// `type` -> `"in_memory"`, `conf` -> empty map).
    pub fn with(type_: Option<&str>, conf: Option<HashMap<String, Value>>) -> Self {
        Self {
            type_: type_.unwrap_or(TYPE_IN_MEMORY).to_string(),
            conf: conf.unwrap_or_default(),
        }
    }

    pub fn type_(&self) -> &str {
        &self.type_
    }

    pub fn set_type(&mut self, type_: &str) {
        self.type_ = type_.to_string();
    }

    pub fn conf(&self) -> &HashMap<String, Value> {
        &self.conf
    }

    pub fn set_conf(&mut self, conf: HashMap<String, Value>) {
        self.conf = conf;
    }
}

/// Provider that builds a checkpointer from a config map (Java
/// `CheckpointerProvider`, discovered via `ServiceLoader` in Java; in Rust,
/// providers are registered programmatically into [`CheckpointerFactory`]).
pub trait CheckpointerProvider: Send + Sync {
    /// Type name this provider handles (e.g. `"in_memory"`, `"persistence"`).
    fn type_name(&self) -> &str;
    /// Build a checkpointer from the config map.
    fn create(&self, conf: &HashMap<String, Value>) -> Result<SharedCheckpointer, BaseError>;
}

// ---- type-name constants ----

/// `"in_memory"` (Java `InMemoryCheckpointerProvider.typeName()`).
pub const TYPE_IN_MEMORY: &str = "in_memory";
/// `"persistence"` (Java `PersistenceCheckpointerProvider.typeName()`).
pub const TYPE_PERSISTENCE: &str = "persistence";

/// Checkpointer registry/factory (Java `CheckpointerFactory`). Holds two maps:
/// `REGISTRY` (type-name -> provider, drives [`CheckpointerFactory::create`])
/// and `TYPE_CHECKPOINTERS` (store-type -> pre-built instance, drives
/// [`CheckpointerFactory::get_checkpointer`]). A process-default checkpointer
/// mirrors Java's `defaultCheckpointer` field (and the existing
/// [`set_default_checkpointer`]/[`get_default_checkpointer`] pair - the factory
/// methods delegate to those to keep a single source of truth).
pub struct CheckpointerFactory;

impl CheckpointerFactory {
    /// Provider registry: type-name -> provider.
    pub(crate) fn registry(
    ) -> &'static std::sync::Mutex<HashMap<String, Arc<dyn CheckpointerProvider>>> {
        static REGISTRY: std::sync::OnceLock<
            std::sync::Mutex<HashMap<String, Arc<dyn CheckpointerProvider>>>,
        > = std::sync::OnceLock::new();
        REGISTRY.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
    }

    /// Pre-built instance cache: store-type -> checkpointer (Java
    /// `TYPE_CHECKPOINTERS`).
    fn type_checkpointers() -> &'static std::sync::Mutex<HashMap<String, SharedCheckpointer>> {
        static TYPE_CHECKPOINTERS: std::sync::OnceLock<
            std::sync::Mutex<HashMap<String, SharedCheckpointer>>,
        > = std::sync::OnceLock::new();
        TYPE_CHECKPOINTERS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
    }

    /// Register a provider under `name` (Java `register` - overwrites), filling
    /// the redis alias slots (see [`fill_redis_aliases`]).
    pub fn register(name: &str, provider: Arc<dyn CheckpointerProvider>) {
        if let Ok(mut reg) = Self::registry().lock() {
            reg.insert(name.to_string(), Arc::clone(&provider));
            fill_redis_aliases(&mut reg, name);
        }
    }

    /// Register `provider` under `name` only when the slot is still empty —
    /// first registration wins. Returns whether the provider was installed.
    ///
    /// [`Runner::start`](crate::runner::Runner::start) uses this for the
    /// built-in providers: a host that registered its own provider (or a
    /// `with_kv_store`-injected persistence provider) before starting keeps it.
    pub(crate) fn register_if_absent(name: &str, provider: Arc<dyn CheckpointerProvider>) -> bool {
        let Ok(mut reg) = Self::registry().lock() else {
            return false;
        };
        if reg.contains_key(name) {
            return false;
        }
        reg.insert(name.to_string(), Arc::clone(&provider));
        fill_redis_aliases(&mut reg, name);
        true
    }

    /// Create a checkpointer from a [`CheckpointerConfig`] (Java `create(config)`).
    pub fn create_from_config(conf: &CheckpointerConfig) -> Result<SharedCheckpointer, BaseError> {
        Self::create(conf.type_(), conf.conf())
    }

    /// Create a checkpointer by provider type-name + conf map (Java
    /// `create(type, conf)`). Errors if no provider is registered for `type`.
    pub fn create(
        type_: &str,
        conf: &HashMap<String, Value>,
    ) -> Result<SharedCheckpointer, BaseError> {
        let provider = {
            let reg = Self::registry().lock().map_err(|e| {
                build_error(
                    StatusCode::CheckpointerConfigError,
                    format!("registry lock: {e}"),
                )
            })?;
            reg.get(type_).cloned().ok_or_else(|| {
                build_error_with_kv(
                    StatusCode::CheckpointerConfigError,
                    "",
                    &[(
                        "reason",
                        Value::String(format!(
                            "No checkpointer provider registered for type: {type_}"
                        )),
                    )],
                )
            })?
        };
        provider.create(conf)
    }

    /// Set a pre-built checkpointer for `store_type` (Java `setCheckpointer`).
    pub fn set_checkpointer(store_type: &str, checkpointer: SharedCheckpointer) {
        if let Ok(mut tc) = Self::type_checkpointers().lock() {
            tc.insert(store_type.to_string(), checkpointer);
        }
    }

    /// Resolve a checkpointer for `store_type` (Java `getCheckpointer(storeType)`).
    /// Resolution order: (1) `TYPE_CHECKPOINTERS[store_type]` if non-empty;
    /// (2) `"in_memory"` -> a shared in-memory singleton; (3) the process
    /// default if set; (4) the in-memory singleton fallback.
    pub fn get_checkpointer(store_type: Option<&str>) -> SharedCheckpointer {
        if let Some(st) = store_type {
            if !st.is_empty() {
                if let Ok(tc) = Self::type_checkpointers().lock() {
                    if let Some(cp) = tc.get(st) {
                        return Arc::clone(cp);
                    }
                }
                if st == TYPE_IN_MEMORY {
                    return default_inmemory_singleton();
                }
            }
        }
        if has_persistent_default() {
            return get_default_checkpointer();
        }
        default_inmemory_singleton()
    }

    /// Resolve the default checkpointer (Java `getCheckpointer()`).
    pub fn get_default() -> SharedCheckpointer {
        Self::get_checkpointer(None)
    }
}

/// Alias for the redis-cluster checkpointer (Java static-init alias of `redis`).
pub const TYPE_REDIS_CLUSTER: &str = "redis_checkpointer_cluster";

/// `"redis"` — Java's static init registers the redis-cluster provider under
/// this name too, and the two are the same store type. Accepting it here keeps
/// a config written as `{"type": "redis"}` (the shape the Java demo ships)
/// resolving instead of failing with "no provider registered".
pub const TYPE_REDIS: &str = "redis";

/// Populate the redis alias slots after `name` was (re)registered.
///
/// Java's static init treats `redis` and `redis_checkpointer_cluster` as one
/// store type and points both at whichever provider it registered (today: the
/// persistence provider). Same rule here, applied to all three names so a
/// registration under any of them fills the other two; a slot that is already
/// taken is left alone, so an explicitly registered provider is never
/// clobbered by an alias fill.
fn fill_redis_aliases(reg: &mut HashMap<String, Arc<dyn CheckpointerProvider>>, name: &str) {
    if !matches!(name, TYPE_PERSISTENCE | TYPE_REDIS | TYPE_REDIS_CLUSTER) {
        return;
    }
    let Some(provider) = reg.get(name).cloned() else {
        return;
    };
    for alias in [TYPE_REDIS, TYPE_REDIS_CLUSTER] {
        if alias != name && !reg.contains_key(alias) {
            reg.insert(alias.to_string(), Arc::clone(&provider));
        }
    }
}

/// Shared in-memory singleton (Java `DEFAULT_INMEMORY_CHECKPOINTER`) - a single
/// `InMemoryCheckpointer` reused across `get_checkpointer("in_memory")` calls so
/// save/recover stay correlated.
fn default_inmemory_singleton() -> SharedCheckpointer {
    static SINGLETON: std::sync::OnceLock<SharedCheckpointer> = std::sync::OnceLock::new();
    SINGLETON
        .get_or_init(|| Arc::new(inmemory::InMemoryCheckpointer::new()))
        .clone()
}

// ---------------------------------------------------------------------------
// Storage trait (Java `Storage` abstract class)
// ---------------------------------------------------------------------------

/// Agent/workflow state storage base (Java `Storage`). The persistence
/// checkpointer's per-channel storages (agent / workflow) implement this so the
/// lifecycle hooks can delegate `save` / `recover` / `is_exists` uniformly.
///
/// `clear(id)` mirrors Java's abstract `clear(String id)` - which is a no-op in
/// both Java impls (clearing needs both the entity id AND the session id); the
/// real clear is the checkpointer's [`Checkpointer::release`] / a session-scoped
/// clear. The no-op default here preserves that parity.
pub trait Storage: Send + Sync {
    /// Persist the session's full state map (Java `save(session)`).
    fn save(&self, session: &dyn CheckpointSession) -> Result<(), BaseError>;

    /// Restore the session's full state map (Java `recover(session, inputs)`).
    /// `inputs` is the interactive-resume input (workflow channel); agent
    /// storages ignore it.
    fn recover(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError>;

    /// Clear by entity id (Java `clear(id)` - no-op parity, needs session id).
    fn clear(&self, _id: &str) -> Result<(), BaseError> {
        Ok(())
    }

    /// Whether a checkpoint exists for the session (Java `isExists(session)`).
    fn is_exists(&self, session: &dyn CheckpointSession) -> Result<bool, BaseError>;

    /// Convenience: recover without interactive input (Java `recover(session)`
    /// overload -> `recover(session, null)`).
    fn recover_default(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        self.recover(session, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::state_traits::{RecoverableState, State};

    #[test]
    fn default_falls_back_to_inmemory_when_unset() {
        // In test processes set_default_checkpointer is never called, so the
        // default must be a usable (in-memory) checkpointer.
        let cp = get_default_checkpointer();
        let factory = CheckpointerFactory::get_checkpointer(None);
        let provider = inmemory::InMemoryCheckpointerProvider::new()
            .create(&HashMap::new())
            .unwrap();
        assert!(Arc::ptr_eq(&cp, &get_default_checkpointer()));
        assert!(!Arc::ptr_eq(&cp, &factory));
        assert!(!Arc::ptr_eq(&cp, &provider));
        assert!(!Arc::ptr_eq(&factory, &provider));
        // Round-trip via the trait to confirm it behaves as a checkpointer.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let snap = SessionSnapshot::from_messages(&[]);
        rt.block_on(async { cp.save("test-default", &snap).await })
            .unwrap();
        assert!(!rt.block_on(factory.session_exists("test-default")).unwrap());
        assert!(!rt
            .block_on(provider.session_exists("test-default"))
            .unwrap());
        rt.block_on(factory.release("test-default")).unwrap();
        let got = rt
            .block_on(async { cp.recover("test-default").await })
            .unwrap();
        assert!(got.is_some());
        rt.block_on(async { cp.clear("test-default").await })
            .unwrap();
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/session/checkpointer.rs 整体挪入
// （session 子模块收 pub(crate)，外部测试挪入 crate 内部；迁移自 Java InMemoryCheckpointerTest/CheckpointerFactorySpiTest）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

    use std::collections::HashMap;
    use std::sync::Arc;

    use serde_json::{Map, Value, json};

    use crate::common::constants::INTERACTIVE_INPUT;
    use crate::common::exception::{BaseError, StatusCode, build_error};
    use super::inmemory::{InMemoryCheckpointer, InMemoryCheckpointerProvider};
    use super::{
        CheckpointSession, Checkpointer, CheckpointerConfig, CheckpointerFactory, CheckpointerProvider,
        SharedCheckpointer, TYPE_IN_MEMORY,
    };
    use crate::session::config::Config;
    use crate::session::state::SessionState;
    use crate::session::state_traits::{RecoverableState, State};

    // ---- TestSession : implements CheckpointSession ----

    struct TestSession {
        session_id: String,
        agent_id: String,
        workflow_id: String,
        config: Config,
        state: SessionState,
        /// C42: the pending-commit buffer the interactive-resume leg dumps and
        /// reloads. `None` (the flat `SessionState` has no comp partition) by
        /// default, so only the tests that opt in exercise the updates blob.
        updates: std::sync::Mutex<Option<Map<String, Value>>>,
    }

    impl TestSession {
        fn agent(session_id: &str, agent_id: &str) -> Self {
            Self {
                session_id: session_id.to_string(),
                agent_id: agent_id.to_string(),
                workflow_id: session_id.to_string(),
                config: Config::new(),
                state: SessionState::new(),
                updates: std::sync::Mutex::new(None),
            }
        }
        fn workflow(session_id: &str, workflow_id: &str) -> Self {
            Self {
                session_id: session_id.to_string(),
                agent_id: session_id.to_string(),
                workflow_id: workflow_id.to_string(),
                config: Config::new(),
                state: SessionState::new(),
                updates: std::sync::Mutex::new(None),
            }
        }
    }

    impl CheckpointSession for TestSession {
        fn session_id(&self) -> &str {
            &self.session_id
        }
        fn state_map(&self) -> Map<String, Value> {
            self.state.get_state()
        }
        fn set_state_map(&self, state: Map<String, Value>) {
            self.state.set_state(state)
        }
        fn update_state(&self, data: Map<String, Value>) -> Result<(), BaseError> {
            self.state.update(data)
        }
        /// Minimal seam impl for the store-layer double: `TestSession`'s state
        /// is a flat `SessionState` with no comp partition, so the per-node
        /// queue routing is not representable. Record the wire shape instead -
        /// enough to show the hook handed it through. The real routing is
        /// exercised on `WorkflowSession` / `SubWorkflowSession`
        /// (`session::internal` tests).
        fn seed_interactive_inputs(&self, inputs: &Value) -> Result<(), BaseError> {
            let mut m = Map::new();
            m.insert(INTERACTIVE_INPUT.to_string(), inputs.clone());
            self.state.update(m)
        }
        fn state_updates_map(&self) -> Option<Map<String, Value>> {
            self.updates.lock().ok().and_then(|u| u.clone())
        }
        fn set_state_updates_map(&self, updates: Map<String, Value>) {
            if let Ok(mut u) = self.updates.lock() {
                *u = Some(updates);
            }
        }
        fn force_delete_workflow_state(&self) -> bool {
            self.config.force_delete_workflow_state()
        }
        fn workflow_id(&self) -> &str {
            &self.workflow_id
        }
        fn agent_id(&self) -> &str {
            &self.agent_id
        }
    }

    fn global_map(pairs: &[(&str, &str)]) -> Map<String, Value> {
        let mut m = Map::new();
        for (k, v) in pairs {
            m.insert(k.to_string(), json!(v));
        }
        m
    }

    // ---- pre_agent_execute / interrupt / post (Java testPreAgentExecuteRestoresStateAndQueuesInteractiveInput) ----

    #[test]
    fn pre_agent_execute_restores_state_and_queues_interactive_input() {
        let cp = InMemoryCheckpointer::new();
        let session = TestSession::agent("session-1", "agent-1");
        cp.pre_agent_execute(&session, None).unwrap();
        State::update_global(&session.state, global_map(&[("persisted", "value")]));
        cp.interrupt_agent_execute(&session).unwrap();

        let restored = TestSession::agent("session-1", "agent-1");
        cp.pre_agent_execute(&restored, Some(&json!("hello"))).unwrap();

        assert_eq!(State::get_global(&restored.state, &json!("persisted")), Some(json!("value")));
        let ii = restored
            .state
            .get(&Value::String(INTERACTIVE_INPUT.to_string()))
            .expect("INTERACTIVE_INPUT seeded");
        assert_eq!(ii, json!(["hello"]));
    }

    // ---- workflow checkpoint save on exception + clear on completion (Java testWorkflowCheckpointSaveAndClear) ----

    #[tokio::test]
    async fn workflow_checkpoint_saved_on_exception_and_cleared_on_completion() {
        let cp = InMemoryCheckpointer::new();
        let session = TestSession::workflow("session-1", "workflow-1");
        cp.pre_workflow_execute(&session, None).unwrap();
        State::update_global(&session.state, global_map(&[("persisted", "value")]));
        let gs = cp.graph_store().expect("graph store");
        gs.save(
            "session-1",
            "workflow-1",
            json!({ "ns": "workflow-1" }),
        );

        // Exception path: Rust saves the checkpoint and returns Ok (no rethrow).
        let err = build_error(StatusCode::Error, "boom");
        cp.post_workflow_execute(&session, None, Some(&err)).unwrap();
        assert!(cp.session_exists_sync("session-1"));
        assert!(gs.get("session-1", "workflow-1").is_some());

        // A fresh session recovers the persisted workflow state - through the
        // interactive branch, which is the only one that recovers at all
        // (Python `WorkflowStorage.recover`, `inmemory.py:468-474`).
        let restored = TestSession::workflow("session-1", "workflow-1");
        let resume = json!({"user_inputs": {}, "raw_inputs": "resume"});
        cp.pre_workflow_execute(&restored, Some(&resume)).unwrap();
        assert_eq!(State::get_global(&restored.state, &json!("persisted")), Some(json!("value")));
        // The hook handed the wire shape to the session (the double records it).
        assert_eq!(
            restored
                .state
                .get(&Value::String(INTERACTIVE_INPUT.to_string())),
            Some(resume)
        );

        // Normal completion clears the checkpoint + graph store.
        cp.post_workflow_execute(&restored, Some(&json!({"ok": true})), None).unwrap();
        assert!(gs.get("session-1", "workflow-1").is_none());
        assert!(!cp.session_exists_sync("session-1"));
    }

    // ---- C42: the pending-commit updates blob survives an interrupt/resume ----

    #[test]
    fn workflow_updates_blob_round_trips_across_interrupt_resume() {
        let cp = InMemoryCheckpointer::new();
        let session = TestSession::workflow("s-upd", "w-upd");
        cp.pre_workflow_execute(&session, None).unwrap();
        // Stage a pending-commit buffer, then interrupt: `post` dumps both the
        // state-pair and (because the session exposes one) the updates blob -
        // Python `WorkflowStorage.save`, `inmemory.py:456-466`.
        let mut updates = Map::new();
        updates.insert("global_state_updates".to_string(), json!({"n": [{"x": 1}]}));
        session.set_state_updates_map(updates);
        // Interrupt path: the pending node raised, so `post` saves the
        // checkpoint instead of clearing it (Python `save_state_on_error`).
        let err = build_error(StatusCode::Error, "boom");
        cp.post_workflow_execute(&session, None, Some(&err))
            .unwrap();

        // Resume: the interactive branch reloads the state, routes the input,
        // then restores the updates (order matters - the routing commits).
        let restored = TestSession::workflow("s-upd", "w-upd");
        cp.pre_workflow_execute(
            &restored,
            Some(&json!({"user_inputs": {}, "raw_inputs": "go"})),
        )
        .unwrap();
        let restored_updates = restored.state_updates_map().expect("updates restored");
        assert_eq!(
            restored_updates.get("global_state_updates"),
            Some(&json!({"n": [{"x": 1}]}))
        );
    }

    // ---- release clears graph store for interrupted workflows (Java testReleaseClearsGraphStore) ----

    #[tokio::test]
    async fn release_clears_graph_store_for_interrupted_workflows() {
        let cp = InMemoryCheckpointer::new();
        let session = TestSession::workflow("session-1", "workflow-1");
        cp.pre_workflow_execute(&session, None).unwrap();
        let err = build_error(StatusCode::Error, "boom");
        cp.post_workflow_execute(&session, None, Some(&err)).unwrap();

        let gs = cp.graph_store().expect("graph store");
        gs.save("session-1", "workflow-1", json!({ "ns": "workflow-1" }));

        cp.release("session-1").await.unwrap();
        assert!(gs.get("session-1", "workflow-1").is_none());
    }

    // ---- graphStore exposes a real in-memory store (Java testGraphStoreIsInMemoryStore) ----

    #[test]
    fn graph_store_exposes_in_memory_store() {
        let cp = InMemoryCheckpointer::new();
        let gs = cp.graph_store().expect("graph store");
        gs.save("g1", "ns1", json!({ "step": 1 }));
        assert_eq!(gs.get("g1", "ns1").expect("saved")["step"], json!(1));
    }

    // ========================================================================
    // CheckpointerFactorySpiTest (in_memory part)
    // ========================================================================

    #[test]
    fn inmemory_provider_returns_singleton() {
        let p = InMemoryCheckpointerProvider::new();
        assert_eq!(p.type_name(), TYPE_IN_MEMORY);
        let a = p.create(&HashMap::new()).unwrap();
        let b = p.create(&HashMap::new()).unwrap();
        assert!(Arc::ptr_eq(&a, &b));
    }

    #[test]
    fn factory_create_discovers_in_memory_provider() {
        // Register the built-in in_memory provider (Java ServiceLoader auto-discovery).
        CheckpointerFactory::register(TYPE_IN_MEMORY, Arc::new(InMemoryCheckpointerProvider::new()));
        let cp = CheckpointerFactory::create(TYPE_IN_MEMORY, &HashMap::new()).unwrap();
        // `Arc<dyn Checkpointer>` 的类型名无法反映具体类型，改用进程级单例身份验证：
        // in_memory 提供者返回全局单例，工厂结果必须与该单例为同一实例。
        let singleton = InMemoryCheckpointerProvider::new().create(&HashMap::new()).unwrap();
        assert!(Arc::ptr_eq(&cp, &singleton));
    }

    #[test]
    fn factory_register_custom_provider() {
        // A fresh type name avoids collisions with other tests sharing the global registry.
        let name = "mock_custom_migrate";
        CheckpointerFactory::register(name, Arc::new(MockProvider));
        let cp = CheckpointerFactory::create(name, &HashMap::new()).unwrap();
        // MockProvider 每次返回全新 `InMemoryCheckpointer::new()`（非全局单例），
        // 通过"与单例不同实例"验证自定义 provider 确实被工厂使用。
        let singleton = InMemoryCheckpointerProvider::new().create(&HashMap::new()).unwrap();
        assert!(!Arc::ptr_eq(&cp, &singleton), "custom provider must be used");
    }

    #[test]
    fn factory_unknown_type_throws() {
        // `Arc<dyn Checkpointer>` is not Debug, so match instead of unwrap_err.
        match CheckpointerFactory::create("nonexistent_type", &HashMap::new()) {
            Ok(_) => panic!("expected error for unknown type"),
            Err(e) => assert_eq!(e.status(), StatusCode::CheckpointerConfigError),
        }
    }

    #[test]
    fn checkpointer_config_defaults_to_in_memory() {
        let cfg = CheckpointerConfig::new();
        assert_eq!(cfg.type_(), TYPE_IN_MEMORY);
        assert!(cfg.conf().is_empty());
    }

    #[test]
    fn checkpointer_config_null_type_defaults_to_in_memory() {
        let cfg = CheckpointerConfig::with(None, None);
        assert_eq!(cfg.type_(), TYPE_IN_MEMORY);
        assert!(cfg.conf().is_empty());
    }

    #[test]
    fn checkpointer_config_preserves_type_and_conf() {
        let mut conf = HashMap::new();
        conf.insert("url".to_string(), json!("redis://localhost:6379"));
        let cfg = CheckpointerConfig::with(Some("redis"), Some(conf));
        assert_eq!(cfg.type_(), "redis");
        assert_eq!(cfg.conf().get("url"), Some(&json!("redis://localhost:6379")));
    }

    #[test]
    fn factory_create_from_config() {
        CheckpointerFactory::register(TYPE_IN_MEMORY, Arc::new(InMemoryCheckpointerProvider::new()));
        let cfg = CheckpointerConfig::new();
        let cp = CheckpointerFactory::create_from_config(&cfg).unwrap();
        let singleton = InMemoryCheckpointerProvider::new().create(&HashMap::new()).unwrap();
        assert!(Arc::ptr_eq(&cp, &singleton));
    }

    #[test]
    fn factory_get_checkpointer_default_returns_in_memory() {
        // `get_checkpointer(None)` 走模块级默认单例（`default_inmemory_singleton`），
        // 与显式请求 in_memory 返回同一实例，据此验证默认即 in_memory。
        let cp = CheckpointerFactory::get_checkpointer(None);
        let in_memory = CheckpointerFactory::get_checkpointer(Some(TYPE_IN_MEMORY));
        assert!(Arc::ptr_eq(&cp, &in_memory));
    }

    #[test]
    fn factory_set_get_checkpointer_type() {
        // Use a unique store-type slot so we don't disturb the global "in_memory"
        // default consumed by other tests.
        let custom = Arc::new(InMemoryCheckpointer::new()) as SharedCheckpointer;
        CheckpointerFactory::set_checkpointer("in_memory_migrate", Arc::clone(&custom));
        let got = CheckpointerFactory::get_checkpointer(Some("in_memory_migrate"));
        assert!(Arc::ptr_eq(&custom, &got));
    }

    /// Minimal provider that always builds an `InMemoryCheckpointer`.
    struct MockProvider;

    impl CheckpointerProvider for MockProvider {
        fn type_name(&self) -> &str {
            "mock_custom_migrate"
        }
        fn create(&self, _conf: &HashMap<String, Value>) -> Result<SharedCheckpointer, BaseError> {
            Ok(Arc::new(InMemoryCheckpointer::new()))
        }
    }
}
