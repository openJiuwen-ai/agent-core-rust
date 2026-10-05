//! The state graph memory carries through one add — the port of
//! `openjiuwen/core/memory/graph/graph_memory/states.py` (338 lines).
//!
//! Three groups of names live here:
//!
//! * the **data** the engine accumulates — [`GraphMemUpdate`] (what will be
//!   written), [`LookupTables`] (uuid to row, so the same row is not built
//!   twice) and [`EntityMerge`] (one merge in progress);
//! * the **state** itself, [`GraphMemState`], whose buffers hold the LLM calls
//!   in flight and the relations/entities waiting on them;
//! * the **two steps** that read the state back out — [`batch_embed`] and
//!   [`persist_to_db`] — plus [`classify_relations_extracted`], which sorts
//!   the extracted relations into keep/remove before either runs.
//!
//! # Divergences (documented)
//!
//! 1. **`nested_clear_dataclass` is written out, not reflected over.** Python
//!    walks `dataclasses.fields()` and calls `clear` on whichever field has
//!    one; Rust has no runtime field list, so [`GraphMemState::clear_references`]
//!    and the three `clear` methods name their fields. The set is exactly the
//!    one reflection reaches: the lists, maps and sets, plus [`LookupTables`]
//!    and [`GraphMemPrompting`]; `mem_update`, `mem_update_skip_embed`,
//!    `strategy` and the scalars have no `clear` upstream and are left alone.
//! 2. **`tmp_buffer` is three named buffers.** Upstream reuses one untyped
//!    list for three disjoint jobs; the port names each after its reader —
//!    [`GraphMemState::entities_to_reembed`] ([`persist_to_db`]),
//!    [`GraphMemState::uuids_to_resolve`] (the post-processing passes) and
//!    [`GraphMemState::relation_contents_to_embed`]
//!    ([`classify_relations_extracted`]). The roles never overlap in time, so
//!    the split is observationally faithful.
//! 3. **The `asyncio.Future` buffers are ids into [`InflightLlmCalls`].**
//!    Upstream stores the tasks themselves; the port stores [`LlmCallId`]s and
//!    keeps the handles beside its state, so the buffers stay plain data
//!    (the D6 rule — no hidden global, the caller holds the handle).
//!    Upstream awaits one task more than once (`asyncio.wait` is a barrier
//!    that does not consume), so [`InflightLlmCalls::await_call`] caches a
//!    finished result and serves clones.
//! 4. **`block_keyboard_interrupt` is not ported.** It installs a process-wide
//!    `SIGINT` handler and re-raises `KeyboardInterrupt` once the critical
//!    section ends; a library must not own a process's signal handling, and
//!    Rust has no analogue of the re-raise. [`persist_to_db`]'s writes are the
//!    same sequential block without the wrapper — nothing here can observe the
//!    difference except a user pressing Ctrl-C mid-write.
//! 5. **`db_backend.embedder` is optional.** `batch_embed` answers "did the
//!    whole batch embed" ([`bool`]) where upstream answers the unembedded
//!    subset, and a store with no embedder is treated as a failure the retry
//!    loop runs out into — which is what upstream's `AttributeError` inside
//!    the `try` amounts to.
//! 6. **A relation's endpoints are uuids** (`graph_object.rs`, divergence 2),
//!    so `classify_relations_extracted` takes the entity list to perform the
//!    `relation.lhs.content` update upstream does through the object graph,
//!    and it looks the entity up rather than following a reference
//!    ([`classify_relations_extracted`] documents the two consequences).
//! 7. **`list(set)` is sorted.** `classify_relations_extracted`'s
//!    `list(relations_to_keep ∪ target.relations)` reads a Python set, whose
//!    iteration order is not reproducible; the port answers a sorted union.
//! 8. **`Entity(**input_obj)` is a serde decode.** [`LookupTables::get_entity`]
//!    and its two siblings decode the mapped row instead of splatting it into
//!    a constructor, so an unknown member is ignored where pydantic rejects it
//!    and the failure is a [`BaseError`] rather than a `ValidationError`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::BitOr;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use tokio::task::JoinHandle;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::memory::graph::config::{AddMemStrategy, EpisodeType};
use crate::memory::graph::extraction::base::LanguageTable;
use crate::memory::graph::extraction::entity_type_definition::EntityDef;
use crate::memory::graph::extraction::extraction_models::{
    ENTITY_DUPLICATION, ENTITY_SUMMARY, MERGE_RELATIONS, RELEVANT_FACTS,
};
use crate::memory::graph::extraction::prompts::entity_extraction_cn::CN;
use crate::memory::graph::graph_object::{Entity, Episode, Relation};
use crate::memory::graph::graph_utils::get_current_utc_timestamp;
use crate::memory::graph::memory_graph_store::{
    GraphAddOptions, GraphDeleteRequest, GraphStoreConfig, MemoryGraphStore, ENTITY_COLLECTION,
    RELATION_COLLECTION,
};
use crate::memory::storage::embedding::EmbeddingBackend;
use crate::models::message::AssistantMessage;

use super::utils::validation_error;

// ---- LookupTables (states.py:46) ----

/// `LookupTables` (`:46-83`) — uuid to row, built on demand, so a row read
/// back from the database twice is one object.
#[derive(Debug, Default)]
pub struct LookupTables {
    /// `entities` (`:50`).
    pub entities: BTreeMap<String, Entity>,
    /// `relations` (`:51`).
    pub relations: BTreeMap<String, Relation>,
    /// `episodes` (`:52`).
    pub episodes: BTreeMap<String, Episode>,
}

impl LookupTables {
    /// `get_entity` (`:54-63`) — the row for `input_obj`'s uuid, built from
    /// `input_obj` the first time and the same one afterwards.
    pub fn get_entity(&mut self, input_obj: &Map<String, Value>) -> Result<&mut Entity, BaseError> {
        let id = row_uuid("entity", input_obj)?;
        if !self.entities.contains_key(&id) {
            let entity = parse_row::<Entity>("entity", input_obj)?;
            self.entities.insert(id.clone(), entity);
        }
        Ok(self.entities.get_mut(&id).expect("just inserted"))
    }

    /// `get_relation` (`:65-71`).
    pub fn get_relation(
        &mut self,
        input_obj: &Map<String, Value>,
    ) -> Result<&mut Relation, BaseError> {
        let id = row_uuid("relation", input_obj)?;
        if !self.relations.contains_key(&id) {
            let relation = parse_row::<Relation>("relation", input_obj)?;
            self.relations.insert(id.clone(), relation);
        }
        Ok(self.relations.get_mut(&id).expect("just inserted"))
    }

    /// `get_episode` (`:73-79`).
    pub fn get_episode(
        &mut self,
        input_obj: &Map<String, Value>,
    ) -> Result<&mut Episode, BaseError> {
        let id = row_uuid("episode", input_obj)?;
        if !self.episodes.contains_key(&id) {
            let episode = parse_row::<Episode>("episode", input_obj)?;
            self.episodes.insert(id.clone(), episode);
        }
        Ok(self.episodes.get_mut(&id).expect("just inserted"))
    }

    /// `clear` (`:81-83`) — drop every reference (divergence 1).
    pub fn clear(&mut self) {
        self.entities.clear();
        self.relations.clear();
        self.episodes.clear();
    }
}

