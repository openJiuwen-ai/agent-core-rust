//! Turning what an add extracted into what it will store — the port of
//! `openjiuwen/core/memory/graph/graph_memory/postprocess_graph_objects.py`
//! (190 lines).
//!
//! The five steps run in the order the engine calls them: [`create_episode`]
//! builds the source row, [`process_relations`] connects the relations to
//! their endpoints, [`process_entities`] drains the merge tasks and sorts the
//! entities into added/updated, [`validate_entities_episodes`] makes the
//! episode/entity connections agree both ways, and
//! [`parse_relation_uuids_to_remove`] reads the relation-dedupe answers back.
//!
//! # Divergences (documented)
//!
//! 1. **`update_connected_entities` is written here, not on `Relation`.** The
//!    method lives on the row upstream (`graph_object.py:107`) because `lhs`
//!    and `rhs` are objects; with uuids instead
//!    (`graph_object.rs`, divergence 2-3) the equivalent step needs the entity
//!    map, which is in scope only here. It searches the caller's `entities`
//!    first and `state.lookup_table.entities` second — the two pools a
//!    relation's endpoint can be found in — and skips an endpoint no entity
//!    carries, where upstream would not have a reference to update at all.
//! 2. **A resolved uuid is written back onto the caller's rows.** Upstream
//!    pushes the *same objects* into `mem_update` and mutates them through
//!    identity (`:127-128`, `:189-190`); the port pushes copies, so
//!    [`process_relations`] and [`process_entities`] write the resolved uuids
//!    onto the rows they were handed as well. Without it
//!    [`validate_entities_episodes`], which reads those rows next, would see
//!    stale ids. `relations`' write-back is pinned to the tail of
//!    `added_relation`, where upstream's `zip` restarts at index 0 whether or
//!    not the list already held rows (`:127-128`) — a latent bug the port does
//!    not copy.
//! 3. **`state.to_remove` is used as a per-entity scratch with a local.** The
//!    field holds `Relation`s everywhere else, but `process_entities`
//!    (`:148-154`) appends whatever `entity.relations` holds — a uuid string
//!    here, since the port's rows carry uuids (`graph_object.rs`,
//!    divergence 2) — and consumes it within the same iteration. The port
//!    clears the field as upstream does and collects those uuids in a local;
//!    nothing reads them afterwards.
//! 4. **`state.merging_tasks` is walked from a copy.** Upstream's loop
//!    (`:139-144`) leaves the list alone; the blocking entries were already
//!    removed in `_entity_enrich` (`base.py:989`) and
//!    [`GraphMemState::clear_references`] drops the rest at batch end.
//! 5. **`list(set(...))` is first-occurrence order.** `:41-43`, `:75` and
//!    `:156` all deduplicate through a Python set, whose iteration order is
//!    not reproducible; the port keeps the order it saw. A repeated endpoint
//!    therefore lands where it first appeared.
//! 6. **Two dead upstream branches are not mirrored.** `:113-114` asks whether
//!    a *`Relation` object* is in `entity.relations`, which holds uuids, and
//!    `:58` asks whether an *`Entity` object* is in `ep.entities` for the same
//!    reason; both are always false. The port keeps the effect (nothing) and
//!    drops the test.
//! 7. **`parse_json(...) or {}` reads a non-object answer as empty.** Upstream
//!    would hand a list to `parse_relation_merging` and take the
//!    `AttributeError` its caller swallows; an empty mapping reaches the same
//!    outcome.
//! 8. **`asyncio.Future` is [`LlmCallId`].** The merge tasks and dedupe
//!    futures are named, and awaited through [`GraphMemState::inflight`]
//!    (`states.rs`, divergence 3).

use serde_json::{Map, Value};

use crate::common::exception::BaseError;
use crate::memory::graph::extraction::parse_response::parse_json;
use crate::memory::graph::graph_object::{Entity, Episode, Relation};
use crate::memory::graph::graph_utils::{ensure_unique_uuids, get_uuid};
use crate::memory::graph::memory_graph_store::{
    MemoryGraphStore, ENTITY_COLLECTION, EPISODE_COLLECTION, RELATION_COLLECTION,
};

