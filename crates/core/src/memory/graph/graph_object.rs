//! The three graph collections' rows — the port of
//! `openjiuwen/core/foundation/store/graph/graph_object.py` (plan §7.2).
//!
//! An `Entity`, a `Relation` and an `Episode` are the rows a graph store
//! persists; the extraction prompts format them, `graph_memory` builds them,
//! and the injected store (face 10) reads and writes them.
//!
//! # Divergences (documented)
//!
//! 1. **`BaseGraphObject` is a field set, not a base class.** The three rows
//!    repeat the base fields; the port declares them in each struct instead of
//!    introducing an inheritance one (the treatment `memory_unit.rs` gives the
//!    memory units). Serialization order is upstream's — the base fields
//!    first, then the row's own.
//! 2. **The `BaseGraphObject | str` unions collapse to uuids.** `relations`,
//!    `episodes` and `entities` are `list[BaseGraphObject | str]`, and
//!    `Relation.lhs` / `rhs` are a node or its uuid; the `field_serializer`s
//!    (`graph_object.py:90-93,116-121,131-133`) reduce every one of them to
//!    the uuid on the way out. The in-memory object identity is load-bearing
//!    only inside `graph_memory`'s working set — `update_connected_entities`
//!    (`:107`) pushes `self` into a live entity's `relations` — and that step
//!    belongs with the entity map it mutates (Y19). What is stored, and what
//!    the port carries, is the uuid.
//! 3. **As a result, `update_connected_entities` is not mirrored** — with no
//!    object references in the row there is nothing for it to update. Y19's
//!    postprocess performs the equivalent step where the entity map is in
//!    scope.
//! 4. **`metadata` / `attributes` are always objects.** Upstream declares them
//!    `Optional[dict]` with a `{}` default and an after-validator that turns
//!    `None` back into `{}` (`:51-60`); the mirror types the *validated* value
//!    (a map, default empty), so `None` is unrepresentable.
//! 5. **`fetch_embed_task` becomes `embed_tasks`.** Upstream answers
//!    `(self, attribute, content)` triples because its caller zips the results
//!    back onto the objects by identity (`states.py:213-235`); a Rust method
//!    already has `self`, so the mirror answers the `(attribute, content)`
//!    pairs.
//! 6. **`version` is a method, not a private attribute.** Upstream's
//!    `_version = PrivateAttr(1)` is never written and never serialized;
//!    [`version`](Entity::version) answers the constant.
//! 7. **The `language` pattern and the `ge`/`le` bounds are gone**, as in
//!    every other mirror of this batch.
//! 8. **A pydantic default that is a literal is a serde default; a
//!    `default_factory` is not.** `user_id`'s `"default_user"` (`:24`) comes
//!    through a field so that the partial dicts `graph_memory` builds — and
//!    the loop the prompts make of a stored row — deserialize as they do
//!    upstream. `uuid` and `created_at` (`:19-20`) are `default_factory`
//!    instead: `get_uuid` draws a fresh id and `get_current_utc_timestamp`
//!    reads the clock, so a missing one is a **missing field** here rather
//!    than an implicit id or an implicit `now`. Whoever builds a row supplies
//!    both (see [`Entity::new`]).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The constant upstream's `_version` holds (`graph_object.py:44`).
pub const GRAPH_OBJECT_VERSION: i32 = 1;

