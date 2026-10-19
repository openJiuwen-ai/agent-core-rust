//! Agent-**team** session — the `TeamSession` facade.
//!
//! Mirrors Python `openjiuwen.core.session.agent_team.Session`: the team
//! counterpart of the single-agent session. It differs from a plain session in
//! exactly two places —
//!
//! 1. its global state is stored under the `agent-team` KV namespace and keyed
//!    by **team id**, not session id (`CheckpointSession::team_id`), which is
//!    what the M05 `pre`/`post_agent_team_execute` hooks were added for; and
//! 2. `create_agent_session` hands out **child** sessions that publish into the
//!    team's own stream writer manager with `source_agent_id` /
//!    `source_team_id` tags attached, so one consumer sees the whole team.
//!
//! Deliberately **not** ported from the Python class (see the multi_agent
//! plan's §8.1 implementation-period revision):
//!
//! - KVC (`get_cache_identity` / `prepare_kvc` / `suspend_kvc` /
//!   `release_kvc` / `set_team_cache_scope` / `get_kv_cache_runtime`) — the
//!   Rust session line carries no `KVCacheRuntimeProtocol`; the whole KV-cache
//!   subsystem lives outside this port.
//! - `trace_id` — the Rust [`Tracer`](crate::session::tracer::Tracer) has no
//!   id parameter (`Tracer::new()` takes no arguments).
//! - the `AGENT_SESSION_CREATED` callback on `pre_run` — Rust's callback
//!   manager is per-agent, not per-session (same note as
//!   [`Session::pre_run`](crate::session::session::Session::pre_run)).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::common::exception::BaseError;
use crate::session::config::Config;
use crate::session::session::{Session, SessionOptions};
use crate::session::state::SessionState;
use crate::session::state_traits::{RecoverableState, State};
use crate::session::stream::{normalize_output_stream, tag_output_schema, tag_payload};
use crate::session::stream_emitter::{StreamIterator, StreamWriterManager};
use crate::store::checkpoint::{get_default_checkpointer, CheckpointSession, SharedCheckpointer};

/// Python `create_agent_team_session`'s default `team_id`
/// (`session/agent_team.py:214`).
pub const DEFAULT_TEAM_ID: &str = "agent_team";

/// The card id Python falls back to when `create_agent_session` is called
/// without an id (`AgentCard(id=agent_id or "team_agent")`,
/// `session/agent_team.py:164`).
pub const DEFAULT_TEAM_AGENT_ID: &str = "team_agent";

/// Tag keys written into outgoing frames. Wire-visible, so spelled once here.
const SOURCE_TEAM_ID: &str = "source_team_id";
const SOURCE_AGENT_ID: &str = "source_agent_id";
const SOURCE_MEMBER_NAME: &str = "source_member_name";

/// Agent-team session (Python `session/agent_team.py::Session`).
///
/// Owns the team's `Config` + global state, one [`StreamWriterManager`] shared
/// with every child session it hands out, and the checkpointer whose
/// `pre`/`post_agent_team_execute` hooks persist that state under the
/// `agent-team` namespace.
pub struct TeamSession {
    session_id: String,
    team_id: String,
    config: Config,
    state: SessionState,
    stream_writer_manager: Arc<StreamWriterManager>,
    checkpointer: SharedCheckpointer,
    /// Python `_source_metadata_enabled`: when `false`, neither the team nor
    /// its children tag outgoing frames at all.
    source_metadata_enabled: bool,
    /// Python `_pre_run_done` / `_post_run_done` (see [`Session`]).
    pre_run_done: AtomicBool,
    post_run_done: AtomicBool,
}

impl TeamSession {
    /// Build a team session. Argument order follows
    /// [`create_agent_team_session`] (which is the entry point callers use).
    pub fn new(
        session_id: Option<&str>,
        envs: Option<&HashMap<String, Value>>,
        team_id: Option<&str>,
        source_metadata_enabled: bool,
    ) -> Self {
        let id = session_id
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let config = Config::new();
        if let Some(envs) = envs {
            config.set_envs(envs);
        }
        Self {
            session_id: id,
            team_id: team_id.unwrap_or(DEFAULT_TEAM_ID).to_string(),
            config,
            state: SessionState::new(),
            stream_writer_manager: Arc::new(StreamWriterManager::default_manager()),
            checkpointer: get_default_checkpointer(),
            source_metadata_enabled,
            pre_run_done: AtomicBool::new(false),
            post_run_done: AtomicBool::new(false),
        }
    }

    pub fn get_session_id(&self) -> &str {
        &self.session_id
    }