use super::parse_llm_response::parse_relation_merging;
use super::states::{GraphMemState, LlmCallId};
use super::utils::{update_entity, validation_error};

// ---- validate_entities_episodes (postprocess_graph_objects.py:38) ----

/// `validate_entities_episodes` (`:38-75`) — make every episode's entity list
/// agree with the entities' episode lists, in both directions.
///
/// Upstream calls the entity's list "always up-to-date" (`:70`), so where the
/// two disagree the episode is the one that changes — except when an entity
/// was folded into another, where the episode's stale uuid is rewritten to the
/// merge's target first.
pub fn validate_entities_episodes(
    entities: &[Entity],
    current_episode: &mut Episode,
    state: &mut GraphMemState,
) {
    // `:41-43` — the episode's endpoints plus the entities it just extracted.
    for entity in entities {
        if !current_episode.entities.contains(&entity.uuid) {
            current_episode.entities.push(entity.uuid.clone());
        }
    }
    dedupe_in_order(&mut current_episode.entities);

    // `:44-46` — a row that will be updated does not also need to skip the
    // embed step.
    {
        let updated = state.mem_update.updated_entity.clone();
        state
            .mem_update_skip_embed
            .updated_entity
            .retain(|entity| !updated.contains(entity));
    }

    // `:48-64` — every episode a merged-away entity was part of now points at
    // the target instead.
    for (target_uuid, merge_info) in &state.merge_infos {
        for (source_uuid, source) in &merge_info.source {
            for episode_uuid in &source.episodes {
                // The `source` arm of `:58` is dead (divergence 6).
                let updated = {
                    let Some(episode) = state.lookup_table.episodes.get_mut(episode_uuid) else {
                        continue;
                    };
                    if remove_first(&mut episode.entities, source_uuid) {
                        episode.entities.push(target_uuid.clone());
                        Some(episode.clone())
                    } else {
                        None
                    }
                };
                if let Some(episode) = updated {
                    if !state
                        .mem_update_skip_embed
                        .updated_episode
                        .contains(&episode)
                    {
                        state.mem_update_skip_embed.updated_episode.push(episode);
                    }
                }
            }
        }
    }

    // `:66-75` — the last word per episode. The entity lists are read into
    // locals first so the episode list can be walked mutably.
    let entity_rows: Vec<(String, Vec<String>)> = state
        .mem_update
        .updated_entity
        .iter()
        .chain(state.mem_update_skip_embed.updated_entity.iter())
        .map(|entity| (entity.uuid.clone(), entity.episodes.clone()))
        .collect();
    {
        let mut episodes: Vec<&mut Episode> = state
            .mem_update_skip_embed
            .updated_episode
            .iter_mut()
            .collect();
        episodes.push(&mut *current_episode);
        for episode in episodes {
            for (uuid, episode_uuids) in &entity_rows {
                let entity_mentioned = episode.entities.iter().any(|endpoint| endpoint == uuid);
                let episode_mentioned = episode_uuids.iter().any(|held| held == &episode.uuid);
                if entity_mentioned && !episode_mentioned {
                    // `:71-72` — `[Episode] -> [Entity]`.
                    remove_first(&mut episode.entities, uuid);
                } else if episode_mentioned && !entity_mentioned {
                    // `:73-74` — `[Episode] <- [Entity]`.
                    episode.entities.push(uuid.clone());
                }
            }
            dedupe_in_order(&mut episode.entities);
        }
    }
}

/// `list` with its first occurrence of each value kept, in place (`:41-43`).
///
/// `pub(crate)` because `graph_memory::base`'s entity-merge pass collects a
/// merged entity's episode list the same way (`base.py:831`).
pub(crate) fn dedupe_in_order(values: &mut Vec<String>) {
    let mut seen: Vec<String> = Vec::new();
    values.retain(|value| {
        if seen.contains(value) {
            false
        } else {
            seen.push(value.clone());
            true
        }
    });
}

