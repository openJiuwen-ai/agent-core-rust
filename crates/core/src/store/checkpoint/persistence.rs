//! PersistenceCheckpointer - `BaseKVStore`-backed checkpointer.
//!
//! Mirrors Java `com.openjiuwen.core.session.checkpointer.PersistenceCheckpointer`.
//! Delegates to four inner storages:
//! - [`PersistenceAgentStorage`] - agent state map (Java `PersistenceAgentStorage`).
//! - [`PersistenceAgentTeamStorage`] - agent **team** global state map (Python
//!   `AgentTeamStorage`, M05; keyed by `session.team_id()`).
//! - [`PersistenceWorkflowStorage`] - workflow state map + pending updates
//!   (Java `PersistenceWorkflowStorage`).
//! - [`PersistenceGraphStore`] - graph checkpoint state (Java `PersistenceGraphStore`).
//!
//! ## Encoding
//! Java stores state maps / graph state as Java-serialized objects and tags
//! each blob with a `*_dump_type` marker (`"java_serialized"`). Rust has no
//! Java serialization; blobs are stored as JSON strings (`RedisValue::String`)
//! and tagged `"rust_serialized"`. The dump-type marker is written for parity
//! and `is_exists` checks (both keys present), but recovery parses the blob
//! JSON directly - it does not gate on the marker, so a rust-written blob is
//! recoverable regardless of the marker value.
//!
//! ## Deferrals
//! `processInteractiveInputs` (the per-node queue fan-out on the *agent*
//! side) is not ported. The workflow side is complete: the state pair and the
//! pending-commit updates pair both round-trip, and a resumed
//! `InteractiveInput` is routed back into the session's state through the
//! [`CheckpointSession::seed_interactive_inputs`] seam (C42) - which is where
//! the per-node queue fan-out lives, on the workflow session types rather than
//! in this storage layer.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Map, Value};

use super::{
    build_key_with_namespace, CheckpointSession, Checkpointer, CheckpointerProvider, GraphStore,
    SessionSnapshot, SharedCheckpointer, Storage, WorkflowSnapshot, SESSION_NAMESPACE_AGENT,
    SESSION_NAMESPACE_AGENT_TEAM, SESSION_NAMESPACE_WORKFLOW, TASK_STATUS_INTERRUPT,
    TYPE_PERSISTENCE, WORKFLOW_NAMESPACE_GRAPH,
};
use crate::common::constants::INTERACTIVE_INPUT;
use crate::common::exception::{build_error, build_error_with_kv, BaseError, StatusCode};
#[cfg(feature = "store-sqlite")]
use crate::store::kv::SqliteKVStore;
use crate::store::kv::{BaseKVStore, RedisValue, StoreError};

// ---- dump-type marker + blob-name constants (Java parity) ----

/// Dump-type marker written alongside every blob (Java `"java_serialized"`;
/// Rust stores JSON, so the marker is `"rust_serialized"`).
const RUST_SERIALIZED: &str = "rust_serialized";

const AGENT_STATE_BLOBS: &str = "agent_state_blobs";
const AGENT_STATE_BLOBS_DUMP_TYPE: &str = "agent_state_blobs_dump_type";

const AGENT_TEAM_STATE_BLOBS: &str = "agent_team_state_blobs";
const AGENT_TEAM_STATE_BLOBS_DUMP_TYPE: &str = "agent_team_state_blobs_dump_type";

const WORKFLOW_STATE_BLOBS: &str = "workflow_state_blobs";
const WORKFLOW_STATE_BLOBS_DUMP_TYPE: &str = "workflow_state_blobs_dump_type";
const WORKFLOW_UPDATE_BLOBS: &str = "workflow_update_blobs";
const WORKFLOW_UPDATE_BLOBS_DUMP_TYPE: &str = "workflow_update_blobs_dump_type";

const GRAPH_DATA_TYPE: &str = "checkpoint_data_type";
const GRAPH_DATA_VALUE: &str = "checkpoint_data_value";

// ---- Rust-extension namespaces for the message-channel snapshots ----
// (Java's PersistenceCheckpointer has no message channel; these keys persist
// `SessionSnapshot`/`WorkflowSnapshot` JSON so the trait's save/recover/clear
// are functional. Both namespaces participate in session release.)
const SESSION_SNAPSHOT_NAMESPACE: &str = "session";
const SESSION_SNAPSHOT_ENTITY: &str = "snapshot";
const WORKFLOW_SNAPSHOT_NAMESPACE: &str = "workflow-snapshot";

/// Map a KV-store error to a `BaseError` (Java bubbles `RuntimeException` up
/// through the checkpointer; Rust converts at the SPI boundary).
fn map_store_err(e: StoreError) -> BaseError {
    build_error(StatusCode::SessionError, format!("kv store: {e}"))
}

fn field_namespace(field: &str) -> Option<&'static str> {
    match field {
        AGENT_STATE_BLOBS | AGENT_STATE_BLOBS_DUMP_TYPE => Some(SESSION_NAMESPACE_AGENT),
        AGENT_TEAM_STATE_BLOBS | AGENT_TEAM_STATE_BLOBS_DUMP_TYPE => {
            Some(SESSION_NAMESPACE_AGENT_TEAM)
        }
        WORKFLOW_STATE_BLOBS
        | WORKFLOW_STATE_BLOBS_DUMP_TYPE
        | WORKFLOW_UPDATE_BLOBS
        | WORKFLOW_UPDATE_BLOBS_DUMP_TYPE => Some(SESSION_NAMESPACE_WORKFLOW),
        GRAPH_DATA_TYPE | GRAPH_DATA_VALUE => Some(WORKFLOW_NAMESPACE_GRAPH),
        _ => None,
    }
}

// 旧键未转义冒号。枚举每个可能的切分点，包括共享冒号的相邻命名空间，
// 同时检查无尾字段的工作流快照。只有一种解释才可读写或清理。
fn legacy_owner(key: &str) -> Option<&str> {
    let (_, field) = key.rsplit_once(':')?;
    let namespace = field_namespace(field);
    let mut owners = key.match_indices(':').filter_map(|(index, _)| {
        let (ns, rest) = key[index + 1..].split_once(':')?;
        let valid = ns == WORKFLOW_SNAPSHOT_NAMESPACE
            || (ns == SESSION_SNAPSHOT_NAMESPACE && rest == SESSION_SNAPSHOT_ENTITY)
            || (Some(ns) == namespace && rest.contains(':'));
        valid.then_some(&key[..index])
    });
    let owner = owners.next()?;
    owners.next().is_none().then_some(owner)
}

// 逐字节编码保留图命名空间的前缀语义。新格式不含冒号，与所有旧键互斥。
fn encode_id(value: &str) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(value.len() * 2);
    for byte in value.bytes() {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 15) as usize] as char);
    }
    encoded
}

fn encoded_prefix(session_id: &str) -> String {
    format!("@ojcp2|{}|", encode_id(session_id))
}

fn checkpoint_key(session_id: &str, namespace: &str, entity_id: &str, suffixes: &[&str]) -> String {
    let legacy = build_key_with_namespace(session_id, namespace, entity_id, suffixes);
    if legacy_owner(&legacy) == Some(session_id) {
        return legacy;
    }
    format!(
        "{}{namespace}|{}|{}",
        encoded_prefix(session_id),
        encode_id(entity_id),
        suffixes.join("|")
    )
}