    pub fn get_team_id(&self) -> &str {
        &self.team_id
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Python `get_env(key, default)`.
    pub fn get_env(&self, key: &str) -> Option<Value> {
        self.config.get_env(key)
    }

    /// Python `get_envs()`.
    pub fn get_envs(&self) -> HashMap<String, Value> {
        self.config.get_envs()
    }

    pub fn source_metadata_enabled(&self) -> bool {
        self.source_metadata_enabled
    }

    /// Python `set_source_metadata_enabled`. Takes `&mut self` where Python
    /// mutates a field: unlike the run flags this is a configuration knob, and
    /// the Rust surface keeps it on the same side of the `&self`/`&mut self`
    /// line as the other accessors.
    pub fn set_source_metadata_enabled(&mut self, enabled: bool) {
        self.source_metadata_enabled = enabled;
    }

    /// Python `update_state` -> `state().update_global(data)`. Rust's
    /// [`SessionState`] is global-only, so this is the whole of it.
    pub fn update_state(&self, data: &HashMap<String, Value>) {
        self.state.update_global(data);
    }

    /// Python `get_state(key=None)` -> `state().get_global(key)`.
    pub fn get_state(&self, key: &str) -> Option<Value> {
        self.state.get_global(key)
    }

    /// Python `dump_state()` -> `state().dump()`.
    pub fn dump_state(&self) -> HashMap<String, Value> {
        self.state.dump()
    }

    /// The manager the team and all of its children publish into.
    pub fn stream_writer_manager(&self) -> &Arc<StreamWriterManager> {
        &self.stream_writer_manager
    }

    /// Python `create_agent_session` (`session/agent_team.py:157`): build a
    /// **child** session sharing this team's stream, tagged with
    /// `source_agent_id` / `source_team_id`.
    ///
    /// The default path shares the stream writer, matching Python's
    /// `share_stream_writer=True`.
    pub fn create_agent_session(&self, agent_id: Option<&str>) -> Session {
        self.create_agent_session_with(agent_id, true, None)
    }

    /// Full form of [`Self::create_agent_session`]: `share_stream_writer`
    /// picks between the team's manager and the child's private channel, and
    /// `member_name` adds the `source_member_name` tag Python writes when a
    /// caller names the member.
    pub fn create_agent_session_with(
        &self,
        agent_id: Option<&str>,
        share_stream_writer: bool,
        member_name: Option<&str>,
    ) -> Session {
        let card_id = agent_id.unwrap_or(DEFAULT_TEAM_AGENT_ID);
        let source_metadata = if self.source_metadata_enabled {
            let mut m = Map::new();
            m.insert(
                SOURCE_AGENT_ID.to_string(),
                Value::String(card_id.to_string()),
            );
            m.insert(
                SOURCE_TEAM_ID.to_string(),
                Value::String(self.team_id.clone()),
            );
            if let Some(name) = member_name {
                m.insert(
                    SOURCE_MEMBER_NAME.to_string(),
                    Value::String(name.to_string()),
                );
            }
            m
        } else {
            Map::new()
        };
        let options = SessionOptions {
            envs: Some(self.get_envs()),
            shared_stream: if share_stream_writer {
                Some(self.stream_writer_manager.clone())
            } else {
                None
            },
            // Python passes `close_stream_on_post_run=False`: the team, not the
            // child, owns when the stream ends.
            close_stream_on_post_run: false,
            source_metadata,
        };
        Session::new_with_options(Some(&self.session_id), agent_id, options)
    }

    /// Python `_tag_stream_payload` for a team: only `source_team_id` is added
    /// (a team has no agent id of its own, `session/agent_team.py:190`).
    fn tagged_metadata(&self) -> Map<String, Value> {
        let mut m = Map::new();
        if self.source_metadata_enabled {
            m.insert(
                SOURCE_TEAM_ID.to_string(),
                Value::String(self.team_id.clone()),
            );
        }
        m
    }

    /// Python `Session.write_stream(data)`: tag, normalize, write to the
    /// output writer.
    pub async fn write_stream(&self, data: Value) -> Result<(), String> {
        let tagged = tag_payload(data, &self.tagged_metadata());
        self.write_schema(normalize_output_stream(tagged)).await
    }

    /// `write_stream` for a caller that already holds an [`OutputSchema`]
    /// (Python's `OutputSchema` branch, `session/agent_team.py:192`).
    pub async fn write_stream_schema(
        &self,
        schema: crate::session::stream::OutputSchema,
    ) -> Result<(), String> {
        self.write_schema(tag_output_schema(schema, &self.tagged_metadata()))
            .await
    }

    /// Python `write_custom_stream(data)`: tag, then the custom writer (no
    /// normalization).
    pub async fn write_custom_stream(&self, data: Value) -> Result<(), String> {
        let tagged = tag_payload(data, &self.tagged_metadata());
        match self.stream_writer_manager.get_custom_writer() {
            Some(w) => w.write_value(tagged).await.map_err(|e| e.to_string()),
            None => Err("no custom stream writer registered".to_string()),
        }
    }

    async fn write_schema(
        &self,
        schema: crate::session::stream::OutputSchema,
    ) -> Result<(), String> {
        match self.stream_writer_manager.get_output_writer() {
            Some(w) => w.write(schema).await.map_err(|e| e.to_string()),
            None => Err("no output stream writer registered".to_string()),
        }
    }

    /// Python `stream_iterator()`: take the shared stream's consumer end.
    /// Single-consumer — the receiver moves out of the manager.
    pub fn stream_iterator(&self) -> StreamIterator {
        self.stream_writer_manager.stream_iterator()
    }

    /// Python `close_stream()`.
    pub async fn close_stream(&self) {
        self.stream_writer_manager
            .get_stream_emitter()
            .close()
            .await;
    }

    /// Python `pre_run(inputs=...)`: run the checkpointer's
    /// `pre_agent_team_execute` hook (recover the team's global state + seed
    /// `INTERACTIVE_INPUT`). Idempotent; the flag is set only on success.
    pub async fn pre_run(&self, inputs: Option<Value>) -> Result<(), BaseError> {
        if self.pre_run_done.load(Ordering::Acquire) {
            return Ok(());
        }
        self.checkpointer
            .pre_agent_team_execute(self, inputs.as_ref())?;
        self.pre_run_done.store(true, Ordering::Release);
        Ok(())
    }

    /// Python `post_run()`: close the stream, then commit. Idempotent.
    pub async fn post_run(&self) -> Result<(), BaseError> {
        if self.post_run_done.load(Ordering::Acquire) {
            return Ok(());
        }
        self.close_stream().await;
        self.commit()?;
        self.post_run_done.store(true, Ordering::Release);
        Ok(())
    }

    /// Python `commit()`: run `post_agent_team_execute` without closing the
    /// stream.
    pub fn commit(&self) -> Result<(), BaseError> {
        self.checkpointer.post_agent_team_execute(self)
    }

    /// Python `flush_checkpoint()` — an alias for [`Self::commit`] in the
    /// Python class; kept so the surface matches.
    pub fn flush_checkpoint(&self) -> Result<(), BaseError> {
        self.commit()
    }
}

/// `TeamSession` adapts to the checkpointer's session view. The only override
/// beyond the plain [`Session`] trio is [`CheckpointSession::team_id`], which
/// keys the `agent-team` KV namespace by team id rather than session id.
impl CheckpointSession for TeamSession {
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