/// `input_obj["uuid"]` (`:59`, `:67`, `:75`) — a `KeyError` upstream
/// (divergence 8).
fn row_uuid(what: &str, input_obj: &Map<String, Value>) -> Result<String, BaseError> {
    input_obj
        .get("uuid")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| validation_error(format!("graph memory {what} row carries no uuid")))
}

/// `Entity(**input_obj)` (`:62`) and its two siblings (divergence 8).
fn parse_row<T: DeserializeOwned>(
    what: &str,
    input_obj: &Map<String, Value>,
) -> Result<T, BaseError> {
    serde_json::from_value(Value::Object(input_obj.clone()))
        .map_err(|error| validation_error(format!("graph memory {what} row is invalid: {error}")))
}

// ---- EntityMerge (states.py:86) ----

/// `EntityMerge` (`:86-97`) — one merge in progress: the entity that survives,
/// the ones folded into it, and the relations the merge produced.
#[derive(Clone, Debug)]
pub struct EntityMerge {
    /// `target` (`:90`) — the entity that survives.
    pub target: Entity,
    /// `source` (`:91`) — uuid to the entity folded in.
    pub source: BTreeMap<String, Entity>,
    /// `new_relations` (`:92`) — what the merge task produced.
    pub new_relations: Vec<Relation>,
    /// `relations_to_keep` (`:93`) — the uuids of `new_relations` that stay.
    pub relations_to_keep: BTreeSet<String>,
}

impl Default for EntityMerge {
    fn default() -> Self {
        Self {
            target: Entity::new(String::new(), 0),
            source: BTreeMap::new(),
            new_relations: Vec::new(),
            relations_to_keep: BTreeSet::new(),
        }
    }
}

impl EntityMerge {
    /// A merge toward `target`.
    pub fn new(target: Entity) -> Self {
        Self {
            target,
            ..Self::default()
        }
    }

    /// `clear` (`:95-97`) — the three containers, not `target`, which has no
    /// `clear` upstream (divergence 1).
    pub fn clear(&mut self) {
        self.source.clear();
        self.new_relations.clear();
        self.relations_to_keep.clear();
    }
}

// ---- GraphMemUpdate (states.py:100) ----

/// `GraphMemUpdate` (`:100-123`) — the rows one add will write, accumulated
/// as the add proceeds and flushed once at the end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphMemUpdate {
    /// `added_episode` (`:104`).
    pub added_episode: Vec<Episode>,
    /// `updated_episode` (`:105`).
    pub updated_episode: Vec<Episode>,
    /// `added_entity` (`:106`).
    pub added_entity: Vec<Entity>,
    /// `updated_entity` (`:107`).
    pub updated_entity: Vec<Entity>,
    /// `added_relation` (`:108`).
    pub added_relation: Vec<Relation>,
    /// `updated_relation` (`:109`).
    pub updated_relation: Vec<Relation>,
    /// `removed_entity` (`:110`).
    pub removed_entity: BTreeSet<String>,
    /// `removed_relation` (`:111`).
    pub removed_relation: BTreeSet<String>,
}

impl BitOr for GraphMemUpdate {
    type Output = GraphMemUpdate;

    /// `__or__` (`:113-123`) — sets union, lists concatenate.
    fn bitor(self, other: Self) -> Self::Output {
        Self {
            added_episode: concat(self.added_episode, other.added_episode),
            updated_episode: concat(self.updated_episode, other.updated_episode),
            added_entity: concat(self.added_entity, other.added_entity),
            updated_entity: concat(self.updated_entity, other.updated_entity),
            added_relation: concat(self.added_relation, other.added_relation),
            updated_relation: concat(self.updated_relation, other.updated_relation),
            removed_entity: self
                .removed_entity
                .union(&other.removed_entity)
                .cloned()
                .collect(),
            removed_relation: self
                .removed_relation
                .union(&other.removed_relation)
                .cloned()
                .collect(),
        }
    }
}

/// `a + b` for two lists (`:121`).
fn concat<T>(mut left: Vec<T>, other: Vec<T>) -> Vec<T> {
    left.extend(other);
    left
}

// ---- GraphMemPrompting (states.py:126) ----

/// `GraphMemPrompting` (`:126-144`) — the four output schemas and the four
/// language codes the prompts are built with.
///
/// Upstream's `default_factory` calls `response_format()` with no argument,
/// which is the `"cn"` default; [`Default`] therefore builds from the CN
/// table and [`new`](GraphMemPrompting::new) takes another one.
#[derive(Clone, Debug)]
pub struct GraphMemPrompting {
    /// `schema_entity_extraction` (`:131`).
    pub schema_entity_extraction: Value,
    /// `schema_entity_dedupe` (`:132`).
    pub schema_entity_dedupe: Value,
    /// `schema_relation_merge` (`:133`).
    pub schema_relation_merge: Value,
    /// `schema_relation_filter` (`:134`).
    pub schema_relation_filter: Value,
    /// `language` (`:137`).
    pub language: String,
    /// `entity_extraction_language` (`:138`).
    pub entity_extraction_language: String,
    /// `relation_extraction_language` (`:139`).
    pub relation_extraction_language: String,
    /// `entity_dedupe_language` (`:140`).
    pub entity_dedupe_language: String,
}

impl Default for GraphMemPrompting {
    fn default() -> Self {
        Self::new(&CN)
    }
}

impl GraphMemPrompting {
    /// The four schemas of `table`, every language `table.code`.
    pub fn new(table: &LanguageTable) -> Self {
        Self {
            schema_entity_extraction: ENTITY_SUMMARY.response_format(table),
            schema_entity_dedupe: ENTITY_DUPLICATION.response_format(table),
            schema_relation_merge: MERGE_RELATIONS.response_format(table),
            schema_relation_filter: RELEVANT_FACTS.response_format(table),
            language: table.code.to_string(),
            entity_extraction_language: table.code.to_string(),
            relation_extraction_language: table.code.to_string(),
            entity_dedupe_language: table.code.to_string(),
        }
    }

    /// `clear` (`:142-144`) — the four schema objects go back to `{}` (the
    /// language strings have no `clear` upstream either, divergence 1).
    pub fn clear(&mut self) {
        self.schema_entity_extraction = Value::Object(Map::new());
        self.schema_entity_dedupe = Value::Object(Map::new());
        self.schema_relation_merge = Value::Object(Map::new());
        self.schema_relation_filter = Value::Object(Map::new());
    }
}

// ---- the in-flight LLM calls (divergence 3) ----

/// One in-flight LLM call, named — upstream's `asyncio.Future` identity
/// (`:152-157`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LlmCallId(u64);