fn decode_id(hex: &str) -> Option<String> {
    if !hex.is_ascii() || hex.len() % 2 != 0 {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    String::from_utf8(bytes).ok()
}

// 共用 KV 时，只有能按当前写入规则重建的键才归本会话所有。
fn is_encoded_checkpoint(key: &str, prefix: &str, session_id: &str) -> bool {
    let Some((ns, parts)) = key
        .strip_prefix(prefix)
        .and_then(|tail| tail.split_once('|'))
    else {
        return false;
    };
    let Some((entity, field)) = parts.split_once('|') else {
        return false;
    };
    let Some(id) = decode_id(entity) else {
        return false;
    };
    let suffixes: &[&str] = match ns {
        SESSION_SNAPSHOT_NAMESPACE if id == SESSION_SNAPSHOT_ENTITY && field.is_empty() => &[],
        WORKFLOW_SNAPSHOT_NAMESPACE if field.is_empty() => &[],
        _ if Some(ns) == field_namespace(field) => std::slice::from_ref(&field),
        _ => return false,
    };
    checkpoint_key(session_id, ns, &id, suffixes) == key
}

// 前缀只用于缩小候选集。查询和删除使用相同的完整归属判断。
fn session_keys(
    kv: &dyn BaseKVStore,
    session_id: &str,
    graph_ns: Option<&str>,
) -> Result<Vec<String>, BaseError> {
    let mut legacy = format!("{session_id}:");
    let encoded = encoded_prefix(session_id);
    let mut versioned = encoded.clone();
    if let Some(ns) = graph_ns {
        legacy.push_str(&format!("{WORKFLOW_NAMESPACE_GRAPH}:{ns}"));
        versioned.push_str(&format!("{WORKFLOW_NAMESPACE_GRAPH}|{}", encode_id(ns)));
    }

    let mut keys = Vec::new();
    for key in kv
        .get_by_prefix(&legacy)
        .map_err(map_store_err)?
        .into_keys()
    {
        if legacy_owner(&key) != Some(session_id) {
            continue;
        }
        // 图前缀只能匹配命名空间，不能延伸到末尾的字段名。
        if graph_ns.is_some()
            && !key
                .rsplit_once(':')
                .is_some_and(|(stem, _)| stem.starts_with(&legacy))
        {
            continue;
        }
        keys.push(key);
    }
    let candidates = kv.get_by_prefix(&versioned).map_err(map_store_err)?;
    keys.extend(candidates.into_keys().filter(|key| {
        key.starts_with(&versioned) && is_encoded_checkpoint(key, &encoded, session_id)
    }));
    Ok(keys)
}

fn delete_session_keys(
    kv: &dyn BaseKVStore,
    session_id: &str,
    graph_ns: Option<&str>,
) -> Result<(), BaseError> {
    // SQLite 的 batch_delete 按键生成 SQL 占位符，限制单条语句的参数数量。
    const MAX_DELETE_KEYS: usize = 999;
    let keys = session_keys(kv, session_id, graph_ns)?;
    for chunk in keys.chunks(MAX_DELETE_KEYS) {
        let batch: Vec<_> = chunk.iter().map(String::as_str).collect();
        kv.batch_delete(&batch, None).map_err(map_store_err)?;
    }
    Ok(())
}

/// Serialize a state map to a JSON string for storage.
fn state_map_to_json(state: &Map<String, Value>) -> String {
    serde_json::to_string(state).unwrap_or_else(|_| "{}".to_string())
}

/// Parse a stored blob (`RedisValue::String` holding JSON) back into a state
/// map. Returns `None` for non-string / unparseable / null blobs.
fn parse_state_map(rv: &RedisValue) -> Option<Map<String, Value>> {
    let s = rv.as_str()?;
    if s.is_empty() {
        return None;
    }
    serde_json::from_str::<Map<String, Value>>(s).ok()
}

// ===========================================================================
// PersistenceAgentStorage (Java `PersistenceAgentStorage extends Storage`)
// ===========================================================================

/// Agent state storage backed by `BaseKVStore`. Keys:
/// `session_id:agent:agent_id:agent_state_blobs[_dump_type]`.
/// 对歧义标识符的处理与 [`PersistenceCheckpointer`] 一致。
pub struct PersistenceAgentStorage {
    kv: Arc<dyn BaseKVStore>,
}

impl PersistenceAgentStorage {
    pub fn new(kv: Arc<dyn BaseKVStore>) -> Self {
        Self { kv }
    }

    fn dump_key(session_id: &str, agent_id: &str) -> String {
        checkpoint_key(
            session_id,
            SESSION_NAMESPACE_AGENT,
            agent_id,
            &[AGENT_STATE_BLOBS_DUMP_TYPE],
        )
    }

    fn blob_key(session_id: &str, agent_id: &str) -> String {
        checkpoint_key(
            session_id,
            SESSION_NAMESPACE_AGENT,
            agent_id,
            &[AGENT_STATE_BLOBS],
        )
    }

    /// Save the agent state map (Java `save(session)`).
    pub fn save(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let agent_id = session.agent_id();
        let state = session.state_map();
        let pipeline = self.kv.pipeline().map_err(map_store_err)?;
        pipeline.set(
            Self::dump_key(session_id, agent_id),
            RedisValue::from_string(RUST_SERIALIZED),
        );
        pipeline.set(
            Self::blob_key(session_id, agent_id),
            RedisValue::from_string(state_map_to_json(&state)),
        );
        let _ = pipeline.execute();
        Ok(())
    }

    /// Recover the agent state map (Java `recover(session, inputs)` - inputs
    /// ignored for the agent channel).
    pub fn recover(
        &self,
        session: &dyn CheckpointSession,
        _inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let agent_id = session.agent_id();
        let pipeline = self.kv.pipeline().map_err(map_store_err)?;
        pipeline.get(Self::dump_key(session_id, agent_id));
        pipeline.get(Self::blob_key(session_id, agent_id));
        let results = pipeline.execute();
        if results.len() != 2 {
            return Ok(());
        }
        if let Some(map) = parse_state_map(&results[1]) {
            session.set_state_map(map);
        }
        Ok(())
    }

    /// Clear by `(agent_id, session_id)` (Java `clear(agentId, sessionId)`).
    pub fn clear(&self, agent_id: &str, session_id: &str) -> Result<(), BaseError> {
        self.kv
            .delete(&Self::dump_key(session_id, agent_id))
            .map_err(map_store_err)?;
        self.kv
            .delete(&Self::blob_key(session_id, agent_id))
            .map_err(map_store_err)?;
        Ok(())
    }

    /// Whether a checkpoint exists for `(session_id, agent_id)` (Java `isExists(session)`).
    pub fn is_exists(&self, session: &dyn CheckpointSession) -> Result<bool, BaseError> {
        let session_id = session.session_id();
        let agent_id = session.agent_id();
        Ok(self
            .kv
            .is_exists(&Self::dump_key(session_id, agent_id))
            .map_err(map_store_err)?
            && self
                .kv
                .is_exists(&Self::blob_key(session_id, agent_id))
                .map_err(map_store_err)?)
    }
}

impl Storage for PersistenceAgentStorage {
    fn save(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        PersistenceAgentStorage::save(self, session)
    }
    fn recover(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        PersistenceAgentStorage::recover(self, session, inputs)
    }
    /// No-op parity (Java `clear(String id)` - needs sessionId too; use
    /// [`PersistenceAgentStorage::clear`] with both ids).
    fn clear(&self, _id: &str) -> Result<(), BaseError> {
        Ok(())
    }
    fn is_exists(&self, session: &dyn CheckpointSession) -> Result<bool, BaseError> {
        PersistenceAgentStorage::is_exists(self, session)
    }
}

// ===========================================================================
// PersistenceAgentTeamStorage (Python `AgentTeamStorage extends
// BaseSingleStateStorage`)
// ===========================================================================

/// Agent **team** global state storage backed by `BaseKVStore`. Keys:
/// `session_id:agent-team:team_id:agent_team_state_blobs[_dump_type]`
/// (Python `checkpointer/persistence.py:307-326`).
///
/// Structurally the same single-blob layout as [`PersistenceAgentStorage`] -
/// only the entity id (`session.team_id()` instead of `agent_id()`), the KV
/// namespace (`agent-team`), and the blob names differ. Python's two
/// partition hooks (`_get_state_to_save` = `state().get_global(None)`,
/// `_restore_state` = `global_state.set_state(...)`) read/write the *global*
/// partition, which is the whole map for Rust's global-only `SessionState`
/// (`session/state.rs`), so both collapse onto `state_map()` /
/// `set_state_map()`.
/// 对歧义标识符的处理与 [`PersistenceCheckpointer`] 一致。
pub struct PersistenceAgentTeamStorage {
    kv: Arc<dyn BaseKVStore>,
}

impl PersistenceAgentTeamStorage {
    pub fn new(kv: Arc<dyn BaseKVStore>) -> Self {
        Self { kv }
    }

    fn dump_key(session_id: &str, team_id: &str) -> String {
        checkpoint_key(
            session_id,
            SESSION_NAMESPACE_AGENT_TEAM,
            team_id,
            &[AGENT_TEAM_STATE_BLOBS_DUMP_TYPE],
        )
    }

    fn blob_key(session_id: &str, team_id: &str) -> String {
        checkpoint_key(
            session_id,
            SESSION_NAMESPACE_AGENT_TEAM,
            team_id,
            &[AGENT_TEAM_STATE_BLOBS],
        )
    }

    /// Save the team's global state map (Python `AgentTeamStorage.save`).
    pub fn save(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let team_id = session.team_id();
        let state = session.state_map();
        let pipeline = self.kv.pipeline().map_err(map_store_err)?;
        pipeline.set(
            Self::dump_key(session_id, team_id),
            RedisValue::from_string(RUST_SERIALIZED),
        );
        pipeline.set(
            Self::blob_key(session_id, team_id),
            RedisValue::from_string(state_map_to_json(&state)),
        );
        let _ = pipeline.execute();
        Ok(())
    }

    /// Recover the team's global state map (Python `AgentTeamStorage.recover`;
    /// `inputs` is ignored - the base storage never reads it).
    pub fn recover(
        &self,
        session: &dyn CheckpointSession,
        _inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let team_id = session.team_id();
        let pipeline = self.kv.pipeline().map_err(map_store_err)?;
        pipeline.get(Self::dump_key(session_id, team_id));
        pipeline.get(Self::blob_key(session_id, team_id));
        let results = pipeline.execute();
        if results.len() != 2 {
            return Ok(());
        }
        if let Some(map) = parse_state_map(&results[1]) {
            session.set_state_map(map);
        }
        Ok(())
    }

    /// Clear by `(team_id, session_id)` (Python `clear(entity_id)` narrowed to
    /// the two ids the key needs, same as the agent storage's port).
    pub fn clear(&self, team_id: &str, session_id: &str) -> Result<(), BaseError> {
        self.kv
            .delete(&Self::dump_key(session_id, team_id))
            .map_err(map_store_err)?;
        self.kv
            .delete(&Self::blob_key(session_id, team_id))
            .map_err(map_store_err)?;
        Ok(())
    }

    /// Whether a checkpoint exists for `(session_id, team_id)`.
    pub fn is_exists(&self, session: &dyn CheckpointSession) -> Result<bool, BaseError> {
        let session_id = session.session_id();
        let team_id = session.team_id();
        Ok(self
            .kv
            .is_exists(&Self::dump_key(session_id, team_id))
            .map_err(map_store_err)?
            && self
                .kv
                .is_exists(&Self::blob_key(session_id, team_id))
                .map_err(map_store_err)?)
    }
}

impl Storage for PersistenceAgentTeamStorage {
    fn save(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        PersistenceAgentTeamStorage::save(self, session)
    }
    fn recover(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        PersistenceAgentTeamStorage::recover(self, session, inputs)
    }
    /// No-op parity - needs both ids; use
    /// [`PersistenceAgentTeamStorage::clear`] instead.
    fn clear(&self, _id: &str) -> Result<(), BaseError> {
        Ok(())
    }
    fn is_exists(&self, session: &dyn CheckpointSession) -> Result<bool, BaseError> {
        PersistenceAgentTeamStorage::is_exists(self, session)
    }
}

// ===========================================================================
// PersistenceWorkflowStorage (Java `PersistenceWorkflowStorage extends Storage`)
// ===========================================================================

/// Workflow state storage backed by `BaseKVStore`. Keys (4):
/// `session_id:workflow:workflow_id:workflow_state_blobs[_dump_type]` and
/// `...:workflow_update_blobs[_dump_type]`.
///
/// All four keys carry real payloads: the state pair always, the updates pair
/// whenever the session's state keeps pending-commit buffers (workflow-scoped
/// sessions - the same condition Python's falsy-blob check encodes).
/// 对歧义标识符的处理与 [`PersistenceCheckpointer`] 一致。
pub struct PersistenceWorkflowStorage {
    kv: Arc<dyn BaseKVStore>,
}

impl PersistenceWorkflowStorage {
    pub fn new(kv: Arc<dyn BaseKVStore>) -> Self {
        Self { kv }
    }

    fn state_dump_key(session_id: &str, workflow_id: &str) -> String {
        checkpoint_key(
            session_id,
            SESSION_NAMESPACE_WORKFLOW,
            workflow_id,
            &[WORKFLOW_STATE_BLOBS_DUMP_TYPE],
        )
    }
    fn state_blob_key(session_id: &str, workflow_id: &str) -> String {
        checkpoint_key(
            session_id,
            SESSION_NAMESPACE_WORKFLOW,
            workflow_id,
            &[WORKFLOW_STATE_BLOBS],
        )
    }
    fn updates_dump_key(session_id: &str, workflow_id: &str) -> String {
        checkpoint_key(
            session_id,
            SESSION_NAMESPACE_WORKFLOW,
            workflow_id,
            &[WORKFLOW_UPDATE_BLOBS_DUMP_TYPE],
        )
    }
    fn updates_blob_key(session_id: &str, workflow_id: &str) -> String {
        checkpoint_key(
            session_id,
            SESSION_NAMESPACE_WORKFLOW,
            workflow_id,
            &[WORKFLOW_UPDATE_BLOBS],
        )
    }

    /// Save the workflow state map + pending commit updates (Python
    /// `WorkflowStorage.save`, `checkpointer/inmemory.py:456-466`). The
    /// updates pair is skipped for a session whose state keeps no commit
    /// buffers (Python skips the falsy blob).
    pub fn save(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let workflow_id = session.workflow_id();
        let state = session.state_map();
        let updates = session.state_updates_map();
        let pipeline = self.kv.pipeline().map_err(map_store_err)?;
        pipeline.set(
            Self::state_dump_key(session_id, workflow_id),
            RedisValue::from_string(RUST_SERIALIZED),
        );
        pipeline.set(
            Self::state_blob_key(session_id, workflow_id),
            RedisValue::from_string(state_map_to_json(&state)),
        );
        if let Some(updates) = updates {
            pipeline.set(
                Self::updates_dump_key(session_id, workflow_id),
                RedisValue::from_string(RUST_SERIALIZED),
            );
            pipeline.set(
                Self::updates_blob_key(session_id, workflow_id),
                RedisValue::from_string(state_map_to_json(&updates)),
            );
        }
        let _ = pipeline.execute();
        Ok(())
    }

    /// Recover the workflow state map, route a resumed `InteractiveInput`
    /// back into state, then restore the pending commit updates (Python
    /// `WorkflowStorage.recover`, `checkpointer/inmemory.py:468-497` - the
    /// order matters: the routing commits, so the updates must be restored
    /// after it to survive).
    pub fn recover(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let workflow_id = session.workflow_id();
        let pipeline = self.kv.pipeline().map_err(map_store_err)?;
        pipeline.get(Self::state_dump_key(session_id, workflow_id));
        pipeline.get(Self::state_blob_key(session_id, workflow_id));
        pipeline.get(Self::updates_dump_key(session_id, workflow_id));
        pipeline.get(Self::updates_blob_key(session_id, workflow_id));
        let results = pipeline.execute();
        // results[1] = state blob; results[3] = updates blob.
        if results.len() != 4 {
            return Ok(());
        }
        if let Some(map) = parse_state_map(&results[1]) {
            session.set_state_map(map);
        }
        if let Some(inputs) = inputs {
            session.seed_interactive_inputs(inputs)?;
        }
        if let Some(updates) = parse_state_map(&results[3]) {
            session.set_state_updates_map(updates);
        }
        Ok(())
    }

    /// Clear by `(workflow_id, session_id)` (Java `clear(workflowId, sessionId)`).
    /// Deletes all four keys (state + updates).
    pub fn clear(&self, workflow_id: &str, session_id: &str) -> Result<(), BaseError> {
        for key in &[
            Self::state_dump_key(session_id, workflow_id),
            Self::state_blob_key(session_id, workflow_id),
            Self::updates_dump_key(session_id, workflow_id),
            Self::updates_blob_key(session_id, workflow_id),
        ] {
            self.kv.delete(key).map_err(map_store_err)?;
        }
        Ok(())
    }

    /// Whether a state checkpoint exists (Java `isExists(session)`).
    pub fn is_exists(&self, session: &dyn CheckpointSession) -> Result<bool, BaseError> {
        let session_id = session.session_id();
        let workflow_id = session.workflow_id();
        Ok(self
            .kv
            .is_exists(&Self::state_dump_key(session_id, workflow_id))
            .map_err(map_store_err)?
            && self
                .kv
                .is_exists(&Self::state_blob_key(session_id, workflow_id))
                .map_err(map_store_err)?)
    }
}

impl Storage for PersistenceWorkflowStorage {
    fn save(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        PersistenceWorkflowStorage::save(self, session)
    }
    fn recover(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        PersistenceWorkflowStorage::recover(self, session, inputs)
    }
    fn clear(&self, _id: &str) -> Result<(), BaseError> {
        Ok(())
    }
    fn is_exists(&self, session: &dyn CheckpointSession) -> Result<bool, BaseError> {
        PersistenceWorkflowStorage::is_exists(self, session)
    }
}

// ===========================================================================
// PersistenceGraphStore (Java `PersistenceGraphStore implements Store`)
// ===========================================================================

/// Graph state store backed by `BaseKVStore` (Java `PersistenceGraphStore`).
/// Keys: `session_id:workflow-graph:ns:checkpoint_data_type` / `..._value`.
/// 对歧义标识符的处理与 [`PersistenceCheckpointer`] 一致。
pub struct PersistenceGraphStore {
    kv: Arc<dyn BaseKVStore>,
}

impl PersistenceGraphStore {
    pub fn new(kv: Arc<dyn BaseKVStore>) -> Self {
        Self { kv }
    }

    fn keys(session_id: &str, ns: &str) -> (String, String) {
        (
            checkpoint_key(session_id, WORKFLOW_NAMESPACE_GRAPH, ns, &[GRAPH_DATA_TYPE]),
            checkpoint_key(
                session_id,
                WORKFLOW_NAMESPACE_GRAPH,
                ns,
                &[GRAPH_DATA_VALUE],
            ),
        )
    }
}

impl GraphStore for PersistenceGraphStore {
    fn get(&self, session_id: &str, ns: &str) -> Option<Value> {
        let (type_key, value_key) = Self::keys(session_id, ns);
        let pipeline = self.kv.pipeline().ok()?;
        pipeline.get(type_key);
        pipeline.get(value_key);
        let results = pipeline.execute();
        if results.len() != 2 {
            return None;
        }
        let type_val = &results[0];
        let value_val = &results[1];
        if type_val.is_null() || value_val.is_null() {
            return None;
        }
        let s = value_val.as_str()?;
        // the payload is opaque at this seam: the engine's `GraphState` is
        // serialized to JSON by `SyncStoreAdapter` and read back there
        serde_json::from_str(s).ok()
    }

    fn save(&self, session_id: &str, ns: &str, state: Value) {
        let (type_key, value_key) = Self::keys(session_id, ns);
        let Ok(pipeline) = self.kv.pipeline() else {
            return;
        };
        let json = serde_json::to_string(&state).unwrap_or_else(|_| "null".to_string());
        pipeline.set(type_key, RedisValue::from_string(RUST_SERIALIZED));
        pipeline.set(value_key, RedisValue::from_string(json));
        let _ = pipeline.execute();
    }

    fn delete(&self, session_id: &str, ns: Option<&str>) {
        let _ = delete_session_keys(self.kv.as_ref(), session_id, Some(ns.unwrap_or_default()));
    }
}

// ===========================================================================
// PersistenceCheckpointer (Java `PersistenceCheckpointer extends Checkpointer`)
// ===========================================================================

/// `BaseKVStore`-backed checkpointer (Java `PersistenceCheckpointer`).
///
/// 各存储通道共享一个 KV 后端。会话存在性和释放只匹配属于指定会话的检查点键。
/// 只有唯一解释的旧键会继续使用。旧键若能由多种会话与实体组合产生，
/// 各组合分别读写独立的版本化键。原始歧义记录不自动恢复、覆盖或清理。
pub struct PersistenceCheckpointer {
    kv: Arc<dyn BaseKVStore>,
    agent_storage: PersistenceAgentStorage,
    agent_team_storage: PersistenceAgentTeamStorage,
    workflow_storage: PersistenceWorkflowStorage,
    graph_store: Arc<PersistenceGraphStore>,
}

impl PersistenceCheckpointer {
    pub fn new(kv: Arc<dyn BaseKVStore>) -> Self {
        Self {
            agent_storage: PersistenceAgentStorage::new(kv.clone()),
            agent_team_storage: PersistenceAgentTeamStorage::new(kv.clone()),
            workflow_storage: PersistenceWorkflowStorage::new(kv.clone()),
            graph_store: Arc::new(PersistenceGraphStore::new(kv.clone())),
            kv,
        }
    }

    fn session_snapshot_key(session_id: &str) -> String {
        checkpoint_key(
            session_id,
            SESSION_SNAPSHOT_NAMESPACE,
            SESSION_SNAPSHOT_ENTITY,
            &[],
        )
    }

    fn workflow_snapshot_key(session_id: &str, workflow_id: &str) -> String {
        checkpoint_key(session_id, WORKFLOW_SNAPSHOT_NAMESPACE, workflow_id, &[])
    }

    fn has_session(&self, session_id: &str) -> Result<bool, BaseError> {
        Ok(!session_keys(self.kv.as_ref(), session_id, None)?.is_empty())
    }

    /// 仅检查当前会话。同步入口保留存储异常时返回 false 的约定。
    pub fn session_exists_sync(&self, session_id: &str) -> bool {
        self.has_session(session_id).unwrap_or(false)
    }
}

#[async_trait]
impl Checkpointer for PersistenceCheckpointer {
    // ---- message channel (Rust extension; JSON via kv_store) ----

    async fn save(&self, session_id: &str, snapshot: &SessionSnapshot) -> Result<(), BaseError> {
        let key = Self::session_snapshot_key(session_id);
        let json = serde_json::to_string(snapshot)
            .map_err(|e| build_error(StatusCode::SessionError, format!("snapshot encode: {e}")))?;
        self.kv
            .set(&key, &RedisValue::from_string(json))
            .map_err(map_store_err)
    }

    async fn recover(&self, session_id: &str) -> Result<Option<SessionSnapshot>, BaseError> {
        let key = Self::session_snapshot_key(session_id);
        let rv = self.kv.get(&key).map_err(map_store_err)?;
        if rv.is_null() {
            return Ok(None);
        }
        let s = rv.as_str().ok_or_else(|| {
            build_error(
                StatusCode::SessionError,
                "snapshot blob is not a string".to_string(),
            )
        })?;
        let snap: SessionSnapshot = serde_json::from_str(s)
            .map_err(|e| build_error(StatusCode::SessionError, format!("snapshot decode: {e}")))?;
        Ok(Some(snap))
    }

    async fn clear(&self, session_id: &str) -> Result<(), BaseError> {
        self.kv
            .delete(&Self::session_snapshot_key(session_id))
            .map_err(map_store_err)
    }

    async fn save_workflow(
        &self,
        session_id: &str,
        workflow_id: &str,
        snapshot: &WorkflowSnapshot,
    ) -> Result<(), BaseError> {
        let key = Self::workflow_snapshot_key(session_id, workflow_id);
        let json = serde_json::to_string(snapshot).map_err(|e| {
            build_error(StatusCode::SessionError, format!("wf snapshot encode: {e}"))
        })?;
        self.kv
            .set(&key, &RedisValue::from_string(json))
            .map_err(map_store_err)
    }

    async fn recover_workflow(
        &self,
        session_id: &str,
        workflow_id: &str,
    ) -> Result<Option<WorkflowSnapshot>, BaseError> {
        let key = Self::workflow_snapshot_key(session_id, workflow_id);
        let rv = self.kv.get(&key).map_err(map_store_err)?;
        if rv.is_null() {
            return Ok(None);
        }
        let s = rv.as_str().ok_or_else(|| {
            build_error(
                StatusCode::SessionError,
                "wf snapshot blob is not a string".to_string(),
            )
        })?;
        let snap: WorkflowSnapshot = serde_json::from_str(s).map_err(|e| {
            build_error(StatusCode::SessionError, format!("wf snapshot decode: {e}"))
        })?;
        Ok(Some(snap))
    }

    async fn clear_workflow(&self, session_id: &str, workflow_id: &str) -> Result<(), BaseError> {
        self.kv
            .delete(&Self::workflow_snapshot_key(session_id, workflow_id))
            .map_err(map_store_err)
    }

    async fn session_exists(&self, session_id: &str) -> Result<bool, BaseError> {
        self.has_session(session_id)
    }

    async fn release(&self, session_id: &str) -> Result<(), BaseError> {
        delete_session_keys(self.kv.as_ref(), session_id, None)
    }

    // ---- lifecycle hooks (Java PersistenceCheckpointer overrides) ----

    fn pre_workflow_execute(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let workflow_id = session.workflow_id();
        if inputs.is_some() {
            self.workflow_storage.recover(session, inputs)?;
            return Ok(());
        }
        if !self.workflow_storage.is_exists(session)? {
            return Ok(());
        }
        if session.force_delete_workflow_state() {
            self.graph_store.delete(session_id, Some(workflow_id));
            self.workflow_storage.clear(workflow_id, session_id)?;
            return Ok(());
        }
        Err(build_error_with_kv(
            StatusCode::CheckpointerPreWorkflowExecutionError,
            "workflow state exists but non-interactive input and cleanup is disabled",
            &[
                ("session_id", Value::String(session_id.to_string())),
                ("workflow", Value::String(workflow_id.to_string())),
                (
                    "reason",
                    Value::String(
                        "workflow state exists but non-interactive input and cleanup is disabled"
                            .to_string(),
                    ),
                ),
            ],
        ))
    }

    fn post_workflow_execute(
        &self,
        session: &dyn CheckpointSession,
        result: Option<&Value>,
        exception: Option<&BaseError>,
    ) -> Result<(), BaseError> {
        let session_id = session.session_id();
        let workflow_id = session.workflow_id();
        if exception.is_some() {
            // Java: `workflowStorage.save(session)` then rethrow. Rust: save and
            // return Ok - the caller propagates the original exception it holds
            // (`BaseError` is not `Clone`).
            self.workflow_storage.save(session)?;
            return Ok(());
        }
        if let Some(res) = result {
            if let Some(map) = res.as_object() {
                if map.contains_key(TASK_STATUS_INTERRUPT) {
                    self.workflow_storage.save(session)?;
                    return Ok(());
                }
            }
        }
        // Normal completion - clear.
        self.graph_store.delete(session_id, Some(workflow_id));
        self.workflow_storage.clear(workflow_id, session_id)?;
        Ok(())
    }

    fn pre_agent_execute(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        self.agent_storage.recover(session, None)?;
        if let Some(inputs) = inputs {
            let mut m = Map::new();
            m.insert(
                INTERACTIVE_INPUT.to_string(),
                Value::Array(vec![inputs.clone()]),
            );
            session.update_state(m)?;
        }
        Ok(())
    }

    fn interrupt_agent_execute(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        self.agent_storage.save(session)
    }

    fn post_agent_execute(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        self.agent_storage.save(session)
    }

    fn pre_agent_team_execute(
        &self,
        session: &dyn CheckpointSession,
        inputs: Option<&Value>,
    ) -> Result<(), BaseError> {
        self.agent_team_storage.recover(session, None)?;
        if let Some(inputs) = inputs {
            // Python: `session.state().update_global({INTERACTIVE_INPUT:
            // [inputs]})` (`persistence.py:768`); the global partition is the
            // whole map for Rust's global-only `SessionState` (`session/state.rs`).
            let mut m = Map::new();
            m.insert(
                INTERACTIVE_INPUT.to_string(),
                Value::Array(vec![inputs.clone()]),
            );
            session.update_state(m)?;
        }
        Ok(())
    }

    fn post_agent_team_execute(&self, session: &dyn CheckpointSession) -> Result<(), BaseError> {
        self.agent_team_storage.save(session)
    }

    fn graph_store(&self) -> Option<Arc<dyn GraphStore>> {
        Some(self.graph_store.clone())
    }
}

// ===========================================================================
// PersistenceCheckpointerProvider (Java `PersistenceCheckpointerProvider`)
// ===========================================================================

/// Provider for the persistence checkpointer (Java `PersistenceCheckpointerProvider`).
///
/// # Build order
/// `create` resolves a backing KV store in three tiers, highest priority first:
/// 1. **Injection** — a store bound via [`with_kv_store`](Self::with_kv_store) at
///    construction. This is the path the JNI bridge uses
///    (`JniKvStoreCheckpointer` → `set_default_checkpointer` bypasses `create`
///    entirely; but when the provider *is* asked to `create`, the injected store
///    wins). Existing tests + the JNI `with_kv_store` callers keep working.
/// 2. **Declarative config** — when no store is injected, `create` reads the
///    `conf` map the caller passed in (the `Runner::start` path: a
///    `CheckpointerConfig { type: "persistence", conf: { db_type, db_path } }`
///    flows from `RunnerConfig` into here). Recognized keys:
///    - `db_type: "sqlite"` (or the alias `kv_store_type: "sqlite"`) → builds a
///      [`SqliteKVStore`] from `db_path` (`:memory:` for an in-process db).
///    This is the path demo_py/jiuwen_sa/web use today; before this dispatch
///    existed, `create` *ignored* `conf` and silently fell back to
///    `InMemoryCheckpointer`, so persistence mode was a no-op there. Now the
///    sqlite path actually persists.
/// 3. **Fallback** — no injected store and no recognized conf →
///    `InMemoryCheckpointer` (Java's fallback when `kv_store` is absent).
///
/// Tiers 1 and 3 preserve every existing behavior; tier 2 is the additive
/// dispatch that makes declarative config work for both the jni and py paths
/// without touching either caller.
pub struct PersistenceCheckpointerProvider {
    kv_store: Option<Arc<dyn BaseKVStore>>,
}

impl Default for PersistenceCheckpointerProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl PersistenceCheckpointerProvider {
    pub fn new() -> Self {
        Self { kv_store: None }
    }

    /// Bind a KV store that `create` will use to build `PersistenceCheckpointer`s.
    pub fn with_kv_store(kv: Arc<dyn BaseKVStore>) -> Self {
        Self { kv_store: Some(kv) }
    }
}

impl CheckpointerProvider for PersistenceCheckpointerProvider {
    fn type_name(&self) -> &str {
        TYPE_PERSISTENCE
    }

    fn create(
        &self,
        conf: &std::collections::HashMap<String, Value>,
    ) -> Result<SharedCheckpointer, BaseError> {
        // Tier 1: injected store (JNI `with_kv_store` callers + existing tests).
        if let Some(kv) = &self.kv_store {
            log::info!(
                "PersistenceCheckpointerProvider: using the injected KV store \
                 (durability is the host's)"
            );
            return Ok(Arc::new(PersistenceCheckpointer::new(kv.clone())));
        }
        // Tier 2: declarative config (Runner::start path — demo_py + jni both
        // reach here with a {db_type, db_path} conf). Only "sqlite" is wired
        // today; an unrecognized type falls through to the in-memory fallback
        // rather than erroring, matching the lenient spirit of Java's provider
        // (which returns an InMemoryCheckpointer when `kv_store` is absent).
        if let Some(kv) = build_kv_store_from_conf(conf)? {
            log::info!(
                "PersistenceCheckpointerProvider: persistent KV store installed \
                 (db_type={:?}, db_path={:?})",
                conf.get("db_type").or_else(|| conf.get("kv_store_type")),
                conf.get("db_path")
            );
            return Ok(Arc::new(PersistenceCheckpointer::new(kv)));
        }
        // Tier 3: Java fallback — no kv_store -> InMemoryCheckpointer. Say so
        // loudly: the type name resolved, so the only visible symptom would
        // otherwise be "state vanishes on restart".
        log::warn!(
            "PersistenceCheckpointerProvider: conf carries no db_type/db_path - \
             falling back to the in-process InMemory checkpointer; conversation \
             state will NOT survive a restart"
        );
        Ok(Arc::new(super::inmemory::InMemoryCheckpointer::new()))
    }
}

/// Resolve a declarative KV store from the `conf` map, returning `None` (not
/// an error) when no known backend is specified — the caller falls back to
/// `InMemoryCheckpointer`. An explicit-but-malformed config (e.g. `db_type:
/// "sqlite"` without `db_path`) is a hard error so misconfiguration surfaces
/// instead of silently degrading to in-memory.
fn build_kv_store_from_conf(
    conf: &std::collections::HashMap<String, Value>,
) -> Result<Option<Arc<dyn BaseKVStore>>, BaseError> {
    let db_type = conf.get("db_type").and_then(|v| v.as_str());
    let kv_store_type = conf.get("kv_store_type").and_then(|v| v.as_str());
    let store_type = db_type.or(kv_store_type);
    match store_type {
        // sqlite tier 随 `store-sqlite` 刀（§4.4）：不含该刀的档位（L0）没有
        // SQLite 后端，`db_type: "sqlite"` 因而落到下方的「未识别类型」分支，
        // warn 后回落到 InMemoryCheckpointer —— 注入路径与内存路径都保留。
        #[cfg(feature = "store-sqlite")]
        Some(t) if t.eq_ignore_ascii_case("sqlite") => {
            let path = conf
                .get("db_path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    build_error(
                        StatusCode::SessionError,
                        "sqlite persistence conf requires 'db_path'",
                    )
                })?;
            let store = SqliteKVStore::new(path).map_err(map_store_err)?;
            Ok(Some(Arc::new(store)))
        }
        // An explicit non-sqlite type is left for a future backend; fall back
        // to in-memory so the process still boots (logged for visibility).
        Some(t) => {
            log::warn!(
                "PersistenceCheckpointerProvider: unrecognized db_type '{t}', \
                 falling back to the in-process InMemory checkpointer; \
                 conversation state will NOT survive a restart"
            );
            Ok(None)
        }
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::BaseMessage;
    use crate::session::config::Config;
    use crate::session::constants::FORCE_DEL_WORKFLOW_STATE_KEY;
    use crate::session::state::SessionState;
    use crate::session::state_traits::{RecoverableState, State};
    use crate::store::kv::InProcessRedisClient;
    use std::collections::HashMap;

    fn sample_messages() -> Vec<BaseMessage> {
        vec![BaseMessage {
            role: "user".to_string(),
            content: serde_json::Value::String("hello".to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }]
    }

    struct TestSession {
        session_id: String,
        agent_id: String,
        team_id: String,
        workflow_id: String,
        config: Config,
        state: SessionState,
        /// C42: the pending-commit buffer the persistence leg dumps/reloads
        /// (Python `WorkflowStorage.save`/`recover`). `None` unless a test
        /// stages one.
        updates: std::sync::Mutex<Option<Map<String, Value>>>,
    }

    impl TestSession {
        fn new_agent(session_id: &str, agent_id: &str) -> Self {
            Self {
                session_id: session_id.to_string(),
                agent_id: agent_id.to_string(),
                team_id: session_id.to_string(),
                workflow_id: session_id.to_string(),
                config: Config::new(),
                state: SessionState::new(),
                updates: std::sync::Mutex::new(None),
            }
        }
        fn new_workflow(session_id: &str, workflow_id: &str) -> Self {
            Self {
                session_id: session_id.to_string(),
                agent_id: session_id.to_string(),
                team_id: session_id.to_string(),
                workflow_id: workflow_id.to_string(),
                config: Config::new(),
                state: SessionState::new(),
                updates: std::sync::Mutex::new(None),
            }
        }
        /// A session whose `team_id()` differs from its `session_id()`.
        fn new_team(session_id: &str, team_id: &str) -> Self {
            Self {
                session_id: session_id.to_string(),
                agent_id: session_id.to_string(),
                team_id: team_id.to_string(),
                workflow_id: session_id.to_string(),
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
        fn force_delete_workflow_state(&self) -> bool {
            self.config.force_delete_workflow_state()
        }
        fn state_updates_map(&self) -> Option<Map<String, Value>> {
            self.updates.lock().ok().and_then(|u| u.clone())
        }
        fn set_state_updates_map(&self, updates: Map<String, Value>) {
            if let Ok(mut u) = self.updates.lock() {
                *u = Some(updates);
            }
        }
        fn seed_interactive_inputs(&self, inputs: &Value) -> Result<(), BaseError> {
            let mut m = Map::new();
            m.insert(INTERACTIVE_INPUT.to_string(), inputs.clone());
            self.state.update(m)
        }
        fn workflow_id(&self) -> &str {
            &self.workflow_id
        }
        fn agent_id(&self) -> &str {
            &self.agent_id
        }
        fn team_id(&self) -> &str {
            &self.team_id
        }
    }

    fn cp() -> PersistenceCheckpointer {
        PersistenceCheckpointer::new(Arc::new(InProcessRedisClient::new()))
    }

    fn cp_with_kv() -> (PersistenceCheckpointer, Arc<InProcessRedisClient>) {
        let kv = Arc::new(InProcessRedisClient::new());
        (PersistenceCheckpointer::new(kv.clone()), kv)
    }

    // ---- message channel save/recover/clear via InProcessRedisClient ----

    #[tokio::test]
    async fn message_save_recover_clear_roundtrip() {
        let cp = cp();
        let snap = SessionSnapshot::from_messages(&sample_messages());
        cp.save("s1", &snap).await.unwrap();
        let got = cp.recover("s1").await.unwrap().expect("snapshot present");
        assert_eq!(got.messages.len(), 1);
        assert_eq!(got.messages[0].role, "user");
        assert_eq!(got.version, SessionSnapshot::VERSION);
        cp.clear("s1").await.unwrap();
        assert!(cp.recover("s1").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn message_recover_missing_is_none() {
        let cp = cp();
        assert!(cp.recover("nope").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn workflow_snapshot_save_recover_clear() {
        let cp = cp();
        let snap = WorkflowSnapshot::new(serde_json::json!({"step": 3}));
        cp.save_workflow("s2", "wf-1", &snap).await.unwrap();
        let got = cp
            .recover_workflow("s2", "wf-1")
            .await
            .unwrap()
            .expect("present");
        assert_eq!(got.state["step"], 3);
        cp.clear_workflow("s2", "wf-1").await.unwrap();
        assert!(cp.recover_workflow("s2", "wf-1").await.unwrap().is_none());
    }

    // ---- agent state-map channel (hooks) ----

    #[test]
    fn agent_pre_recover_post_save_roundtrip() {
        let cp = cp();
        let sess = TestSession::new_agent("a1", "agent-x");
        cp.pre_agent_execute(&sess, None).unwrap();
        let mut m = Map::new();
        m.insert("count".to_string(), Value::Number(42.into()));
        sess.state.update(m).unwrap();
        cp.post_agent_execute(&sess).unwrap();
        assert!(cp.session_exists_sync("a1"));

        // New handle, same ids: pre recovers the saved state.
        let sess2 = TestSession::new_agent("a1", "agent-x");
        cp.pre_agent_execute(&sess2, None).unwrap();
        assert_eq!(
            sess2.state.get(&Value::String("count".to_string())),
            Some(Value::Number(42.into()))
        );
    }

    #[test]
    fn agent_pre_with_inputs_seeds_interactive_input() {
        let cp = cp();
        let sess = TestSession::new_agent("a2", "agent-x");
        cp.pre_agent_execute(&sess, Some(&Value::String("ping".to_string())))
            .unwrap();
        let ii = sess
            .state
            .get(&Value::String(INTERACTIVE_INPUT.to_string()))
            .expect("seeded");
        assert_eq!(ii.as_array().unwrap()[0], Value::String("ping".to_string()));
    }

    #[test]
    fn agent_storage_is_exists_after_save() {
        let cp = cp();
        let sess = TestSession::new_agent("a3", "agent-x");
        assert!(!cp.agent_storage.is_exists(&sess).unwrap());
        cp.agent_storage.save(&sess).unwrap();
        assert!(cp.agent_storage.is_exists(&sess).unwrap());
    }

    // ---- agent-team global state-map channel (hooks, M05) ----

    #[test]
    fn team_pre_recover_post_save_roundtrip() {
        let cp = cp();
        let sess = TestSession::new_team("t1", "team-x");
        cp.pre_agent_team_execute(&sess, None).unwrap();
        let mut m = Map::new();
        m.insert("count".to_string(), Value::Number(7.into()));
        sess.state.update(m).unwrap();
        cp.post_agent_team_execute(&sess).unwrap();
        assert!(cp.session_exists_sync("t1"));

        let sess2 = TestSession::new_team("t1", "team-x");
        cp.pre_agent_team_execute(&sess2, None).unwrap();
        assert_eq!(
            sess2.state.get(&Value::String("count".to_string())),
            Some(Value::Number(7.into()))
        );
    }

    #[test]
    fn team_pre_with_inputs_seeds_interactive_input() {
        let cp = cp();
        let sess = TestSession::new_team("t2", "team-x");
        cp.pre_agent_team_execute(&sess, Some(&Value::String("ping".to_string())))
            .unwrap();
        let ii = sess
            .state
            .get(&Value::String(INTERACTIVE_INPUT.to_string()))
            .expect("seeded");
        assert_eq!(ii.as_array().unwrap()[0], Value::String("ping".to_string()));
    }

    #[test]
    fn team_storage_keys_match_python_namespace() {
        // Python `AgentTeamStorage` writes
        // `{session}:agent-team:{team_id}:agent_team_state_blobs[_dump_type]`
        // (`persistence.py:307-326`, `base.py:82`). Pin the literals - they are
        // wire-visible.
        let (cp, kv) = cp_with_kv();
        let sess = TestSession::new_team("t3", "team-x");
        cp.agent_team_storage.save(&sess).unwrap();

        let blob = build_key_with_namespace(
            "t3",
            SESSION_NAMESPACE_AGENT_TEAM,
            "team-x",
            &[AGENT_TEAM_STATE_BLOBS],
        );
        let dump = build_key_with_namespace(
            "t3",
            SESSION_NAMESPACE_AGENT_TEAM,
            "team-x",
            &[AGENT_TEAM_STATE_BLOBS_DUMP_TYPE],
        );
        assert_eq!(blob, "t3:agent-team:team-x:agent_team_state_blobs");
        assert_eq!(
            dump,
            "t3:agent-team:team-x:agent_team_state_blobs_dump_type"
        );
        assert!(kv.is_exists(&blob).unwrap());
        assert!(kv.is_exists(&dump).unwrap());
        assert_eq!(
            kv.get(&dump).unwrap().as_str(),
            Some(RUST_SERIALIZED),
            "dump-type marker written alongside the blob"
        );
    }

    #[test]
    fn team_storage_is_exists_after_save() {
        let cp = cp();
        let sess = TestSession::new_team("t4", "team-x");
        assert!(!cp.agent_team_storage.is_exists(&sess).unwrap());
        cp.agent_team_storage.save(&sess).unwrap();
        assert!(cp.agent_team_storage.is_exists(&sess).unwrap());
    }

    #[test]
    fn team_and_agent_storage_use_disjoint_keys() {
        // Same (session_id, entity_id): the two namespaces must not collide.
        let (cp, kv) = cp_with_kv();
        let sess = TestSession::new_team("t5", "entity-x");
        cp.agent_storage.save(&sess).unwrap();
        cp.agent_team_storage.save(&sess).unwrap();

        // `new_team` leaves `agent_id` at `session_id`, so the agent leg keys on
        // "t5" while the team leg keys on "entity-x" - disjoint on both axes.
        let agent_key =
            build_key_with_namespace("t5", SESSION_NAMESPACE_AGENT, "t5", &[AGENT_STATE_BLOBS]);
        let team_key = build_key_with_namespace(
            "t5",
            SESSION_NAMESPACE_AGENT_TEAM,
            "entity-x",
            &[AGENT_TEAM_STATE_BLOBS],
        );
        assert_ne!(agent_key, team_key);
        assert!(kv.is_exists(&agent_key).unwrap());
        assert!(kv.is_exists(&team_key).unwrap());
    }

    #[test]
    fn team_clear_removes_both_keys() {
        let cp = cp();
        let sess = TestSession::new_team("t6", "team-x");
        cp.agent_team_storage.save(&sess).unwrap();
        cp.agent_team_storage.clear("team-x", "t6").unwrap();
        assert!(!cp.agent_team_storage.is_exists(&sess).unwrap());
    }

    #[tokio::test]
    async fn release_clears_the_team_keys() {
        let cp = cp();
        let sess = TestSession::new_team("t7", "team-x");
        cp.agent_team_storage.save(&sess).unwrap();
        assert!(cp.session_exists_sync("t7"));
        cp.release("t7").await.unwrap();
        assert!(!cp.session_exists_sync("t7"));
        assert!(!cp.agent_team_storage.is_exists(&sess).unwrap());
    }

    // ---- workflow state-map channel (hooks) ----

    #[test]
    fn workflow_post_interrupt_saves_then_pre_no_input_errors() {
        let cp = cp();
        let sess = TestSession::new_workflow("w1", "wf-1");
        cp.pre_workflow_execute(&sess, None).unwrap();
        let mut m = Map::new();
        m.insert("phase".to_string(), Value::Number(1.into()));
        sess.state.update(m).unwrap();
        let res = serde_json::json!({ TASK_STATUS_INTERRUPT: true });
        cp.post_workflow_execute(&sess, Some(&res), None).unwrap();
        assert!(cp.session_exists_sync("w1"));

        // A second pre with no inputs and no force-delete should error (state lingers).
        let err = cp.pre_workflow_execute(&sess, None).unwrap_err();
        assert_eq!(
            err.status(),
            StatusCode::CheckpointerPreWorkflowExecutionError
        );
    }

    #[test]
    fn workflow_post_normal_completion_clears() {
        let cp = cp();
        let sess = TestSession::new_workflow("w2", "wf-1");
        cp.pre_workflow_execute(&sess, None).unwrap();
        cp.post_workflow_execute(&sess, Some(&Value::Null), None)
            .unwrap();
        assert!(!cp.session_exists_sync("w2"));
    }

    #[test]
    fn workflow_force_delete_clears_instead_of_erroring() {
        let cp = cp();
        let sess = TestSession::new_workflow("w3", "wf-1");
        sess.config
            .set_env(FORCE_DEL_WORKFLOW_STATE_KEY, Value::Bool(true));
        cp.pre_workflow_execute(&sess, None).unwrap();
        let res = serde_json::json!({ TASK_STATUS_INTERRUPT: true });
        cp.post_workflow_execute(&sess, Some(&res), None).unwrap();
        // Force-delete path: pre clears instead of erroring.
        cp.pre_workflow_execute(&sess, None).unwrap();
    }

    #[test]
    fn workflow_exception_saves_checkpoint() {
        let cp = cp();
        let sess = TestSession::new_workflow("w4", "wf-1");
        cp.pre_workflow_execute(&sess, None).unwrap();
        let mut m = Map::new();
        m.insert("err".to_string(), Value::Bool(true));
        sess.state.update(m).unwrap();
        let exc = build_error(StatusCode::SessionError, "boom");
        cp.post_workflow_execute(&sess, None, Some(&exc)).unwrap();
        assert!(cp.session_exists_sync("w4"));
    }

    // ---- C42: the pending-commit updates blob round-trips through the KV ----

    #[test]
    fn workflow_updates_blob_round_trips_across_interrupt_resume() {
        let cp = cp();
        let sess = TestSession::new_workflow("w-upd", "wf-1");
        cp.pre_workflow_execute(&sess, None).unwrap();
        let mut updates = Map::new();
        updates.insert(
            "global_state_updates".to_string(),
            serde_json::json!({"n": [{"x": 1}]}),
        );
        sess.set_state_updates_map(updates);
        let exc = build_error(StatusCode::SessionError, "boom");
        cp.post_workflow_execute(&sess, None, Some(&exc)).unwrap();

        let restored = TestSession::new_workflow("w-upd", "wf-1");
        cp.pre_workflow_execute(
            &restored,
            Some(&serde_json::json!({"user_inputs": {}, "raw_inputs": "go"})),
        )
        .unwrap();
        let restored_updates = restored.state_updates_map().expect("updates restored");
        assert_eq!(
            restored_updates.get("global_state_updates"),
            Some(&serde_json::json!({"n": [{"x": 1}]}))
        );
    }

    // ---- graph store ----

    #[test]
    fn graph_store_save_get_delete() {
        let cp = cp();
        let gs = cp.graph_store().expect("persistence exposes a graph store");
        gs.save("g1", "ns1", serde_json::json!({ "ns": "ns1" }));
        let got = gs.get("g1", "ns1").expect("present");
        assert_eq!(got["ns"], "ns1");
        gs.delete("g1", Some("ns1"));
        assert!(gs.get("g1", "ns1").is_none());
    }

    #[test]
    fn graph_store_delete_all_namespaces() {
        let cp = cp();
        let gs = cp.graph_store().unwrap();
        gs.save("g2", "ns1", serde_json::json!({ "ns": "ns1" }));
        gs.save("g2", "ns2", serde_json::json!({ "ns": "ns2" }));
        // delete(session, None) wipes all namespaces for the session.
        gs.delete("g2", None);
        assert!(gs.get("g2", "ns1").is_none());
        assert!(gs.get("g2", "ns2").is_none());
    }

    // ---- release + session_exists (prefix scan) ----

    #[tokio::test]
    async fn release_keeps_colon_delimited_sessions_independent_across_channels() {
        for child in [
            "foo:child",
            "foo:agent:child",
            "foo:agent-team:child",
            "foo:workflow:child",
            "foo:workflow-snapshot:child",
            "foo:workflow-graph:child",
        ] {
            let (cp, kv) = cp_with_kv();
            let session = TestSession::new_agent(child, child);
            session.set_state_updates_map(Map::new());
            cp.agent_storage.save(&session).unwrap();
            cp.agent_team_storage.save(&session).unwrap();
            cp.workflow_storage.save(&session).unwrap();
            cp.graph_store.save(child, "root:step", Value::Bool(true));
            let snap = SessionSnapshot::from_messages(&sample_messages());
            cp.save(child, &snap).await.unwrap();
            cp.save_workflow(child, child, &WorkflowSnapshot::new(Value::Bool(true)))
                .await
                .unwrap();
            let child_entries = kv.get_by_prefix("").unwrap();
            assert_eq!(child_entries.len(), 12);
            assert!(cp.session_exists_sync(child));
            assert!(!cp.session_exists_sync("foo"));
            assert!(!cp.session_exists("foo").await.unwrap());
            cp.graph_store.delete("foo", None);
            cp.release("foo").await.unwrap();
            assert_eq!(kv.get_by_prefix("").unwrap(), child_entries);

            cp.save("foo", &snap).await.unwrap();
            assert!(cp.session_exists("foo").await.unwrap());
            cp.release("foo").await.unwrap();
            assert_eq!(kv.get_by_prefix("").unwrap(), child_entries);
            cp.save("foo", &snap).await.unwrap();
            cp.release(child).await.unwrap();
            assert!(!cp.session_exists_sync(child));
            assert!(cp.recover("foo").await.unwrap().is_some());
            assert_eq!(kv.get_by_prefix("").unwrap().len(), 1);
        }
    }

    #[tokio::test]
    async fn ambiguous_legacy_records_belong_to_neither_candidate() {
        let candidates = [("foo", "child:agent:worker"), ("foo:agent:child", "worker")];
        for (source, entity) in candidates {
            let (cp, kv) = cp_with_kv();
            for (field, value) in [
                (AGENT_STATE_BLOBS_DUMP_TYPE, RUST_SERIALIZED.to_owned()),
                (
                    AGENT_STATE_BLOBS,
                    serde_json::json!({"global_state": {"owner": source}}).to_string(),
                ),
            ] {
                let key =
                    build_key_with_namespace(source, SESSION_NAMESPACE_AGENT, entity, &[field]);
                kv.set(&key, &RedisValue::from_string(value)).unwrap();
            }
            let original = kv.get_by_prefix("foo:").unwrap();
            for (sid, agent) in candidates {
                assert!(!cp.session_exists(sid).await.unwrap());
                let session = TestSession::new_agent(sid, agent);
                cp.pre_agent_execute(&session, None).unwrap();
                assert_eq!(session.state.get_global("owner"), None);
                cp.agent_storage.clear(agent, sid).unwrap();
                cp.release(sid).await.unwrap();
                assert_eq!(kv.get_by_prefix("foo:").unwrap(), original);
            }

            for (sid, agent) in candidates {
                let session = TestSession::new_agent(sid, agent);
                session
                    .update_state(Map::from_iter([("owner".into(), Value::from(sid))]))
                    .unwrap();
                cp.post_agent_execute(&session).unwrap();
            }
            for (sid, agent) in candidates {
                let session = TestSession::new_agent(sid, agent);
                assert!(cp.session_exists(sid).await.unwrap());
                cp.pre_agent_execute(&session, None).unwrap();
                assert_eq!(session.state.get_global("owner"), Some(Value::from(sid)));
                cp.release(sid).await.unwrap();
                assert!(!cp.session_exists(sid).await.unwrap());
            }
            assert_eq!(kv.get_by_prefix("").unwrap(), original);
        }
    }

    #[tokio::test]
    async fn unique_legacy_records_remain_readable_including_empty_and_unicode_ids() {
        for sid in ["", " ", "会话:child", "ordinary"] {
            let (cp, kv) = cp_with_kv();
            kv.set(
                &format!("{sid}:unrelated"),
                &RedisValue::from_string("keep"),
            )
            .unwrap();
            let blob = format!("{sid}:agent::agent_state_blobs");
            kv.set(
                &blob,
                &RedisValue::from_string(r#"{"global_state":{"saved":true}}"#),
            )
            .unwrap();
            let session = TestSession::new_agent(sid, "");
            assert!(cp.session_exists(sid).await.unwrap());
            cp.pre_agent_execute(&session, None).unwrap();
            assert_eq!(session.state.get_global("saved"), Some(Value::Bool(true)));
            cp.release(sid).await.unwrap();
            assert!(!cp.session_exists(sid).await.unwrap());
            assert!(kv.is_exists(&format!("{sid}:unrelated")).unwrap());
        }
    }

    #[cfg(feature = "store-sqlite")]
    #[tokio::test]
    async fn sqlite_reopen_preserves_legacy_ownership_and_independent_sessions() {
        let path = std::env::temp_dir().join(format!("checkpoint-{}.db", uuid::Uuid::new_v4()));
        let open = || Arc::new(SqliteKVStore::new(path.to_str().unwrap()).unwrap());
        let unique = "parent:child:agent:worker:agent_state_blobs";
        let ambiguous = "foo:agent:child:agent:worker:agent_state_blobs";
        let old = RedisValue::from_string(r#"{"global_state":{"owner":"old"}}"#);
        let candidates = [("foo", "child:agent:worker"), ("foo:agent:child", "worker")];
        {
            let kv = open();
            for key in [unique, ambiguous] {
                kv.set(key, &old).unwrap();
                kv.set(
                    &format!("{key}_dump_type"),
                    &RedisValue::from_string(RUST_SERIALIZED),
                )
                .unwrap();
            }
            kv.set("foo:other", &RedisValue::from_string("unrelated"))
                .unwrap();
            let cp = PersistenceCheckpointer::new(kv.clone());
            assert!(!cp.session_exists("parent").await.unwrap());
            cp.release("parent").await.unwrap();
            assert!(cp.session_exists("parent:child").await.unwrap());
            let session = TestSession::new_agent("parent:child", "worker");
            cp.pre_agent_execute(&session, None).unwrap();
            assert_eq!(session.state.get_global("owner"), Some(Value::from("old")));
            session
                .update_state(Map::from_iter([("owner".into(), Value::from("updated"))]))
                .unwrap();
            cp.post_agent_execute(&session).unwrap();
            assert!(kv
                .get(unique)
                .unwrap()
                .as_str()
                .unwrap()
                .contains("updated"));
            assert!(kv.get_by_prefix("@ojcp2|").unwrap().is_empty());
            for (sid, agent) in candidates {
                assert!(!cp.session_exists(sid).await.unwrap());
                let session = TestSession::new_agent(sid, agent);
                cp.pre_agent_execute(&session, None).unwrap();
                assert_eq!(session.state.get_global("owner"), None);
                session
                    .update_state(Map::from_iter([("owner".into(), Value::from(sid))]))
                    .unwrap();
                cp.post_agent_execute(&session).unwrap();
            }
        }
        {
            let kv = open();
            let cp = PersistenceCheckpointer::new(kv.clone());
            for (sid, agent) in candidates {
                let session = TestSession::new_agent(sid, agent);
                assert!(cp.session_exists_sync(sid));
                cp.pre_agent_execute(&session, None).unwrap();
                assert_eq!(session.state.get_global("owner"), Some(Value::from(sid)));
                cp.release(sid).await.unwrap();
                assert!(!cp.session_exists(sid).await.unwrap());
            }
            cp.release("parent:child").await.unwrap();
            assert!(!kv.is_exists(unique).unwrap());
            assert_eq!(kv.get(ambiguous).unwrap(), old);
            assert!(kv.is_exists(&format!("{ambiguous}_dump_type")).unwrap());
            assert_eq!(kv.get("foo:other").unwrap().as_str(), Some("unrelated"));
            assert!(kv.get_by_prefix("@ojcp2|").unwrap().is_empty());
        }
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn overlapping_namespaces_and_cross_channel_legacy_keys_are_ignored() {
        let (cp, kv) = cp_with_kv();
        for key in [
            "x:agent:agent:y:agent_state_blobs",
            "x:agent:y:agent:x:agent:y:agent_state_blobs",
            "x:workflow-snapshot:y:session:snapshot",
            "x:workflow-snapshot:y:workflow-snapshot:z",
            "x:workflow-snapshot:y:agent:a:agent_state_blobs",
        ] {
            kv.set(key, &RedisValue::from_string("untouched")).unwrap();
        }
        let original = kv.get_by_prefix("").unwrap();
        let sid = "x:workflow-snapshot:y";
        let snap = SessionSnapshot::from_messages(&sample_messages());
        cp.save(sid, &snap).await.unwrap();
        cp.save_workflow(
            "x",
            "y:session:snapshot",
            &WorkflowSnapshot::new(Value::Bool(true)),
        )
        .await
        .unwrap();
        cp.release(sid).await.unwrap();
        assert!(cp.recover(sid).await.unwrap().is_none());
        assert!(cp
            .recover_workflow("x", "y:session:snapshot")
            .await
            .unwrap()
            .is_some());
        cp.release("x").await.unwrap();
        assert_eq!(kv.get_by_prefix("").unwrap(), original);
    }

    #[tokio::test]
    async fn release_preserves_unrelated_keys_with_the_versioned_prefix() {
        let (cp, kv) = cp_with_kv();
        for key in [
            "@ojcp2|73|agent|ff|agent_state_blobs",
            "@ojcp2|73|agent|7A|agent_state_blobs",
            "@ojcp2|73|agent|61|agent_state_blobs",
            "@ojcp2|73|workflow-graph|0|checkpoint_data_value",
        ] {
            kv.set(key, &RedisValue::from_string("external")).unwrap();
        }
        let original = kv.get_by_prefix("").unwrap();
        assert!(!cp.session_exists("s").await.unwrap());
        cp.release("s").await.unwrap();
        assert_eq!(kv.get_by_prefix("").unwrap(), original);
    }

    #[test]
    fn graph_prefix_delete_matches_encoded_and_plain_keys() {
        let cp = cp();
        let graph = cp.graph_store().unwrap();
        graph.save("s", "root:workflow-graph:child", Value::Bool(true));
        graph.save("s", "root:step", Value::Bool(true));
        graph.save("s:workflow-graph:root", "child", Value::Bool(false));
        graph.save("s", "other:workflow-graph:child", Value::Bool(false));
        assert_eq!(
            graph.get("s", "root:workflow-graph:child"),
            Some(Value::Bool(true))
        );
        graph.delete("s", Some("root:step:checkpoint_data"));
        assert_eq!(graph.get("s", "root:step"), Some(Value::Bool(true)));
        graph.delete("s", Some("root"));
        assert!(graph.get("s", "root:step").is_none());
        assert!(graph.get("s", "root:workflow-graph:child").is_none());
        assert_eq!(
            graph.get("s:workflow-graph:root", "child"),
            Some(Value::Bool(false))
        );
        assert_eq!(
            graph.get("s", "other:workflow-graph:child"),
            Some(Value::Bool(false))
        );
    }

    #[tokio::test]
    async fn release_deletes_large_batches_without_touching_unrelated_keys() {
        let (cp, kv) = cp_with_kv();
        for i in 0..1100 {
            kv.set(&format!("s:0:{i}"), &RedisValue::from_string("other"))
                .unwrap();
            kv.set(
                &format!("s:agent:{i}:agent_state_blobs"),
                &RedisValue::from_string("owned"),
            )
            .unwrap();
        }
        assert!(cp.session_exists("s").await.unwrap());
        cp.release("s").await.unwrap();
        assert!(!cp.session_exists("s").await.unwrap());
        assert_eq!(kv.get_by_prefix("s:").unwrap().len(), 1100);
    }

    #[tokio::test]
    async fn release_clears_all_session_keys() {
        let cp = cp();
        let sess = TestSession::new_agent("r1", "agent-x");
        cp.pre_agent_execute(&sess, None).unwrap();
        sess.state
            .update({
                let mut m = Map::new();
                m.insert("k".to_string(), Value::String("v".to_string()));
                m
            })
            .unwrap();
        cp.post_agent_execute(&sess).unwrap();
        cp.save("r1", &SessionSnapshot::from_messages(&sample_messages()))
            .await
            .unwrap();
        assert!(cp.session_exists("r1").await.unwrap());
        cp.release("r1").await.unwrap();
        assert!(!cp.session_exists("r1").await.unwrap());
        // Agent state gone too.
        let sess2 = TestSession::new_agent("r1", "agent-x");
        cp.pre_agent_execute(&sess2, None).unwrap();
        assert!(sess2.state.get(&Value::String("k".to_string())).is_none());
    }

    // ---- provider ----

    #[test]
    fn provider_without_kv_falls_back_to_inmemory() {
        let p = PersistenceCheckpointerProvider::new();
        let cp = p.create(&HashMap::new()).unwrap();
        // No kv_store -> InMemoryCheckpointer fallback. Verify it's usable via a
        // save/recover round-trip (InMemory message channel).
        let rt = tokio::runtime::Runtime::new().unwrap();
        let snap = SessionSnapshot::from_messages(&sample_messages());
        rt.block_on(async { cp.save("fb1", &snap).await }).unwrap();
        let got = rt.block_on(async { cp.recover("fb1").await }).unwrap();
        assert!(got.is_some());
    }

    #[test]
    fn provider_with_kv_creates_persistence() {
        let p =
            PersistenceCheckpointerProvider::with_kv_store(Arc::new(InProcessRedisClient::new()));
        let cp = p.create(&HashMap::new()).unwrap();
        assert_eq!(p.type_name(), TYPE_PERSISTENCE);
        // Round-trip a message snapshot to confirm it's the KV-backed impl.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let snap = SessionSnapshot::from_messages(&sample_messages());
        rt.block_on(async { cp.save("pv1", &snap).await }).unwrap();
        let got = rt.block_on(async { cp.recover("pv1").await }).unwrap();
        assert!(got.is_some());
    }

    // ---- factory registration (cross-module) ----

    #[test]
    fn factory_create_persistence_via_registered_provider() {
        use super::super::{CheckpointerConfig, CheckpointerFactory};
        CheckpointerFactory::register(
            TYPE_PERSISTENCE,
            Arc::new(PersistenceCheckpointerProvider::with_kv_store(Arc::new(
                InProcessRedisClient::new(),
            ))),
        );
        let conf = CheckpointerConfig::with(Some(TYPE_PERSISTENCE), None);
        let cp = CheckpointerFactory::create_from_config(&conf).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let snap = SessionSnapshot::from_messages(&sample_messages());
        rt.block_on(async { cp.save("fv1", &snap).await }).unwrap();
        let got = rt.block_on(async { cp.recover("fv1").await }).unwrap();
        assert!(got.is_some());
    }

    // ---- declarative conf dispatch (tier 2: db_type/db_path → SqliteKVStore) ----
    // 以下三条随 `store-sqlite` 刀（§4.4）：`db_type: "sqlite"` 的 tier 2 分支
    // 本身即该刀的一部分，关刀时 sqlite 是「未识别类型」⇒ 语义不同（回落内存），
    // 故三条一并出图（含那条断言「无 db_path 必须报错」的用例）。

    #[cfg(feature = "store-sqlite")]
    fn sqlite_conf(path: &str) -> HashMap<String, Value> {
        let mut conf = HashMap::new();
        conf.insert("db_type".to_string(), Value::String("sqlite".to_string()));
        conf.insert("db_path".to_string(), Value::String(path.to_string()));
        conf
    }

    #[cfg(feature = "store-sqlite")]
    #[test]
    fn provider_conf_sqlite_persists_across_instances() {
        // Two separate checkpointer instances built from the same db_path must
        // share data — that's the whole point of persistence mode (the demo's
        // jiuwen_sa relies on a session surviving a runner restart).
        let dir = std::env::temp_dir();
        let path = dir.join(format!("jiuwen_persist_test_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let conf = sqlite_conf(path.to_str().unwrap());
        let p = PersistenceCheckpointerProvider::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        {
            let cp = p.create(&conf).unwrap();
            let snap = SessionSnapshot::from_messages(&sample_messages());
            rt.block_on(async { cp.save("persist:1", &snap).await })
                .unwrap();
            // Recover within the same instance to confirm it's a real KV store,
            // not the in-memory fallback (which would lose the data on drop).
            let got = rt
                .block_on(async { cp.recover("persist:1").await })
                .unwrap();
            assert!(
                got.is_some(),
                "in-instance recover should find the snapshot"
            );
        }
        // Drop the first checkpointer, build a fresh one from the same conf —
        // the snapshot must survive across instances (true persistence).
        {
            let cp = p.create(&conf).unwrap();
            let got = rt
                .block_on(async { cp.recover("persist:1").await })
                .unwrap();
            assert!(
                got.is_some(),
                "snapshot must survive across checkpointer instances (sqlite persisted)"
            );
            let snap = got.unwrap();
            assert_eq!(snap.messages.len(), 1);
        }
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(feature = "store-sqlite")]
    #[test]
    fn provider_conf_injection_takes_priority_over_sqlite_conf() {
        // Tier 1 (with_kv_store) must win over tier 2 (conf). Build a provider
        // with an in-process store AND a sqlite conf — the injected store is
        // what the checkpointer should use, not a fresh sqlite db.
        let p =
            PersistenceCheckpointerProvider::with_kv_store(Arc::new(InProcessRedisClient::new()));
        // A sqlite conf that points at a *different* (nonexistent dir) path —
        // if tier 2 were used, create would error trying to open it. If tier 1
        // wins, the conf is never consulted and create succeeds.
        let mut conf = HashMap::new();
        conf.insert("db_type".to_string(), Value::String("sqlite".to_string()));
        conf.insert(
            "db_path".to_string(),
            Value::String("/nonexistent-dir/no-such-file.db".to_string()),
        );
        let cp = p.create(&conf).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let snap = SessionSnapshot::from_messages(&sample_messages());
        rt.block_on(async { cp.save("inj:1", &snap).await })
            .unwrap();
        let got = rt.block_on(async { cp.recover("inj:1").await }).unwrap();
        assert!(got.is_some());
    }

    #[cfg(feature = "store-sqlite")]
    #[test]
    fn provider_conf_sqlite_missing_db_path_is_error() {
        // An explicit db_type=sqlite with no db_path must error — surfacing the
        // misconfiguration instead of silently falling back to in-memory.
        let p = PersistenceCheckpointerProvider::new();
        let mut conf = HashMap::new();
        conf.insert("db_type".to_string(), Value::String("sqlite".to_string()));
        // Match on Err directly — the Ok variant holds a `SharedCheckpointer`
        // (`Arc<dyn Checkpointer>`) which isn't Debug, so `unwrap_err` cannot
        // format it if the assertion regresses.
        match p.create(&conf) {
            Err(e) => assert!(
                e.to_string().contains("db_path"),
                "expected db_path in error, got: {e}"
            ),
            Ok(_) => panic!("expected error for sqlite conf without db_path, got Ok"),
        }
    }

    #[test]
    fn provider_conf_unrecognized_type_falls_back_to_inmemory() {
        // An explicit-but-unknown db_type must not error — it falls back to the
        // in-memory checkpointer (lenient, matches Java's spirit of "absent
        // kv_store → InMemory").
        let p = PersistenceCheckpointerProvider::new();
        let mut conf = HashMap::new();
        conf.insert(
            "db_type".to_string(),
            Value::String("future-backend".to_string()),
        );
        let cp = p.create(&conf).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let snap = SessionSnapshot::from_messages(&sample_messages());
        rt.block_on(async { cp.save("unk:1", &snap).await })
            .unwrap();
        let got = rt.block_on(async { cp.recover("unk:1").await }).unwrap();
        assert!(got.is_some());
    }
}