    fn team_id(&self) -> &str {
        &self.team_id
    }
}

/// Create an agent-team session (Python `create_agent_team_session`,
/// `session/agent_team.py:211`). Argument order follows the Python signature
/// (`session_id`, `envs`, `team_id`, `source_metadata_enabled`); the trailing
/// Python-only keyword args (`kv_cache_runtime`, `trace_id`) have no Rust
/// counterpart - see the module note.
pub fn create_agent_team_session(
    session_id: Option<&str>,
    envs: Option<&HashMap<String, Value>>,
    team_id: Option<&str>,
    source_metadata_enabled: bool,
) -> TeamSession {
    TeamSession::new(session_id, envs, team_id, source_metadata_enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Port of `tests/unit_tests/multi_agent/team/test_team_runner_session.py::`
    /// `test_team_session_forwards_child_stream_output_with_source_tags`.
    ///
    /// The Python fixture swaps in an isolated checkpointer; here the
    /// process-default checkpointer is used with a unique session id per test -
    /// every store channel is keyed by session id, so that is the isolation
    /// that matters. The `pre_run` / `post_run` calls are kept because they are
    /// what drives the M05 team hooks (`pre`/`post_agent_team_execute`) on a
    /// real `TeamSession`.
    ///
    /// `test_runneder_run_agent_team_recovers_team_and_child_state`, the other
    /// case in that file, needs `Runner::run_agent_team` + `BaseTeam` +
    /// `runtime.send` and lands with M21.
    #[tokio::test]
    async fn team_session_forwards_child_stream_output_with_source_tags() {
        let session_id = format!("stream_{}", Uuid::new_v4().simple());
        let team_session =
            create_agent_team_session(Some(&session_id), None, Some("stream_team"), true);
        team_session
            .pre_run(Some(json!({"query": "hello"})))
            .await
            .expect("team pre_run");

        let child = team_session.create_agent_session(Some("worker_a"));
        child
            .pre_run(Some(json!({"payload": "child"})))
            .await
            .expect("child pre_run");
        child
            .write_stream_payload(json!({"kind": "agent"}))
            .await
            .expect("child write_stream");
        child.post_run().await.expect("child post_run");

        team_session
            .write_stream(json!({"kind": "team"}))
            .await
            .expect("team write_stream");
        team_session.post_run().await.expect("team post_run");

        let mut chunks = Vec::new();
        let mut it = team_session.stream_iterator();
        while let Some(frame) = it.next().await.expect("stream frame") {
            chunks.push(frame);
        }

        assert!(
            chunks.iter().any(|c| {
                c.payload.get("source_agent_id") == Some(&json!("worker_a"))
                    && c.payload.get("source_team_id") == Some(&json!("stream_team"))
            }),
            "expected a child frame tagged with both source ids, got {chunks:?}"
        );
        assert!(
            chunks.iter().any(|c| {
                c.payload.get("kind") == Some(&json!("team"))
                    && c.payload.get("source_team_id") == Some(&json!("stream_team"))
            }),
            "expected a team frame tagged with the team id, got {chunks:?}"
        );
    }
}
