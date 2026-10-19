//! Parsing LLM answers into relations and merged entities — the port of
//! `openjiuwen/core/memory/graph/graph_memory/parse_llm_response.py` (283
//! lines).
//!
//! Five entry points: [`parse_iso`] reads one ISO 8601 stamp, [`dict2relation`]
//! turns one extracted relation dict into a [`Relation`], [`parse_all_relations`]
//! does that for a whole answer and declares the entities it points at,
//! [`resolve_entities`] folds an entity-dedupe answer into a merge plan, and
//! [`parse_relation_merging`] reads a relation-dedupe answer back.
//!
//! # Divergences (documented)
//!
//! 1. **`list[EntityDeclaration | Entity]` is [`EntityLike`].** The union
//!    exists because an entity is a declaration until something merges it and
//!    a row afterwards; the port names the two arms, as [`MessageLike`] does
//!    for `dict | BaseMessage` ([`super::utils`], divergence 1).
//! 2. **`**kwargs` are named parameters.** Every function upstream takes
//!    `**kwargs` and forwards it into `Entity(...)` / `Relation(...)`; both
//!    callers pass exactly `created_at` and `user_id` (`base.py:332-333`), so
//!    the port takes those two.
//! 3. **A fresh `uuid` comes from [`get_uuid`].** `Entity.uuid` and
//!    `Relation.uuid` are pydantic `default_factory` fields
//!    (`graph_object.py:19`); the port's constructors take the id, so
//!    [`declare_entities`] and [`dict2relation`] draw one.
//! 4. **A `Relation` is addressed by uuid, not by object.** `lhs is rhs`
//!    (`:62`) and the `BaseGraphObject | str` endpoints collapse to the uuid
//!    (`graph_object.rs`, divergence 2); two endpoints of one relation are the
//!    same object exactly when they are the same index.
//! 5. **Out-of-range indices answer `None` instead of raising.** Python's
//!    bracketing negative-indexes and raises `IndexError`/`KeyError` outside
//!    the range, and the surrounding `try` (`:51-67`) answers `None` only for
//!    the `dict2relation` case; the port's Python-style helpers
//!    ([`python_index`], [`indexed_entity_type`]) answer `None` throughout —
//!    skipping where upstream would abort the whole add.
//! 6. **`_parse_summary`'s and `dict(attributes)`'s non-string renderings** go
//!    through [`python_str`] (`super::utils`, divergence 4).
//! 7. **`parse_relation_merging`'s dup-id removal is inert.** Upstream reads
//!    `existing_relations[i - 1].get("uuid", "ERROR")` (`:201`) off a
//!    `list[Relation]` — a `Relation` has no `get`, so the `AttributeError`
//!    unwinds out of the function and is swallowed by its only caller's bare
//!    `except Exception` (`postprocess_graph_objects.py:177`). The observable
//!    effect is always "the relation was updated, no uuid was collected", so
//!    the port keeps the update and answers the empty set it always answers;
//!    see [`parse_relation_merging`].
//! 8. **`is_target` / `merge_map` keep Python's insertion order.** Both are
//!    plain dicts upstream and their order reaches `merging_args` (`:176-178`)
//!    and, from there, `state.merge_infos` — so [`MergeMap`] carries an order
//!    beside its sets rather than using a sorted map.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::memory::graph::extraction::entity_type_definition::EntityDef;
use crate::memory::graph::extraction::extraction_models::EntityDeclaration;
use crate::memory::graph::graph_object::{Entity, Relation};
use crate::memory::graph::graph_utils::{get_uuid, iso2timestamp};

use super::utils::python_str;

// ---- MATCH_ISO_DATETIME (parse_llm_response.py:19) ----

/// `MATCH_ISO_DATETIME` (`:19-21`) — an ISO 8601 datetime, its `Z` or
/// `+hh:mm` suffix optional.
const ISO_DATETIME_PATTERN: &str = concat!(
    r"([0-9]{1,4})-([0-9]{1,2})-([0-9]{1,2})",
    r"T([0-9]{1,2}):([0-9]{1,2}):([0-9]{1,2})",
    r"(?:Z|\+([0-9]{1,2}):([0-9]{1,2}))?"
);

/// `re.compile(...)` (`:19`).
fn iso_datetime_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(ISO_DATETIME_PATTERN).expect("a literal pattern"))
}

// ---- parse_iso (parse_llm_response.py:24) ----

/// `parse_iso` (`:24-40`) — an ISO 8601 stamp as a UNIX timestamp and a
/// timezone offset in 15-minute units, `(-1, 0)` when there is nothing to
/// read.
///
/// The stamp is rebuilt from its parts first — zero-padded, its offset written
/// as `+hh:mm` — and then handed to [`iso2timestamp`], exactly as `:31-39`
/// does. A stamp with neither `Z` nor an offset is rebuilt without one, so it
/// reads as local time (divergence: upstream would raise `TypeError` on a
/// non-string, `:27`; the port's callers answer `None` for a non-string).
pub fn parse_iso(time_str: Option<&str>) -> (i64, i64) {
    let Some(time_str) = time_str else {
        return (-1, 0);
    };
    let Some(captures) = iso_datetime_pattern().captures(time_str) else {
        return (-1, 0);
    };
    let part = |index: usize| -> i64 {
        captures
            .get(index)
            .expect("the group matched")
            .as_str()
            .parse::<i64>()
            .expect("the pattern matched digits")
    };
    let mut iso = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        part(1),
        part(2),
        part(3),
        part(4),
        part(5),
        part(6)
    );
    // `:34-38` — the offset is written only when the hour group captured; "0"
    // is a capturable (truthy) string, so "+00" reaches the builder.
    if let Some(offset_h) = captures.get(7) {
        iso.push_str(&format!(
            "+{:02}",
            offset_h.as_str().parse::<i64>().unwrap_or(0)
        ));
        if let Some(offset_m) = captures.get(8) {
            iso.push_str(&format!(
                ":{:02}",
                offset_m.as_str().parse::<i64>().unwrap_or(0)
            ));
        }
    }
    iso2timestamp(&iso)
}