impl LlmCallId {
    /// The id as a number, for a test that wants to compare two.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// One call's slot.
enum Inflight {
    /// Still running.
    Running(JoinHandle<Result<AssistantMessage, BaseError>>),
    /// Finished cleanly; kept so a second await serves the same answer.
    Done(AssistantMessage),
}

/// The handles behind the state's [`LlmCallId`] buffers (divergence 3).
///
/// Upstream's buffers hold `asyncio.Future`s; the port keeps the tasks here
/// and the buffers hold ids, so the state stays plain data. The two rules that
/// matter: a finished call's answer is cached, because upstream awaits some
/// calls twice (`asyncio.wait` is a barrier that does not consume its tasks,
/// and the next line awaits one of them again), and a failed call is not
/// cached — upstream's second await would raise again, and so does this.
#[derive(Default)]
pub struct InflightLlmCalls {
    next_id: u64,
    calls: BTreeMap<LlmCallId, Inflight>,
}

impl InflightLlmCalls {
    /// An empty set of calls.
    pub fn new() -> Self {
        Self::default()
    }

    /// Take ownership of a spawned call (upstream's
    /// `asyncio.create_task(...)`).
    pub fn register(
        &mut self,
        handle: JoinHandle<Result<AssistantMessage, BaseError>>,
    ) -> LlmCallId {
        let id = LlmCallId(self.next_id);
        self.next_id += 1;
        self.calls.insert(id, Inflight::Running(handle));
        id
    }

    /// Spawn `future` on the current runtime and register it.
    pub fn spawn<F>(&mut self, future: F) -> LlmCallId
    where
        F: std::future::Future<Output = Result<AssistantMessage, BaseError>> + Send + 'static,
    {
        self.register(tokio::spawn(future))
    }

    /// `await task` (`base.py:940`) — the call's answer, served from the cache
    /// when the call has already finished.
    pub async fn await_call(&mut self, id: LlmCallId) -> Result<AssistantMessage, BaseError> {
        match self.calls.remove(&id) {
            Some(Inflight::Done(message)) => {
                let answer = message.clone();
                self.calls.insert(id, Inflight::Done(message));
                Ok(answer)
            }
            Some(Inflight::Running(handle)) => match handle.await {
                Ok(Ok(message)) => {
                    self.calls.insert(id, Inflight::Done(message.clone()));
                    Ok(message)
                }
                Ok(Err(error)) => Err(error),
                Err(error) => Err(invoke_error(format!(
                    "graph memory LLM task failed: {error}"
                ))),
            },
            None => Err(invoke_error(format!(
                "graph memory LLM call #{} is not in flight",
                id.get()
            ))),
        }
    }

    /// `await asyncio.wait(tasks)` (`base.py:916`) — drive every named call to
    /// completion without consuming its answer, and without raising for one
    /// that failed (upstream's barrier does not either).
    pub async fn settle(&mut self, ids: &[LlmCallId]) {
        for id in ids {
            let _ = self.await_call(*id).await;
        }
    }

    /// `state.merging_tasks.remove(task)` (`base.py:989`) — drop a call
    /// without awaiting it.
    pub fn forget(&mut self, id: LlmCallId) {
        self.calls.remove(&id);
    }

    /// `list.clear()` — drop every call.
    pub fn clear(&mut self) {
        self.calls.clear();
    }

    /// How many calls are held.
    pub fn len(&self) -> usize {
        self.calls.len()
    }

    /// Whether no call is held.
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }
}

/// `build_error(MEMORY_GRAPH_INVOKE_LLM_FAILED, error_msg=…)` (`:266`).
///
/// `pub(crate)` rather than private: `graph_memory::base`'s retry loop is the
/// second raiser (`base.py:266` is upstream's only one).
pub(crate) fn invoke_error(error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(StatusCode::MemoryGraphInvokeLlmFailed)
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

// ---- DeferredRelationUpdate (states.py:156) ----

/// Which end of a relation a deferred update replaces (`base.py:436-486`
/// passes the literal `"lhs"` / `"rhs"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelationSide {
    /// `"lhs"`.
    Lhs,
    /// `"rhs"`.
    Rhs,
}

impl RelationSide {
    /// `setattr(relation, side, uuid)` (`base.py:479`).
    pub fn apply(self, relation: &mut Relation, uuid: String) {
        match self {
            Self::Lhs => relation.lhs = uuid,
            Self::Rhs => relation.rhs = uuid,
        }
    }
}

/// One `(relation, side, uuid)` of `relation_deferred_updates` (`:156`).
#[derive(Clone, Debug)]
pub struct DeferredRelationUpdate {
    /// The relation whose endpoint changes.
    pub relation: Relation,
    /// Which endpoint.
    pub side: RelationSide,
    /// The uuid it becomes.
    pub target_uuid: String,
}

// ---- GraphMemState (states.py:147) ----

/// `GraphMemState` (`:147-190`) — everything one add accumulates.
#[derive(Default)]
pub struct GraphMemState {
    // Task buffers (deferred update or concurrency).
    /// `tasks` (`:152`) — the LLM calls in flight.
    pub tasks: Vec<LlmCallId>,
    /// `merging_tasks` (`:153`).
    pub merging_tasks: Vec<LlmCallId>,
    /// `merging_tasks_entities` (`:154`) — what each merge task works toward.
    pub merging_tasks_entities: BTreeMap<LlmCallId, Entity>,
    /// `pending_merge` (`:155`) — uuid to the merge task that must finish
    /// before that entity is summarised.
    pub pending_merge: BTreeMap<String, LlmCallId>,
    /// `relation_deferred_updates` (`:156`) — endpoint replacements held back
    /// until the relation filter has run.
    pub relation_deferred_updates: BTreeMap<String, Vec<DeferredRelationUpdate>>,
    /// `relation_filter_tasks` (`:157`) — each filter task and what it filters.
    pub relation_filter_tasks: BTreeMap<LlmCallId, (Entity, Vec<Relation>)>,
    /// The calls those ids name (divergence 3).
    pub inflight: InflightLlmCalls,

    // General-purpose temporary buffers (divergence 2).
    /// `to_remove` (`:160`) — the relations that came out of
    /// [`classify_relations_extracted`] as removals.
    pub to_remove: Vec<Relation>,
    /// `tmp_buffer`, as `persist_to_db` uses it (`:245-253`).
    pub entities_to_reembed: Vec<Entity>,
    /// `tmp_buffer`, as the post-processing passes use it.
    pub uuids_to_resolve: Vec<String>,
    /// `tmp_buffer`, as [`classify_relations_extracted`] uses it (`:338`).
    pub relation_contents_to_embed: Vec<String>,

    // Special-purpose temporary buffers.
    /// `updated_entities_in_current_ep` (`:164`).
    pub updated_entities_in_current_ep: Vec<Entity>,
    /// `retrieved_entities` (`:165`).
    pub retrieved_entities: BTreeMap<String, Entity>,
    /// `retrieved_relations` (`:166`).
    pub retrieved_relations: BTreeMap<String, Relation>,
    /// `faulty_relations` (`:167`).
    pub faulty_relations: BTreeMap<String, Relation>,
    /// `merge_infos` (`:168`) — uuid to the merge it is the target of.
    pub merge_infos: BTreeMap<String, EntityMerge>,

    // Changes to memory.
    /// `mem_update` (`:171`).
    pub mem_update: GraphMemUpdate,
    /// `mem_update_skip_embed` (`:172`) — rows the caller embedded already.
    pub mem_update_skip_embed: GraphMemUpdate,

