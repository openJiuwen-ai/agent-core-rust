//! **G's engine body** — the port of
//! `openjiuwen/core/memory/graph/graph_memory/base.py` (1,134 lines).
//!
//! [`GraphMemory`] is the whole graph engine: one `add_memory` call turns an
//! episode into declarations, relations and a merged graph and writes it
//! through the injected [`MemoryGraphStore`]; one `search` call runs a
//! configured strategy over the three collections. Every helper the add uses
//! lives in a sibling module ([`super::states`], [`super::parse_llm_response`],
//! [`super::postprocess_graph_objects`], [`super::utils`],
//! [`super::validate_input`]); this file is the orchestration between them and
//! the two injected faces ([`MemoryGraphStore`], [`Reranker`]) plus the two
//! model faces ([`Model`], [`EmbeddingBackend`]).
//!
//! # Divergences (documented)
//!
//! 1. **The store, the embedder and the LLM client are injected.** Upstream's
//!    `__init__` builds its backend with `GraphStoreFactory.from_config` from a
//!    `GraphConfig` and takes an optional `Model`; the port takes the built
//!    [`MemoryGraphStore`] as its first argument and the model in
//!    [`GraphMemoryConfig`] (D6: no module singletons, the caller holds the
//!    handle). `db_kwargs`, the factory and `self.config` are dropped; the two
//!    config reads (`request_max_retries`, `embed_batch_size`) go through
//!    [`MemoryGraphStore::config`].
//! 2. **`ensure_valid_language` answers a language table, not a code.**
//!    Upstream stores `self.language` as the validated *string*; the port stores
//!    the [`LanguageTable`] and spells the code back out wherever a state wants
//!    one (`self.language.code`). `table_for` recovers the table from a code the
//!    state carries.
//! 3. **`invoke_llm` has no `response_format`, `llm_extra_kwargs` or `**extra`
//!    channel.** `assemble_invoke_params` still builds the request map (with the
//!    output schema, exactly as upstream), but the ported [`Model`] takes its
//!    sampling knobs from the `ModelRequestConfig` it was built with, so the
//!    `response_format` member, `llm_extra_kwargs` and `**extra` are dropped by
//!    the time the client is called. No caller in the ported range passes
//!    `**extra`, so that parameter is not ported at all.
//! 4. **A failed model call is re-raised without a `cause`.** `build_error(...,
//!    cause=e)` keeps the wrapped exception; the port's
//!    [`BaseError`] has no cause chain, so [`super::states::invoke_error`]
//!    carries only the message.
//! 5. **The retry jitter is clock-derived.** Upstream sleeps
//!    `random.random() / 2`; the port has no `rand` dependency and reads the
//!    clock's subsecond field instead.
//! 6. **Locks are `tokio::sync` where they guard an await, `std::sync`
//!    elsewhere.** The per-user locks and the GC lock are async mutexes;
//!    the strategy registry, the reranker slot and the GC timer are plain
//!    mutexes, held for a read or a store and never across an await.
//! 7. **The entity-embedding task is not in `state.tasks`.** That buffer holds
//!    [`AssistantMessage`] calls (divergence 3 of [`super::states`]); the name
//!    embedding is a `Vec<Vec<f64>>` handle the add carries separately, so
//!    `len(state.tasks) <= 1` becomes "no embedding was scheduled".
//! 8. **Clones replace shared objects.** Upstream threads one `Entity` object
//!    through `merge_infos`, the lookup table and the declaration list; the
//!    port's slots hold clones, so the two passes that extend a merge target
//!    write the result back onto every copy that can be observed
//!    (`resolve_entity_merges`, [`super::states::classify_relations_extracted`]).
//! 9. **`asyncio.as_completed` becomes a sequential loop.** The `search`
//!    result is keyed by collection, so completion order is unobservable; a
//!    collection the backend answers no key for becomes an empty list where
//!    upstream would `TypeError`. All three rerank checks now run before the
//!    first search, where upstream runs each just before its own task.
//! 10. **`state.episode_type` is never set from `src_type`.** That is
//!     upstream's own behaviour — the field is declared `EpisodeType.CONVERSATION`
//!     (`states.py:182`) and no line of `add_memory` assigns it — so an episode's
//!     `obj_type` is always `"Conversation"`. Kept as it stands.
//! 11. **`gc.collect()` and the `del …` lines are not mirrored**; the object
//!     counts are the runtime's business.
//! 12. **`_init_state`'s `reference_time` check is the parameter's type.** The
//!     `"reference_time must be a valid datetime object"` raise (`:545-548`)
//!     guards a value the port's `Option<DateTime<FixedOffset>>` cannot carry.
//! 13. **Set-derived orders are first-occurrence orders.** `list(set(...))`
//!     (`_resolve_entity_merges`), `set(...)` indexing
//!     (`_parse_relation_filtering_result`) and `set.intersection`
//!     (`_update_entities_for_relation_removal`) all lose upstream's arbitrary
//!     set order; the port keeps encounter order, which every consumer reads as
//!     a set.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, FixedOffset};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{Map, Value};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use tokio::task::JoinHandle;

use crate::common::exception::BaseError;
use crate::memory::graph::config::{default_strategy, AddMemStrategy, EpisodeType, SearchConfig};
use crate::memory::graph::extraction::base::LanguageTable;
use crate::memory::graph::extraction::entity_type_definition::{
    built_in_entity_types, BUILT_IN_ENTITY_TYPE_REFS,
};
use crate::memory::graph::extraction::extraction_models::{
    EntityDeclaration, ENTITY_DUPLICATION, ENTITY_SUMMARY, MERGE_RELATIONS, RELATION_EXTRACTION,
    RELEVANT_FACTS, TIMEZONE_PREDICTIONS,
};
use crate::memory::graph::extraction::extraction_prompts::{
    dedupe_entity_list, dedupe_relation_list, extract_entity_attributes,
    extract_entity_declaration, extract_relation_declaration, extract_timezone,
    filter_relations_for_merge, merge_existing_entities, ExtractionPrompt,
};
use crate::memory::graph::extraction::parse_response::{ensure_list, parse_json};
use crate::memory::graph::extraction::prompts::entity_extraction_base::{
    ensure_valid_language, language_table,
};
use crate::memory::graph::extraction::prompts::manager::PromptManager;
use crate::memory::graph::graph_object::{Entity, Episode, Relation};
use crate::memory::graph::graph_utils::{
    format_list_of_messages, format_timestamp, DEFAULT_TIMESTAMP_FORMAT,
};
use crate::memory::graph::memory_graph_store::{
    GraphQuery, GraphSearchRequest, MemoryGraphStore, COLLECTIONS, ENTITY_COLLECTION,
    EPISODE_COLLECTION, RELATION_COLLECTION,
};
use crate::memory::graph::query_expr::{
    chain_filters, eq, filter_user, in_list, lte, MatchMode, QueryExpr,
};
use crate::memory::graph::result_ranking::WeightedRankConfig;
use crate::memory::storage::embedding::EmbeddingBackend;
use crate::memory::storage::reranker::Reranker;
use crate::models::message::{AssistantMessage, BaseMessage};
use crate::models::model::Model;

use super::parse_llm_response::{parse_all_relations, resolve_entities, EntityLike};
use super::postprocess_graph_objects::{
    create_episode, dedupe_in_order, parse_relation_uuids_to_remove, process_entities,
    process_relations, validate_entities_episodes, DedupeRelationTask,
};
use super::states::{
    classify_relations_extracted, invoke_error, persist_to_db, DeferredRelationUpdate, EntityMerge,
    GraphMemState, GraphMemUpdate, LlmCallId, RelationSide,
};
use super::utils::{assemble_invoke_params, is_truthy, msg2dict, update_entity};
use super::validate_input::{validate_add_memory_input, validate_search_input};

/// `_STORE_TYPE` (`:79`) — this file's store label.
///
/// Note the *other* store label: `utils.rs`'s errors carry `"graph memory"`
/// (`utils.py:33`) where this file, `validate_input.rs` and the store double
/// all carry `"graph mem store"`. Both are upstream's; the port keeps each on
/// the file that raises it.
const STORE_TYPE: &str = "graph mem store";

/// `build_error(MEMORY_STORE_VALIDATION_INVALID, store_type=_STORE_TYPE,
/// error_msg=…)` — this file's validation error.
fn validation_error(error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    crate::common::exception::StatusCodeTemplate::new(
        crate::common::exception::StatusCode::MemoryStoreValidationInvalid,
    )
    .with("store_type", Value::from(STORE_TYPE))
    .with("error_msg", Value::from(error_msg.clone()))
    .build(error_msg)
}

/// `format_list_of_messages`'s default template (`store/graph/utils.py:113`).
const DEFAULT_MESSAGE_TEMPLATE: &str = "{role}: {content}\n";

/// `{"user", "assistant", "User", "Assistant", "USER", "ASSISTANT"}`
/// (`:691`) — the role names an extracted declaration may never carry.
const ENTITY_NAME_EXCLUSIONS: [&str; 6] = [
    "user",
    "assistant",
    "User",
    "Assistant",
    "USER",
    "ASSISTANT",
];

/// One `embed_documents` call for a batch of entity names (`:731-735`).
type EmbedTask = JoinHandle<Result<Vec<Vec<f64>>, BaseError>>;

/// The content one `add_memory` call carries (`base.py:229`) — a string, or a
/// conversation the engine renders through the message template.
#[derive(Clone, Debug, PartialEq)]
pub enum EpisodeContent {
    /// `content: str`.
    Text(String),
    /// `content: list[BaseMessage | dict]`.
    Messages(Vec<super::utils::MessageLike>),
}

/// What [`GraphMemory::search`] answers (`:404`) — one optional list per
/// collection, present only when that collection was searched.
///
/// Upstream answers a `dict[str, list[tuple[float, BaseGraphObject]]]` the
/// caller indexes; the port names the three keys as fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchResults {
    /// `ENTITY_COLLECTION` (`base.py:407`).
    pub entities: Option<Vec<(f64, Entity)>>,
    /// `RELATION_COLLECTION`.
    pub relations: Option<Vec<(f64, Relation)>>,
    /// `EPISODE_COLLECTION`.
    pub episodes: Option<Vec<(f64, Episode)>>,
}

/// `GraphMemory.__init__`'s keyword arguments (`:91-102`, divergence 1).
#[derive(Default)]
pub struct GraphMemoryConfig {
    /// `llm_client` — the model every extraction call runs on.
    pub llm_client: Option<Arc<Model>>,
    /// `llm_structured_output` (`:97`), upstream default `True` — whether the
    /// output schema is requested (divergence 3).
    pub llm_structured_output: bool,
    /// `reranker` (`:98`) — the cross-encoder a `rerank` strategy needs.
    pub reranker: Option<Arc<dyn Reranker>>,
    /// `extraction_strategy` (`:99`), upstream default `DEFAULT_STRATEGY`.
    pub extraction_strategy: Option<AddMemStrategy>,
    /// `llm_extra_kwargs` (`:101`) — merged into every request upstream; kept
    /// as provenance only (divergence 3).
    pub llm_extra_kwargs: Option<Map<String, Value>>,
    /// `language` (`:102`), default `"cn"`.
    pub language: String,
    /// `debug` (`:103`) — log every template and its answer.
    pub debug: bool,
}

impl GraphMemoryConfig {
    /// The defaults of `__init__`'s signature, with `llm_structured_output`
    /// on as upstream has it.
    pub fn new() -> Self {
        Self {
            llm_client: None,
            llm_structured_output: true,
            reranker: None,
            extraction_strategy: None,
            llm_extra_kwargs: None,
            language: "cn".to_string(),
            debug: false,
        }
    }
}