/// Remove one occurrence of `value` (`entity.relations.remove(...)`, `:111`),
/// answering whether one was there.
fn remove_first(values: &mut Vec<String>, value: &str) -> bool {
    match values.iter().position(|held| held == value) {
        Some(position) => {
            values.remove(position);
            true
        }
        None => false,
    }
}

// ---- create_episode (postprocess_graph_objects.py:78) ----

/// `create_episode` (`:78-97`) — the episode row for `content`, with a uuid
/// de-duplicated against the stored episodes.
pub async fn create_episode(
    store: &dyn MemoryGraphStore,
    user_id: &str,
    content: &str,
    state: &mut GraphMemState,
) -> Result<Episode, BaseError> {
    // `:81-88` — the fields `Episode(...)` is built with; `uuid` and
    // `created_at` are the port's constructor arguments
    // (`graph_object.rs`, divergence 8).
    let mut episode = Episode::new(get_uuid(), state.current_timestamp);
    episode.valid_since = state.reference_timestamp;
    episode.user_id = user_id.to_string();
    episode.obj_type = state.episode_type.name().to_string();
    episode.language = state.prompting.language.clone();
    episode.content = content.to_string();

    // `:91-95` — one id in, one id out.
    let resolved = ensure_unique_uuids(
        store,
        std::slice::from_ref(&episode.uuid),
        EPISODE_COLLECTION,
        state.strategy.skip_uuid_dedupe,
    )
    .await?;
    if let Some(unique_uuid) = resolved.into_iter().next() {
        episode.uuid = unique_uuid;
    }

    state.mem_update.added_episode.push(episode.clone());
    Ok(episode)
}

// ---- process_relations (postprocess_graph_objects.py:100) ----

/// `process_relations` (`:100-128`) — drop the removed relations from the
/// entities that still list them, connect the new ones, and settle their uuids.
pub async fn process_relations(
    store: &dyn MemoryGraphStore,
    entities: &mut [Entity],
    relations: &mut [Relation],
    state: &mut GraphMemState,
) -> Result<(), BaseError> {
    state.uuids_to_resolve.clear();

    // `:108-114` — the deprecated relations come off the entities first.
    let removed: Vec<String> = state.mem_update.removed_relation.iter().cloned().collect();
    for relation_uuid in &removed {
        for entity in entities.iter_mut() {
            remove_first(&mut entity.relations, relation_uuid);
        }
        for entity in state.mem_update_skip_embed.updated_entity.iter_mut() {
            remove_first(&mut entity.relations, relation_uuid);
        }
    }

    // `:116-120` — each new relation connects its two endpoints, then joins
    // the batch.
    let base = state.mem_update.added_relation.len();
    for relation in relations.iter() {
        update_connected_entities(relation, entities, state);
        state.mem_update.added_relation.push(relation.clone());
        state.uuids_to_resolve.push(relation.uuid.clone());
    }

    // `:122-128` — the uuids are de-duplicated against the stored relations.
    if !state.uuids_to_resolve.is_empty() {
        let unique_uuids = ensure_unique_uuids(
            store,
            &state.uuids_to_resolve,
            RELATION_COLLECTION,
            state.strategy.skip_uuid_dedupe,
        )
        .await?;
        for (relation, unique_uuid) in relations.iter_mut().zip(unique_uuids) {
            relation.uuid = unique_uuid;
        }
        // Upstream's `added_relation` entries are the same objects as
        // `relations` (`:127-128`); the port keeps its copies in step
        // (divergence 2).
        state.mem_update.added_relation.truncate(base);
        state
            .mem_update
            .added_relation
            .extend(relations.iter().cloned());
    }
    Ok(())
}

/// `Relation.update_connected_entities()` (`graph_object.py:107`, divergence 1)
/// — every endpoint's row gains this relation's uuid.
fn update_connected_entities(
    relation: &Relation,
    entities: &mut [Entity],
    state: &mut GraphMemState,
) {
    for endpoint in relation.endpoints() {
        if let Some(entity) = entities.iter_mut().find(|entity| entity.uuid == endpoint) {
            if !entity.relations.contains(&relation.uuid) {
                entity.relations.push(relation.uuid.clone());
            }
            continue;
        }
        if let Some(entity) = state.lookup_table.entities.get_mut(endpoint) {
            if !entity.relations.contains(&relation.uuid) {
                entity.relations.push(relation.uuid.clone());
            }
        }
    }
}