    // Shared variables / dictionaries.
    /// `current_timestamp` (`:175`), now.
    pub current_timestamp: i64,
    /// `reference_timestamp` (`:176`), 0.
    pub reference_timestamp: i64,
    /// `lookup_table` (`:177`).
    pub lookup_table: LookupTables,
    /// `extras` (`:178`).
    pub extras: Map<String, Value>,
    /// `strategy` (`:179`).
    pub strategy: AddMemStrategy,
    /// `prompting` (`:180`).
    pub prompting: GraphMemPrompting,
    /// `entity_types` (`:181`) — the add fills this in.
    pub entity_types: Vec<EntityDef>,
    /// `episode_type` (`:182`).
    pub episode_type: EpisodeType,
    /// `content` (`:183`).
    pub content: String,
    /// `history` (`:184`).
    pub history: String,
}

impl GraphMemState {
    /// `clear_references` (`:186-190`) — let go of everything this add
    /// accumulated (divergence 1).
    ///
    /// The merges are cleared first, as upstream does, then every field
    /// reflection would reach. `mem_update`, `mem_update_skip_embed`,
    /// `strategy`, the scalars and the two strings are deliberately left
    /// alone: none of them has a `clear` upstream.
    pub fn clear_references(&mut self) {
        for merge_info in self.merge_infos.values_mut() {
            merge_info.clear();
        }
        self.tasks.clear();
        self.merging_tasks.clear();
        self.merging_tasks_entities.clear();
        self.pending_merge.clear();
        self.relation_deferred_updates.clear();
        self.relation_filter_tasks.clear();
        self.inflight.clear();
        self.to_remove.clear();
        self.entities_to_reembed.clear();
        self.uuids_to_resolve.clear();
        self.relation_contents_to_embed.clear();
        self.updated_entities_in_current_ep.clear();
        self.retrieved_entities.clear();
        self.retrieved_relations.clear();
        self.faulty_relations.clear();
        self.merge_infos.clear();
        self.lookup_table.clear();
        self.extras.clear();
        self.prompting.clear();
        self.entity_types.clear();
    }
}

impl std::fmt::Debug for GraphMemState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GraphMemState")
            .field("tasks", &self.tasks)
            .field("merging_tasks", &self.merging_tasks)
            .field("pending_merge", &self.pending_merge)
            .field("current_timestamp", &self.current_timestamp)
            .field("reference_timestamp", &self.reference_timestamp)
            .field("episode_type", &self.episode_type)
            .finish_non_exhaustive()
    }
}

impl GraphMemState {
    /// A state as `GraphMemState()` builds it (`:147-184`), with the clock
    /// read once for `current_timestamp`.
    pub fn new() -> Self {
        Self {
            current_timestamp: get_current_utc_timestamp(),
            prompting: GraphMemPrompting::default(),
            ..Self::default()
        }
    }
}

// ---- batch_embed (states.py:212) ----

/// A graph row that can be embedded (`fetch_embed_task`, `:223`) — the
/// `(attribute, text)` pairs to embed and the setter that takes the answer
/// back.
///
/// Upstream's triples carry the object itself because its caller zips by
/// identity (`graph_object.rs`, divergence 5); a method already has `self`,
/// and the consumer holds the objects in a slice it can index.
pub trait GraphObject: Send {
    /// `fetch_embed_task()` — `(attribute, text)` per embedded field.
    fn embed_tasks(&self) -> Vec<(&'static str, &str)>;

    /// `setattr(obj, attribute, embedding)` (`:235`).
    fn set_embedding(&mut self, attribute: &str, embedding: Vec<f64>);
}

impl GraphObject for Entity {
    fn embed_tasks(&self) -> Vec<(&'static str, &str)> {
        Entity::embed_tasks(self)
    }

    fn set_embedding(&mut self, attribute: &str, embedding: Vec<f64>) {
        match attribute {
            "name_embedding" => self.name_embedding = Some(embedding),
            _ => self.content_embedding = Some(embedding),
        }
    }
}

impl GraphObject for Relation {
    fn embed_tasks(&self) -> Vec<(&'static str, &str)> {
        Relation::embed_tasks(self)
    }

    fn set_embedding(&mut self, _attribute: &str, embedding: Vec<f64>) {
        self.content_embedding = Some(embedding);
    }
}

impl GraphObject for Episode {
    fn embed_tasks(&self) -> Vec<(&'static str, &str)> {
        Episode::embed_tasks(self)
    }

    fn set_embedding(&mut self, _attribute: &str, embedding: Vec<f64>) {
        self.content_embedding = Some(embedding);
    }
}

/// `batch_embed` (`:212-238`) — embed every field of every object, answering
/// whether the whole batch went through.
///
/// Upstream answers `[]` on success and `list(data)` on failure; the caller
/// only ever tests falsiness, so the port answers the test itself. On failure
/// nothing is written, as upstream sets no attribute after its `try` raises.
pub async fn batch_embed(
    objects: &mut [&mut dyn GraphObject],
    embedder: Arc<dyn EmbeddingBackend>,
    batch_size: i64,
) -> bool {
    if objects.is_empty() {
        return true;
    }
    // `:221-226` — `(index, attribute, text)` per embedded field.
    let mut tasks: Vec<(usize, &'static str, String)> = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        for (attribute, text) in object.embed_tasks() {
            tasks.push((index, attribute, text.to_string()));
        }
    }
    if tasks.is_empty() {
        return true;
    }
    let texts: Vec<String> = tasks.iter().map(|(_, _, text)| text.clone()).collect();
    match embedder.embed_documents(&texts, Some(batch_size)).await {
        Ok(embeddings) => {
            // `:234-235` — `zip` stops at the shorter of the two.
            for ((index, attribute, _), embedding) in tasks.iter().zip(embeddings) {
                objects[*index].set_embedding(attribute, embedding);
            }
            true
        }
        Err(_) => false,
    }
}

// ---- persist_to_db (states.py:241) ----