/// Python `Entity` (`graph_object.py:73`) — a node. The fields of `:16-41` are
/// `BaseGraphObject`'s, then those of `:70` (`NamedGraphObject`), then its own
/// (divergence 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    /// `uuid` (`:19`) — a 32-char hex id.
    pub uuid: String,
    /// `created_at` (`:20`) — a UNIX timestamp.
    pub created_at: i64,
    /// `user_id` (`:24`), default `"default_user"` (divergence 8).
    #[serde(default = "default_user")]
    pub user_id: String,
    /// `obj_type` (`:25`, re-declared as `Entity` at `:76`).
    #[serde(default)]
    pub obj_type: String,
    /// `language` (`:26`), default `"cn"`.
    #[serde(default)]
    pub language: String,
    /// `metadata` (`:31`, divergence 4).
    #[serde(default)]
    pub metadata: Map<String, Value>,
    /// `content` (`:35`).
    #[serde(default)]
    pub content: String,
    /// `content_embedding` (`:36`).
    #[serde(default)]
    pub content_embedding: Option<Vec<f64>>,
    /// `content_bm25` (`:39`).
    #[serde(default)]
    pub content_bm25: Option<Vec<f64>>,
    /// `name` (`:70`) — from `NamedGraphObject`.
    #[serde(default)]
    pub name: String,
    /// `name_embedding` (`:77`).
    #[serde(default)]
    pub name_embedding: Option<Vec<f64>>,
    /// `relations` (`:80`) — relation uuids (divergence 2).
    #[serde(default)]
    pub relations: Vec<String>,
    /// `episodes` (`:83`) — episode uuids (divergence 2).
    #[serde(default)]
    pub episodes: Vec<String>,
    /// `attributes` (`:84`, divergence 4).
    #[serde(default)]
    pub attributes: Map<String, Value>,
}

/// Python `Relation` (`graph_object.py:96`) — an edge (divergence 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relation {
    /// `uuid` (`:19`) — a 32-char hex id.
    pub uuid: String,
    /// `created_at` (`:20`) — a UNIX timestamp.
    pub created_at: i64,
    /// `user_id` (`:24`), default `"default_user"` (divergence 8).
    #[serde(default = "default_user")]
    pub user_id: String,
    /// `obj_type` (`:25`, re-declared as `Relation` at `:99`).
    #[serde(default)]
    pub obj_type: String,
    /// `language` (`:26`), default `"cn"`.
    #[serde(default)]
    pub language: String,
    /// `metadata` (`:31`, divergence 4).
    #[serde(default)]
    pub metadata: Map<String, Value>,
    /// `content` (`:35`).
    #[serde(default)]
    pub content: String,
    /// `content_embedding` (`:36`).
    #[serde(default)]
    pub content_embedding: Option<Vec<f64>>,
    /// `content_bm25` (`:39`).
    #[serde(default)]
    pub content_bm25: Option<Vec<f64>>,
    /// `name` (`:70`) — from `NamedGraphObject`.
    #[serde(default)]
    pub name: String,
    /// `valid_since` (`:100`), default -1.
    #[serde(default = "minus_one")]
    pub valid_since: i64,
    /// `valid_until` (`:101`), default -1.
    #[serde(default = "minus_one")]
    pub valid_until: i64,
    /// `offset_since` (`:102`), default 0 — a timezone offset in 15-minute
    /// units.
    #[serde(default)]
    pub offset_since: i64,
    /// `offset_until` (`:103`), default 0.
    #[serde(default)]
    pub offset_until: i64,
    /// `lhs` (`:104`) — the left-hand entity's uuid (divergence 2).
    #[serde(default)]
    pub lhs: String,
    /// `rhs` (`:105`) — the right-hand entity's uuid (divergence 2).
    #[serde(default)]
    pub rhs: String,
}

/// Python `Episode` (`graph_object.py:124`) — a source fragment, with no name
/// (divergence 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Episode {
    /// `uuid` (`:19`) — a 32-char hex id.
    pub uuid: String,
    /// `created_at` (`:20`) — a UNIX timestamp.
    pub created_at: i64,
    /// `user_id` (`:24`), default `"default_user"` (divergence 8).
    #[serde(default = "default_user")]
    pub user_id: String,
    /// `obj_type` (`:25`, re-declared as `Episode` at `:127`).
    #[serde(default)]
    pub obj_type: String,
    /// `language` (`:26`), default `"cn"`.
    #[serde(default)]
    pub language: String,
    /// `metadata` (`:31`, divergence 4).
    #[serde(default)]
    pub metadata: Map<String, Value>,
    /// `content` (`:35`).
    #[serde(default)]
    pub content: String,
    /// `content_embedding` (`:36`).
    #[serde(default)]
    pub content_embedding: Option<Vec<f64>>,
    /// `content_bm25` (`:39`).
    #[serde(default)]
    pub content_bm25: Option<Vec<f64>>,
    /// `valid_since` (`:128`), default -1.
    #[serde(default = "minus_one")]
    pub valid_since: i64,
    /// `entities` (`:129`) — entity uuids (divergence 2).
    #[serde(default)]
    pub entities: Vec<String>,
}

