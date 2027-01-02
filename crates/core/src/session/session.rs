use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::common::exception::BaseError;
use crate::session::config::Config;
use crate::session::internal::{BaseSession, WorkflowSession};
use crate::session::session_api::SessionApi;
use crate::session::state::SessionState;
use crate::session::state_traits::{RecoverableState, State};
use crate::session::stream::{
    normalize_output_stream, tag_output_schema, tag_payload, OutputSchema,
};
use crate::session::stream_emitter::{StreamWriterManager, END_FRAME};
use crate::store::checkpoint::{CheckpointSession, Checkpointer, SharedCheckpointer};

/// 固定宿主选定的存储及独立的消息键。持有它无需保留会话的输出管道和回调。
#[cfg(feature = "duplex_core")]
pub(crate) struct MessageCheckpoint {
    store: SharedCheckpointer,
    key: String,
}

#[cfg(feature = "duplex_core")]
impl MessageCheckpoint {
    /// 为宿主会话绑定独立消息空间。显式禁用检查点的会话不会回退到全局存储。
    pub(crate) fn bind(session: &Session, key: String) -> Option<Self> {
        Some(Self {
            store: session.checkpointer()?,
            key,
        })
    }

    /// 绑定本地 Agent 显式提供的存储，不改变默认检查点或宿主会话。
    pub(crate) fn with_store(store: SharedCheckpointer, key: String) -> Self {
        Self { store, key }
    }

    /// 同一个键在不同的宿主存储之间相互独立。
    pub(crate) fn same_target(&self, other: &Self) -> bool {
        self.key == other.key && Arc::ptr_eq(&self.store, &other.store)
    }

    /// 空记录代表首次打开，损坏或不支持的版本必须报错，避免覆盖原记录。
    pub(crate) async fn load(
        &self,
    ) -> Result<Option<Vec<crate::models::message::BaseMessage>>, BaseError> {
        use crate::store::checkpoint::SessionSnapshot;
        let Some(snapshot) = self.store.recover(&self.key).await? else {
            return Ok(None);
        };
        if snapshot.version != SessionSnapshot::VERSION {
            return Err(crate::common::exception::build_error(
                crate::common::exception::StatusCode::SessionError,
                "unsupported session snapshot version",
            ));
        }
        Ok(Some(snapshot.messages))
    }

    /// 一次替换完整的消息快照，避免多次写入留下不完整的历史。
    pub(crate) async fn save(
        &self,
        messages: Vec<crate::models::message::BaseMessage>,
    ) -> Result<(), BaseError> {
        use crate::store::checkpoint::SessionSnapshot;
        let snapshot = SessionSnapshot {
            version: SessionSnapshot::VERSION,
            messages,
        };
        self.store.save(&self.key, &snapshot).await
    }