/// Python `GraphMemory` (`:85`) — the graph memory engine.
pub struct GraphMemory {
    /// `db_backend` (`:124`) — the injected face 10.
    db_backend: Arc<dyn MemoryGraphStore>,
    /// `llm_client` (`:128`).
    llm_client: Option<Arc<Model>>,
    /// `llm_extra_kwargs` (`:130`) — held, never applied (divergence 3).
    #[allow(dead_code)]
    llm_extra_kwargs: Option<Map<String, Value>>,
    /// `llm_structured_output` (`:131`).
    llm_structured_output: bool,
    /// `reranker` (`:126`).
    reranker: Mutex<Option<Arc<dyn Reranker>>>,
    /// `default_extraction_strategy` (`:120`).
    default_extraction_strategy: AddMemStrategy,
    /// `language` (`:122`) — the validated table (divergence 2).
    language: &'static LanguageTable,
    /// `debug` (`:135`).
    debug: bool,
    /// `_search_strategies` (`:139`) — name to the three configs in
    /// `[entity, relation, episode]` order.
    search_strategies: Mutex<BTreeMap<String, [SearchConfig; 3]>>,
    /// `_lock` (`:132`) — serializes the GC block.
    lock: AsyncMutex<()>,
    /// `_user_locks` (`:133`) — one lock per user, so one user's adds serialize.
    user_locks: Mutex<BTreeMap<String, Arc<AsyncMutex<()>>>>,
    /// `_semaphore` (`:148`) — the concurrency cap on LLM calls.
    semaphore: Arc<Semaphore>,
    /// `metric_is_sim` (`:137`).
    metric_is_sim: bool,
    /// `time_till_next_gc` (`:136`), 300 seconds.
    time_till_next_gc: f64,
    /// `_last_gc` (`:145`).
    last_gc: Mutex<f64>,
    /// `TemplateManager()` (`:221`) — the prompt templates the builders read.
    prompts: PromptManager,
}

impl GraphMemory {
    /// `__init__` (`:91-148`, divergences 1, 2, 6) — the store arrives built,
    /// the language is validated against the store's own column width.
    pub fn new(
        db_backend: Arc<dyn MemoryGraphStore>,
        config: GraphMemoryConfig,
    ) -> Result<Self, BaseError> {
        let language = ensure_valid_language(
            &config.language,
            db_backend.config().db_storage_config.language,
        )?;
        // `self.db_backend.config.max_concurrent or 8` (`:147`); a
        // non-positive count cannot make a `Semaphore`, so it also reads as 8
        // (upstream would raise for a negative).
        let max_concurrent = db_backend.config().max_concurrent;
        let concurrency_limit = if max_concurrent > 0 {
            max_concurrent as usize
        } else {
            8
        };
        let metric_is_sim = db_backend.return_similarity_score();
        let mut search_strategies = BTreeMap::new();
        search_strategies.insert("default".to_string(), default_search_strategies());
        Ok(Self {
            db_backend,
            llm_client: config.llm_client,
            llm_extra_kwargs: config.llm_extra_kwargs,
            llm_structured_output: config.llm_structured_output,
            reranker: Mutex::new(config.reranker),
            default_extraction_strategy: config
                .extraction_strategy
                .unwrap_or_else(default_strategy),
            language,
            debug: config.debug,
            search_strategies: Mutex::new(search_strategies),
            lock: AsyncMutex::new(()),
            user_locks: Mutex::new(BTreeMap::new()),
            semaphore: Arc::new(Semaphore::new(concurrency_limit)),
            metric_is_sim,
            time_till_next_gc: 300.0,
            last_gc: Mutex::new(now_secs()),
            prompts: PromptManager::new(),
        })
    }

    // ---- embedder / reranker / strategies (:150-215) ----

    /// `embedder` (`:151-153`) — the store's embedder, once attached.
    pub fn embedder(&self) -> Option<Arc<dyn EmbeddingBackend>> {
        self.db_backend.embedder()
    }

    /// `attach_embedder` (`:155-157`).
    pub fn attach_embedder(&self, embedder: Arc<dyn EmbeddingBackend>) {
        self.db_backend.attach_embedder(embedder);
    }

    /// `attach_reranker` (`:159-169`).
    ///
    /// Upstream tests `isinstance(reranker, Reranker)` and raises otherwise;
    /// the parameter type makes a non-reranker unrepresentable, so only the
    /// store remains.
    pub fn attach_reranker(&self, reranker: Arc<dyn Reranker>) {
        *self.reranker.lock().expect("lock") = Some(reranker);
    }

    /// `register_search_strategy` (`:171-215`, divergence 1) — register a named
    /// strategy, or fail when the name is taken and `force` is off.
    pub fn register_search_strategy(
        &self,
        name: &str,
        search_entity: Option<SearchConfig>,
        search_relation: Option<SearchConfig>,
        search_episode: Option<SearchConfig>,
        force: bool,
    ) -> Result<(), BaseError> {
        // `:194-200` — the `isinstance` guard is the parameters' type.
        if name.is_empty() {
            return Err(validation_error(
                "Search config cannot be registered as an empty value.",
            ));
        }
        let mut strategies = self.search_strategies.lock().expect("lock");
        if strategies.contains_key(name) && !force {
            return Err(validation_error(format!(
                "Search config with name [{name}] already exists."
            )));
        }
        strategies.insert(
            name.to_string(),
            [
                search_entity.unwrap_or_else(default_search_entity),
                search_relation.unwrap_or_else(default_search_relation),
                search_episode.unwrap_or_else(default_search_episode),
            ],
        );
        Ok(())
    }