/// `valid_since` / `valid_until`'s default (`graph_object.py:100-101`).
fn minus_one() -> i64 {
    -1
}

/// `user_id`'s default (`graph_object.py:24`) — the one literal pydantic
/// default the base fields declare (divergence 8).
fn default_user() -> String {
    "default_user".to_string()
}

impl Entity {
    /// `Entity()` (`graph_object.py:73`) — the field defaults, with the
    /// re-declared `obj_type` (`:76`).
    pub fn new(uuid: impl Into<String>, created_at: i64) -> Self {
        Self {
            uuid: uuid.into(),
            created_at,
            user_id: "default_user".to_string(),
            obj_type: "Entity".to_string(),
            language: "cn".to_string(),
            metadata: Map::new(),
            content: String::new(),
            content_embedding: None,
            content_bm25: None,
            name: String::new(),
            name_embedding: None,
            relations: Vec::new(),
            episodes: Vec::new(),
            attributes: Map::new(),
        }
    }

    /// `fetch_embed_task` (`:86-88`, divergence 5) — content first, then name.
    pub fn embed_tasks(&self) -> Vec<(&'static str, &str)> {
        vec![
            ("content_embedding", self.content.as_str()),
            ("name_embedding", self.name.as_str()),
        ]
    }

    /// `version` (`:46-49`, divergence 6).
    pub fn version(&self) -> i32 {
        GRAPH_OBJECT_VERSION
    }
}

impl Relation {
    /// `Relation()` (`graph_object.py:96`) — the field defaults, with the
    /// re-declared `obj_type` (`:99`).
    pub fn new(uuid: impl Into<String>, created_at: i64) -> Self {
        Self {
            uuid: uuid.into(),
            created_at,
            user_id: "default_user".to_string(),
            obj_type: "Relation".to_string(),
            language: "cn".to_string(),
            metadata: Map::new(),
            content: String::new(),
            content_embedding: None,
            content_bm25: None,
            name: String::new(),
            valid_since: -1,
            valid_until: -1,
            offset_since: 0,
            offset_until: 0,
            lhs: String::new(),
            rhs: String::new(),
        }
    }

    /// `fetch_embed_task` (`:62-64`) — the content only.
    pub fn embed_tasks(&self) -> Vec<(&'static str, &str)> {
        vec![("content_embedding", self.content.as_str())]
    }

    /// The two endpoints, in `lhs` / `rhs` order (`:109`).
    pub fn endpoints(&self) -> [&str; 2] {
        [self.lhs.as_str(), self.rhs.as_str()]
    }

    /// `version` (`:46-49`, divergence 6).
    pub fn version(&self) -> i32 {
        GRAPH_OBJECT_VERSION
    }
}

impl Episode {
    /// `Episode()` (`graph_object.py:124`) — the field defaults, with the
    /// re-declared `obj_type` (`:127`).
    pub fn new(uuid: impl Into<String>, created_at: i64) -> Self {
        Self {
            uuid: uuid.into(),
            created_at,
            user_id: "default_user".to_string(),
            obj_type: "Episode".to_string(),
            language: "cn".to_string(),
            metadata: Map::new(),
            content: String::new(),
            content_embedding: None,
            content_bm25: None,
            valid_since: -1,
            entities: Vec::new(),
        }
    }

    /// `fetch_embed_task` (`:62-64`) — the content only.
    pub fn embed_tasks(&self) -> Vec<(&'static str, &str)> {
        vec![("content_embedding", self.content.as_str())]
    }

    /// `version` (`:46-49`, divergence 6).
    pub fn version(&self) -> i32 {
        GRAPH_OBJECT_VERSION
    }
}