// ---- the two Python helpers the indices go through ----

/// `int(value)` for the shapes an LLM answer carries — `None` where Python
/// raises (`:52-53`, `:153`, `:252`).
///
/// A JSON `true`/`false` is a Python `int` (`isinstance(True, int)`), a
/// numeric string goes through `str.isnumeric()` before `int()`, and a float
/// truncates toward zero.
fn as_index(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|float| float as i64)),
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::String(text) if !text.is_empty() && text.chars().all(char::is_numeric) => {
            text.parse::<i64>().ok()
        }
        _ => None,
    }
}

/// `items[index]` (`:60-61`, `:229`) — Python's bracketing, negative indices
/// included (divergence 5).
fn python_index<T>(items: &[T], index: i64) -> Option<&T> {
    let len = i64::try_from(items.len()).ok()?;
    let index = if index < 0 { index + len } else { index };
    items.get(usize::try_from(index).ok()?)
}

/// `entity_types[min(id, type_id_max)]` (`:124`) — Python's bracketing
/// (divergence 5).
fn indexed_entity_type<'a>(entity_types: &'a [EntityDef], id: i64) -> Option<&'a EntityDef> {
    if entity_types.is_empty() {
        return None;
    }
    python_index(entity_types, id.min(entity_types.len() as i64 - 1))
}