    /// `_ensure_user_lock` (`:216-220`).
    fn ensure_user_lock(&self, user_id: &str) {
        self.user_locks
            .lock()
            .expect("lock")
            .entry(user_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())));
    }

    /// The per-user lock `user_id` was registered under.
    fn user_lock(&self, user_id: &str) -> Arc<AsyncMutex<()>> {
        Arc::clone(
            self.user_locks
                .lock()
                .expect("lock")
                .get(user_id)
                .expect("ensure_user_lock inserted it"),
        )
    }

    // ---- add_memory (:222-367) ----

    /// `add_memory` (`:222-367`) — extract `content` into the graph under
    /// `user_id` and answer what changed.
    ///
    /// Split from [`add_memory_locked`](Self::add_memory_locked) so the GC
    /// block runs with *both* the user lock and the engine lock released, as
    /// upstream's two `async with` blocks do.
    pub async fn add_memory(
        self: &Arc<Self>,
        src_type: EpisodeType,
        user_id: &str,
        content: EpisodeContent,
        content_fmt_kwargs: Option<&BTreeMap<String, String>>,
        reference_time: Option<DateTime<FixedOffset>>,
    ) -> Result<GraphMemUpdate, BaseError> {
        self.ensure_user_lock(user_id);
        if self.embedder().is_none() {
            return Err(embed_error("use the attach_embedder method to attach one"));
        }
        let user_lock = self.user_lock(user_id);
        let update = {
            let _guard = user_lock.lock().await;
            self.add_memory_locked(
                src_type,
                user_id,
                content,
                content_fmt_kwargs,
                reference_time,
            )
            .await?
        };

        // `:353-360` — the occasional compaction, under the engine lock.
        let _guard = self.lock.lock().await;
        if self.time_till_next_gc >= 0.0 {
            let elapsed = now_secs() - *self.last_gc.lock().expect("lock");
            if elapsed > self.time_till_next_gc {
                *self.last_gc.lock().expect("lock") = now_secs();
                self.db_backend.refresh(false).await?;
            }
        }
        Ok(update)
    }

    /// The body of `add_memory` inside `async with self._user_locks[user_id]`
    /// (`:249-351`).
    async fn add_memory_locked(
        self: &Arc<Self>,
        src_type: EpisodeType,
        user_id: &str,
        content: EpisodeContent,
        content_fmt_kwargs: Option<&BTreeMap<String, String>>,
        reference_time: Option<DateTime<FixedOffset>>,
    ) -> Result<GraphMemUpdate, BaseError> {
        let mut state = self.init_state(reference_time)?;

        let content = self
            .prepare_episodes(src_type, user_id, content, &mut state, content_fmt_kwargs)
            .await?;
        let mut current_episode =
            create_episode(self.db_backend.as_ref(), user_id, &content, &mut state).await?;
        let content = format!(
            "{}\n{}",
            format_timestamp_utc(state.reference_timestamp),
            content
        );
        state.content = content.clone();

        // `:279-287` — the timezone prediction, on its own task (never in
        // `state.tasks`).
        let timezone_prompt =
            extract_timezone(&self.prompts, self.language, &content, &state.history, None);
        let timezone_call = self.spawn_llm(&mut state, timezone_prompt);

        // `:289-292` — the entity declarations.
        let (no_existing_entity, declarations, embed_task) = self
            .extract_entity_declarations(src_type, &content, &mut state)
            .await?;

        // `:294-316` — the relation extraction, on `state.tasks`.
        let timezone_response = state.inflight.await_call(timezone_call).await?;
        let tz_info = parse_json(
            &timezone_response.content_str(),
            Some(&TIMEZONE_PREDICTIONS.response_format(self.language)),
        )
        .filter(is_truthy)
        .unwrap_or(Value::Array(Vec::new()));
        let relation_prompt = extract_relation_declaration(
            &self.prompts,
            self.language,
            None,
            &declarations,
            state.reference_timestamp,
            &tz_info,
            &content,
            &state.history,
            Some(BUILT_IN_ENTITY_TYPE_REFS.as_slice()),
            None,
        );
        let relation_call = self.spawn_llm(&mut state, relation_prompt);
        state.tasks.push(relation_call);

        // `:318-320` — the entities already in the graph that this episode
        // touches.
        self.fetch_relevant_entities(
            &declarations,
            no_existing_entity,
            user_id,
            embed_task,
            &mut state,
        )
        .await?;

        // `:322-340` — the entity de-duplication and merging.
        let existing_entities: Vec<Map<String, Value>> =
            state.retrieved_entities.values().map(model_dump).collect();
        if !existing_entities.is_empty() {
            let prompt = dedupe_entity_list(
                &self.prompts,
                table_for(&state.prompting.entity_dedupe_language),
                &content,
                &declarations,
                &existing_entities,
                Some(BUILT_IN_ENTITY_TYPE_REFS.as_slice()),
                &state.history,
                None,
            );
            let call = self.spawn_llm(&mut state, prompt);
            state.tasks.push(call);
        }
        let mut merged: Vec<EntityLike> = declarations.into_iter().map(EntityLike::from).collect();
        self.entity_merge(&mut merged, &existing_entities, &mut state)
            .await?;

        // `:342-356` — the relations, parsed against the (now merged) entities.
        let relation_call = state.tasks.remove(0);
        let relation_response = state.inflight.await_call(relation_call).await?;
        let relation_answer = parse_json(
            &relation_response.content_str(),
            Some(
                &RELATION_EXTRACTION
                    .response_format(table_for(&state.prompting.relation_extraction_language)),
            ),
        )
        .filter(is_truthy)
        .unwrap_or(Value::Array(Vec::new()));
        let relation_dicts: Vec<Map<String, Value>> = ensure_list(relation_answer)
            .into_iter()
            .filter_map(|value| match value {
                Value::Object(object) => Some(object),
                _ => None,
            })
            .collect();
        let parsed = parse_all_relations(
            &relation_dicts,
            &merged,
            &state.entity_types,
            state.reference_timestamp,
            user_id,
        );
        let mut relations = parsed.relations;
        let mut entities = parsed.entities;

        // `:358-366` — the last four passes before the write.
        entities = self.entity_enrich(entities, &content, &mut state).await?;
        self.parse_relation_filtering_result(&mut relations, &mut entities, &mut state)
            .await?;
        self.handle_relation_dedupe(user_id, &content, &mut relations, &mut state)
            .await?;
        self.update_entities_for_relation_removal(&merged, &mut state)
            .await?;

        // `:368-379` — post-process, persist, and let go.
        process_relations(
            self.db_backend.as_ref(),
            &mut entities,
            &mut relations,
            &mut state,
        )
        .await?;
        process_entities(
            self.db_backend.as_ref(),
            &mut entities,
            &current_episode,
            &mut state,
        )
        .await?;
        validate_entities_episodes(&entities, &mut current_episode, &mut state);
        persist_to_db(
            self.db_backend.as_ref(),
            &mut state,
            self.db_backend.config(),
        )
        .await?;
        state.clear_references();
        self.db_backend.refresh(true).await?;

        Ok(state.mem_update.clone() | state.mem_update_skip_embed.clone())
    }

    // ---- search (:369-433) ----

    /// `search` (`:369-433`, divergence 9) — run a registered strategy over
    /// the requested collections.
    pub async fn search(
        &self,
        query: &str,
        user_id: &[String],
        search_strategy: &str,
        entity: bool,
        relation: bool,
        episode: bool,
        query_embedding: Option<Vec<f64>>,
    ) -> Result<SearchResults, BaseError> {
        if !self
            .search_strategies
            .lock()
            .expect("lock")
            .contains_key(search_strategy)
        {
            if search_strategy.trim().is_empty() {
                return Err(validation_error(
                    "strategy must be a non-empty string value",
                ));
            }
            return Err(validation_error(format!(
                "Strategy [{search_strategy}] not found, please register with register_search_configs \
                 method or use \"default\"."
            )));
        }
        validate_search_input(query, user_id)?;

        let query_embedding = match query_embedding {
            Some(embedding) => embedding,
            None => {
                let Some(embedder) = self.embedder() else {
                    return Err(embed_error("use the attach_embedder method to attach one"));
                };
                embedder.embed_query(query).await?
            }
        };

        // `:407-414` — schedule all three, then await them.
        let mut planned: Vec<(usize, SearchConfig)> = Vec::new();
        if entity {
            planned.push(self.perform_search(0, user_id, search_strategy)?);
        }
        if relation {
            planned.push(self.perform_search(1, user_id, search_strategy)?);
        }
        if episode {
            planned.push(self.perform_search(2, user_id, search_strategy)?);
        }

        let mut results = SearchResults::default();
        for (col_idx, config) in planned {
            let col = COLLECTIONS[col_idx];
            let rows = self
                .search_collection(col, query, &config, Some(query_embedding.clone()))
                .await?;
            match col {
                ENTITY_COLLECTION => results.entities = Some(decode_scored::<Entity>(rows)?),
                RELATION_COLLECTION => results.relations = Some(decode_scored::<Relation>(rows)?),
                _ => results.episodes = Some(decode_scored::<Episode>(rows)?),
            }
        }
        Ok(results)
    }

    /// `_perform_search` (`:660-677`) — resolve one collection's config and
    /// check its reranker, answering the config the search will run with.
    fn perform_search(
        &self,
        col_idx: usize,
        user_id: &[String],
        search_strategy: &str,
    ) -> Result<(usize, SearchConfig), BaseError> {
        let mut config = self
            .search_strategies
            .lock()
            .expect("lock")
            .get(search_strategy)
            .expect("the caller checked the name")[col_idx]
            .clone();
        if config.rerank && self.reranker.lock().expect("lock").is_none() {
            return Err(validation_error(format!(
                "Search strategy [{search_strategy}] for {} has rerank=True but reranker is not set, \
                 please use the attach_reranker method to attach a reranker.",
                COLLECTIONS[col_idx]
            )));
        }
        let filter_by_user = filter_user(user_id.iter().cloned(), "user_id");
        config.filter_expr = match config.filter_expr.take() {
            Some(expr) => Some(expr & filter_by_user),
            None => Some(filter_by_user),
        };
        Ok((col_idx, config))
    }

    /// `_search` (`:679-701`) — one collection's search, as its raw rows.
    async fn search_collection(
        &self,
        col: &str,
        query: &str,
        config: &SearchConfig,
        query_embedding: Option<Vec<f64>>,
    ) -> Result<Vec<Map<String, Value>>, BaseError> {
        let reranker = if config.rerank {
            self.reranker.lock().expect("lock").clone()
        } else {
            None
        };
        self.search_rows(GraphSearchRequest {
            query: query.to_string(),
            k: config.top_k,
            collection: col.to_string(),
            ranker_config: config.rank_config.clone(),
            reranker,
            bfs_depth: config.bfs_depth,
            bfs_k: config.bfs_k,
            filter_expr: config.filter_expr.clone(),
            output_fields: config.output_fields.clone(),
            query_embedding,
            language: config.language.clone(),
            min_score: config.min_score,
        })
        .await
    }

    /// `(await backend.search(...)).get(col)` — the rows under `col`, empty
    /// where the backend answered no such key (divergence 9).
    async fn search_rows(
        &self,
        request: GraphSearchRequest,
    ) -> Result<Vec<Map<String, Value>>, BaseError> {
        let collection = request.collection.clone();
        let answer = self.db_backend.search(request).await?;
        Ok(answer.get(&collection).cloned().unwrap_or_default())
    }

    // ---- the merge passes (:435-495, :812-910) ----

    /// `_replace_one_side_of_relation` (`:435-453`) — hold a relation's new
    /// endpoint back, or mark the relation faulty when a second side would
    /// change it too.
    fn replace_one_side_of_relation(
        side: RelationSide,
        relation: &Relation,
        tgt_uuid: &str,
        entity_relation_updates: &mut BTreeMap<String, BTreeMap<String, Relation>>,
        state: &mut GraphMemState,
    ) {
        let updates = entity_relation_updates
            .get_mut(tgt_uuid)
            .expect("dispatched for this target");
        if !updates.contains_key(&relation.uuid) {
            state
                .relation_deferred_updates
                .get_mut(tgt_uuid)
                .expect("seeded for this target")
                .push(DeferredRelationUpdate {
                    relation: relation.clone(),
                    side,
                    target_uuid: tgt_uuid.to_string(),
                });
            updates.insert(relation.uuid.clone(), relation.clone());
        } else {
            state
                .faulty_relations
                .insert(relation.uuid.clone(), relation.clone());
            updates.remove(&relation.uuid);
            if let Some(deferred) = state.relation_deferred_updates.get_mut(tgt_uuid) {
                deferred.retain(|update| update.relation.uuid != relation.uuid);
            }
        }
    }

    /// `_resolve_entity_merges` (`:812-842`, divergence 8) — remap every source
    /// entity's relations onto its merge target and record the episodes to
    /// re-embed.
    ///
    /// `declarations` is the port's addition: the merge extends the target's
    /// episode list, and upstream's shared object reaches the declaration list
    /// and the lookup table as well as `merge_infos`; the clones do not, so
    /// the extension is written back onto each.
    async fn resolve_entity_merges(
        self: &Arc<Self>,
        declarations: &mut [EntityLike],
        merging_args: &[(Entity, Vec<Entity>)],
        state: &mut GraphMemState,
    ) -> Result<(), BaseError> {
        let mut episodes_to_update: BTreeSet<String> = BTreeSet::new();
        let mut entity_relation_updates: BTreeMap<String, BTreeMap<String, Relation>> =
            BTreeMap::new();
        let mut map_src2tgt: BTreeMap<String, String> = BTreeMap::new();
        let mut episode_extensions: Vec<(String, Vec<String>)> = Vec::new();

        for (tgt_entity, src_entities) in merging_args {
            let tgt_uuid = tgt_entity.uuid.clone();
            let mut merge_info = EntityMerge::new(tgt_entity.clone());
            for source in src_entities {
                merge_info
                    .source
                    .insert(source.uuid.clone(), source.clone());
            }
            let mut alias: BTreeSet<String> = merge_info.source.keys().cloned().collect();
            alias.insert(tgt_uuid.clone());
            state.merge_infos.insert(tgt_uuid.clone(), merge_info);
            state
                .relation_deferred_updates
                .insert(tgt_uuid.clone(), Vec::new());
            entity_relation_updates.insert(tgt_uuid.clone(), BTreeMap::new());

            let mut extended: Vec<String> = Vec::new();
            for source in src_entities {
                map_src2tgt.insert(source.uuid.clone(), tgt_uuid.clone());
                let source_episodes: Vec<String> = source.episodes.clone();
                // `:828-829` — upstream extends twice; the `set` below absorbs
                // the duplicate (divergence 13).
                extended.extend(source_episodes.iter().cloned());
                episodes_to_update.extend(source_episodes.iter().cloned());
                if source.relations.is_empty() {
                    continue;
                }
                self.resolve_each_relation(
                    &tgt_uuid,
                    source,
                    &map_src2tgt,
                    &mut entity_relation_updates,
                    state,
                    &alias,
                )
                .await?;
            }
            dedupe_in_order(&mut extended);
            episode_extensions.push((tgt_uuid, extended));
        }

        // `:831-832` — `list(set(...))` onto the target, written back to every
        // copy (divergence 8).
        for (uuid, extended) in episode_extensions {
            let Some(info) = state.merge_infos.get_mut(&uuid) else {
                continue;
            };
            let mut episodes = info.target.episodes.clone();
            episodes.extend(extended);
            dedupe_in_order(&mut episodes);
            info.target.episodes = episodes.clone();
            if let Some(stored) = state.lookup_table.entities.get_mut(&uuid) {
                stored.episodes = episodes.clone();
            }
            for declaration in declarations.iter_mut() {
                if let EntityLike::Entity(entity) = declaration {
                    if entity.uuid == uuid {
                        entity.episodes = episodes.clone();
                    }
                }
            }
        }

        state
            .mem_update
            .removed_relation
            .extend(state.faulty_relations.keys().cloned());
        self.dispatch_entity_merge_tasks(episodes_to_update, &entity_relation_updates, state)
            .await
    }

    /// `_dispatch_entity_merge_tasks` (`:844-865`) — the relation-filter task
    /// per merge target, then the episodes to re-embed.
    async fn dispatch_entity_merge_tasks(
        self: &Arc<Self>,
        episodes_to_update: BTreeSet<String>,
        entity_relation_updates: &BTreeMap<String, BTreeMap<String, Relation>>,
        state: &mut GraphMemState,
    ) -> Result<(), BaseError> {
        if state.strategy.merge_filter {
            for (tgt_uuid, relation_dict) in entity_relation_updates {
                let target = state.lookup_table.entities.get(tgt_uuid).cloned();
                let Some(target) = target else {
                    continue;
                };
                let relation_list: Vec<Relation> = relation_dict
                    .values()
                    .filter(|relation| !state.faulty_relations.contains_key(&relation.uuid))
                    .cloned()
                    .collect();
                if let Some(info) = state.merge_infos.get_mut(tgt_uuid) {
                    info.new_relations = relation_list.clone();
                }
                let prompt = filter_relations_for_merge(
                    &self.prompts,
                    self.language,
                    &target,
                    &relation_list,
                    Some(&state.extras),
                );
                let call = self.spawn_llm(state, prompt);
                state
                    .relation_filter_tasks
                    .insert(call, (target, relation_list));
            }
        }
        if !episodes_to_update.is_empty() {
            let query_result = self
                .db_backend
                .query(GraphQuery::ids(
                    EPISODE_COLLECTION,
                    episodes_to_update.into_iter().collect(),
                ))
                .await?;
            let mut episodes: Vec<Episode> = Vec::new();
            for row in &query_result {
                episodes.push(state.lookup_table.get_episode(row)?.clone());
            }
            state.mem_update_skip_embed.updated_episode.extend(episodes);
        }
        Ok(())
    }

    /// `_resolve_each_relation` (`:867-910`) — remap one source entity's
    /// relations onto the target, marking self-pointing and disconnected ones
    /// faulty.
    async fn resolve_each_relation(
        &self,
        tgt_uuid: &str,
        src_entity: &Entity,
        map_src2tgt: &BTreeMap<String, String>,
        entity_relation_updates: &mut BTreeMap<String, BTreeMap<String, Relation>>,
        state: &mut GraphMemState,
        alias: &BTreeSet<String>,
    ) -> Result<(), BaseError> {
        let mut self_pointing: BTreeSet<String> = BTreeSet::new();
        let query_result = self
            .db_backend
            .query(GraphQuery::ids(
                RELATION_COLLECTION,
                src_entity.relations.clone(),
            ))
            .await?;
        let mut src_relations: Vec<Relation> = Vec::new();
        for row in &query_result {
            src_relations.push(state.lookup_table.get_relation(row)?.clone());
        }

        for relation in &src_relations {
            let mut to_replace: Option<String> = Some(src_entity.uuid.clone());
            let endpoints = [relation.lhs.as_str(), relation.rhs.as_str()];
            // `:884-888` — a relation between two merged entities disappears.
            if endpoints.iter().all(|uuid| alias.contains(*uuid)) {
                state
                    .faulty_relations
                    .insert(relation.uuid.clone(), relation.clone());
                self_pointing.insert(relation.uuid.clone());
                to_replace = None;
            }
            // `:890-910` — the `while … else:` walks the remap chain.
            let mut replaced = false;
            while to_replace
                .as_deref()
                .is_some_and(|uuid| map_src2tgt.contains_key(uuid))
                && !state.faulty_relations.contains_key(&relation.uuid)
            {
                let current = to_replace.clone().expect("the condition checked it");
                if relation.lhs == current {
                    Self::replace_one_side_of_relation(
                        RelationSide::Lhs,
                        relation,
                        tgt_uuid,
                        entity_relation_updates,
                        state,
                    );
                    replaced = true;
                    break;
                }
                if relation.rhs == current {
                    Self::replace_one_side_of_relation(
                        RelationSide::Rhs,
                        relation,
                        tgt_uuid,
                        entity_relation_updates,
                        state,
                    );
                    replaced = true;
                    break;
                }
                to_replace = map_src2tgt.get(&current).cloned();
            }
            if !replaced && !self_pointing.contains(&relation.uuid) {
                log::warn!(
                    "[memory] Graph Memory: relation [{}] not connected to entity [{}] (caught remapping to -> [{}])\n[{}]-<{}>-[{}]",
                    relation.uuid,
                    src_entity.uuid,
                    tgt_uuid,
                    relation.lhs,
                    relation.uuid,
                    relation.rhs
                );
                state
                    .faulty_relations
                    .insert(relation.uuid.clone(), relation.clone());
            }
        }
        Ok(())
    }

    // ---- the LLM plumbing (:497-523, :355-367) ----

    /// Spawn `prompt` on the runtime and register it with `state` (upstream's
    /// `asyncio.create_task(self._invoke_llm(*prompt))`).
    fn spawn_llm(
        self: &Arc<Self>,
        state: &mut GraphMemState,
        prompt: ExtractionPrompt,
    ) -> LlmCallId {
        let this = Arc::clone(self);
        state
            .inflight
            .spawn(async move { this.invoke_llm(&prompt).await })
    }

    /// `_invoke_llm` (`:497-523`, divergences 3, 4, 5) — one model call with
    /// upstream's retry plan.
    ///
    /// The request map is built exactly as upstream builds it; its
    /// `response_format` member, `llm_extra_kwargs` and `**extra` have no
    /// channel into the ported [`Model`], so only the messages survive.
    async fn invoke_llm(&self, prompt: &ExtractionPrompt) -> Result<AssistantMessage, BaseError> {
        let output_model = if self.llm_structured_output {
            Some(&prompt.response_format)
        } else {
            None
        };
        let params = assemble_invoke_params(&prompt.kwargs, &prompt.template, output_model)?;
        let messages = decode_messages(params.get("messages"))?;

        let client = self.llm_client.as_ref().ok_or_else(|| {
            invoke_error("graph memory has no LLM client; set GraphMemoryConfig::llm_client")
        })?;
        let plan = retry_plan(self.db_backend.config().request_max_retries);
        let _permit = self
            .semaphore
            .acquire()
            .await
            .expect("the semaphore is never closed");

        let mut answer = None;
        for raise_on_failure in plan {
            match client.invoke_default(&messages, None).await {
                Ok(response) => {
                    answer = Some(response);
                    break;
                }
                Err(error) => {
                    if raise_on_failure {
                        return Err(invoke_error(error.to_string()));
                    }
                    log::error!("[memory] Graph Memory LLM Invoke Error: {error}");
                    tokio::time::sleep(llm_backoff()).await;
                }
            }
        }
        let response = answer.expect("the retry plan's last attempt raises on failure");

        if self.debug {
            let separator = format!("\n{}\n", "=".repeat(60));
            let query = messages
                .last()
                .map(BaseMessage::content_str)
                .unwrap_or_default();
            log::info!(
                "[memory] Graph Memory LLM Invoke: TEMPLATE {}{separator}{query}{separator}{}",
                prompt.template.name,
                response.content_str()
            );
        }
        Ok(response)
    }

    // ---- state and episodes (:525-657) ----

    /// `_init_state` (`:525-551`, divergence 2) — a fresh state for one add.
    fn init_state(
        &self,
        reference_time: Option<DateTime<FixedOffset>>,
    ) -> Result<GraphMemState, BaseError> {
        let strategy = self.default_extraction_strategy.clone();
        let language = self.language.code;

        let mut state = GraphMemState::new();
        state.strategy = strategy.clone();
        state.entity_types = built_in_entity_types().to_vec();
        state.prompting.language = language.to_string();
        state.prompting.entity_extraction_language = if strategy.chinese_entity {
            "cn".to_string()
        } else {
            language.to_string()
        };
        state.prompting.relation_extraction_language = if strategy.chinese_relation {
            "cn".to_string()
        } else {
            language.to_string()
        };
        state.prompting.entity_dedupe_language = if strategy.chinese_entity_dedupe {
            "cn".to_string()
        } else {
            language.to_string()
        };
        state.prompting.schema_entity_extraction = ENTITY_SUMMARY.response_format(self.language);
        state.prompting.schema_entity_dedupe =
            ENTITY_DUPLICATION.response_format(table_for(&state.prompting.entity_dedupe_language));
        state.prompting.schema_relation_merge = MERGE_RELATIONS.response_format(self.language);
        state.prompting.schema_relation_filter = RELEVANT_FACTS.response_format(self.language);

        state.extras = Map::new();
        state.extras.insert(
            "summary_target".to_string(),
            Value::from(strategy.summary_target.to_string()),
        );

        state.reference_timestamp = match reference_time {
            None => state.current_timestamp,
            Some(time) => time.timestamp(),
        };
        Ok(state)
    }

    /// `_prepare_episodes` (`:553-656`) — validate the content, render it, and
    /// recall the history episodes into `state`.
    async fn prepare_episodes(
        &self,
        src_type: EpisodeType,
        user_id: &str,
        content: EpisodeContent,
        state: &mut GraphMemState,
        content_fmt_kwargs: Option<&BTreeMap<String, String>>,
    ) -> Result<String, BaseError> {
        validate_add_memory_input(
            self.db_backend.config().db_storage_config.user_id,
            src_type,
            user_id,
            content_fmt_kwargs,
        )?;

        let content = match content {
            EpisodeContent::Text(text) => {
                if content_fmt_kwargs.is_some() {
                    return Err(validation_error(
                        "content_fmt_kwargs has no effect when content is str, please leave it empty",
                    ));
                }
                text
            }
            EpisodeContent::Messages(messages) => {
                if src_type != EpisodeType::Conversation {
                    return Err(validation_error(
                        "The content must be str when source type is not conversation",
                    ));
                }
                let dicts = msg2dict(&messages, false);
                // `:575-582` — the inner role/content check upstream is caught
                // by the surrounding `except` and re-raised as the outer
                // message; the port raises the message the caller sees.
                if !dicts
                    .iter()
                    .all(|message| message.contains_key("role") && message.contains_key("content"))
                {
                    return Err(validation_error(
                        "The content must be str or list of messages in dict or BaseMessage",
                    ));
                }
                format_list_of_messages(&dicts, content_fmt_kwargs, DEFAULT_MESSAGE_TEMPLATE)
            }
        };
        let content = content.trim();
        if content.is_empty() {
            return Err(validation_error(
                "content must be a non-empty value of either a str or a list of messages in OpenAI \
                 (dict[str, str]) / openJiuwen (BaseMessage) standard",
            ));
        }

        // `:604-650` — the history recall.
        let recall = state.strategy.recall_episode.clone();
        let maximize = self.metric_is_sim || recall.rank_config.higher_is_better();
        let mut result: Vec<Episode> = Vec::new();
        if recall.top_k != 0 && !self.db_backend.is_empty(EPISODE_COLLECTION) {
            let mut query_components: Vec<QueryExpr> = Vec::new();
            if !user_id.is_empty() {
                query_components.push(filter_user([user_id], "user_id"));
            }
            if recall.same_kind {
                query_components.push(eq("obj_type", src_type.name()));
            }
            if recall.exclude_future_results {
                query_components.push(lte("valid_since", state.reference_timestamp));
            }
            let mut request = GraphSearchRequest::new(
                content,
                recall.top_k,
                EPISODE_COLLECTION,
                recall.rank_config.clone(),
            );
            request.filter_expr = chain_filters(query_components);
            request.language = state.prompting.language.clone();
            let rows = self.search_rows(request).await?;
            let rows = filter_by_score(rows, recall.min_score, maximize);
            result = rows
                .iter()
                .map(|row| decode_row::<Episode>("episode", row))
                .collect::<Result<_, _>>()?;
            result.sort_by_key(|episode| episode.valid_since);
        }
        for episode in &result {
            state
                .lookup_table
                .episodes
                .insert(episode.uuid.clone(), episode.clone());
        }
        state.history = result
            .iter()
            .map(|episode| {
                format!(
                    "{}\n{}",
                    format_timestamp_utc(episode.created_at),
                    episode.content
                )
            })
            .collect::<Vec<_>>()
            .join("\n---\n");
        Ok(content.to_string())
    }

    // ---- entity declarations and recall (:677-810) ----

    /// `_extract_entity_declarations` (`:677-735`, divergences 7, 12) — the
    /// name-and-type extraction, plus the name-embedding handle when the graph
    /// already holds entities.
    async fn extract_entity_declarations(
        &self,
        src_type: EpisodeType,
        content: &str,
        state: &mut GraphMemState,
    ) -> Result<(bool, Vec<EntityDeclaration>, Option<EmbedTask>), BaseError> {
        let prompt = extract_entity_declaration(
            &self.prompts,
            table_for(&state.prompting.entity_extraction_language),
            src_type,
            content,
            &state.history,
            None,
            Some(BUILT_IN_ENTITY_TYPE_REFS.as_slice()),
            Some(&state.extras),
        );
        let response = self.invoke_llm(&prompt).await?;
        let mut declarations = parse_json(&response.content_str(), Some(&prompt.response_format))
            .filter(is_truthy)
            .unwrap_or(Value::Array(Vec::new()));

        // `:697-703` — a one-entry wrapper is unwrapped once.
        if let Value::Object(object) = &declarations {
            if let Some(inner) = object.values().next() {
                if inner.is_object() {
                    declarations = Value::Array(vec![inner.clone()]);
                } else if inner.is_array() {
                    declarations = inner.clone();
                }
            }
        }

        // `:705-721` — the role names and duplicates drop out.
        let mut entity_names: BTreeSet<String> = ENTITY_NAME_EXCLUSIONS
            .iter()
            .map(|name| name.to_string())
            .collect();
        let mut extracted: Vec<Map<String, Value>> = Vec::new();
        if let Value::Array(entries) = declarations {
            for entry in entries {
                let Value::Object(mut extraction) = entry else {
                    // Upstream would `AttributeError` on `extraction.pop`.
                    continue;
                };
                let name = match extraction.remove("name") {
                    Some(Value::String(name)) => name.trim().to_string(),
                    _ => String::new(),
                };
                if name.is_empty() || entity_names.contains(&name) {
                    continue;
                }
                entity_names.insert(name.clone());
                // `:716` — the first key whose name mentions "type".
                let type_id = extraction
                    .iter()
                    .find(|(key, _)| key.to_lowercase().contains("type"))
                    .map(|(_, value)| value.clone());
                let Some(type_id) = type_id else {
                    // Upstream raises `StopIteration`; the port drops the entry.
                    continue;
                };
                let mut record = Map::new();
                record.insert("name".to_string(), Value::String(name));
                record.insert("entity_type_id".to_string(), type_id);
                extracted.push(record);
            }
        }

        let declarations: Vec<EntityDeclaration> = extracted
            .into_iter()
            .filter(|entry| {
                entry
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|name| !name.trim().is_empty())
            })
            .filter_map(|entry| {
                serde_json::from_value::<EntityDeclaration>(Value::Object(entry)).ok()
            })
            .collect();

        // `:727-735` — the name embedding, when the graph already holds rows.
        let no_existing_entity = self.db_backend.is_empty(ENTITY_COLLECTION);
        let names: Vec<String> = declarations.iter().map(|decl| decl.name.clone()).collect();
        let embed_task = if !no_existing_entity && !names.is_empty() {
            match self.embedder() {
                Some(embedder) => {
                    let batch_size = self.db_backend.config().embed_batch_size;
                    Some(tokio::spawn(async move {
                        embedder.embed_documents(&names, Some(batch_size)).await
                    }))
                }
                // `add_memory` has already required an embedder; a direct call
                // without one schedules nothing where upstream would
                // `AttributeError`.
                None => None,
            }
        } else {
            None
        };
        Ok((no_existing_entity, declarations, embed_task))
    }

    /// `_fetch_relevant_entities` (`:737-810`, divergence 7) — the semantic and
    /// name recalls per declaration, into `state.retrieved_entities`.
    async fn fetch_relevant_entities(
        &self,
        declarations: &[EntityDeclaration],
        no_existing_entity: bool,
        user_id: &str,
        embed_task: Option<EmbedTask>,
        state: &mut GraphMemState,
    ) -> Result<(), BaseError> {
        if no_existing_entity {
            return Ok(());
        }
        let Some(embed_task) = embed_task else {
            return Ok(());
        };
        let embed_results = embed_task.await.map_err(|error| {
            invoke_error(format!(
                "graph memory entity embedding task failed: {error}"
            ))
        })??;

        let recall = state.strategy.recall_entity.clone();
        let maximize = self.metric_is_sim || recall.rank_config.higher_is_better();
        let filter_by_user = filter_user([user_id], "user_id");
        for (entity, embedding) in declarations.iter().zip(embed_results) {
            // `:750-754` — a type index past the list answers no type.
            let entity_type = state
                .entity_types
                .get(usize::try_from(entity.entity_type_id).unwrap_or(usize::MAX))
                .copied();

            if !recall.same_kind {
                let mut request = GraphSearchRequest::new(
                    entity.name.clone(),
                    recall.top_k,
                    ENTITY_COLLECTION,
                    recall.rank_config.clone(),
                );
                request.filter_expr = Some(filter_by_user.clone());
                request.query_embedding = Some(embedding.clone());
                request.language = state.prompting.language.clone();
                let rows = self.search_rows(request).await?;
                remember_entities(state, &filter_by_score(rows, recall.min_score, maximize))?;
            }

            // `:777-793` — the typed search always runs.
            let rows = match entity_type {
                Some(entity_type) => {
                    let mut request = GraphSearchRequest::new(
                        entity.name.clone(),
                        recall.top_k,
                        ENTITY_COLLECTION,
                        recall.rank_config.clone(),
                    );
                    request.filter_expr =
                        Some(filter_by_user.clone() & match_on("obj_type", &entity_type.name));
                    request.query_embedding = Some(embedding.clone());
                    request.language = state.prompting.language.clone();
                    self.search_rows(request).await?
                }
                None => Vec::new(),
            };
            remember_entities(state, &filter_by_score(rows, recall.min_score, maximize))?;

            // `:796-810` — the exact and infix name matches.
            let limit = (recall.top_k as f64 / 2.0).ceil() as i64;
            let exact = self
                .db_backend
                .query(GraphQuery {
                    collection: ENTITY_COLLECTION.to_string(),
                    ids: None,
                    expr: Some(filter_by_user.clone() & match_on("name", &entity.name)),
                    silence_errors: true,
                    limit: Some(limit),
                    output_fields: None,
                })
                .await?;
            let infix = self
                .db_backend
                .query(GraphQuery {
                    collection: ENTITY_COLLECTION.to_string(),
                    ids: None,
                    expr: Some(filter_by_user.clone() & match_infix("name", &entity.name)),
                    silence_errors: true,
                    limit: Some(limit),
                    output_fields: None,
                })
                .await?;
            let rows: Vec<Map<String, Value>> = exact.into_iter().chain(infix).collect();
            remember_entities(state, &rows)?;
        }
        Ok(())
    }

    // ---- entity merging and enrichment (:912-1007) ----

    /// `_entity_merge` (`:912-959`, divergence 8) — read the deduplication
    /// answer, dispatch the merge tasks, and resolve their relations.
    async fn entity_merge(
        self: &Arc<Self>,
        declarations: &mut Vec<EntityLike>,
        existing_entities_list: &[Map<String, Value>],
        state: &mut GraphMemState,
    ) -> Result<(), BaseError> {
        if !state.tasks.is_empty() {
            let pending = state.tasks.clone();
            state.inflight.settle(&pending).await;
        }
        if existing_entities_list.is_empty() {
            return Ok(());
        }
        let dedupe_call = state.tasks.pop().expect("the dedupe call was appended");
        let response = state.inflight.await_call(dedupe_call).await?;

        let mut existing_entities: Vec<Entity> = Vec::new();
        for row in existing_entities_list {
            existing_entities.push(state.lookup_table.get_entity(row)?.clone());
        }
        let dedupe_answer = parse_json(
            &response.content_str(),
            Some(&state.prompting.schema_entity_dedupe),
        )
        .filter(is_truthy)
        .unwrap_or(Value::Array(Vec::new()));
        let dedupe_entity: Vec<Map<String, Value>> = ensure_list(dedupe_answer)
            .into_iter()
            .filter_map(|value| match value {
                Value::Object(object) => Some(object),
                _ => None,
            })
            .collect();

        let resolved = resolve_entities(declarations, &existing_entities, &dedupe_entity);
        *declarations = resolved.entities;
        let mut merging_args = resolved.merging_args;
        if !state.strategy.merge_entities {
            merging_args.clear();
        } else {
            state
                .mem_update
                .removed_entity
                .extend(resolved.entity_uuids_to_remove.iter().cloned());
        }

        // `:935-955` — the blocking tasks first, then the rest.
        let mut non_blocking: Vec<(Entity, ExtractionPrompt)> = Vec::new();
        for (target, sources) in &merging_args {
            let prompt = merge_existing_entities(
                &self.prompts,
                self.language,
                target,
                sources,
                Some(&state.extras),
            );
            if declarations.contains(&EntityLike::Entity(target.clone())) {
                let call = self.spawn_llm(state, prompt);
                state.pending_merge.insert(target.uuid.clone(), call);
                state.merging_tasks.push(call);
                state.merging_tasks_entities.insert(call, target.clone());
            } else {
                non_blocking.push((target.clone(), prompt));
            }
        }
        for (target, prompt) in non_blocking {
            let call = self.spawn_llm(state, prompt);
            state.merging_tasks.push(call);
            state.merging_tasks_entities.insert(call, target);
        }

        self.resolve_entity_merges(declarations, &merging_args, state)
            .await
    }

    /// `_entity_enrich` (`:961-1007`) — wait for the blocking merges, then run
    /// the summary extraction per entity.
    async fn entity_enrich(
        self: &Arc<Self>,
        entities: Vec<Entity>,
        content: &str,
        state: &mut GraphMemState,
    ) -> Result<Vec<Entity>, BaseError> {
        state.tasks.clear();
        let mut entities_blocking: Vec<Entity> = Vec::new();
        let mut entities_non_blocking: Vec<Entity> = Vec::new();
        for entity in entities {
            if state.pending_merge.contains_key(&entity.uuid) {
                entities_blocking.push(entity);
            } else {
                entities_non_blocking.push(entity);
            }
        }

        // `:971-981` — the non-blocking summaries first.
        for entity in &entities_non_blocking {
            let prompt = extract_entity_attributes(
                &self.prompts,
                self.language,
                entity,
                content,
                &state.history,
                Some(&state.extras),
            );
            let call = self.spawn_llm(state, prompt);
            state.tasks.push(call);
        }

        // `:983-996` — a blocking entity waits for its merge first.
        for entity in &mut entities_blocking {
            let call = *state
                .pending_merge
                .get(&entity.uuid)
                .expect("classified as blocking");
            let response = state.inflight.await_call(call).await?;
            state.merging_tasks.retain(|id| *id != call);
            state.inflight.forget(call);
            update_entity(
                entity,
                &response.content_str(),
                &state.prompting.schema_entity_extraction,
            );
            let prompt = extract_entity_attributes(
                &self.prompts,
                self.language,
                entity,
                content,
                &state.history,
                Some(&state.extras),
            );
            let call = self.spawn_llm(state, prompt);
            state.tasks.push(call);
        }

        if !state.tasks.is_empty() {
            let pending = state.tasks.clone();
            state.inflight.settle(&pending).await;
        }

        // `:998-1004` — `zip(entities, state.tasks)`: one answer per entity, in
        // order, and any entity past the task count is left as it is.
        let mut entities: Vec<Entity> = entities_non_blocking;
        entities.extend(entities_blocking);
        let pending = state.tasks.clone();
        for (index, call) in pending.iter().enumerate() {
            let response = state.inflight.await_call(*call).await?;
            if let Some(entity) = entities.get_mut(index) {
                update_entity(
                    entity,
                    &response.content_str(),
                    &state.prompting.schema_entity_extraction,
                );
            }
        }
        state.tasks.clear();
        Ok(entities)
    }

    // ---- relation de-duplication (:1009-1101) ----

    /// `_handle_relation_dedupe` (`:1009-1024`) — drop the self-pointing
    /// relations, embed the rest, and run the per-relation dedupe.
    async fn handle_relation_dedupe(
        self: &Arc<Self>,
        user_id: &str,
        content: &str,
        relations: &mut Vec<Relation>,
        state: &mut GraphMemState,
    ) -> Result<(), BaseError> {
        for relation in &state.to_remove {
            relations.retain(|kept| kept != relation);
        }
        if state.strategy.merge_relations
            && !state.relation_contents_to_embed.is_empty()
            && !self.db_backend.is_empty(RELATION_COLLECTION)
        {
            let texts = state.relation_contents_to_embed.clone();
            let Some(embedder) = self.embedder() else {
                return Err(embed_error("use the attach_embedder method to attach one"));
            };
            let batch_size = self.db_backend.config().embed_batch_size;
            let results = embedder.embed_documents(&texts, Some(batch_size)).await?;
            self.relation_dedupe(user_id, content, relations, results, state)
                .await?;
        }
        Ok(())
    }

    /// `_relation_dedupe` (`:1026-1101`) — recall similar stored relations and
    /// run the merge prompt per new relation.
    async fn relation_dedupe(
        self: &Arc<Self>,
        user_id: &str,
        content: &str,
        relations: &[Relation],
        relation_embed_results: Vec<Vec<f64>>,
        state: &mut GraphMemState,
    ) -> Result<(), BaseError> {
        state.tasks.clear();
        let mut dedupe_relation_tasks: Vec<DedupeRelationTask> = Vec::new();

        for (new_relation, embedding) in relations.iter().zip(relation_embed_results) {
            let mut current_relations: Vec<Relation> = Vec::new();
            // `:1050-1053` — the port's endpoints are always uuids, so the
            // `isinstance(e, str)` branch is the only arm; an empty endpoint
            // drops the relation from the batch.
            let endpoints = [new_relation.lhs.clone(), new_relation.rhs.clone()];
            if endpoints.iter().any(String::is_empty) {
                continue;
            }
            let mut request = GraphSearchRequest::new(
                new_relation.content.clone(),
                state.strategy.recall_relation.top_k,
                RELATION_COLLECTION,
                state.strategy.recall_relation.rank_config.clone(),
            );
            request.filter_expr = Some(
                in_list("lhs", endpoints.clone())
                    & in_list("rhs", endpoints.clone())
                    & filter_user([user_id], "user_id"),
            );
            request.query_embedding = Some(embedding);
            request.language = state.prompting.language.clone();
            let maximize = self.metric_is_sim
                || state
                    .strategy
                    .recall_relation
                    .rank_config
                    .higher_is_better();
            let rows = self.search_rows(request).await?;
            let rows = filter_by_score(rows, state.strategy.recall_relation.min_score, maximize);
            for row in &rows {
                let relation = state.lookup_table.get_relation(row)?.clone();
                state
                    .retrieved_relations
                    .insert(relation.uuid.clone(), relation.clone());
                current_relations.push(relation);
            }
            if current_relations.is_empty() {
                continue;
            }

            let existing_entities = vec![
                endpoint_to_entity_dict(state, &new_relation.lhs)?,
                endpoint_to_entity_dict(state, &new_relation.rhs)?,
            ];
            let prompt = dedupe_relation_list(
                &self.prompts,
                table_for(&state.prompting.language),
                content,
                new_relation,
                &current_relations,
                &existing_entities,
                &state.history,
                None,
            );
            let call = self.spawn_llm(state, prompt);
            state.tasks.push(call);
            dedupe_relation_tasks.push((new_relation.clone(), current_relations, call));
        }

        if !state.tasks.is_empty() {
            let pending = state.tasks.clone();
            state.inflight.settle(&pending).await;
            state.tasks.clear();
        }
        parse_relation_uuids_to_remove(&mut dedupe_relation_tasks, state).await;
        Ok(())
    }

    /// `_update_entities_for_relation_removal` (`:1103-1134`, divergences 8, 13)
    /// — take the removed relation uuids off the entities that still list them.
    async fn update_entities_for_relation_removal(
        &self,
        update_needs_embed: &[EntityLike],
        state: &mut GraphMemState,
    ) -> Result<(), BaseError> {
        let mut affected: BTreeSet<String> = BTreeSet::new();
        for relation in &state.to_remove {
            affected.insert(relation.lhs.clone());
            affected.insert(relation.rhs.clone());
        }
        if affected.is_empty() {
            return Ok(());
        }

        let query_result = self
            .db_backend
            .query(GraphQuery::ids(
                ENTITY_COLLECTION,
                affected.into_iter().collect(),
            ))
            .await?;
        let mut retrieved: Vec<Entity> = Vec::new();
        for row in &query_result {
            retrieved.push(state.lookup_table.get_entity(row)?.clone());
        }

        for mut entity in retrieved {
            if let Some(stored) = state.lookup_table.entities.get(&entity.uuid) {
                entity = stored.clone();
            }
            let mut needs_re_embed = false;
            for item in update_needs_embed {
                if let EntityLike::Entity(candidate) = item {
                    if candidate.uuid == entity.uuid {
                        entity = candidate.clone();
                        needs_re_embed = true;
                    }
                }
            }
            let removed: Vec<String> = entity
                .relations
                .iter()
                .filter(|uuid| state.mem_update.removed_relation.contains(*uuid))
                .cloned()
                .collect();
            let mut update_without_embed = false;
            for relation_uuid in removed {
                if let Some(position) = entity
                    .relations
                    .iter()
                    .position(|uuid| *uuid == relation_uuid)
                {
                    entity.relations.remove(position);
                    if !needs_re_embed {
                        update_without_embed = true;
                    }
                }
            }
            // `:1113-1114` — when nothing re-embeds, `entity` *is* the lookup
            // table's object (divergence 8).
            if !needs_re_embed {
                if let Some(stored) = state.lookup_table.entities.get_mut(&entity.uuid) {
                    stored.relations = entity.relations.clone();
                }
            }
            if update_without_embed
                && !state.mem_update_skip_embed.updated_entity.contains(&entity)
                && !state.mem_update.removed_entity.contains(&entity.uuid)
            {
                state.mem_update_skip_embed.updated_entity.push(entity);
            }
        }
        Ok(())
    }

    /// `_parse_relation_filtering_result` (`:455-495`, divergences 8, 13) —
    /// apply the relation filters, settle the deferred endpoint updates, and
    /// classify the relations.
    async fn parse_relation_filtering_result(
        &self,
        relations: &mut [Relation],
        entities: &mut [Entity],
        state: &mut GraphMemState,
    ) -> Result<(), BaseError> {
        if !state.relation_filter_tasks.is_empty() {
            let pending: Vec<LlmCallId> = state.relation_filter_tasks.keys().copied().collect();
            state.inflight.settle(&pending).await;
        }

        let filter_calls: Vec<LlmCallId> = state.relation_filter_tasks.keys().copied().collect();
        for call in filter_calls {
            let Some((target, new_relation_list)) = state.relation_filter_tasks.get(&call).cloned()
            else {
                continue;
            };
            let target_uuid = target.uuid.clone();
            let filtered = self
                .apply_relation_filter(call, &target_uuid, &new_relation_list, state)
                .await;
            let filtered = filtered.unwrap_or_else(|| new_relation_list.clone());
            if let Some(info) = state.merge_infos.get_mut(&target_uuid) {
                info.new_relations = filtered;
            }
        }

        // `:485-494` — the deferred endpoint updates.
        let merge_uuids: Vec<String> = state.merge_infos.keys().cloned().collect();
        for target_uuid in merge_uuids {
            let deferred = state
                .relation_deferred_updates
                .get(&target_uuid)
                .cloned()
                .unwrap_or_default();
            for update in deferred {
                let kept = state
                    .merge_infos
                    .get(&target_uuid)
                    .is_some_and(|info| info.new_relations.contains(&update.relation));
                if !kept {
                    state
                        .mem_update
                        .removed_relation
                        .insert(update.relation.uuid.clone());
                    state.to_remove.push(update.relation.clone());
                    continue;
                }
                if let Some(info) = state.merge_infos.get_mut(&target_uuid) {
                    if let Some(relation) = info
                        .new_relations
                        .iter_mut()
                        .find(|relation| relation.uuid == update.relation.uuid)
                    {
                        update.side.apply(relation, update.target_uuid.clone());
                        let updated = relation.clone();
                        if !state
                            .mem_update_skip_embed
                            .updated_relation
                            .contains(&updated)
                        {
                            state.mem_update_skip_embed.updated_relation.push(updated);
                        }
                    }
                }
            }
        }

        classify_relations_extracted(relations, entities, state);
        Ok(())
    }

    /// One relation-filter answer (`:466-478`) — the kept relations, or `None`
    /// where upstream's `except` falls back to the unfiltered list.
    async fn apply_relation_filter(
        &self,
        call: LlmCallId,
        _target_uuid: &str,
        new_relation_list: &[Relation],
        state: &mut GraphMemState,
    ) -> Option<Vec<Relation>> {
        let response = state.inflight.await_call(call).await.ok()?;
        let answer = parse_json(
            &response.content_str(),
            Some(&state.prompting.schema_relation_filter),
        )?;
        let Value::Object(answer) = answer else {
            return None;
        };
        let ids = answer.get("relevant_relations")?.as_array()?;
        let mut kept: Vec<Relation> = Vec::new();
        for id in ids {
            let index = id.as_i64()?;
            let relation = python_index(new_relation_list, index - 1)?;
            if !kept.contains(relation) {
                kept.push(relation.clone());
            }
        }
        Some(kept)
    }
}