// ---- process_entities (postprocess_graph_objects.py:131) ----

/// `process_entities` (`:131-163`) — finish the merge tasks, then sort every
/// entity into added/updated and settle the new uuids.
pub async fn process_entities(
    store: &dyn MemoryGraphStore,
    entities: &mut Vec<Entity>,
    current_episode: &Episode,
    state: &mut GraphMemState,
) -> Result<(), BaseError> {
    state.uuids_to_resolve.clear();

    // `:139-144` — the merge tasks still pending. The list is walked from a
    // copy: upstream never clears it here (the blocking ones were already
    // taken off in `_entity_enrich`, `base.py:989`, and
    // [`GraphMemState::clear_references`] drops the rest at batch end).
    for call in state.merging_tasks.clone() {
        let response = state.inflight.await_call(call).await?;
        let Some(entity) = state.merging_tasks_entities.get_mut(&call) else {
            return Err(validation_error(format!(
                "graph memory merge task #{} carries no entity",
                call.get()
            )));
        };
        update_entity(
            entity,
            &response.content_str(),
            &state.prompting.schema_entity_extraction,
        );
        let merged = entity.clone();
        if !entities.contains(&merged) {
            entities.push(merged);
        }
    }

    // `:146-162` — per entity.
    let mut added_indices: Vec<usize> = Vec::new();
    for (index, entity) in entities.iter_mut().enumerate() {
        // `:147` — `removeprefix("\n")`.
        if let Some(trimmed) = entity.content.strip_prefix('\n').map(str::to_string) {
            entity.content = trimmed;
        }
        // `:148` — the field is cleared, exactly as upstream does; the uuids
        // are collected locally (divergence 3).
        state.to_remove.clear();
        let stale: Vec<String> = entity
            .relations
            .iter()
            .filter(|endpoint| state.mem_update.removed_relation.contains(*endpoint))
            .cloned()
            .collect();
        for endpoint in &stale {
            remove_first(&mut entity.relations, endpoint);
        }
        // `:155` — the episode is always appended where it is missing. The
        // object arm of the test is dead (divergence 6).
        if !entity.episodes.contains(&current_episode.uuid) {
            entity.episodes.push(current_episode.uuid.clone());
        }
        entity.language = state.prompting.language.clone();
        if state.retrieved_entities.contains_key(&entity.uuid) {
            // `:158-159` — this one exists already, so it is an update.
            state.mem_update.updated_entity.push(entity.clone());
        } else {
            state.mem_update.added_entity.push(entity.clone());
            state.uuids_to_resolve.push(entity.uuid.clone());
            added_indices.push(index);
        }
    }
    resolve_entity_uuid(store, state).await?;

    // `:189-190` — the resolved uuids go back onto the rows this function was
    // handed (divergence 2).
    for (index, row) in added_indices
        .iter()
        .zip(state.mem_update.added_entity.iter())
    {
        if let Some(entity) = entities.get_mut(*index) {
            entity.uuid = row.uuid.clone();
        }
    }
    Ok(())
}

// ---- parse_relation_uuids_to_remove (postprocess_graph_objects.py:166) ----

/// One relation-dedupe task (`:167`) — the relation being deduplicated, the
/// stored relations it was compared against, and the call to read back.
pub type DedupeRelationTask = (Relation, Vec<Relation>, LlmCallId);