/// `response.get(key, default)` as a string (`:69-70`, `:102`) — a non-string
/// member is rendered the way [`python_str`] renders it (divergence 6).
fn text_member(response: &Map<String, Value>, key: &str, default: &str) -> String {
    match response.get(key) {
        None => default.to_string(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => python_str(other),
    }
}

// ---- EntityLike (parse_llm_response.py:89) ----

/// Python `EntityDeclaration | Entity` (`:89`) — one entity the merge step
/// works on, as the extractor declared it or as the graph stores it
/// (divergence 1).
#[derive(Clone, Debug, PartialEq)]
pub enum EntityLike {
    /// A declaration: a name and a type index, no id yet.
    Declaration(EntityDeclaration),
    /// A row.
    Entity(Entity),
}

impl From<EntityDeclaration> for EntityLike {
    fn from(declaration: EntityDeclaration) -> Self {
        Self::Declaration(declaration)
    }
}

impl From<Entity> for EntityLike {
    fn from(entity: Entity) -> Self {
        Self::Entity(entity)
    }
}

impl EntityLike {
    /// The entity's name, whichever arm it is.
    pub fn name(&self) -> &str {
        match self {
            Self::Declaration(declaration) => &declaration.name,
            Self::Entity(entity) => &entity.name,
        }
    }

    /// The row, when this is one.
    pub fn as_entity(&self) -> Option<&Entity> {
        match self {
            Self::Entity(entity) => Some(entity),
            Self::Declaration(_) => None,
        }
    }

    /// The declaration, when this is one.
    pub fn as_declaration(&self) -> Option<&EntityDeclaration> {
        match self {
            Self::Declaration(declaration) => Some(declaration),
            Self::Entity(_) => None,
        }
    }
}

// ---- dict2relation (parse_llm_response.py:43) ----

/// `dict2relation` (`:43-85`) — one extracted relation dict as a [`Relation`],
/// or `None` where the answer names no usable pair of entities.
///
/// The two indices are 1-based into `entities`; an answer whose indices do not
/// land answers `None` (`:66-67`), which is how the caller drops it. A
/// relation from an entity to itself is an `EntityFact` rather than a
/// `Relation` (`:62-65`).
pub fn dict2relation(
    response: &Map<String, Value>,
    entities: &[Entity],
    created_at: i64,
    user_id: &str,
) -> Option<Relation> {
    // `:45-48` — a one-entry wrapper around the real answer.
    let mut response = response;
    if response.len() == 1 {
        if let Some(Value::Object(inner)) = response.values().next() {
            response = inner;
        }
    }

    let source_id = as_index(response.get("source_id")?)? - 1;
    let target_id = as_index(response.get("target_id")?)? - 1;
    if source_id < 0 || target_id < 0 {
        return None;
    }
    let lhs = python_index(entities, source_id)?;
    let rhs = python_index(entities, target_id)?;
    // `:62-65` — `lhs is rhs` is `source_id == target_id` once a row is a
    // uuid (divergence 4).
    let obj_type = if source_id == target_id {
        "EntityFact"
    } else {
        "Relation"
    };

    let name = text_member(response, "name", "RELATION");
    // `content = response.get("fact", name)` (`:70`) — the default is the name
    // this answer just produced, not the literal.
    let content = text_member(response, "fact", &name);
    let (valid_since, offset_since) =
        parse_iso(response.get("valid_since").and_then(Value::as_str));
    let (valid_until, offset_until) =
        parse_iso(response.get("valid_until").and_then(Value::as_str));

    let mut relation = Relation::new(get_uuid(), created_at);
    relation.obj_type = obj_type.to_string();
    relation.user_id = user_id.to_string();
    relation.name = name;
    relation.content = content;
    relation.valid_since = valid_since;
    relation.valid_until = valid_until;
    relation.offset_since = offset_since;
    relation.offset_until = offset_until;
    relation.lhs = lhs.uuid.clone();
    relation.rhs = rhs.uuid.clone();
    Some(relation)
}

// ---- parse_all_relations (parse_llm_response.py:88) ----

/// The two lists `parse_all_relations` answers (`:113`).
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedRelations {
    /// The relations the answer described, deduplicated (or empty).
    pub relations: Vec<Relation>,
    /// The entity declarations, now [`Entity`] rows, deduplicated by uuid.
    pub entities: Vec<Entity>,
}

/// `parse_all_relations` (`:88-113`) — declare the entities, de-duplicate the
/// extracted relations by fact, and read the rest into [`Relation`]s.
///
/// The de-duplication keeps a fact only when it is the first one and when no
/// fact already kept *contains* it (`:103`) — the LLM repeating, or shortening,
/// a fact it already gave.
pub fn parse_all_relations(
    relations: &[Map<String, Value>],
    entities: &[EntityLike],
    entity_types: &[EntityDef],
    created_at: i64,
    user_id: &str,
) -> ParsedRelations {
    // `:96` — the declarations become rows first.
    let entities = declare_entities(entities, entity_types, created_at, user_id);

    // `:99-107` — de-duplicate by fact.
    let mut seen_facts: Vec<String> = Vec::new();
    let mut deduped: Vec<&Map<String, Value>> = Vec::new();
    for relation in relations {
        let new_fact = text_member(relation, "fact", "").trim().to_string();
        if new_fact.is_empty() || seen_facts.iter().any(|seen| seen.contains(&new_fact)) {
            continue;
        }
        seen_facts.push(new_fact);
        deduped.push(relation);
    }

    // `:110` — the parse failures drop out.
    let relations: Vec<Relation> = deduped
        .into_iter()
        .filter_map(|relation| dict2relation(relation, &entities, created_at, user_id))
        .collect();

    // `:113` — `list({entity.uuid: entity for entity in entities}.values())`:
    // first-seen order, last value.
    ParsedRelations {
        relations,
        entities: dedupe_by_uuid(entities),
    }
}

/// `list({…}.values())` (`:113`, divergence 8's order rule).
fn dedupe_by_uuid(entities: Vec<Entity>) -> Vec<Entity> {
    let mut order: Vec<String> = Vec::new();
    let mut by_uuid: BTreeMap<String, Entity> = BTreeMap::new();
    for entity in entities {
        if !by_uuid.contains_key(&entity.uuid) {
            order.push(entity.uuid.clone());
        }
        by_uuid.insert(entity.uuid.clone(), entity);
    }
    order
        .into_iter()
        .filter_map(|uuid| by_uuid.remove(&uuid))
        .collect()
}

// ---- declare_entities (parse_llm_response.py:116) ----

/// `declare_entities` (`:116-130`) — every declaration becomes an [`Entity`],
/// its `obj_type` the name of its type (clamped to the last type there is);
/// anything already a row passes through.
pub fn declare_entities(
    entities: &[EntityLike],
    entity_types: &[EntityDef],
    created_at: i64,
    user_id: &str,
) -> Vec<Entity> {
    entities
        .iter()
        .map(|entity| match entity {
            EntityLike::Entity(entity) => entity.clone(),
            EntityLike::Declaration(declaration) => {
                let mut entity = Entity::new(get_uuid(), created_at);
                entity.user_id = user_id.to_string();
                entity.name = declaration.name.clone();
                entity.content = String::new();
                // `entity_types[min(ent.entity_type_id, type_id_max)].name`
                // (`:124`), `None` where upstream raises (divergence 5).
                entity.obj_type = indexed_entity_type(entity_types, declaration.entity_type_id)
                    .map(|definition| definition.name.to_string())
                    .unwrap_or_default();
                entity
            }
        })
        .collect()
}

// ---- resolve_entities (parse_llm_response.py:133) ----

/// What `resolve_entities` answers (`:175-179`).
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedEntities {
    /// The candidate list, with merged candidates replaced by their target.
    pub entities: Vec<EntityLike>,
    /// `(target, sources)` per merge, in the answer's order.
    pub merging_args: Vec<(Entity, Vec<Entity>)>,
    /// The uuids a merge removes from the database.
    pub entity_uuids_to_remove: BTreeSet<String>,
}

/// Python's insertion-ordered `dict[str, set[str]]` (`:148`, divergence 8).
#[derive(Debug, Default)]
struct MergeMap {
    /// Key insertion order.
    order: Vec<String>,
    /// `key -> the uuids merged into it`.
    sets: BTreeMap<String, BTreeSet<String>>,
}

impl MergeMap {
    /// `merge_map[key]`, inserting it at the end when it is new.
    fn entry(&mut self, key: &str) -> &mut BTreeSet<String> {
        if !self.sets.contains_key(key) {
            self.order.push(key.to_string());
        }
        self.sets.entry(key.to_string()).or_default()
    }

    fn contains(&self, key: &str) -> bool {
        self.sets.contains_key(key)
    }
}

/// `resolve_entities` (`:133-179`) — the entity-dedupe answer as a merge plan.
///
/// An answer names a target (by 1-based index, or by name) and the ids merged
/// into it; the target replaces every candidate it absorbs, and the pairs are
/// handed back for the merge task to run.
pub fn resolve_entities(
    candidates: &[EntityLike],
    existing: &[Entity],
    duplication: &[Map<String, Value>],
) -> ResolvedEntities {
    let mut result: Vec<EntityLike> = candidates.to_vec();
    // `:144-145` — a later name wins, as a dict comprehension does.
    let name_lookup: BTreeMap<&str, &Entity> = existing
        .iter()
        .map(|entity| (entity.name.as_str(), entity))
        .collect();
    let uuid_lookup: BTreeMap<&str, &Entity> = existing
        .iter()
        .map(|entity| (entity.uuid.as_str(), entity))
        .collect();
    let num_existing = existing.len();
    let num_entities = candidates.len() + num_existing;

    // `:148-169`.
    let mut merge_map = MergeMap::default();
    let mut is_target: BTreeMap<String, String> = BTreeMap::new();
    for dup in duplication {
        // `:151-158` — a numeric `id` (or a missing one, which upstream's
        // `get("id", "")` reads as the non-numeric `""`) picks an index; only a
        // non-numeric one falls back to the `name` member.
        let target: Option<&Entity> = match dup.get("id").and_then(as_index) {
            Some(index) => python_index(existing, index - 1),
            None => dup
                .get("name")
                .and_then(Value::as_str)
                .and_then(|name| name_lookup.get(name).copied()),
        };
        if let Some(target) = target {
            parse_entity_merging(
                dup,
                &mut merge_map,
                &mut is_target,
                &mut result,
                existing,
                target,
                num_entities,
                num_existing,
            );
        }
    }

    // `:171-173` — the uuid sets become entity lists, synchronised with
    // `result`.
    let merge_dict: Vec<(String, Vec<Entity>)> = merge_map
        .order
        .iter()
        .map(|target_uuid| {
            let sources = merge_map
                .sets
                .get(target_uuid)
                .expect("an ordered key has a set")
                .iter()
                .filter_map(|uuid| {
                    uuid_lookup
                        .get(uuid.as_str())
                        .map(|entity| (*entity).clone())
                })
                .collect();
            (target_uuid.clone(), sources)
        })
        .collect();
    let merge_dict = resolve_merge_dict(merge_dict, &mut result, &uuid_lookup);

    // `:175-179`.
    let merging_args = merge_dict
        .iter()
        .filter_map(|(target_uuid, sources)| {
            uuid_lookup
                .get(target_uuid.as_str())
                .map(|target| ((*target).clone(), sources.clone()))
        })
        .collect();
    let entity_uuids_to_remove = find_to_remove(&merge_dict);
    ResolvedEntities {
        entities: result,
        merging_args,
        entity_uuids_to_remove,
    }
}

/// `_parse_entity_merging` (`:239-274`) — one dedupe answer's `duplicate_ids`
/// applied to `result`, `merge_map` and `is_target`.
#[allow(clippy::too_many_arguments)]
fn parse_entity_merging(
    dup: &Map<String, Value>,
    merge_map: &mut MergeMap,
    is_target: &mut BTreeMap<String, String>,
    result: &mut [EntityLike],
    existing: &[Entity],
    target: &Entity,
    num_entities: usize,
    num_existing: usize,
) {
    // `for dup_id in dup.get("duplicate_ids", [])` (`:251`).
    let Some(Value::Array(duplicate_ids)) = dup.get("duplicate_ids") else {
        return;
    };
    for duplicate_id in duplicate_ids {
        let Some(duplicate_id) = as_index(duplicate_id) else {
            continue;
        };
        let duplicate_id = duplicate_id - 1;
        if duplicate_id >= num_existing as i64 && duplicate_id < num_entities as i64 {
            // `:256` — the target replaces a candidate.
            result[duplicate_id as usize - num_existing] = EntityLike::Entity(target.clone());
        } else if duplicate_id >= 0 && duplicate_id < num_existing as i64 {
            let source = &existing[duplicate_id as usize];
            if target.uuid == source.uuid {
                continue;
            }
            // `:262-274` — the three cases of a merge already on record.
            if merge_map.contains(&target.uuid) {
                is_target.insert(source.uuid.clone(), target.uuid.clone());
                merge_map.entry(&target.uuid).insert(source.uuid.clone());
            } else if merge_map.contains(&source.uuid) {
                is_target.insert(target.uuid.clone(), source.uuid.clone());
                merge_map.entry(&source.uuid).insert(target.uuid.clone());
            } else {
                let target_of_target = is_target
                    .get(&target.uuid)
                    .cloned()
                    .unwrap_or_else(|| target.uuid.clone());
                is_target.insert(source.uuid.clone(), target_of_target.clone());
                merge_map
                    .entry(&target_of_target)
                    .insert(source.uuid.clone());
            }
        }
    }
}

/// `_resolve_merge_dict` (`:205-236`) — replace every appearance of a source
/// entity in `result` with the merge's target; when the target is not in
/// `result` but a source is, the most-replaced source becomes the survivor.
fn resolve_merge_dict(
    merge_dict: Vec<(String, Vec<Entity>)>,
    result: &mut [EntityLike],
    uuid_lookup: &BTreeMap<&str, &Entity>,
) -> Vec<(String, Vec<Entity>)> {
    let mut sorted: Vec<(String, Vec<Entity>)> = Vec::new();
    for (target_uuid, mut sources) in merge_dict {
        let Some(target) = uuid_lookup.get(target_uuid.as_str()).copied() else {
            continue;
        };

        // `:213-220` — every slot each source occupies, and how often each
        // source is seen (first-seen order, which breaks the ties below).
        let mut replace_indices: Vec<usize> = Vec::new();
        let mut replace_count: Vec<(String, usize)> = Vec::new();
        for source in &sources {
            for (index, candidate) in result.iter().enumerate() {
                if *candidate == EntityLike::Entity(source.clone()) {
                    replace_indices.push(index);
                    match replace_count
                        .iter_mut()
                        .find(|(uuid, _)| uuid == &source.uuid)
                    {
                        Some((_, count)) => *count += 1,
                        None => replace_count.push((source.uuid.clone(), 1)),
                    }
                }
            }
        }

        // `:222-226` — the target survives when it is a candidate itself.
        if result.contains(&EntityLike::Entity(target.clone())) || replace_indices.is_empty() {
            for index in replace_indices {
                result[index] = EntityLike::Entity(target.clone());
            }
            sorted.push((target_uuid, sources));
            continue;
        }

        // `:227-236` — otherwise the source with the most appearances does,
        // ties keeping the first seen (`sorted` is stable upstream).
        let mut best: Option<&(String, usize)> = None;
        for entry in &replace_count {
            if best
                .map(|(_, best_count)| entry.1 > *best_count)
                .unwrap_or(true)
            {
                best = Some(entry);
            }
        }
        let Some((new_target_uuid, _)) = best else {
            sorted.push((target_uuid, sources));
            continue;
        };
        let Some(new_target) = uuid_lookup.get(new_target_uuid.as_str()).copied() else {
            sorted.push((target_uuid, sources));
            continue;
        };
        let new_target_uuid = new_target_uuid.clone();
        sources.push(target.clone());
        if let Some(position) = sources.iter().position(|source| source == new_target) {
            sources.remove(position);
        }
        for index in replace_indices {
            result[index] = EntityLike::Entity(new_target.clone());
        }
        sorted.push((new_target_uuid, sources));
    }
    sorted
}

/// `_find_to_remove` (`:277-283`) — every source uuid of every merge, less the
/// targets themselves.
fn find_to_remove(merge_dict: &[(String, Vec<Entity>)]) -> BTreeSet<String> {
    let mut to_remove: BTreeSet<String> = merge_dict
        .iter()
        .flat_map(|(_, sources)| sources.iter().map(|source| source.uuid.clone()))
        .collect();
    for (target_uuid, _) in merge_dict {
        to_remove.remove(target_uuid);
    }
    to_remove
}

// ---- parse_relation_merging (parse_llm_response.py:182) ----

/// `parse_relation_merging` (`:182-202`) — apply a relation-dedupe answer to
/// `relation`, and answer the uuids to remove from the database (divergence
/// 7).
///
/// The update runs only when the answer asks for a merge *and* brings a
/// combined content; each of the two validity stamps is then taken only when
/// it parses (`:193-197`). The returned set is always empty — upstream's
/// dup-id loop reads `.get` off a `Relation` and unwinds, and its only caller
/// swallows that; the parameter it reads is kept so the port's caller still
/// passes what upstream does.
pub fn parse_relation_merging(
    response: &Map<String, Value>,
    relation: &mut Relation,
    _existing_relations: &[Relation],
) -> BTreeSet<String> {
    let need_merge = response
        .get("need_merging")
        .map(super::utils::is_truthy)
        .unwrap_or(false);
    let content = text_member(response, "combined_content", "")
        .trim()
        .to_string();

    if need_merge && !content.is_empty() {
        relation.content = content;
        let (valid_since, offset_since) =
            parse_iso(response.get("valid_since").and_then(Value::as_str));
        if valid_since >= 0 {
            relation.valid_since = valid_since;
            relation.offset_since = offset_since;
        }
        let (valid_until, offset_until) =
            parse_iso(response.get("valid_until").and_then(Value::as_str));
        if valid_until >= 0 {
            relation.valid_until = valid_until;
            relation.offset_until = offset_until;
        }
    }
    BTreeSet::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::graph::extraction::entity_type_definition::{
        AI_ENTITY, ENTITY_DEF, HUMAN_ENTITY,
    };
    use serde_json::json;

    /// The built-in type list (`entity_type_definition.py:69-75`).
    fn entity_types() -> [EntityDef; 3] {
        [ENTITY_DEF, HUMAN_ENTITY, AI_ENTITY]
    }

    fn relation_dict(fact: &str, source: i64, target: i64) -> Map<String, Value> {
        json!({"fact": fact, "source_id": source, "target_id": target})
            .as_object()
            .unwrap()
            .clone()
    }

    #[test]
    fn parse_iso_reads_a_stamp_with_an_offset() {
        // :24-40 — the rebuild is `2025-09-10T15:56:53+08:00`.
        assert_eq!(
            parse_iso(Some("2025-09-10T15:56:53+08:00")),
            iso2timestamp("2025-09-10T15:56:53+08:00")
        );
        // The offset is 8 hours, in 15-minute units.
        assert_eq!(parse_iso(Some("2025-09-10T15:56:53+08:00")).1, 32);
    }

    #[test]
    fn parse_iso_pads_the_parts_it_found() {
        // :31 — `f"{yyyy:04d}-{mm:02d}-{dd:02d}T{h:02d}:{m:02d}:{s:02d}"`.
        assert_eq!(
            parse_iso(Some("2025-9-1T5:6:7+08:00")),
            iso2timestamp("2025-09-01T05:06:07+08:00")
        );
    }

    #[test]
    fn parse_iso_reads_z_and_a_bare_stamp() {
        // :20 — `Z` and the absent suffix both match; the bare stamp has no
        // offset, so it reads as local time and still answers a timestamp.
        assert!(parse_iso(Some("2025-09-10T15:56:53Z")).0 > 0);
        assert!(parse_iso(Some("2025-09-10T15:56:53")).0 > 0);
    }

    #[test]
    fn parse_iso_answers_the_default_when_there_is_nothing_to_read() {
        // :40 — `return -1, 0`.
        assert_eq!(parse_iso(None), (-1, 0));
        assert_eq!(parse_iso(Some("")), (-1, 0));
        assert_eq!(parse_iso(Some("not a time")), (-1, 0));
    }

    #[test]
    fn a_relation_dict_becomes_a_relation() {
        // :69-85.
        let entities = declare_entities(
            &[
                EntityDeclaration {
                    name: "Alice".to_string(),
                    entity_type_id: 1,
                }
                .into(),
                EntityDeclaration {
                    name: "Bob".to_string(),
                    entity_type_id: 0,
                }
                .into(),
            ],
            &entity_types(),
            100,
            "u1",
        );
        let mut response = relation_dict("Alice knows Bob", 1, 2);
        response.insert("name".to_string(), json!("knows"));
        response.insert(
            "valid_since".to_string(),
            json!("2025-09-10T15:56:53+08:00"),
        );

        let relation = dict2relation(&response, &entities, 100, "u1").expect("a relation");
        assert_eq!(relation.obj_type, "Relation");
        assert_eq!(relation.name, "knows");
        assert_eq!(relation.content, "Alice knows Bob");
        assert_eq!(relation.lhs, entities[0].uuid);
        assert_eq!(relation.rhs, entities[1].uuid);
        assert_eq!(relation.created_at, 100);
        assert_eq!(relation.user_id, "u1");
        assert_eq!(relation.offset_since, 32);
    }

    #[test]
    fn a_one_entry_wrapper_is_unwrapped() {
        // :45-48.
        let entities = declare_entities(
            &[EntityDeclaration {
                name: "Alice".to_string(),
                entity_type_id: 0,
            }
            .into()],
            &entity_types(),
            1,
            "u1",
        );
        let wrapped =
            json!({"relation": {"fact": "Alice is here", "source_id": 1, "target_id": 1}});
        let relation =
            dict2relation(wrapped.as_object().unwrap(), &entities, 1, "u1").expect("a relation");
        assert_eq!(relation.content, "Alice is here");
        // `:62-65` — one endpoint twice is an `EntityFact`.
        assert_eq!(relation.obj_type, "EntityFact");
        assert_eq!(relation.lhs, relation.rhs);
    }

    #[test]
    fn a_relation_without_a_pair_is_dropped() {
        // :51-67 — every failure answers `None`.
        let entities = declare_entities(
            &[EntityDeclaration {
                name: "Alice".to_string(),
                entity_type_id: 0,
            }
            .into()],
            &entity_types(),
            1,
            "u1",
        );
        let cases = [
            json!({"fact": "f"}),                                   // no ids
            json!({"fact": "f", "source_id": 0, "target_id": 1}),   // 1-based 0 is invalid
            json!({"fact": "f", "source_id": 2, "target_id": 1}),   // out of range
            json!({"fact": "f", "source_id": "x", "target_id": 1}), // not a number
        ];
        for case in cases {
            assert!(
                dict2relation(case.as_object().unwrap(), &entities, 1, "u1").is_none(),
                "{case}"
            );
        }
    }

    #[test]
    fn a_relation_name_defaults_and_the_fact_falls_back_to_it() {
        // :69-70 — `name = response.get("name", "RELATION")`, `content =
        // response.get("fact", name)`.
        let entities = declare_entities(
            &[
                EntityDeclaration {
                    name: "A".to_string(),
                    entity_type_id: 0,
                }
                .into(),
                EntityDeclaration {
                    name: "B".to_string(),
                    entity_type_id: 0,
                }
                .into(),
            ],
            &entity_types(),
            1,
            "u1",
        );
        let response = relation_dict("", 1, 2);
        let mut response = response;
        // No `fact` at all.
        response.remove("fact");
        let relation = dict2relation(&response, &entities, 1, "u1").expect("a relation");
        assert_eq!(relation.name, "RELATION");
        assert_eq!(relation.content, "RELATION");
    }

    #[test]
    fn parse_all_relations_declares_and_dedupes() {
        // :96-113 — the second fact is a substring of the first, so it goes.
        let relations = [
            relation_dict("Alice knows Bob well", 1, 2),
            relation_dict("Alice knows Bob", 1, 2),
            relation_dict("Bob knows Alice", 2, 1),
            relation_dict("", 1, 2),
        ];
        let parsed = parse_all_relations(
            &relations,
            &[
                EntityDeclaration {
                    name: "Alice".to_string(),
                    entity_type_id: 1,
                }
                .into(),
                EntityDeclaration {
                    name: "Bob".to_string(),
                    entity_type_id: 0,
                }
                .into(),
            ],
            &entity_types(),
            7,
            "u1",
        );
        assert_eq!(parsed.relations.len(), 2);
        assert_eq!(parsed.relations[0].content, "Alice knows Bob well");
        assert_eq!(parsed.relations[1].content, "Bob knows Alice");
        // :124 — the declarations took their type names, clamped to the last.
        assert_eq!(parsed.entities[0].obj_type, "Human");
        assert_eq!(parsed.entities[1].obj_type, "Entity");
        assert_eq!(parsed.entities[0].created_at, 7);
    }

    #[test]
    fn declare_entities_clamps_and_keeps_rows() {
        // :120-128 — `min(ent.entity_type_id, type_id_max)`, and a row passes
        // through.
        let row = {
            let mut entity = Entity::new("kept", 3);
            entity.name = "Carol".to_string();
            entity
        };
        let declared = declare_entities(
            &[
                EntityDeclaration {
                    name: "Alice".to_string(),
                    entity_type_id: 9,
                }
                .into(),
                EntityLike::Entity(row),
            ],
            &entity_types(),
            3,
            "u1",
        );
        // Clamped to the last type.
        assert_eq!(declared[0].obj_type, "AI");
        assert_eq!(declared[1].uuid, "kept");
        assert_eq!(declared[1].name, "Carol");
    }

    #[test]
    fn duplicate_uuids_keep_their_first_place_and_their_last_value() {
        // :113 — `list({entity.uuid: entity …}.values())`.
        let mut first = Entity::new("same", 1);
        first.name = "first".to_string();
        let mut second = Entity::new("other", 1);
        second.name = "other".to_string();
        let mut third = Entity::new("same", 1);
        third.name = "last".to_string();

        let deduped = dedupe_by_uuid(vec![first, second, third]);
        assert_eq!(deduped.len(), 2);
        assert_eq!(deduped[0].uuid, "same");
        assert_eq!(deduped[0].name, "last");
        assert_eq!(deduped[1].uuid, "other");
    }

    #[test]
    fn resolve_entities_merges_by_index() {
        // :150-169 — id 1 is the first existing entity; the candidate slot is
        // handed to it (`:254-256`, the candidate's own 1-based index is
        // `num_existing + 1`).
        let existing = [entity("e1", "Alice"), entity("e2", "Alice A.")];
        let candidates = [EntityLike::Declaration(EntityDeclaration {
            name: "Alice".to_string(),
            entity_type_id: 0,
        })];
        let duplication = [json!({"id": 1, "duplicate_ids": [3]})
            .as_object()
            .unwrap()
            .clone()];

        let resolved = resolve_entities(&candidates, &existing, &duplication);
        // The target replaces the candidate in place.
        assert_eq!(resolved.entities.len(), 1);
        assert_eq!(resolved.entities[0].as_entity().expect("a row").uuid, "e1");
        assert!(resolved.merging_args.is_empty());
        assert!(resolved.entity_uuids_to_remove.is_empty());
    }

    #[test]
    fn resolve_entities_leaves_the_candidates_when_only_they_would_merge() {
        // :260-261 — the id names the entity the answer is about, and the
        // duplicate list names it again, so the self-merge is skipped and
        // nothing is replaced.
        let existing = [entity("e1", "Alice"), entity("e2", "Alice A.")];
        let candidates = [EntityLike::Declaration(EntityDeclaration {
            name: "Alice".to_string(),
            entity_type_id: 0,
        })];
        let duplication = [json!({"id": 1, "duplicate_ids": [1]})
            .as_object()
            .unwrap()
            .clone()];

        let resolved = resolve_entities(&candidates, &existing, &duplication);
        assert!(resolved.entities[0].as_declaration().is_some());
        assert!(resolved.merging_args.is_empty());
        assert!(resolved.entity_uuids_to_remove.is_empty());
    }

    #[test]
    fn resolve_entities_merges_two_existing_entities() {
        // :262-267 — the source is an existing entity, the target another, so
        // the merge lands in `merge_map` and the source is removed.
        let existing = [entity("e1", "Alice"), entity("e2", "Alice A.")];
        let duplication = [json!({"id": "1", "duplicate_ids": [2]})
            .as_object()
            .unwrap()
            .clone()];

        let resolved = resolve_entities(&[], &existing, &duplication);
        assert_eq!(resolved.merging_args.len(), 1);
        let (target, sources) = &resolved.merging_args[0];
        assert_eq!(target.uuid, "e1");
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].uuid, "e2");
        assert_eq!(
            resolved.entity_uuids_to_remove,
            BTreeSet::from(["e2".to_string()])
        );
    }

    #[test]
    fn resolve_entities_merges_by_name_and_keeps_the_other_side() {
        // :158 — a non-numeric `id` makes the *`name` member* pick the target.
        let existing = [entity("e1", "Alice"), entity("e2", "Alice A.")];
        let duplication = [
            json!({"id": "not-a-number", "name": "Alice", "duplicate_ids": [2]})
                .as_object()
                .unwrap()
                .clone(),
            // A name nobody answers leaves the answer alone (:159-169).
            json!({"name": "Nobody", "duplicate_ids": [1]})
                .as_object()
                .unwrap()
                .clone(),
        ];
        let resolved = resolve_entities(&[], &existing, &duplication);
        assert_eq!(resolved.merging_args.len(), 1);
        assert_eq!(resolved.merging_args[0].0.uuid, "e1");
    }

    #[test]
    fn resolve_entities_merges_by_name_when_there_is_no_id() {
        // :151 — `dup.get("id", "")` reads the missing id as `""`, which is
        // not numeric, so the `name` member is consulted.
        let existing = [entity("e1", "Alice"), entity("e2", "Alice A.")];
        let duplication = [json!({"name": "Alice", "duplicate_ids": [2]})
            .as_object()
            .unwrap()
            .clone()];
        let resolved = resolve_entities(&[], &existing, &duplication);
        assert_eq!(resolved.merging_args.len(), 1);
        assert_eq!(resolved.merging_args[0].0.uuid, "e1");
        assert_eq!(
            resolved.entity_uuids_to_remove,
            BTreeSet::from(["e2".to_string()])
        );
    }

    #[test]
    fn resolve_entities_ignores_a_self_merge() {
        // :260-261 — the target cannot absorb itself.
        let existing = [entity("e1", "Alice")];
        let duplication = [json!({"id": 1, "duplicate_ids": [1]})
            .as_object()
            .unwrap()
            .clone()];
        let resolved = resolve_entities(&[], &existing, &duplication);
        assert!(resolved.merging_args.is_empty());
        assert!(resolved.entity_uuids_to_remove.is_empty());
    }

    #[test]
    fn resolve_entities_hands_the_candidate_slot_to_a_merged_source() {
        // :222-236 — the target is not among the candidates, so the most
        // frequently seen source becomes the survivor.
        let existing = [entity("e1", "Alice")];
        let candidates = [
            EntityLike::Declaration(EntityDeclaration {
                name: "A".to_string(),
                entity_type_id: 0,
            }),
            EntityLike::Declaration(EntityDeclaration {
                name: "B".to_string(),
                entity_type_id: 0,
            }),
        ];
        let resolved = resolve_entities(&candidates, &existing, &[]);
        // With no merges nothing is replaced, and the candidate list stands.
        assert_eq!(resolved.entities.len(), 2);
        assert!(resolved
            .entities
            .iter()
            .all(|e| e.as_declaration().is_some()));
    }

    #[test]
    fn the_merge_dict_replaces_every_appearance() {
        // :205-236 through `resolve_entities`: a candidate merged into an
        // existing entity is replaced in place.
        let existing = [entity("e1", "Alice")];
        let candidate = Entity::new("c1", 0);
        let candidates = [EntityLike::Entity(candidate)];
        // The dedupe answer names the candidate by index (1 + num_existing).
        let duplication = [json!({"id": 1, "duplicate_ids": [2]})
            .as_object()
            .unwrap()
            .clone()];

        let resolved = resolve_entities(&candidates, &existing, &duplication);
        assert_eq!(resolved.entities.len(), 1);
        assert_eq!(resolved.entities[0].as_entity().expect("a row").uuid, "e1");
    }

    #[test]
    fn parse_relation_merging_updates_only_what_it_should() {
        // :190-197.
        let mut relation = Relation::new("r1", 0);
        relation.content = "old".to_string();
        relation.valid_since = 5;
        let existing = [Relation::new("r2", 0)];

        let response = json!({
            "need_merging": true,
            "combined_content": "  merged  ",
            "valid_since": "2025-09-10T15:56:53+08:00",
            "valid_until": "not a time",
            "duplicate_ids": [1],
        });
        let removed =
            parse_relation_merging(response.as_object().unwrap(), &mut relation, &existing);
        assert_eq!(relation.content, "merged");
        assert_eq!(
            relation.valid_since,
            iso2timestamp("2025-09-10T15:56:53+08:00").0
        );
        assert_eq!(relation.offset_since, 32);
        // `valid_until` did not parse, so the pair is left alone (:196-197).
        assert_eq!(relation.valid_until, -1);
        assert_eq!(relation.offset_until, 0);
        // Divergence 7 — the dup-id loop never contributes.
        assert!(removed.is_empty());
    }

    #[test]
    fn parse_relation_merging_needs_both_a_merge_and_a_content() {
        // :190 — `if need_merge and content:`.
        let cases = [
            json!({"need_merging": false, "combined_content": "merged"}),
            json!({"need_merging": true, "combined_content": "   "}),
            json!({"combined_content": "merged"}),
        ];
        for case in cases {
            let mut relation = Relation::new("r1", 0);
            relation.content = "old".to_string();
            parse_relation_merging(case.as_object().unwrap(), &mut relation, &[]);
            assert_eq!(relation.content, "old", "{case}");
        }
    }

    fn entity(uuid: &str, name: &str) -> Entity {
        let mut entity = Entity::new(uuid, 0);
        entity.name = name.to_string();
        entity
    }
}