impl std::fmt::Debug for GraphMemory {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GraphMemory")
            .field("language", &self.language.code)
            .field("debug", &self.debug)
            .field("metric_is_sim", &self.metric_is_sim)
            .finish_non_exhaustive()
    }
}

// ---- the search strategies (:139-144) ----

/// The three configs `_search_strategies["default"]` is built from
/// (`:140-144`).
fn default_search_strategies() -> [SearchConfig; 3] {
    [
        default_search_entity(),
        default_search_relation(),
        default_search_episode(),
    ]
}

/// `SearchConfig(rank_config=WeightedRankConfig())` (`:142`).
fn default_search_entity() -> SearchConfig {
    SearchConfig {
        rank_config: crate::memory::graph::result_ranking::RankConfig::Weighted(
            WeightedRankConfig::default(),
        ),
        ..SearchConfig::default()
    }
}

/// `SearchConfig(min_score=0.02)` (`:143`).
fn default_search_relation() -> SearchConfig {
    SearchConfig {
        min_score: 0.02,
        ..SearchConfig::default()
    }
}

/// `SearchConfig(min_score=0.025)` (`:144`).
fn default_search_episode() -> SearchConfig {
    SearchConfig {
        min_score: 0.025,
        ..SearchConfig::default()
    }
}

// ---- the small helpers ----