    /// 仅清除绑定的消息键，不影响宿主会话的其他检查点。
    pub(crate) async fn clear(&self) -> Result<(), BaseError> {
        self.store.clear(&self.key).await
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunPhase {
    // 宿主的准备和提交各自幂等，只有显式进入托管轮次才会重置。
    Host { prepared: bool, committed: bool },
    Managed,
    Closed,
    Finished,
}

/// Session — represents a single agent conversation session.
///
/// Manages:
/// - Session ID and metadata
/// - Stream output (write/read chunks)
/// - Session state (key-value store)
/// - Checkpointer (optional; persists conversation messages for restart-resume)
pub struct Session {
    session_id: String,
    config: Config,
    /// Session state behind an `Arc` so a caller can keep a handle across a
    /// consuming boundary and observe later writes. `BaseAgent::invoke` takes
    /// `Option<Session>` **by value** (and `Session` is not `Clone`), so
    /// `multi_agent`'s `ContainerAgent` - which reads back what the target
    /// agent wrote into the very session it handed over - takes a handle via
    /// [`Session::state_handle`] first. Same shape as `AgentSession`'s
    /// `Arc<SessionState>` (`session/state.rs` documents it).
    state: Arc<SessionState>,
    agent_id: Option<String>,
    stream_tx: mpsc::Sender<OutputSchema>,
    // `Mutex` so `Session: Sync` (mpsc::Receiver is Send but not Sync). Required
    // for `impl SessionApi for Session` (SessionApi: Send + Sync) so `&dyn Session`
    // can be held across `.await` in callback/tracer/checkpointer hooks.
    stream_rx: Mutex<Option<mpsc::Receiver<OutputSchema>>>,
    checkpointer: Option<SharedCheckpointer>,
    // Interior-mutable so the `SessionApi::set_current_operator_id(&self, …)`
    // trait method (takes `&self`) can mutate it.
    current_operator_id: Mutex<Option<String>>,
    /// Python `Session._source_metadata` (`session/agent.py:61`): source tags
    /// (`source_agent_id` / `source_team_id` / `source_member_name`) merged
    /// into every outgoing frame. Empty for a standalone session, which makes
    /// the whole tagging path a no-op.
    source_metadata: Map<String, Value>,
    /// Optional **shared** stream writer manager. A team hands every child the
    /// same manager it holds (`session/agent_team.py:166`), so children and
    /// the team publish into one consumer-visible stream. `None` for a
    /// standalone session, which publishes into its own `stream_tx`.
    shared_stream: Option<Arc<StreamWriterManager>>,
    /// Python `Session._close_stream_on_post_run` (`session/agent.py:60`):
    /// `true` for a standalone session (its `post_run` ends the stream),
    /// `false` for a team child (the team owns the stream lifetime).
    close_stream_on_post_run: bool,
    // 宿主预处理和托管轮次分开标记，未提交的托管轮次可能已被取消。
    phase: Mutex<RunPhase>,
}

/// Keyword-argument bundle for the full `create_agent_session` construction
/// path (Python `create_agent_session`, `session/agent.py:323`).
///
/// [`Session::new`] / [`Session::with_agent`] are the no-option equivalent,
/// which is what every pre-existing caller uses. A **team child** is the only
/// caller that supplies all four (`session/agent_team.py:164-179`).
#[derive(Clone)]
pub(crate) struct SessionOptions {
    /// Env vars seeded into the child's [`Config`] (Python `envs`).
    pub(crate) envs: Option<HashMap<String, Value>>,
    /// Manager the child publishes into instead of its own channel (Python
    /// `stream_writer_manager`). `None` -> the child's private `stream_tx`.
    pub(crate) shared_stream: Option<Arc<StreamWriterManager>>,
    /// Python `close_stream_on_post_run`.
    pub(crate) close_stream_on_post_run: bool,
    /// Python `source_metadata` - source tags merged into each frame.
    pub(crate) source_metadata: Map<String, Value>,
}

impl Default for SessionOptions {
    fn default() -> Self {
        Self {
            envs: None,
            shared_stream: None,
            // Python's default for `close_stream_on_post_run` is `True`, so
            // `Default` cannot be derived.
            close_stream_on_post_run: true,
            source_metadata: Map::new(),
        }
    }
}

/// `Session` adapts to the checkpointer's minimal session view (Java
/// `BaseSession`, narrowed). `agent_id` falls back to `session_id` when unset
/// (Java `getAgentId` reflective fallback) - matching the `CheckpointSession`
/// default, but overridden here so a real agent id is used when present.
impl CheckpointSession for Session {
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

    fn force_delete_workflow_state(&self) -> bool {
        self.config.force_delete_workflow_state()
    }

    fn agent_id(&self) -> &str {
        self.agent_id.as_deref().unwrap_or(&self.session_id)
    }
}

impl Session {
    pub fn new(session_id: Option<&str>) -> Self {
        Self::new_with_options(session_id, None, SessionOptions::default())
    }

    pub fn with_agent(session_id: Option<&str>, agent_id: &str) -> Self {
        Self::new_with_options(session_id, Some(agent_id), SessionOptions::default())
    }

    /// Full-parameter construction (Python `Session.__init__`,
    /// `session/agent.py:34`). See [`SessionOptions`] for the extra knobs.
    pub(crate) fn new_with_options(
        session_id: Option<&str>,
        agent_id: Option<&str>,
        options: SessionOptions,
    ) -> Self {
        let id = session_id
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let (tx, rx) = mpsc::channel(1000);
        let config = Config::new();
        if let Some(envs) = &options.envs {
            config.set_envs(envs);
        }
        // Auto-pick up the process-global default checkpointer (installed by
        // a binding host at startup, or falls back to in-memory). A caller
        // can still override per-session via `set_checkpointer`.
        let checkpointer = Some(crate::store::checkpoint::get_default_checkpointer());
        Self {
            session_id: id,
            config,
            state: Arc::new(SessionState::new()),
            agent_id: agent_id.map(|s| s.to_string()),
            stream_tx: tx,
            stream_rx: Mutex::new(Some(rx)),
            checkpointer,
            current_operator_id: Mutex::new(None),
            source_metadata: options.source_metadata,
            shared_stream: options.shared_stream,
            close_stream_on_post_run: options.close_stream_on_post_run,
            phase: Mutex::new(RunPhase::Host {
                prepared: false,
                committed: false,
            }),
        }
    }

    pub fn get_session_id(&self) -> &str {
        &self.session_id
    }

    pub fn agent_id(&self) -> Option<&str> {
        self.agent_id.as_deref()
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut Config {
        &mut self.config
    }

    /// Get the session's checkpointer, if any.
    ///
    /// Returns a cloned `Arc<dyn Checkpointer>` (cheap — just bumps the refcount)
    /// so callers can `await` on it without borrowing `self`.
    pub fn checkpointer(&self) -> Option<SharedCheckpointer> {
        self.checkpointer.clone()
    }

    /// Set (or replace) the session's checkpointer.
    ///
    /// Pass `None` to clear. Setting a checkpointer does NOT auto-recover —
    /// the ReAct loop calls `checkpointer.recover()` at loop start.
    pub fn set_checkpointer(&mut self, cp: Option<SharedCheckpointer>) {
        self.checkpointer = cp;
    }

    /// 配置流的关闭责任和输出来源。应在首次写入或交给运行时前调用。
    ///
    /// 当 `close_stream_on_post_run` 为 `false` 时，宿主负责调用
    /// [`Self::close_stream`]。来源字段会覆盖输出载荷中的同名字段。
    /// 默认在提交前关闭流，且不添加来源字段。
    pub fn with_stream_options(
        mut self,
        close_stream_on_post_run: bool,
        source_metadata: Map<String, Value>,
    ) -> Self {
        self.close_stream_on_post_run = close_stream_on_post_run;
        self.source_metadata = source_metadata;
        self
    }

    /// This session's source tags (Python `get_source_metadata`,
    /// `session/agent.py:116`). Empty for a standalone session.
    pub fn source_metadata(&self) -> &Map<String, Value> {
        &self.source_metadata
    }

    /// Write an [`OutputSchema`] frame, tagging it with this session's
    /// `source_metadata` first (Python `Session.write_stream`'s `OutputSchema`
    /// branch, `session/agent.py:304`).
    pub async fn write_stream(&self, schema: OutputSchema) -> Result<(), String> {
        self.write_schema(tag_output_schema(schema, &self.source_metadata))
            .await
    }

    /// Write a raw payload: tag (Python's **dict** branch,
    /// `{**data, **metadata}`) then normalize into an [`OutputSchema`] - the
    /// order Python uses (`_tag_stream_payload` before
    /// `_normalize_output_stream`, `session/agent.py:319`).
    pub async fn write_stream_payload(&self, data: Value) -> Result<(), String> {
        let tagged = tag_payload(data, &self.source_metadata);
        self.write_schema(normalize_output_stream(tagged)).await
    }

    /// Python `Session.write_custom_stream` (`session/agent.py:326`): tag,
    /// then straight to the *custom* writer (no normalization - Python hands
    /// the dict to the writer's validator).
    pub async fn write_custom_stream(&self, data: Value) -> Result<(), String> {
        let tagged = tag_payload(data, &self.source_metadata);
        if let Some(mgr) = &self.shared_stream {
            if let Some(w) = mgr.get_custom_writer() {
                return w.write_value(tagged).await.map_err(|e| e.to_string());
            }
        }
        self.stream_tx
            .send(OutputSchema::new("custom", 0, tagged))
            .await
            .map_err(|e| format!("Stream closed: {}", e))
    }

    /// Route a ready frame to the shared manager's output writer when the
    /// session has one, else to the session's own channel.
    async fn write_schema(&self, schema: OutputSchema) -> Result<(), String> {
        if let Some(mgr) = &self.shared_stream {
            if let Some(w) = mgr.get_output_writer() {
                return w.write(schema).await.map_err(|e| e.to_string());
            }
        }
        self.stream_tx
            .send(schema)
            .await
            .map_err(|e| format!("Stream closed: {}", e))
    }

    /// Python `Session.pre_run` (`session/agent.py:253`): run the
    /// checkpointer's `pre_agent_execute` hook (recover + interactive-input
    /// seeding). A host prepares the session once, even across `post_run` and
    /// `close_stream`. After a managed [`Self::begin_turn`] ends, a host can
    /// take over by calling `pre_run` to restore the last committed checkpoint.
    /// Await preparation before executing and committing the turn. The host
    /// must serialize calls to this method on the same session.
    ///
    /// # Errors
    /// A failed checkpoint recovery or input update can be retried.
    ///
    /// The `AGENT_SESSION_CREATED` callback Python triggers first is not
    /// ported: Rust's [`CallbackManager`](crate::session::callback) is
    /// per-agent, not per-session, so there is no session-created event on
    /// this seam (see the multi_agent plan's §8.1 divergence note).
    pub async fn pre_run(&self, inputs: Option<Value>) -> Result<(), BaseError> {
        let phase = *self.phase();
        if matches!(
            phase,
            RunPhase::Host { prepared: true, .. } | RunPhase::Managed
        ) {
            return Ok(());
        }
        self.prepare_turn(phase, inputs.as_ref())?;
        // 恢复期间 post_run 可能已提交，保留最新的提交标记。
        let mut current = self.phase();
        if let RunPhase::Host { prepared, .. } = &mut *current {
            *prepared = true;
        } else {
            *current = RunPhase::Host {
                prepared: true,
                committed: false,
            };
        }
        Ok(())
    }

    fn phase(&self) -> std::sync::MutexGuard<'_, RunPhase> {
        self.phase.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 开始新的托管轮次，恢复已提交的检查点并写入本轮输入。
    ///
    /// 适用于按轮复用同一会话和接收器的流式宿主。调用方必须独占会话直至
    /// 本轮结束，禁止并发启动或在回调中重入。成功后调用 [`Self::post_run`]，
    /// 失败时只关闭流。已调用 [`Self::pre_run`] 的首轮只补充输入，避免覆盖
    /// 宿主准备的状态。配置检查点时，下一轮会丢弃上个托管轮次未提交的本地状态。
    ///
    /// # Errors
    /// 检查点恢复或输入写入失败时返回对应错误，可以重新开始本轮。
    pub fn begin_turn(&self, inputs: Option<&Value>) -> Result<(), BaseError> {
        let phase = *self.phase();
        self.prepare_turn(phase, inputs)?;
        *self.phase() = RunPhase::Managed;
        Ok(())
    }

    fn prepare_turn(&self, phase: RunPhase, inputs: Option<&Value>) -> Result<(), BaseError> {
        if let Some(cp) = &self.checkpointer {
            match phase {
                RunPhase::Host {
                    prepared: true,
                    committed: false,
                } => crate::store::checkpoint::seed_agent_input(self, inputs)?,
                RunPhase::Host {
                    prepared: false, ..
                } => cp.pre_agent_execute(self, inputs)?,
                _ => {
                    // 未提交过的失败轮次没有可恢复的检查点，不能让其状态混入下次提交。
                    self.state.clear();
                    cp.pre_agent_execute(self, inputs)?;
                }
            }
        }
        Ok(())
    }

    /// Python `Session.post_run` (`session/agent.py:278`): close the stream
    /// (standalone sessions only - a team child leaves the stream to its team)
    /// then commit. After success, later calls skip both steps. The host
    /// must serialize calls to this method on the same session.
    ///
    /// # Errors
    /// A failed checkpoint commit can be retried.
    pub async fn post_run(&self) -> Result<(), BaseError> {
        let phase = *self.phase();
        if matches!(
            phase,
            RunPhase::Finished
                | RunPhase::Host {
                    committed: true,
                    ..
                }
        ) {
            return Ok(());
        }
        if self.close_stream_on_post_run && phase != RunPhase::Closed {
            self.close_stream().await;
        }
        self.commit()?;
        let mut current = self.phase();
        if let RunPhase::Host { committed, .. } = &mut *current {
            *committed = true;
        } else {
            *current = RunPhase::Finished;
        }
        Ok(())
    }

    /// Python `Session.commit` (`session/agent.py:287`): run the
    /// checkpointer's `post_agent_execute` hook **without** closing the stream.
    ///
    /// Synchronous here because the Rust `Checkpointer` hooks are sync methods
    /// (the async ones on the trait are `save` / `recover` / `release`).
    pub fn commit(&self) -> Result<(), BaseError> {
        match &self.checkpointer {
            Some(cp) => cp.post_agent_execute(self),
            None => Ok(()),
        }
    }

    /// Python `Session.close_stream` (`session/agent.py:267`): end the stream
    /// so a consumer's iterator unblocks with END_FRAME.
    ///
    /// A shared-stream session closes the **shared** emitter - the same object
    /// the team holds, since team and children share one manager. A standalone
    /// session has no emitter object (its channel is a bare `mpsc` pair), so
    /// the END_FRAME sentinel is pushed straight into `stream_tx`; consumers
    /// (`StreamWriterManager::collect_stream_output` / `StreamIterator`) stop
    /// on the same `type_ == "end_frame"` marker either way.
    ///
    /// Python also unregisters the `{session_id}write_stream` callback event;
    /// this port never registers it, so there is nothing to undo.
    pub async fn close_stream(&self) {
        match &self.shared_stream {
            Some(mgr) => mgr.get_stream_emitter().close().await,
            None => {
                let _ = self
                    .stream_tx
                    .send(OutputSchema::new(
                        "end_frame",
                        0,
                        serde_json::json!(END_FRAME),
                    ))
                    .await;
            }
        }
        // 只结束托管轮次。普通宿主关闭流不改变会话的准备和提交状态。
        let mut phase = self.phase();
        if *phase == RunPhase::Managed {
            *phase = RunPhase::Closed;
        }
    }

    /// Take the stream receiver (can only be called once).
    pub fn take_stream_rx(&mut self) -> Option<mpsc::Receiver<OutputSchema>> {
        self.stream_rx.lock().unwrap().take()
    }

    /// Get a clone of the stream sender for external use.
    pub fn stream_sender(&self) -> mpsc::Sender<OutputSchema> {
        self.stream_tx.clone()
    }

    pub fn get_state(&self, key: &str) -> Option<serde_json::Value> {
        self.state.get_global(key)
    }

    pub fn dump_state(&self) -> HashMap<String, serde_json::Value> {
        self.state.dump()
    }

    /// A shared handle on this session's state map, for readers that outlive
    /// the session value itself (see the `state` field doc). Crate-internal:
    /// the public surface keeps going through `get_state` / `SessionApi`.
    pub(crate) fn state_handle(&self) -> Arc<SessionState> {
        Arc::clone(&self.state)
    }
}

/// `Session` implements the tools layer's narrow session channel (the
/// session→tools direction keeps `tools` free of any `session` dependency).
/// Tools that need session-scoped interaction receive it as
/// `&dyn ToolSessionChannel`; everything else never sees the session.
#[async_trait::async_trait]
impl crate::tools::ToolSessionChannel for Session {
    fn channel_agent_id(&self) -> Option<&str> {
        self.agent_id()
    }
    fn channel_session_id(&self) -> &str {
        self.get_session_id()
    }

    async fn emit_stream_chunk(
        &self,
        chunk_type: &str,
        index: u32,
        payload: Value,
    ) -> Result<(), String> {
        self.write_stream(OutputSchema::new(chunk_type, index, payload))
            .await
    }
}

/// `Session` implements [`SessionApi`] (the Java `Session` interface port) so
/// it can be used through `&dyn SessionApi` / `Arc<dyn SessionApi>` by the
/// session subsystem (context holder, callbacks, tracers, checkpointers).
///
/// `write_stream` keeps the trait's default no-op here - the concrete streaming
/// path is the inherent async `write_stream(OutputSchema)` used by react_agent;
/// wiring the trait to it lands in Commit 2 (stream parity).
impl SessionApi for Session {
    fn get_session_id(&self) -> &str {
        &self.session_id
    }

    fn get_state(&self, key: &str) -> Option<serde_json::Value> {
        self.state.get_global(key)
    }

    fn update_state(&self, state: &HashMap<String, serde_json::Value>) -> Result<(), BaseError> {
        self.state.update_global(state);
        Ok(())
    }

    fn set_current_operator_id(&self, operator_id: Option<&str>) {
        if let Ok(mut m) = self.current_operator_id.lock() {
            *m = operator_id.map(|s| s.to_string());
        }
    }

    fn get_current_operator_id(&self) -> Option<String> {
        self.current_operator_id.lock().ok().and_then(|m| m.clone())
    }
}

/// Create a new agent session.
pub fn create_agent_session(session_id: Option<&str>, agent_id: Option<&str>) -> Session {
    match agent_id {
        Some(id) => Session::with_agent(session_id, id),
        None => Session::new(session_id),
    }
}

/// A **root workflow session** — the `session` argument of
/// [`Workflow::invoke`](crate::workflow::Workflow::invoke) /
/// [`Workflow::stream`](crate::workflow::Workflow::stream) for callers outside
/// this crate (capi / jni / napi / py).
///
/// Python's equivalent is the carrier object `create_workflow_session()`
/// (`session/workflow.py:50`), which the port does not model (see the module
/// divergences in `workflow/engine.rs`): the invoke paths only ever read
/// `session_id()`, `config()` and `state()` off it, so a bare
/// [`WorkflowSession`](crate::session::internal::WorkflowSession) with no parent
/// carries the whole surface. `None` leaves the id to `WorkflowSession::new`
/// (a fresh UUID); the config it hands out is a fresh [`Config`], which is what
/// seeding `_execute_timeout` and friends through
/// [`Config`](crate::session::Config) needs.
///
/// The return type is `Arc<dyn BaseSession>` even though [`BaseSession`] stays
/// crate-private: naming the trait is not part of the consumer contract, and
/// the value is created and consumed in one expression on the caller's side.
pub fn create_workflow_session(session_id: Option<&str>) -> Arc<dyn BaseSession> {
    Arc::new(WorkflowSession::new(None, None, session_id, None, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::exception::{build_error, StatusCode};
    use crate::store::checkpoint::SessionSnapshot;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn session_new_auto_id() {
        let session = Session::new(None);
        assert!(!session.get_session_id().is_empty());
    }

    #[test]
    fn session_new_auto_picks_global_default() {
        let session = Session::new(Some("cp-auto-test"));
        assert!(session.checkpointer().is_some());
    }

    #[test]
    fn session_new_custom_id() {
        let session = Session::new(Some("my-session"));
        assert_eq!(session.get_session_id(), "my-session");
    }

    #[test]
    fn session_with_agent() {
        let session = Session::with_agent(Some("s1"), "agent-1");
        assert_eq!(session.get_session_id(), "s1");
        assert_eq!(session.agent_id(), Some("agent-1"));
    }

    #[test]
    fn create_agent_session_no_agent() {
        let session = create_agent_session(Some("s2"), None);
        assert_eq!(session.get_session_id(), "s2");
        assert!(session.agent_id().is_none());
    }

    #[test]
    fn create_workflow_session_carries_id_config_state() {
        // `None` -> a fresh UUID (the `WorkflowSession::new` fallback), and two
        // roots never collide.
        let root = create_workflow_session(None);
        let other = create_workflow_session(None);
        assert!(!root.session_id().is_empty());
        assert_ne!(root.session_id(), other.session_id());

        // An explicit id round-trips, and the three accessors the workflow
        // invoke paths read (`session_id()` / `config()` / `state()` -
        // `workflow/engine.rs:139`) are all reachable off the trait object.
        let named = create_workflow_session(Some("wf-root"));
        assert_eq!(named.session_id(), "wf-root");
        // Fresh `Config`, so nothing has registered a workflow config yet.
        assert!(named.config().get_workflow_config("wf-root").is_none());
        // Fresh state: a root session has no committed inputs/outputs.
        assert!(named.state().get_outputs(None).is_none());
        assert!(named.parent().is_none());

        // The state is a real workflow state - seeding inputs commits, and the
        // root of *another* session stays untouched (no shared parents here).
        let mut inputs = Map::new();
        inputs.insert("k".to_string(), serde_json::json!(1));
        named.state().commit_user_inputs(inputs);
        assert!(other.state().get_outputs(None).is_none());
    }

    #[tokio::test]
    async fn session_write_stream() {
        let session = Session::new(None);
        let schema = crate::session::stream::OutputSchema::answer("hello");
        let result = session.write_stream(schema).await;
        assert!(result.is_ok());
    }

    #[test]
    fn session_take_stream_rx_once() {
        let mut session = Session::new(None);
        let rx = session.take_stream_rx();
        assert!(rx.is_some());
        let rx2 = session.take_stream_rx();
        assert!(rx2.is_none());
    }

    #[tokio::test]
    async fn first_managed_turn_preserves_prepared_state_and_seeds_current_input() {
        let mut session = Session::new(None);
        session.set_checkpointer(Some(crate::store::checkpoint::default_inmemory()));
        session.pre_run(None).await.unwrap();
        session.commit().unwrap();
        SessionApi::update_state(
            &session,
            &HashMap::from([("staged".into(), Value::Bool(true))]),
        )
        .unwrap();
        session.begin_turn(Some(&Value::from("current"))).unwrap();
        assert_eq!(session.get_state("staged"), Some(Value::Bool(true)));
        assert_eq!(
            session.get_state("__interactive_input__"),
            Some(serde_json::json!(["current"]))
        );
    }

    #[tokio::test]
    async fn host_lifecycle_does_not_restart_after_post_or_close() {
        let mut session = Session::new(None);
        let cp = crate::store::checkpoint::default_inmemory();
        session.set_checkpointer(Some(cp.clone()));
        let mut receiver = session.take_stream_rx().unwrap();
        session.pre_run(Some("accepted".into())).await.unwrap();
        session.pre_run(Some("duplicate".into())).await.unwrap();
        session.close_stream().await;
        assert_eq!(receiver.try_recv().unwrap().type_, "end_frame");
        session.pre_run(Some("after close".into())).await.unwrap();
        session.post_run().await.unwrap();
        assert_eq!(receiver.try_recv().unwrap().type_, "end_frame");

        SessionApi::update_state(
            &session,
            &HashMap::from([("pending".into(), Value::Bool(true))]),
        )
        .unwrap();
        session.pre_run(Some("rejected".into())).await.unwrap();
        assert_eq!(session.get_state("pending"), Some(Value::Bool(true)));
        assert_eq!(
            session.get_state("__interactive_input__"),
            Some(serde_json::json!(["accepted"]))
        );
        session.post_run().await.unwrap();
        assert!(receiver.try_recv().is_err());
        let mut restored = Session::new(Some(session.get_session_id()));
        restored.set_checkpointer(Some(cp));
        restored.pre_run(None).await.unwrap();
        assert_eq!(restored.get_state("pending"), None);
    }

    #[derive(Default)]
    struct HookCheckpointer {
        fail_first: bool,
        preparations: AtomicUsize,
        commits: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl Checkpointer for HookCheckpointer {
        async fn save(&self, _: &str, _: &SessionSnapshot) -> Result<(), BaseError> {
            Ok(())
        }

        async fn recover(&self, _: &str) -> Result<Option<SessionSnapshot>, BaseError> {
            Ok(None)
        }

        async fn clear(&self, _: &str) -> Result<(), BaseError> {
            Ok(())
        }

        fn pre_agent_execute(
            &self,
            _: &dyn CheckpointSession,
            _: Option<&Value>,
        ) -> Result<(), BaseError> {
            if self.preparations.fetch_add(1, Ordering::SeqCst) == 0 && self.fail_first {
                return Err(build_error(StatusCode::SessionError, "recovery failed"));
            }
            Ok(())
        }

        fn post_agent_execute(&self, _: &dyn CheckpointSession) -> Result<(), BaseError> {
            if self.commits.fetch_add(1, Ordering::SeqCst) == 0 && self.fail_first {
                return Err(build_error(StatusCode::SessionError, "commit failed"));
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn waiting_post_run_preserves_preparation() {
        let mut session = Session::new(None);
        session.set_checkpointer(Some(crate::store::checkpoint::default_inmemory()));
        let mut receiver = session.take_stream_rx().unwrap();
        // 在提交等待结束帧期间完成准备，阶段更新应保留这次准备的结果。
        let sender = session.stream_sender();
        let permits = sender.reserve_many(sender.max_capacity()).await.unwrap();
        let mut commit = std::pin::pin!(session.post_run());
        assert!(futures::poll!(&mut commit).is_pending());
        session.pre_run(Some("accepted".into())).await.unwrap();
        drop(permits);
        commit.await.unwrap();
        session.pre_run(Some("ignored".into())).await.unwrap();
        assert_eq!(
            session.get_state("__interactive_input__"),
            Some(serde_json::json!(["accepted"]))
        );
        assert_eq!(receiver.try_recv().unwrap().type_, "end_frame");
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn failed_hooks_are_retryable_and_managed_stream_closes_once() {
        let cp = Arc::new(HookCheckpointer {
            fail_first: true,
            ..Default::default()
        });
        let mut session = Session::new(None);
        session.set_checkpointer(Some(cp.clone()));
        let mut receiver = session.take_stream_rx().unwrap();
        assert!(session.pre_run(None).await.is_err());
        session.pre_run(None).await.unwrap();
        session.begin_turn(None).unwrap();
        assert!(session.post_run().await.is_err());
        session.post_run().await.unwrap();
        session.post_run().await.unwrap();
        assert_eq!(cp.preparations.load(Ordering::SeqCst), 2);
        assert_eq!(cp.commits.load(Ordering::SeqCst), 2);
        assert_eq!(receiver.try_recv().unwrap().type_, "end_frame");
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn host_can_resume_after_a_cancelled_managed_turn() {
        let mut session = Session::new(None);
        session.set_checkpointer(Some(crate::store::checkpoint::default_inmemory()));
        session.begin_turn(Some(&Value::from("cancelled"))).unwrap();
        SessionApi::update_state(
            &session,
            &HashMap::from([("pending".into(), Value::Bool(true))]),
        )
        .unwrap();
        session.close_stream().await;
        session.pre_run(Some("accepted".into())).await.unwrap();
        assert_eq!(session.get_state("pending"), None);
        assert_eq!(
            session.get_state("__interactive_input__"),
            Some(serde_json::json!(["accepted"]))
        );
        session.post_run().await.unwrap();
    }

    #[tokio::test]
    async fn managed_turns_recover_only_committed_state_and_close_each_stream_once() {
        let mut session = Session::new(None);
        let checkpointer = crate::store::checkpoint::default_inmemory();
        session.set_checkpointer(Some(checkpointer.clone()));
        let mut receiver = session.take_stream_rx().unwrap();

        session
            .begin_turn(Some(&serde_json::json!("rejected")))
            .unwrap();
        SessionApi::update_state(
            &session,
            &HashMap::from([("pending".into(), Value::Bool(true))]),
        )
        .unwrap();
        session.close_stream().await;
        assert_eq!(receiver.try_recv().unwrap().type_, "end_frame");
        for query in ["one", "two"] {
            let input = serde_json::json!({"query": query});
            session.begin_turn(Some(&input)).unwrap();
            assert!(session.get_state("pending").is_none());
            assert_eq!(
                session.get_state("__interactive_input__"),
                Some(serde_json::json!([input]))
            );
            SessionApi::update_state(
                &session,
                &HashMap::from([("last".into(), Value::from(query))]),
            )
            .unwrap();
            session.post_run().await.unwrap();
            session.post_run().await.unwrap();
            assert_eq!(receiver.try_recv().unwrap().type_, "end_frame");
            assert!(receiver.try_recv().is_err());
            let mut restored = Session::new(Some(session.get_session_id()));
            restored.set_checkpointer(Some(checkpointer.clone()));
            restored.pre_run(None).await.unwrap();
            assert_eq!(restored.get_state("last"), Some(Value::from(query)));
        }
    }

    #[test]
    fn session_state() {
        let session = Session::new(None);
        SessionApi::update_state(
            &session,
            &HashMap::from([("key".to_string(), serde_json::json!("value"))]),
        )
        .unwrap();
        assert_eq!(
            session.get_state("key").unwrap(),
            serde_json::json!("value")
        );
    }

    #[test]
    fn session_impls_session_api() {
        let session = Session::new(Some("api-1"));
        let api: &dyn SessionApi = &session;
        assert_eq!(api.get_session_id(), "api-1");
        // Trait-dispatched update_state takes &self (interior mutability).
        let mut upd = HashMap::new();
        upd.insert("k".to_string(), serde_json::json!(1));
        api.update_state(&upd).unwrap();
        assert_eq!(api.get_state("k"), Some(serde_json::json!(1)));
    }

    #[test]
    fn session_current_operator_id_via_trait() {
        let session = Session::new(None);
        let api: &dyn SessionApi = &session;
        assert!(api.get_current_operator_id().is_none());
        api.set_current_operator_id(Some("op-1"));
        assert_eq!(api.get_current_operator_id(), Some("op-1".to_string()));
        api.set_current_operator_id(None);
        assert!(api.get_current_operator_id().is_none());
    }

    #[test]
    fn session_is_send_sync() {
        // Session must be Send + Sync so Arc<dyn SessionApi> can cross awaits.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Session>();
    }
}