/// `persist_to_db` (`:241-311`) — embed what the add accumulated and write it.
///
/// The rows that arrived already embedded (`mem_update_skip_embed`) are
/// validated first: an entity missing an embedding moves over to `mem_update`
/// so the loops below embed it. Then the two retry loops — one halving the new
/// episode's content each time, for the context limit upstream suspects — and
/// the writes. The `block_keyboard_interrupt` wrapper is not ported
/// (divergence 4).
pub async fn persist_to_db(
    store: &dyn MemoryGraphStore,
    state: &mut GraphMemState,
    config: &GraphStoreConfig,
) -> Result<(), BaseError> {
    // `:244-253` — validate the already-embedded entities.
    state.entities_to_reembed.clear();
    for entity in &state.mem_update_skip_embed.updated_entity {
        if entity.content_embedding.is_none() || entity.name_embedding.is_none() {
            state.entities_to_reembed.push(entity.clone());
        }
    }
    for entity in &state.entities_to_reembed {
        if !state.mem_update.updated_entity.contains(entity) {
            state.mem_update.updated_entity.push(entity.clone());
        }
    }
    // `:251-253` — `while entity in …: remove(entity)` drops every equal row.
    for entity in &state.entities_to_reembed {
        state
            .mem_update_skip_embed
            .updated_entity
            .retain(|kept| kept != entity);
    }

    let embedder = store.embedder();

    // `:255-269` — the new and updated rows.
    {
        let mut objects: Vec<&mut dyn GraphObject> = Vec::new();
        objects.extend(
            state
                .mem_update
                .added_entity
                .iter_mut()
                .map(|row| row as &mut dyn GraphObject),
        );
        objects.extend(
            state
                .mem_update
                .added_relation
                .iter_mut()
                .map(|row| row as &mut dyn GraphObject),
        );
        objects.extend(
            state
                .mem_update
                .updated_entity
                .iter_mut()
                .map(|row| row as &mut dyn GraphObject),
        );
        if !retry_embed(
            &mut objects,
            embedder.as_ref(),
            config.embed_batch_size,
            config.request_max_retries,
        )
        .await
        {
            return Err(embedding_error("Unable to access embedding service"));
        }
    }

    // `:271-286` — the new episode, halved on every retry.
    {
        let mut embedded = false;
        let mut retries = config.request_max_retries;
        while retries > 0 {
            let mut objects: Vec<&mut dyn GraphObject> = state
                .mem_update
                .added_episode
                .iter_mut()
                .map(|row| row as &mut dyn GraphObject)
                .collect();
            let ok = match embedder.as_ref() {
                Some(embedder) => {
                    batch_embed(&mut objects, Arc::clone(embedder), config.embed_batch_size).await
                }
                // Divergence 5 — no embedder is a failure, unless there is
                // nothing to embed.
                None => objects.is_empty(),
            };
            drop(objects);
            if ok {
                embedded = true;
                break;
            }
            if let Some(episode) = state.mem_update.added_episode.first_mut() {
                // `:280` — Python slices characters, so this counts characters.
                let half = episode.content.chars().count() / 2;
                episode.content = episode.content.chars().take(half).collect();
            }
            retries -= 1;
        }
        if !embedded {
            return Err(embedding_error(
                "Unable to access embedding service for new episode, maybe exceeding context limit",
            ));
        }
    }

    // `:288-311` — the writes, in upstream's order. `GraphAddOptions::buffered`
    // is exactly the `flush=False, no_embed=True` shape every one of them uses.
    store
        .add_entity(
            &state.mem_update.added_entity,
            GraphAddOptions::buffered(false),
        )
        .await?;
    store
        .add_relation(
            &state.mem_update.added_relation,
            GraphAddOptions::buffered(false),
        )
        .await?;
    store
        .add_episode(
            &state.mem_update.added_episode,
            GraphAddOptions::buffered(false),
        )
        .await?;
    store
        .add_entity(
            &state.mem_update.updated_entity,
            GraphAddOptions::buffered(true),
        )
        .await?;

    if !state.mem_update_skip_embed.updated_episode.is_empty() {
        store
            .add_episode(
                &state.mem_update_skip_embed.updated_episode,
                GraphAddOptions::buffered(true),
            )
            .await?;
    }
    if !state.mem_update_skip_embed.updated_entity.is_empty() {
        store
            .add_entity(
                &state.mem_update_skip_embed.updated_entity,
                GraphAddOptions::buffered(true),
            )
            .await?;
    }
    if !state.mem_update_skip_embed.updated_relation.is_empty() {
        store
            .add_relation(
                &state.mem_update_skip_embed.updated_relation,
                GraphAddOptions::buffered(true),
            )
            .await?;
    }
    if !state.mem_update.removed_entity.is_empty() {
        store
            .delete(GraphDeleteRequest {
                collection: ENTITY_COLLECTION.to_string(),
                ids: Some(state.mem_update.removed_entity.iter().cloned().collect()),
                expr: None,
            })
            .await?;
    }
    if !state.mem_update.removed_relation.is_empty() {
        store
            .delete(GraphDeleteRequest {
                collection: RELATION_COLLECTION.to_string(),
                ids: Some(state.mem_update.removed_relation.iter().cloned().collect()),
                expr: None,
            })
            .await?;
    }
    Ok(())
}

/// One retry loop (`:259-269`, `:273-286`) — answer whether the batch went
/// through within `retries` attempts.
async fn retry_embed(
    objects: &mut [&mut dyn GraphObject],
    embedder: Option<&Arc<dyn EmbeddingBackend>>,
    batch_size: i64,
    retries: i64,
) -> bool {
    let mut remaining = retries;
    while remaining > 0 {
        let ok = match embedder {
            Some(embedder) => batch_embed(objects, Arc::clone(embedder), batch_size).await,
            // Divergence 5 — no embedder fails, unless there is nothing to do.
            None => objects.is_empty(),
        };
        if ok {
            return true;
        }
        remaining -= 1;
    }
    // `while … else:` — the loop ran out without breaking.
    false
}

/// `build_error(MEMORY_GRAPH_EMBEDDING_CALL_FAILED, error_msg=…)` (`:266`).
fn embedding_error(error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    StatusCodeTemplate::new(StatusCode::MemoryGraphEmbeddingCallFailed)
        .with("error_msg", Value::from(error_msg.clone()))
        .build(error_msg)
}

// ---- classify_relations_extracted (states.py:314) ----