/// `build_error(MEMORY_GRAPH_EMBED_MODEL_NOT_FOUND, error_msg=…)` (`:243-246`).
fn embed_error(error_msg: impl Into<String>) -> BaseError {
    let error_msg = error_msg.into();
    crate::common::exception::StatusCodeTemplate::new(
        crate::common::exception::StatusCode::MemoryGraphEmbedModelNotFound,
    )
    .with("error_msg", Value::from(error_msg.clone()))
    .build(error_msg)
}

/// `format_timestamp(t)` (`:283`) — UTC through the default format.
fn format_timestamp_utc(timestamp: i64) -> String {
    format_timestamp(
        timestamp,
        FixedOffset::east_opt(0).expect("UTC is a valid offset"),
        DEFAULT_TIMESTAMP_FORMAT,
    )
}

/// `time.time()` — the seconds since the epoch, with subsecond precision.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs_f64())
        .unwrap_or(0.0)
}

/// `random.random() / 2` (`:519`, divergence 5) — the retry backoff, read off
/// the clock because the port carries no random source.
fn llm_backoff() -> Duration {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.subsec_nanos())
        .unwrap_or(0);
    Duration::from_secs_f64(f64::from(nanos) / 1_000_000_000.0 / 2.0)
}

/// `[False] * (retries - 1) + [True]` (`:512`) — which attempt raises. A
/// retry budget of one or less answers the single raising attempt, as
/// Python's `[False] * (-1)` does.
fn retry_plan(retries: i64) -> Vec<bool> {
    if retries <= 1 {
        return vec![true];
    }
    let mut plan = vec![false; (retries - 1) as usize];
    plan.push(true);
    plan
}