/// `BaseGraphObject.set_default_values`'s `valid_since == -1` rule
/// (`graph_object.py:51-56`) — a stamp left at -1 takes the creation time.
pub fn resolve_valid_since(valid_since: i64, created_at: i64) -> i64 {
    if valid_since == -1 {
        created_at
    } else {
        valid_since
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_row_defaults_match_upstream() {
        // graph_object.py:19-41,73-88,96-105,124-129.
        let entity = Entity::new("e1", 7);
        assert_eq!(entity.obj_type, "Entity");
        assert_eq!(entity.user_id, "default_user");
        assert_eq!(entity.language, "cn");
        assert_eq!(entity.created_at, 7);
        assert!(entity.metadata.is_empty() && entity.attributes.is_empty());
        assert!(entity.relations.is_empty() && entity.episodes.is_empty());
        assert!(entity.content_embedding.is_none() && entity.name_embedding.is_none());
        assert_eq!(entity.version(), GRAPH_OBJECT_VERSION);

        let relation = Relation::new("r1", 7);
        assert_eq!(relation.obj_type, "Relation");
        assert_eq!((relation.valid_since, relation.valid_until), (-1, -1));
        assert_eq!((relation.offset_since, relation.offset_until), (0, 0));

        let episode = Episode::new("p1", 7);
        assert_eq!(episode.obj_type, "Episode");
        assert_eq!(episode.valid_since, -1);
    }

    #[test]
    fn the_embed_tasks_are_the_content_and_the_name() {
        // graph_object.py:62-64 (base), :86-88 (entity).
        let mut entity = Entity::new("e1", 1);
        entity.content = "body".to_string();
        entity.name = "Alice".to_string();
        assert_eq!(
            entity.embed_tasks(),
            vec![("content_embedding", "body"), ("name_embedding", "Alice")]
        );

        let mut relation = Relation::new("r1", 1);
        relation.content = "knows".to_string();
        assert_eq!(relation.embed_tasks(), vec![("content_embedding", "knows")]);
    }

    #[test]
    fn a_model_dump_is_the_stored_row() {
        // The `field_serializer`s (`:90-93`) reduce the unions to uuids, which
        // is what the row already holds (divergence 2).
        let mut entity = Entity::new("e1", 3);
        entity.name = "Alice".to_string();
        entity.relations = vec!["r2".to_string(), "r1".to_string()];

        let value = serde_json::to_value(&entity).expect("dump");
        assert_eq!(
            value,
            json!({
                "uuid": "e1",
                "created_at": 3,
                "user_id": "default_user",
                "obj_type": "Entity",
                "language": "cn",
                "metadata": {},
                "content": "",
                "content_embedding": null,
                "content_bm25": null,
                "name": "Alice",
                "name_embedding": null,
                "relations": ["r2", "r1"],
                "episodes": [],
                "attributes": {},
            })
        );
        // `_version` is a private attribute upstream and is not serialized.
        assert!(value.get("version").is_none());
        assert!(value.get("_version").is_none());
    }

    #[test]
    fn a_relation_dump_keeps_the_time_fields() {
        // `format_existing_relations` reads these five keys.
        let mut relation = Relation::new("r1", 3);
        relation.content = "works with".to_string();
        relation.valid_since = 100;
        relation.valid_until = 200;
        relation.lhs = "e1".to_string();
        relation.rhs = "e2".to_string();

        let value = serde_json::to_value(&relation).expect("dump");
        assert_eq!(value["content"], "works with");
        assert_eq!(value["valid_since"], 100);
        assert_eq!(value["valid_until"], 200);
        assert_eq!(value["offset_since"], 0);
        assert_eq!(value["offset_until"], 0);
        assert_eq!(value["lhs"], "e1");
        assert_eq!(value["rhs"], "e2");
    }

    #[test]
    fn a_row_round_trips_through_its_stored_form() {
        let mut episode = Episode::new("p1", 9);
        episode.content = "a conversation".to_string();
        episode.entities = vec!["e1".to_string()];

        let value = serde_json::to_value(&episode).expect("dump");
        let back: Episode = serde_json::from_value(value).expect("load");
        assert_eq!(back, episode);
    }

    #[test]
    fn the_valid_since_default_takes_the_creation_stamp() {
        // graph_object.py:54-55.
        assert_eq!(resolve_valid_since(-1, 42), 42);
        assert_eq!(resolve_valid_since(0, 42), 0);
    }
}