/// `classify_relations_extracted` (`:314-338`) — sort the extracted relations
/// into the ones that stay and the ones that go, and fold each merge's
/// relations into its target.
///
/// `entities` is the caller's live entity list: upstream reaches the entity a
/// self-pointing relation points at through `relation.lhs`, and with uuids
/// instead of references (divergence 6) the lookup has to be handed in. Every
/// entity carrying that uuid is updated, which is what upstream's single
/// shared object amounts to once the slots hold clones; when no entity carries
/// it, the update is skipped where upstream would raise `AttributeError`.
///
/// `relations` is taken by `&mut` because upstream writes `relation.language`
/// onto each one.
///
/// The merge target's relation list (`:325`) is written onto the map's copy,
/// every matching entity in `entities` and the hands-off `lookup_table` entry,
/// which is what upstream's single shared object reaches (the port's slots
/// hold clones).
pub fn classify_relations_extracted(
    relations: &mut [Relation],
    entities: &mut [Entity],
    state: &mut GraphMemState,
) {
    // `:317-325` — per merge, keep the relations that do not point at one
    // entity from both ends, and hand the kept uuids to the target.
    //
    // The union is collected first because upstream writes it onto one shared
    // object that the state's map *and* the caller's list both hold; the port's
    // slots hold clones, so after the map is updated the same list is written
    // onto every entity carrying the uuid (see the doc comment).
    let mut merged_relations: Vec<(String, Vec<String>)> = Vec::new();
    for merge_info in state.merge_infos.values_mut() {
        for relation in &merge_info.new_relations {
            if relation.lhs != relation.rhs {
                merge_info.relations_to_keep.insert(relation.uuid.clone());
            } else {
                state
                    .mem_update
                    .removed_relation
                    .insert(relation.uuid.clone());
            }
        }
        // `:325` — `list(relations_to_keep ∪ target.relations)` (divergence 7).
        let mut union = merge_info.relations_to_keep.clone();
        union.extend(merge_info.target.relations.iter().cloned());
        let union: Vec<String> = union.into_iter().collect();
        merge_info.target.relations = union.clone();
        merged_relations.push((merge_info.target.uuid.clone(), union));
    }
    for (uuid, relations) in merged_relations {
        for entity in entities.iter_mut().filter(|entity| entity.uuid == uuid) {
            entity.relations = relations.clone();
        }
        if let Some(entity) = state.lookup_table.entities.get_mut(&uuid) {
            entity.relations = relations;
        }
    }

    // `:327-338` — per extracted relation.
    state.relation_contents_to_embed.clear();
    for relation in relations.iter_mut() {
        relation.language = state.prompting.language.clone();
        if relation.content.trim().is_empty() {
            state.to_remove.push(relation.clone());
        } else if relation.lhs == relation.rhs {
            // `:334-335` — the fact becomes a bullet of the entity's content.
            let suffix = relation.content.as_str();
            for entity in entities
                .iter_mut()
                .filter(|entity| entity.uuid == relation.lhs)
            {
                let content = entity.content.strip_suffix('\n').unwrap_or(&entity.content);
                entity.content = format!("{content}\n- {suffix}");
            }
            state.to_remove.push(relation.clone());
        } else {
            state
                .relation_contents_to_embed
                .push(relation.content.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::graph::extraction::entity_type_definition::HUMAN_ENTITY;
    use crate::memory::storage::testing::DeterministicEmbedding;
    use serde_json::json;

    fn entity(uuid: &str, name: &str) -> Entity {
        let mut entity = Entity::new(uuid, 0);
        entity.name = name.to_string();
        entity
    }

    fn relation(uuid: &str, lhs: &str, rhs: &str, content: &str) -> Relation {
        let mut relation = Relation::new(uuid, 0);
        relation.lhs = lhs.to_string();
        relation.rhs = rhs.to_string();
        relation.content = content.to_string();
        relation
    }

    fn embedder(dimension: i64) -> Arc<dyn EmbeddingBackend> {
        Arc::new(DeterministicEmbedding::new(dimension))
    }

    // ---- the data ----

    #[test]
    fn a_union_concatenates_lists_and_unions_sets() {
        // :113-123.
        let left = GraphMemUpdate {
            added_entity: vec![entity("e1", "Alice")],
            removed_entity: BTreeSet::from(["x".to_string()]),
            ..GraphMemUpdate::default()
        };
        let right = GraphMemUpdate {
            added_entity: vec![entity("e2", "Bob")],
            removed_entity: BTreeSet::from(["y".to_string()]),
            added_relation: vec![Relation::new("r1", 0)],
            ..GraphMemUpdate::default()
        };
        let union = left | right;
        assert_eq!(union.added_entity.len(), 2);
        assert_eq!(union.added_relation.len(), 1);
        assert_eq!(
            union.removed_entity,
            BTreeSet::from(["x".to_string(), "y".to_string()])
        );
    }

    #[test]
    fn a_lookup_table_builds_a_row_once_and_reuses_it() {
        // :54-79.
        let mut tables = LookupTables::default();
        let row = json!({"uuid": "e1", "created_at": 5, "name": "Alice"});
        let row = row.as_object().unwrap();
        tables.get_entity(row).expect("builds").name = "Alice A.".to_string();
        // The second read answers the object the first one returned.
        assert_eq!(tables.get_entity(row).expect("reuses").name, "Alice A.");
        assert_eq!(tables.entities.len(), 1);
    }

    #[test]
    fn a_lookup_table_row_without_a_uuid_is_an_error() {
        // :59 — a `KeyError` upstream (divergence 8).
        let mut tables = LookupTables::default();
        let row = json!({"created_at": 5});
        let error = tables
            .get_entity(row.as_object().unwrap())
            .expect_err("no uuid");
        assert!(error.to_string().contains("uuid"), "{error}");
    }

    #[test]
    fn the_three_lookup_tables_are_separate() {
        // :50-52.
        let mut tables = LookupTables::default();
        let entity_row = json!({"uuid": "same", "created_at": 1, "name": "Alice"});
        let episode_row = json!({"uuid": "same", "created_at": 1, "content": "hi"});
        tables
            .get_entity(entity_row.as_object().unwrap())
            .expect("entity");
        tables
            .get_episode(episode_row.as_object().unwrap())
            .expect("episode");
        assert_eq!(tables.entities.len(), 1);
        assert_eq!(tables.episodes.len(), 1);
        assert!(tables.relations.is_empty());
    }

    #[test]
    fn a_merge_clears_its_containers_but_not_its_target() {
        // :95-97 — `target` has no `clear` upstream (divergence 1).
        let mut merge = EntityMerge::new(entity("e1", "Alice"));
        merge
            .source
            .insert("e2".to_string(), entity("e2", "Alice A."));
        merge.new_relations.push(Relation::new("r1", 0));
        merge.relations_to_keep.insert("r1".to_string());
        merge.clear();
        assert!(merge.source.is_empty());
        assert!(merge.new_relations.is_empty());
        assert!(merge.relations_to_keep.is_empty());
        assert_eq!(merge.target.uuid, "e1");
    }

    #[test]
    fn the_prompting_schemas_come_from_the_language_table() {
        // :131-140 — the default factory is `response_format()`, the CN one.
        let prompting = GraphMemPrompting::default();
        assert_eq!(prompting.language, "cn");
        assert!(prompting
            .schema_entity_extraction
            .get("json_schema")
            .is_some());
        assert!(prompting
            .schema_relation_filter
            .get("json_schema")
            .is_some());
    }

    #[test]
    fn clearing_the_prompting_empties_the_four_schemas() {
        // :142-144.
        let mut prompting = GraphMemPrompting::default();
        prompting.clear();
        assert_eq!(prompting.schema_entity_extraction, json!({}));
        assert_eq!(prompting.schema_entity_dedupe, json!({}));
        assert_eq!(prompting.schema_relation_merge, json!({}));
        assert_eq!(prompting.schema_relation_filter, json!({}));
        // The languages have no `clear` (:137-140).
        assert_eq!(prompting.language, "cn");
    }

    #[test]
    fn a_fresh_state_reads_the_clock_and_the_cn_schemas() {
        // :147-184.
        let state = GraphMemState::new();
        assert!(state.current_timestamp > 0);
        assert_eq!(state.reference_timestamp, 0);
        assert_eq!(state.episode_type, EpisodeType::Conversation);
        assert_eq!(state.prompting.language, "cn");
        assert!(state.entity_types.is_empty());
        assert_eq!(state.strategy.summary_target, 250);
    }

    #[test]
    fn clear_references_lets_go_of_the_buffers_but_not_the_changes() {
        // :186-190 — `mem_update` and the scalars have no `clear`.
        let mut state = GraphMemState::new();
        state.tasks.push(LlmCallId(7));
        state
            .relation_deferred_updates
            .insert("e1".to_string(), Vec::new());
        state.to_remove.push(Relation::new("r1", 0));
        state.entities_to_reembed.push(entity("e1", "Alice"));
        state.uuids_to_resolve.push("e1".to_string());
        state.relation_contents_to_embed.push("a fact".to_string());
        state
            .retrieved_entities
            .insert("e1".to_string(), entity("e1", "Alice"));
        state
            .faulty_relations
            .insert("r2".to_string(), Relation::new("r2", 0));
        state
            .merge_infos
            .insert("e1".to_string(), EntityMerge::new(entity("e1", "Alice")));
        state.entity_types.push(HUMAN_ENTITY);
        state
            .lookup_table
            .get_entity(
                &json!({"uuid": "e1", "created_at": 1})
                    .as_object()
                    .unwrap()
                    .clone(),
            )
            .expect("row");
        state.extras.insert("k".to_string(), json!(1));
        state.mem_update.added_entity.push(entity("e1", "Alice"));

        state.clear_references();

        assert!(state.tasks.is_empty());
        assert!(state.merging_tasks.is_empty());
        assert!(state.merging_tasks_entities.is_empty());
        assert!(state.pending_merge.is_empty());
        assert!(state.relation_deferred_updates.is_empty());
        assert!(state.relation_filter_tasks.is_empty());
        assert!(state.inflight.is_empty());
        assert!(state.to_remove.is_empty());
        assert!(state.entities_to_reembed.is_empty());
        assert!(state.uuids_to_resolve.is_empty());
        assert!(state.relation_contents_to_embed.is_empty());
        assert!(state.retrieved_entities.is_empty());
        assert!(state.faulty_relations.is_empty());
        assert!(state.merge_infos.is_empty());
        assert!(state.lookup_table.entities.is_empty());
        assert!(state.extras.is_empty());
        assert!(state.entity_types.is_empty());
        // Not cleared.
        assert_eq!(state.mem_update.added_entity.len(), 1);
        assert_eq!(state.current_timestamp, state.current_timestamp);
    }

    // ---- the calls in flight ----

    #[tokio::test]
    async fn a_call_awaited_twice_answers_the_same_thing() {
        // base.py:916-919 — the barrier, then `tasks.pop()`.
        let mut inflight = InflightLlmCalls::new();
        let id = inflight.spawn(async { Ok(AssistantMessage::new("answer")) });
        let first = inflight.await_call(id).await.expect("first");
        assert_eq!(first.content, json!("answer"));
        inflight.settle(&[id]).await;
        let second = inflight.await_call(id).await.expect("second");
        assert_eq!(second.content, json!("answer"));
    }

    #[tokio::test]
    async fn a_failed_call_is_not_served_twice() {
        // Upstream's second await would raise again; so does this, with the
        // "not in flight" error.
        let mut inflight = InflightLlmCalls::new();
        let id = inflight.spawn(async { Err(invoke_error("the model refused")) });
        assert!(inflight.await_call(id).await.is_err());
        assert!(inflight.await_call(id).await.is_err());
    }

    #[tokio::test]
    async fn forgetting_a_call_drops_it() {
        // base.py:989 — `state.merging_tasks.remove(task)`.
        let mut inflight = InflightLlmCalls::new();
        let id = inflight.spawn(async { Ok(AssistantMessage::new("answer")) });
        assert_eq!(inflight.len(), 1);
        inflight.forget(id);
        assert!(inflight.is_empty());
        assert!(inflight.await_call(id).await.is_err());
    }

    // ---- batch_embed ----

    #[tokio::test]
    async fn batch_embed_sets_every_field() {
        // :228-236.
        let mut alice = entity("e1", "Alice");
        alice.content = "a person".to_string();
        let mut knows = Relation::new("r1", 0);
        knows.content = "Alice knows Bob".to_string();
        {
            let mut objects: Vec<&mut dyn GraphObject> = vec![&mut alice, &mut knows];
            assert!(batch_embed(&mut objects, embedder(4), 10).await);
        }
        // `Entity.fetch_embed_task` answers two fields, `Relation` one.
        assert_eq!(alice.content_embedding.expect("content").len(), 4);
        assert_eq!(alice.name_embedding.expect("name").len(), 4);
        assert_eq!(knows.content_embedding.expect("content").len(), 4);
    }

    #[tokio::test]
    async fn batch_embed_answers_false_and_writes_nothing_on_failure() {
        // :237-238 — the `except` answer, with no `setattr` run.
        let mut alice = entity("e1", "Alice");
        alice.content = "a person".to_string();
        {
            // A zero batch size is the double's one rejection.
            let mut objects: Vec<&mut dyn GraphObject> = vec![&mut alice];
            assert!(!batch_embed(&mut objects, embedder(4), 0).await);
        }
        assert!(alice.content_embedding.is_none());
        assert!(alice.name_embedding.is_none());
    }

    #[tokio::test]
    async fn an_empty_batch_always_goes_through() {
        // :217-218, `:225-226`.
        let mut objects: Vec<&mut dyn GraphObject> = Vec::new();
        assert!(batch_embed(&mut objects, embedder(4), 10).await);
    }

    // ---- persist_to_db ----

    #[tokio::test]
    async fn persist_writes_the_accumulated_rows() {
        // :288-311.
        use crate::memory::graph::memory_graph_store::{EPISODE_COLLECTION, RELATION_COLLECTION};
        use crate::memory::graph::testing::InMemoryGraphStore;

        let store = InMemoryGraphStore::new();
        store.attach_embedder(embedder(4));

        let mut state = GraphMemState::new();
        let mut episode = Episode::new("p1", 0);
        episode.content = "Alice met Bob".to_string();
        state.mem_update.added_episode.push(episode);
        state.mem_update.added_entity.push(entity("e1", "Alice"));
        state.mem_update.added_relation.push(Relation::new("r1", 0));

        persist_to_db(&store, &mut state, &GraphStoreConfig::default())
            .await
            .expect("persists");

        assert_eq!(store.len(ENTITY_COLLECTION), 1);
        assert_eq!(store.len(RELATION_COLLECTION), 1);
        assert_eq!(store.len(EPISODE_COLLECTION), 1);
        // The episode was embedded before it was written.
        assert!(
            store.row(EPISODE_COLLECTION, "p1").expect("stored")["content_embedding"].is_array()
        );
    }

    #[tokio::test]
    async fn persist_deletes_the_removed_rows() {
        // :308-311.
        use crate::memory::graph::memory_graph_store::ENTITY_COLLECTION;
        use crate::memory::graph::testing::InMemoryGraphStore;

        let store = InMemoryGraphStore::new();
        store.attach_embedder(embedder(4));
        store
            .add_entity(&[entity("gone", "Carol")], GraphAddOptions::default())
            .await
            .expect("seeds");

        let mut state = GraphMemState::new();
        state.mem_update.removed_entity.insert("gone".to_string());
        persist_to_db(&store, &mut state, &GraphStoreConfig::default())
            .await
            .expect("persists");
        assert!(store.is_empty(ENTITY_COLLECTION));
    }

    #[tokio::test]
    async fn persist_moves_an_unembedded_row_over_to_be_embedded() {
        // :244-253.
        use crate::memory::graph::testing::InMemoryGraphStore;

        let store = InMemoryGraphStore::new();
        store.attach_embedder(embedder(4));

        let mut state = GraphMemState::new();
        // No embeddings: it must move over to `mem_update.updated_entity` and
        // out of the skip-embed list.
        let mut unembedded = entity("e1", "Alice");
        unembedded.content = "a person".to_string();
        state.mem_update_skip_embed.updated_entity.push(unembedded);

        persist_to_db(&store, &mut state, &GraphStoreConfig::default())
            .await
            .expect("persists");

        assert!(state.mem_update_skip_embed.updated_entity.is_empty());
        assert_eq!(state.mem_update.updated_entity.len(), 1);
        assert_eq!(state.entities_to_reembed.len(), 1);
        assert!(state.mem_update.updated_entity[0]
            .content_embedding
            .is_some());
    }

    #[tokio::test]
    async fn persist_keeps_an_already_embedded_row_where_it_is() {
        // :246-247 — only a missing embedding moves a row.
        use crate::memory::graph::testing::InMemoryGraphStore;

        let store = InMemoryGraphStore::new();
        store.attach_embedder(embedder(4));

        let mut state = GraphMemState::new();
        let mut embedded = entity("e1", "Alice");
        embedded.content_embedding = Some(vec![0.0; 4]);
        embedded.name_embedding = Some(vec![0.0; 4]);
        state.mem_update_skip_embed.updated_entity.push(embedded);

        persist_to_db(&store, &mut state, &GraphStoreConfig::default())
            .await
            .expect("persists");

        assert_eq!(state.mem_update_skip_embed.updated_entity.len(), 1);
        assert!(state.mem_update.updated_entity.is_empty());
    }

    #[tokio::test]
    async fn persist_halves_the_episode_until_it_embeds() {
        // :271-286 — the retry halves the content each time.
        use crate::memory::graph::testing::InMemoryGraphStore;

        let store = InMemoryGraphStore::new();
        // Batch size 0 is the double's rejection: every attempt fails.
        store.attach_embedder(embedder(4));

        let mut state = GraphMemState::new();
        let mut episode = Episode::new("p1", 0);
        episode.content = "abcdefgh".to_string();
        state.mem_update.added_episode.push(episode);

        let config = GraphStoreConfig {
            embed_batch_size: 0,
            request_max_retries: 3,
            ..GraphStoreConfig::default()
        };
        let error = persist_to_db(&store, &mut state, &config)
            .await
            .expect_err("never embeds");
        assert!(
            error.to_string().contains("exceeding context limit"),
            "{error}"
        );
        // Three failures, three halvings: 8 -> 4 -> 2 -> 1.
        assert_eq!(state.mem_update.added_episode[0].content, "a");
    }

    #[tokio::test]
    async fn persist_runs_out_of_retries_on_the_first_loop_too() {
        // :259-269.
        use crate::memory::graph::testing::InMemoryGraphStore;

        let store = InMemoryGraphStore::new();
        store.attach_embedder(embedder(4));
        let mut state = GraphMemState::new();
        state.mem_update.added_entity.push(entity("e1", "Alice"));

        let config = GraphStoreConfig {
            embed_batch_size: 0,
            request_max_retries: 2,
            ..GraphStoreConfig::default()
        };
        let error = persist_to_db(&store, &mut state, &config)
            .await
            .expect_err("never embeds");
        assert!(
            error
                .to_string()
                .contains("Unable to access embedding service"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn persist_without_an_embedder_fails_only_when_there_is_work() {
        // Divergence 5.
        use crate::memory::graph::testing::InMemoryGraphStore;

        let store = InMemoryGraphStore::new();
        let mut state = GraphMemState::new();
        persist_to_db(&store, &mut state, &GraphStoreConfig::default())
            .await
            .expect("nothing to embed");

        state.mem_update.added_entity.push(entity("e1", "Alice"));
        assert!(
            persist_to_db(&store, &mut state, &GraphStoreConfig::default())
                .await
                .is_err()
        );
    }

    // ---- classify_relations_extracted ----

    #[test]
    fn a_self_pointing_relation_becomes_a_bullet_of_its_entity() {
        // :333-336.
        let mut state = GraphMemState::new();
        let mut alice = entity("e1", "Alice");
        alice.content = "a person".to_string();
        let mut entities = vec![alice];
        let mut relations = vec![relation("r1", "e1", "e1", "likes tea")];

        classify_relations_extracted(&mut relations, &mut entities, &mut state);

        assert_eq!(entities[0].content, "a person\n- likes tea");
        assert_eq!(state.to_remove.len(), 1);
        assert_eq!(state.to_remove[0].uuid, "r1");
        assert!(state.relation_contents_to_embed.is_empty());
        // `:330` — every relation carries the prompting language.
        assert_eq!(relations[0].language, "cn");
    }

    #[test]
    fn a_self_pointing_relation_trims_one_trailing_newline() {
        // :334 — `removesuffix("\n")` drops one, not all.
        let mut state = GraphMemState::new();
        let mut alice = entity("e1", "Alice");
        alice.content = "a person\n\n".to_string();
        let mut entities = vec![alice];
        let mut relations = vec![relation("r1", "e1", "e1", "likes tea")];

        classify_relations_extracted(&mut relations, &mut entities, &mut state);
        assert_eq!(entities[0].content, "a person\n\n- likes tea");
    }

    #[test]
    fn an_empty_relation_goes_to_to_remove() {
        // :331-332.
        let mut state = GraphMemState::new();
        let mut entities = vec![entity("e1", "Alice")];
        let mut relations = vec![relation("r1", "e1", "e2", "   ")];

        classify_relations_extracted(&mut relations, &mut entities, &mut state);
        assert_eq!(state.to_remove.len(), 1);
        assert!(state.relation_contents_to_embed.is_empty());
    }

    #[test]
    fn a_kept_relation_offers_its_content_for_embedding() {
        // :337-338.
        let mut state = GraphMemState::new();
        let mut entities = vec![entity("e1", "Alice")];
        let mut relations = vec![relation("r1", "e1", "e2", "likes tea")];

        classify_relations_extracted(&mut relations, &mut entities, &mut state);
        assert_eq!(
            state.relation_contents_to_embed,
            vec!["likes tea".to_string()]
        );
        assert!(state.to_remove.is_empty());
    }

    #[test]
    fn a_merge_keeps_only_the_relations_with_two_ends() {
        // :317-325.
        let mut state = GraphMemState::new();
        let mut merge = EntityMerge::new(entity("e1", "Alice"));
        merge.new_relations = vec![
            relation("r1", "e1", "e2", "knows"),
            relation("r2", "e1", "e1", "is"),
        ];
        merge.target.relations = vec!["old".to_string()];
        state.merge_infos.insert("e1".to_string(), merge);

        let mut entities = Vec::new();
        let mut relations = Vec::new();
        classify_relations_extracted(&mut relations, &mut entities, &mut state);

        let merge = &state.merge_infos["e1"];
        assert_eq!(merge.relations_to_keep, BTreeSet::from(["r1".to_string()]));
        assert_eq!(
            state.mem_update.removed_relation,
            BTreeSet::from(["r2".to_string()])
        );
        // Sorted union of `{"r1"} ∪ {"old"}` (divergence 7).
        assert_eq!(
            merge.target.relations,
            vec!["old".to_string(), "r1".to_string()]
        );
    }

    #[test]
    fn a_self_pointing_relation_with_no_entity_present_is_skipped() {
        // Divergence 6 — upstream would raise `AttributeError`.
        let mut state = GraphMemState::new();
        let mut entities = vec![entity("e2", "Bob")];
        let mut relations = vec![relation("r1", "e1", "e1", "likes tea")];

        classify_relations_extracted(&mut relations, &mut entities, &mut state);
        assert_eq!(entities[0].content, "");
        assert_eq!(state.to_remove.len(), 1);
    }
}