/// The language table for a code a state carries (divergence 2). Every code a
/// state holds was validated at construction.
fn table_for(code: &str) -> &'static LanguageTable {
    language_table(code).expect("the state's languages are validated at construction")
}

/// `r.get("distance", 0.0)` (`:876`) — keep the rows on the maximizing side of
/// `min_score`.
fn filter_by_score(
    rows: Vec<Map<String, Value>>,
    min_score: f64,
    maximize: bool,
) -> Vec<Map<String, Value>> {
    rows.into_iter()
        .filter(|row| {
            let distance = row.get("distance").and_then(Value::as_f64).unwrap_or(0.0);
            if maximize {
                distance >= min_score
            } else {
                distance <= min_score
            }
        })
        .collect()
}

/// `Entity(**row)` — one stored row as its typed graph object.
fn decode_row<T: DeserializeOwned>(what: &str, row: &Map<String, Value>) -> Result<T, BaseError> {
    serde_json::from_value(Value::Object(row.clone()))
        .map_err(|error| validation_error(format!("graph memory {what} row is invalid: {error}")))
}

/// `(returned_dict.pop("distance", 0.0), g_obj_cls(**returned_dict))`
/// (`:425-427`) — one collection's scored rows.
fn decode_scored<T: DeserializeOwned>(
    rows: Vec<Map<String, Value>>,
) -> Result<Vec<(f64, T)>, BaseError> {
    let mut scored = Vec::new();
    for mut row in rows {
        let distance = row
            .remove("distance")
            .and_then(|value| value.as_f64())
            .unwrap_or(0.0);
        let object = serde_json::from_value::<T>(Value::Object(row)).map_err(|error| {
            validation_error(format!("graph memory search row is invalid: {error}"))
        })?;
        scored.push((distance, object));
    }
    Ok(scored)
}