/// `parse_relation_uuids_to_remove` (`:166-178`) — read each relation-dedupe
/// answer, apply it to its relation, and collect what the answers say should
/// go.
///
/// Every failure is swallowed (`:177-178`): an unreadable answer leaves the
/// relation as it was, which is what the `except` amounts to. The collected
/// uuids are always empty — `parse_relation_merging`'s dup-id loop cannot
/// finish (`parse_llm_response.rs`, divergence 7) — so upstream's
/// `state.to_remove.extend(...)` (`:176`) never adds anything.
pub async fn parse_relation_uuids_to_remove(
    dedupe_relation_tasks: &mut [DedupeRelationTask],
    state: &mut GraphMemState,
) {
    for (relation, current_relations, call) in dedupe_relation_tasks.iter_mut() {
        let Ok(response) = state.inflight.await_call(*call).await else {
            log::info!("[memory] Graph Memory: failed to await a relation-dedupe task");
            continue;
        };
        let answer = parse_json(
            &response.content_str(),
            Some(&state.prompting.schema_relation_merge),
        );
        // `parse_json(...) or {}` (`:173-175`, divergence 7).
        let answer: Map<String, Value> = match answer {
            Some(Value::Object(answer)) => answer,
            _ => Map::new(),
        };
        let _ = parse_relation_merging(&answer, relation, current_relations);
    }
}

// ---- _resolve_entity_uuid (postprocess_graph_objects.py:181) ----