/// `state.retrieved_entities[r["uuid"]] = state.lookup_table.get_entity(r)`
/// (`:789-791`) — remember the rows a recall answered.
fn remember_entities(
    state: &mut GraphMemState,
    rows: &[Map<String, Value>],
) -> Result<(), BaseError> {
    for row in rows {
        let uuid = row
            .get("uuid")
            .and_then(Value::as_str)
            .ok_or_else(|| validation_error("graph memory entity row carries no uuid"))?
            .to_string();
        let entity = state.lookup_table.get_entity(row)?.clone();
        state.retrieved_entities.insert(uuid, entity);
    }
    Ok(())
}

/// `_endpoint_to_entity_dict` (`:1040-1052`) — the entity a relation endpoint
/// names, as the row map a prompt takes.
fn endpoint_to_entity_dict(
    state: &mut GraphMemState,
    endpoint: &str,
) -> Result<Map<String, Value>, BaseError> {
    match state.lookup_table.entities.get(endpoint) {
        Some(entity) => Ok(model_dump(entity)),
        None => Err(validation_error(format!(
            "The entity UUID '{endpoint}' is not present in lookup table while building relation \
             dedupe prompts."
        ))),
    }
}

/// `dict(query_expr.MatchExpr(field=..., value=..., match_mode="exact"))`.
fn match_on(field: &str, value: &str) -> QueryExpr {
    QueryExpr::Match {
        field: field.to_string(),
        value: value.to_string(),
        match_mode: MatchMode::Exact,
    }
}

/// `MatchExpr(field=..., value=..., match_mode="infix")`.
fn match_infix(field: &str, value: &str) -> QueryExpr {
    QueryExpr::Match {
        field: field.to_string(),
        value: value.to_string(),
        match_mode: MatchMode::Infix,
    }
}

/// `list[index]` with Python's negative indexing, `None` where upstream would
/// `IndexError` (`:471`).
fn python_index<T>(values: &[T], index: i64) -> Option<&T> {
    let length = values.len() as i64;
    let position = if index < 0 { index + length } else { index };
    if position < 0 || position >= length {
        return None;
    }
    values.get(position as usize)
}

/// `entity.model_dump()` — a graph object as its row map.
fn model_dump<T: Serialize>(value: &T) -> Map<String, Value> {
    match serde_json::to_value(value) {
        Ok(Value::Object(object)) => object,
        _ => Map::new(),
    }
}

/// `params["messages"]` (`:497`) — the request's messages, decoded back from
/// the map [`assemble_invoke_params`] built.
fn decode_messages(messages: Option<&Value>) -> Result<Vec<BaseMessage>, BaseError> {
    let Some(Value::Array(entries)) = messages else {
        return Ok(Vec::new());
    };
    let mut decoded = Vec::with_capacity(entries.len());
    for entry in entries {
        decoded.push(
            serde_json::from_value::<BaseMessage>(entry.clone()).map_err(|error| {
                validation_error(format!("graph memory prompt message is invalid: {error}"))
            })?,
        );
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_retry_plan_raises_only_on_the_last_attempt() {
        // :512 — `[False] * (retries - 1) + [True]`.
        assert_eq!(retry_plan(5), vec![false, false, false, false, true]);
        assert_eq!(retry_plan(2), vec![false, true]);
        assert_eq!(retry_plan(1), vec![true]);
        // `[False] * (-1)` is `[]`, so the plan is the single raising attempt.
        assert_eq!(retry_plan(0), vec![true]);
        assert_eq!(retry_plan(-3), vec![true]);
    }

    #[test]
    fn the_default_strategies_match_upstreams_literals() {
        // :139-144.
        let entity = default_search_entity();
        assert!(matches!(
            entity.rank_config,
            crate::memory::graph::result_ranking::RankConfig::Weighted(_)
        ));
        assert_eq!(default_search_relation().min_score, 0.02);
        assert_eq!(default_search_episode().min_score, 0.025);
    }

    #[test]
    fn python_index_handles_negative_offsets() {
        // :471 — Python indexing, so 0 counts from the end.
        let values = ["a", "b", "c"];
        assert_eq!(python_index(&values, 0), Some(&"a"));
        assert_eq!(python_index(&values, 2), Some(&"c"));
        assert_eq!(python_index(&values, -1), Some(&"c"));
        assert_eq!(python_index(&values, -3), Some(&"a"));
        assert_eq!(python_index(&values, 3), None);
        assert_eq!(python_index(&values, -4), None);
    }

    #[test]
    fn a_filter_by_score_keeps_the_maximizing_side() {
        // :876-880.
        let row = |distance: f64| {
            let mut map = Map::new();
            map.insert("distance".to_string(), Value::from(distance));
            map
        };
        let rows = vec![row(0.9), row(0.5), row(0.1)];
        let kept = filter_by_score(rows.clone(), 0.5, true);
        assert_eq!(kept.len(), 2);
        let kept = filter_by_score(rows, 0.5, false);
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn the_name_matches_use_the_exact_and_infix_modes() {
        // :796-808 — the two name recalls.
        assert_eq!(
            match_on("name", "alice"),
            QueryExpr::Match {
                field: "name".to_string(),
                value: "alice".to_string(),
                match_mode: MatchMode::Exact,
            }
        );
        assert_eq!(
            match_infix("name", "alice"),
            QueryExpr::Match {
                field: "name".to_string(),
                value: "alice".to_string(),
                match_mode: MatchMode::Infix,
            }
        );
    }

    #[test]
    fn the_llm_backoff_stays_under_half_a_second() {
        // :519 — `random.random() / 2`, read off the clock here.
        assert!(llm_backoff() < Duration::from_millis(500));
    }

    #[test]
    fn a_scored_row_loses_its_distance_on_the_way_in() {
        // :425-427 — `pop("distance", 0.0)` then `g_obj_cls(**rest)`.
        let mut row = Map::new();
        row.insert("uuid".to_string(), Value::from("e1"));
        row.insert("created_at".to_string(), Value::from(7));
        row.insert("distance".to_string(), Value::from(0.25));
        let scored = decode_scored::<Entity>(vec![row]).expect("decodes");
        assert_eq!(scored.len(), 1);
        assert_eq!(scored[0].0, 0.25);
        assert_eq!(scored[0].1.uuid, "e1");
        assert_eq!(scored[0].1.created_at, 7);

        // A row without a distance reads as 0.0.
        let mut row = Map::new();
        row.insert("uuid".to_string(), Value::from("e2"));
        row.insert("created_at".to_string(), Value::from(1));
        let scored = decode_scored::<Entity>(vec![row]).expect("decodes");
        assert_eq!(scored[0].0, 0.0);
    }

    // ---- the add/search main path (Y21) ----
    //
    // The engine's two entry points against real doubles: the store is
    // [`InMemoryGraphStore`], the embedder [`DeterministicEmbedding`], and the
    // model a scripted client that answers per *template*. Dispatching on the
    // prompt's own text (not call order) is what keeps the concurrent
    // timezone/entity/relation tasks from racing for a canned answer.

    mod main_path {
        use super::*;
        use crate::memory::graph::memory_graph_store::GraphStoreConfig;
        use crate::memory::graph::testing::InMemoryGraphStore;
        use crate::memory::storage::testing::DeterministicEmbedding;
        use crate::models::chunk::AssistantMessageChunk;
        use crate::models::client::BaseModelClient;
        use crate::models::model_request_config::ModelClientConfig;
        use futures::Stream;
        use std::pin::Pin;

        /// The canned answers, one per template family. A family whose answer
        /// is `None` fails the call, which is how a retry or a guard is driven.
        #[derive(Default)]
        struct Answers {
            entities: String,
            relations: String,
            summary: String,
            timezone: String,
            dedupe: String,
        }

        /// A model answering by template; the string a call is answered with
        /// depends on the instruction its messages carry.
        struct ScriptedGraphClient {
            answers: Answers,
            prompts: Arc<Mutex<Vec<String>>>,
        }

        impl ScriptedGraphClient {
            /// The template family a prompt belongs to, by a phrase unique to
            /// its system message (`prompts/cn/*.pr.md`).
            fn family(text: &str) -> &'static str {
                if text.contains("推测时区信息的专家") {
                    "timezone"
                } else if text.contains("专精于从文本中提取信息并总结概括") {
                    "summary"
                } else if text.contains("确定从上下文信息中提取的实体是否是已有实体的重复项")
                {
                    "dedupe"
                } else if text.contains("专门从对话消息中提取实体")
                    || text.contains("专门从文本中提取实体")
                    || text.contains("专门从JSON文件中提取实体")
                {
                    "entities"
                } else if text.contains("专门从文本中提取事实三元组") {
                    "relations"
                } else {
                    "unknown"
                }
            }
        }

        #[async_trait::async_trait]
        impl BaseModelClient for ScriptedGraphClient {
            async fn invoke(
                &self,
                _model: &str,
                messages: &[BaseMessage],
                _tools: Option<&[crate::tools::tool_info::ToolInfo]>,
            ) -> Result<AssistantMessage, BaseError> {
                let text = messages
                    .iter()
                    .map(BaseMessage::content_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                let family = ScriptedGraphClient::family(&text);
                self.prompts.lock().expect("lock").push(family.to_string());
                let answer = match family {
                    "entities" => &self.answers.entities,
                    "relations" => &self.answers.relations,
                    "summary" => &self.answers.summary,
                    "timezone" => &self.answers.timezone,
                    "dedupe" => &self.answers.dedupe,
                    other => panic!("unscripted prompt family [{other}]: {text}"),
                };
                Ok(AssistantMessage::new(answer))
            }

            fn stream(
                &self,
                _model: &str,
                _messages: &[BaseMessage],
                _tools: Option<&[crate::tools::tool_info::ToolInfo]>,
            ) -> Pin<Box<dyn Stream<Item = Result<AssistantMessageChunk, BaseError>> + Send>>
            {
                Box::pin(futures::stream::empty())
            }
        }

        /// The two-entity conversation every case in this module drives:
        /// `Alice` and `Bob`, with one relation between them.
        fn alice_and_bob() -> Answers {
            Answers {
                entities: r#"{"extracted_entities":[{"name":"Alice","entity_type_id":1},{"name":"Bob","entity_type_id":1}]}"#.to_string(),
                relations: r#"{"extracted_relations":[{"name":"met","fact":"Alice met Bob.","valid_since":"2026-01-01","valid_until":"","source_id":1,"target_id":2}]}"#.to_string(),
                summary: r#"{"summary":"Alice met Bob.","attributes":{"role":"participant"}}"#.to_string(),
                timezone: r#"{"extracted_relations":[{"name":"UTC+08:00","offset_from_utc":"+08:00","reasoning":"cn"}]}"#.to_string(),
                dedupe: r#"{"duplicated_entities":[]}"#.to_string(),
            }
        }

        /// An engine over a fresh in-memory store and the scripted model.
        fn engine(
            answers: Answers,
        ) -> (
            Arc<GraphMemory>,
            Arc<InMemoryGraphStore>,
            Arc<Mutex<Vec<String>>>,
        ) {
            let prompts = Arc::new(Mutex::new(Vec::new()));
            let store = Arc::new(InMemoryGraphStore::new());
            store.attach_embedder(Arc::new(DeterministicEmbedding::new(8)));
            let mut config = GraphMemoryConfig::new();
            config.llm_client = Some(Arc::new(Model::with_client(
                Box::new(ScriptedGraphClient {
                    answers,
                    prompts: prompts.clone(),
                }),
                ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
                None,
            )));
            let memory = GraphMemory::new(store.clone(), config).expect("constructs");
            (Arc::new(memory), store, prompts)
        }

        #[tokio::test]
        async fn the_add_main_path_writes_the_episode_its_entities_and_its_relation() {
            // The whole `add_memory` chain against real doubles — the case the
            // baseline `test_add_memory_success_returns_graph_mem_update` drives
            // with mocked internals.
            let (memory, store, prompts) = engine(alice_and_bob());

            let update = memory
                .add_memory(
                    EpisodeType::Conversation,
                    "u1",
                    EpisodeContent::Text("Alice met Bob.".to_string()),
                    None,
                    None,
                )
                .await
                .expect("adds");

            // The episode, the two declared entities and the relation all land
            // in the update and in the store.
            assert_eq!(update.added_episode.len(), 1);
            assert_eq!(update.added_entity.len(), 2);
            assert_eq!(update.added_relation.len(), 1);
            assert_eq!(store.len(EPISODE_COLLECTION), 1);
            assert_eq!(store.len(ENTITY_COLLECTION), 2);
            assert_eq!(store.len(RELATION_COLLECTION), 1);

            // Each declared entity got its summary call; the timezone and
            // relation calls ran once each.
            let seen = prompts.lock().expect("lock").clone();
            assert_eq!(seen.iter().filter(|f| *f == "entities").count(), 1);
            assert_eq!(seen.iter().filter(|f| *f == "relations").count(), 1);
            assert_eq!(seen.iter().filter(|f| *f == "timezone").count(), 1);
            assert_eq!(seen.iter().filter(|f| *f == "summary").count(), 2);

            // The episode is the one the caller wrote, tag-stamped.
            let episode = store.rows(EPISODE_COLLECTION).remove(0);
            assert_eq!(episode["user_id"], Value::from("u1"));
            assert_eq!(
                episode["obj_type"],
                Value::from(EpisodeType::Conversation.name())
            );
            assert!(episode["content"]
                .as_str()
                .expect("a string")
                .ends_with("Alice met Bob."));
        }

        #[tokio::test]
        async fn the_search_main_path_answers_the_three_collections() {
            // `test_search_success_with_query_embedding_returns_result`.
            let (memory, _store, _prompts) = engine(alice_and_bob());
            memory
                .add_memory(
                    EpisodeType::Conversation,
                    "u1",
                    EpisodeContent::Text("Alice met Bob.".to_string()),
                    None,
                    None,
                )
                .await
                .expect("adds");

            let results = memory
                .search(
                    "Alice",
                    &["u1".to_string()],
                    "default",
                    true,
                    true,
                    true,
                    None,
                )
                .await
                .expect("searches");

            assert!(results
                .entities
                .as_ref()
                .is_some_and(|rows| !rows.is_empty()));
            assert!(results
                .episodes
                .as_ref()
                .is_some_and(|rows| !rows.is_empty()));
            assert!(results.relations.is_some());

            // A strategy the engine does not hold is the validation error.
            let error = memory
                .search("Alice", &["u1".to_string()], "nope", true, true, true, None)
                .await
                .expect_err("rejects");
            assert_eq!(error.code(), 158008);
            assert!(error.to_string().contains("not found"));

            // An empty name is the other arm.
            let error = memory
                .search("Alice", &["u1".to_string()], "  ", true, true, true, None)
                .await
                .expect_err("rejects");
            assert_eq!(error.code(), 158008);
            assert!(error.to_string().contains("non-empty string"));
        }

        #[tokio::test]
        async fn a_search_that_needs_an_embedding_without_one_is_the_embed_error() {
            // `test_search_no_embedder_no_query_embedding_raises`.
            let store = Arc::new(InMemoryGraphStore::new());
            let mut config = GraphMemoryConfig::new();
            config.llm_client = Some(Arc::new(Model::with_client(
                Box::new(ScriptedGraphClient {
                    answers: alice_and_bob(),
                    prompts: Arc::new(Mutex::new(Vec::new())),
                }),
                ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
                None,
            )));
            let memory = GraphMemory::new(store, config).expect("constructs");

            let error = memory
                .search(
                    "Alice",
                    &["u1".to_string()],
                    "default",
                    true,
                    true,
                    true,
                    None,
                )
                .await
                .expect_err("rejects");
            assert_eq!(error.code(), 158202);
        }

        #[tokio::test]
        async fn an_add_without_an_embedder_is_the_embed_error() {
            // `test_add_memory_without_embedder_raises`.
            let store = Arc::new(InMemoryGraphStore::new());
            let mut config = GraphMemoryConfig::new();
            config.llm_client = Some(Arc::new(Model::with_client(
                Box::new(ScriptedGraphClient {
                    answers: alice_and_bob(),
                    prompts: Arc::new(Mutex::new(Vec::new())),
                }),
                ModelClientConfig::new("OpenAI", "stub", "https://stub/v1"),
                None,
            )));
            let memory = Arc::new(GraphMemory::new(store, config).expect("constructs"));

            let error = memory
                .add_memory(
                    EpisodeType::Conversation,
                    "u1",
                    EpisodeContent::Text("Alice met Bob.".to_string()),
                    None,
                    None,
                )
                .await
                .expect_err("rejects");
            assert_eq!(error.code(), 158202);
        }

        #[tokio::test]
        async fn the_prompt_guards_of_the_add_reject_before_any_model_call() {
            let (memory, _store, prompts) = engine(alice_and_bob());

            // A `str` with `content_fmt_kwargs` (:567-572).
            let kwargs: BTreeMap<String, String> = [("user".to_string(), "张三".to_string())]
                .into_iter()
                .collect();
            let error = memory
                .add_memory(
                    EpisodeType::Conversation,
                    "u1",
                    EpisodeContent::Text("Alice met Bob.".to_string()),
                    Some(&kwargs),
                    None,
                )
                .await
                .expect_err("rejects");
            assert_eq!(error.code(), 158008);
            assert!(error.to_string().contains("has no effect"));

            // A message list under a non-conversation source (:591-596).
            let error = memory
                .add_memory(
                    EpisodeType::Document,
                    "u1",
                    EpisodeContent::Messages(vec![
                        crate::memory::graph::graph_memory::utils::MessageLike::dict(
                            [
                                ("role".to_string(), Value::from("user")),
                                ("content".to_string(), Value::from("hi")),
                            ]
                            .into_iter()
                            .collect(),
                        ),
                    ]),
                    None,
                    None,
                )
                .await
                .expect_err("rejects");
            assert_eq!(error.code(), 158008);
            assert!(error.to_string().contains("must be str when source type"));

            // Blank content (:598-602).
            let error = memory
                .add_memory(
                    EpisodeType::Conversation,
                    "u1",
                    EpisodeContent::Text("   ".to_string()),
                    None,
                    None,
                )
                .await
                .expect_err("rejects");
            assert_eq!(error.code(), 158008);
            assert!(error.to_string().contains("non-empty value"));

            // No model call was made — every guard fires inside
            // `_prepare_episodes`, before the first prompt.
            assert!(prompts.lock().expect("lock").is_empty());
        }

        #[tokio::test]
        async fn a_strategy_registration_follows_upstreams_rules() {
            // `TestGraphMemoryRegisterSearchStrategy`.
            let (memory, _store, _prompts) = engine(alice_and_bob());

            // A fresh name registers.
            memory
                .register_search_strategy("wide", None, None, None, false)
                .expect("registers");

            // The same name without `force` is the duplicate error.
            let error = memory
                .register_search_strategy("wide", None, None, None, false)
                .expect_err("rejects");
            assert_eq!(error.code(), 158008);
            assert!(error.to_string().contains("already exists"));

            // With `force` it overwrites.
            memory
                .register_search_strategy("wide", None, None, None, true)
                .expect("overwrites");

            // An empty name is its own error.
            let error = memory
                .register_search_strategy("", None, None, None, false)
                .expect_err("rejects");
            assert_eq!(error.code(), 158008);
            assert!(error.to_string().contains("empty value"));
        }

        #[test]
        fn a_reference_time_overrides_the_states_clock() {
            // `TestGraphMemoryInitState::test_init_state_returns_state_with_reference_time`.
            let (memory, _store, _prompts) = engine(alice_and_bob());
            let state = memory.init_state(None).expect("inits");
            assert_eq!(state.reference_timestamp, state.current_timestamp);

            let time = DateTime::parse_from_rfc3339("2026-01-01T00:00:00+00:00").expect("parses");
            let state = memory.init_state(Some(time)).expect("inits");
            assert_eq!(state.reference_timestamp, time.timestamp());
            assert_ne!(state.reference_timestamp, state.current_timestamp);
        }

        #[test]
        fn the_store_configuration_seeds_the_engines_knobs() {
            // `TestGraphMemoryInit::test_init_creates_search_strategies` — the
            // three defaults and the store-derived knobs.
            let mut config = GraphStoreConfig::default();
            config.max_concurrent = 4;
            let store = Arc::new(InMemoryGraphStore::with_config(config));
            let memory = GraphMemory::new(store, GraphMemoryConfig::new()).expect("constructs");
            assert_eq!(memory.language.code, "cn");
            assert_eq!(memory.time_till_next_gc, 300.0);
            assert!(memory
                .search_strategies
                .lock()
                .expect("lock")
                .contains_key("default"));
        }
    }
}