/// `_resolve_entity_uuid` (`:181-190`) — de-duplicate the new entities' uuids
/// against the stored ones.
async fn resolve_entity_uuid(
    store: &dyn MemoryGraphStore,
    state: &mut GraphMemState,
) -> Result<(), BaseError> {
    if state.uuids_to_resolve.is_empty() {
        return Ok(());
    }
    let unique_uuids = ensure_unique_uuids(
        store,
        &state.uuids_to_resolve,
        ENTITY_COLLECTION,
        state.strategy.skip_uuid_dedupe,
    )
    .await?;
    for (entity, unique_uuid) in state.mem_update.added_entity.iter_mut().zip(unique_uuids) {
        entity.uuid = unique_uuid;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::graph::memory_graph_store::GraphAddOptions;
    use crate::memory::graph::testing::InMemoryGraphStore;
    use crate::memory::storage::testing::DeterministicEmbedding;
    use serde_json::json;
    use std::sync::Arc;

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

    fn episode(uuid: &str, content: &str) -> Episode {
        let mut episode = Episode::new(uuid, 0);
        episode.content = content.to_string();
        episode
    }

    fn store() -> InMemoryGraphStore {
        let store = InMemoryGraphStore::new();
        store.attach_embedder(Arc::new(DeterministicEmbedding::new(4)));
        store
    }

    // ---- create_episode ----

    #[tokio::test]
    async fn an_episode_takes_its_fields_from_the_state() {
        // :81-96.
        let store = store();
        let mut state = GraphMemState::new();
        state.current_timestamp = 1_700_000_000;
        state.reference_timestamp = 1_699_000_000;

        let episode = create_episode(&store, "u1", "Alice met Bob", &mut state)
            .await
            .expect("creates");
        assert_eq!(episode.created_at, 1_700_000_000);
        assert_eq!(episode.valid_since, 1_699_000_000);
        assert_eq!(episode.user_id, "u1");
        assert_eq!(episode.obj_type, "CONVERSATION");
        assert_eq!(episode.language, "cn");
        assert_eq!(episode.content, "Alice met Bob");
        // :96 — it joins the batch.
        assert_eq!(state.mem_update.added_episode.len(), 1);
        assert_eq!(state.mem_update.added_episode[0].uuid, episode.uuid);
    }

    #[tokio::test]
    async fn an_episode_uuid_is_filled_in_and_kept_when_dedupe_is_skipped() {
        // :91-95 — one id in, one id out; `skip` keeps it (`utils.py:95-97`).
        let store = store();
        let mut state = GraphMemState::new();
        state.strategy.skip_uuid_dedupe = true;

        let episode = create_episode(&store, "u1", "content", &mut state)
            .await
            .expect("creates");
        assert_eq!(episode.uuid.len(), 32);
        assert_eq!(state.mem_update.added_episode[0].uuid, episode.uuid);
    }

    // ---- process_relations ----

    #[tokio::test]
    async fn a_relation_connects_its_two_endpoints() {
        // :116-120 + `graph_object.py:107`.
        let store = store();
        let mut state = GraphMemState::new();
        let mut entities = vec![entity("e1", "Alice"), entity("e2", "Bob")];
        let mut relations = vec![relation("r1", "e1", "e2", "knows")];

        process_relations(&store, &mut entities, &mut relations, &mut state)
            .await
            .expect("processes");

        assert_eq!(entities[0].relations, vec!["r1".to_string()]);
        assert_eq!(entities[1].relations, vec!["r1".to_string()]);
        assert_eq!(state.mem_update.added_relation.len(), 1);
        assert_eq!(relations[0].uuid, state.mem_update.added_relation[0].uuid);
    }

    #[tokio::test]
    async fn a_relation_endpoint_in_the_lookup_table_is_found_too() {
        // Divergence 1 — the second pool.
        let store = store();
        let mut state = GraphMemState::new();
        state
            .lookup_table
            .get_entity(&json_row(
                json!({"uuid": "e3", "created_at": 1, "name": "Carol"}),
            ))
            .expect("row");
        let mut entities = vec![entity("e1", "Alice")];
        let mut relations = vec![relation("r1", "e1", "e3", "knows")];

        process_relations(&store, &mut entities, &mut relations, &mut state)
            .await
            .expect("processes");

        assert_eq!(
            state.lookup_table.entities["e3"].relations,
            vec!["r1".to_string()]
        );
    }

    #[tokio::test]
    async fn a_removed_relation_comes_off_the_entities() {
        // :108-114.
        let store = store();
        let mut state = GraphMemState::new();
        state.mem_update.removed_relation.insert("gone".to_string());
        let mut alice = entity("e1", "Alice");
        alice.relations = vec!["gone".to_string(), "kept".to_string()];
        let mut entities = vec![alice];
        let mut skip = entity("e2", "Bob");
        skip.relations = vec!["gone".to_string()];
        state.mem_update_skip_embed.updated_entity.push(skip);
        let mut relations: Vec<Relation> = Vec::new();

        process_relations(&store, &mut entities, &mut relations, &mut state)
            .await
            .expect("processes");

        assert_eq!(entities[0].relations, vec!["kept".to_string()]);
        assert!(state.mem_update_skip_embed.updated_entity[0]
            .relations
            .is_empty());
    }

    #[tokio::test]
    async fn a_relation_uuid_that_collides_is_renamed() {
        // :122-128.
        let store = store();
        store
            .add_relation(
                &[relation("fixed", "e1", "e2", "stored")],
                GraphAddOptions::buffered(false),
            )
            .await
            .expect("seeds");
        let mut state = GraphMemState::new();
        let mut entities = vec![entity("e1", "Alice"), entity("e2", "Bob")];
        let mut relations = vec![relation("fresh", "e1", "e2", "knows")];
        // Drive the branch: the new relation claims the stored uuid.
        state.mem_update.added_relation.clear();
        relations[0].uuid = "fixed".to_string();

        process_relations(&store, &mut entities, &mut relations, &mut state)
            .await
            .expect("processes");

        assert_ne!(relations[0].uuid, "fixed");
        assert_eq!(state.mem_update.added_relation[0].uuid, relations[0].uuid);
    }

    // ---- process_entities ----

    #[tokio::test]
    async fn a_new_entity_joins_the_batch_and_an_old_one_is_updated() {
        // :146-162.
        let store = store();
        let mut state = GraphMemState::new();
        state
            .retrieved_entities
            .insert("e1".to_string(), entity("e1", "Alice"));
        let mut entities = vec![entity("e1", "Alice"), entity("e2", "Bob")];
        let current = episode("p1", "Alice met Bob");

        process_entities(&store, &mut entities, &current, &mut state)
            .await
            .expect("processes");

        assert_eq!(state.mem_update.updated_entity.len(), 1);
        assert_eq!(state.mem_update.updated_entity[0].uuid, "e1");
        assert_eq!(state.mem_update.added_entity.len(), 1);
        assert_eq!(state.mem_update.added_entity[0].uuid, "e2");
        // :155-157 — the episode is linked and the language stamped.
        assert_eq!(entities[1].episodes, vec!["p1".to_string()]);
        assert_eq!(entities[1].language, "cn");
    }

    #[tokio::test]
    async fn a_leading_newline_comes_off_the_entity_content() {
        // :147 — `removeprefix("\n")` drops one.
        let store = store();
        let mut state = GraphMemState::new();
        let mut alice = entity("e1", "Alice");
        alice.content = "\n\nsummary".to_string();
        let mut entities = vec![alice];
        let current = episode("p1", "content");

        process_entities(&store, &mut entities, &current, &mut state)
            .await
            .expect("processes");

        assert_eq!(entities[0].content, "\nsummary");
    }

    #[tokio::test]
    async fn a_removed_relation_comes_off_an_entity_here_too() {
        // :149-154.
        let store = store();
        let mut state = GraphMemState::new();
        state.mem_update.removed_relation.insert("gone".to_string());
        let mut alice = entity("e1", "Alice");
        alice.relations = vec!["gone".to_string(), "kept".to_string()];
        let mut entities = vec![alice];
        let current = episode("p1", "content");

        process_entities(&store, &mut entities, &current, &mut state)
            .await
            .expect("processes");

        assert_eq!(entities[0].relations, vec!["kept".to_string()]);
    }

    #[tokio::test]
    async fn a_resolved_entity_uuid_reaches_the_row_the_caller_holds() {
        // :163 + :189-190 (divergence 2).
        let store = store();
        store
            .add_entity(
                &[entity("fixed", "Carol")],
                GraphAddOptions::buffered(false),
            )
            .await
            .expect("seeds");
        let mut state = GraphMemState::new();
        let mut entities = vec![entity("fixed", "Alice")];
        let current = episode("p1", "content");

        process_entities(&store, &mut entities, &current, &mut state)
            .await
            .expect("processes");

        assert_ne!(entities[0].uuid, "fixed");
        assert_eq!(entities[0].uuid, state.mem_update.added_entity[0].uuid);
    }

    #[tokio::test]
    async fn the_merge_tasks_are_drained_and_enrich_their_entities() {
        // :139-144.
        let store = store();
        let mut state = GraphMemState::new();
        let target = entity("e1", "Alice");
        let call = state.inflight.spawn(async {
            Ok(crate::models::message::AssistantMessage::new(
                r#"```json
{"summary": "a person", "attributes": {}}
```"#,
            ))
        });
        state.merging_tasks.push(call);
        state.merging_tasks_entities.insert(call, target);
        let mut entities: Vec<Entity> = Vec::new();
        let current = episode("p1", "content");

        process_entities(&store, &mut entities, &current, &mut state)
            .await
            .expect("processes");

        // :139-144 — the list itself is left standing (`base.py:989` and
        // `clear_references` own its lifetime).
        assert_eq!(state.merging_tasks, vec![call]);
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].uuid, "e1");
        assert_eq!(entities[0].content, "a person");
    }

    // ---- validate_entities_episodes ----

    #[test]
    fn the_episode_gains_every_entity_it_does_not_name() {
        // :41-43.
        let mut state = GraphMemState::new();
        let mut current = episode("p1", "content");
        current.entities = vec!["e1".to_string()];
        let entities = vec![entity("e1", "Alice"), entity("e2", "Bob")];

        validate_entities_episodes(&entities, &mut current, &mut state);
        assert_eq!(current.entities, vec!["e1".to_string(), "e2".to_string()]);
    }

    #[test]
    fn a_merged_away_entity_is_replaced_in_its_episodes() {
        // :48-64.
        let mut state = GraphMemState::new();
        state.lookup_table.episodes.insert("p1".to_string(), {
            let mut episode = episode("p1", "content");
            episode.entities = vec!["e2".to_string()];
            episode
        });
        let mut source = entity("e2", "Alice A.");
        source.episodes = vec!["p1".to_string()];
        let mut merge =
            crate::memory::graph::graph_memory::states::EntityMerge::new(entity("e1", "Alice"));
        merge.source.insert("e2".to_string(), source);
        state.merge_infos.insert("e1".to_string(), merge);

        let mut current = episode("p9", "content");
        validate_entities_episodes(&[], &mut current, &mut state);

        let rewritten = &state.lookup_table.episodes["p1"];
        assert_eq!(rewritten.entities, vec!["e1".to_string()]);
        // :63-64 — the episode is queued for an embed-free update.
        assert!(state
            .mem_update_skip_embed
            .updated_episode
            .iter()
            .any(|episode| episode.uuid == "p1"));
    }

    #[test]
    fn an_entity_naming_an_episode_the_episode_does_not_name_adds_it() {
        // :73-74 — `[Episode] <- [Entity]`.
        let mut state = GraphMemState::new();
        let mut alice = entity("e1", "Alice");
        alice.episodes = vec!["p1".to_string()];
        state.mem_update.updated_entity.push(alice);
        let mut current = episode("p1", "content");

        validate_entities_episodes(&[], &mut current, &mut state);
        assert_eq!(current.entities, vec!["e1".to_string()]);
    }

    #[test]
    fn an_episode_naming_an_entity_that_does_not_name_it_drops_it() {
        // :71-72 — `[Episode] -> [Entity]`.
        let mut state = GraphMemState::new();
        state.mem_update.updated_entity.push(entity("e1", "Alice"));
        let mut current = episode("p1", "content");
        current.entities = vec!["e1".to_string(), "e2".to_string()];

        validate_entities_episodes(&[], &mut current, &mut state);
        assert_eq!(current.entities, vec!["e2".to_string()]);
    }

    #[test]
    fn a_skip_embed_row_that_will_be_updated_is_dropped() {
        // :44-46.
        let mut state = GraphMemState::new();
        let twice = entity("e1", "Alice");
        state.mem_update.updated_entity.push(twice.clone());
        state.mem_update_skip_embed.updated_entity.push(twice);
        state
            .mem_update_skip_embed
            .updated_entity
            .push(entity("e2", "Bob"));
        let mut current = episode("p1", "content");

        validate_entities_episodes(&[], &mut current, &mut state);
        assert_eq!(state.mem_update_skip_embed.updated_entity.len(), 1);
        assert_eq!(state.mem_update_skip_embed.updated_entity[0].uuid, "e2");
    }

    // ---- parse_relation_uuids_to_remove ----

    #[tokio::test]
    async fn a_dedupe_answer_rewrites_its_relation() {
        // :166-176.
        let mut state = GraphMemState::new();
        let call = state.inflight.spawn(async {
            Ok(crate::models::message::AssistantMessage::new(
                r#"```json
{"need_merging": true, "combined_content": "Alice knows Bob", "duplicate_ids": []}
```"#,
            ))
        });
        let mut tasks = vec![(
            relation("r1", "e1", "e2", "old"),
            vec![relation("r9", "e1", "e2", "stored")],
            call,
        )];

        parse_relation_uuids_to_remove(&mut tasks, &mut state).await;

        assert_eq!(tasks[0].0.content, "Alice knows Bob");
        // `parse_relation_merging`'s dup-id loop never contributes
        // (`parse_llm_response.rs`, divergence 7), so nothing was collected.
        assert!(state.to_remove.is_empty());
    }

    #[tokio::test]
    async fn an_unreadable_dedupe_answer_leaves_its_relation_alone() {
        // :177-178 — the swallowed failure.
        let mut state = GraphMemState::new();
        let call = state
            .inflight
            .spawn(async { Err(validation_error("refused")) });
        let mut tasks = vec![(relation("r1", "e1", "e2", "old"), Vec::new(), call)];

        parse_relation_uuids_to_remove(&mut tasks, &mut state).await;
        assert_eq!(tasks[0].0.content, "old");
    }

    // ---- helpers ----

    fn json_row(value: serde_json::Value) -> Map<String, Value> {
        value.as_object().expect("an object").clone()
    }
}
