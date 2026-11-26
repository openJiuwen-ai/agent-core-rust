//! The multilingual extraction base — the port of
//! `openjiuwen/core/memory/graph/extraction/base.py`.
//!
//! Upstream's `MultilingualBaseModel` is a pydantic base class whose twelve
//! subclasses ([`super::extraction_models`]) declare an LLM response model
//! once and derive three representations from it: the JSON schema the LLM is
//! constrained to ([`ModelSpec::json_schema`], in the `strict` variant the
//! API requires), the compact "Python-looking" field list that goes into a
//! prompt ([`ModelSpec::readable_schema`]), and the `response_format`
//! envelope wrapping the first ([`ModelSpec::response_format`]). Every string
//! the model shows a human comes from a language table rather than the class,
//! so the same model serves every language.
//!
//! # Divergences (documented)
//!
//! 1. **Field reflection is an explicit table.** Upstream reads
//!    `cls.model_fields` — name, annotation and `Field(description=...)` —
//!    off pydantic, calls `super().model_json_schema()` for the shape, and
//!    derives the readable field list with `get_origin` / `get_args`
//!    (`base.py:27,64,105-113`). The port declares that same information as
//!    data: a [`ModelSpec`] names the model, carries the class docstring
//!    pydantic puts in the schema's `description`, and lists its
//!    [`ModelField`]s in declaration order, each with a [`JsonType`] in place
//!    of an annotation. [`JsonType::python_name`] is `_to_json_types`, and the
//!    schema builders below reproduce pydantic's members — `$defs`,
//!    `properties`, `required`, `title`, `type`, the `$ref`s, the
//!    `additionalProperties: true` a bare `dict` gets — with pydantic's
//!    alphabetical key order, so the payload sent to the LLM is the same one.
//! 2. **`MULTILINGUAL_DESCRIPTION` is a parameter.** The module global
//!    (`base.py:15`) is looked up by language name inside every method; the
//!    port takes a [`LanguageTable`] instead, so a schema cannot be built
//!    against a language that was never registered (see `super`'s note on the
//!    import-time registries). A key the table does not carry is a panic —
//!    upstream's `KeyError` — because the keys are compile-time constants of
//!    the ported models.
//! 3. **`_recursive_replace`'s return value is dropped.** It answers whether
//!    it replaced anything (`base.py:88,100`) and no caller reads it. The two
//!    real uses are split into [`delete_key_recursive`] (`title`, `required`)
//!    and [`replace_key_recursive`] (`description`, `$ref` → `type`), both
//!    breadth-first over every object node as upstream's deque walk is.
//!    `replace_key_recursive` handles the string values both call sites put
//!    at the key; upstream would carry a non-string through unchanged
//!    (`base.py:99`).
//! 4. **The `strict` walk is recursive, not a deque.** Same node set, same
//!    result (`base.py:31-44`); `additionalProperties` is *appended* to the
//!    node as upstream's assignment appends it, which is why a strict object's
//!    members read `…, "type", "additionalProperties"` rather than
//!    alphabetically.
//! 5. **`readable_schema` returns the same pair in the same order** — the
//!    field list as a string, then the `$defs` models' `properties` maps —
//!    with the field list's trailing newline trimmed as
//!    `removesuffix("\n")` does (`base.py:69`).
//! 6. **A member is deleted with `shift_remove`, not `remove`.** The builders
//!    below insert pydantic's members alphabetically; divergence 4's delete
//!    of `description` (and of `title` / `required` in `readable_schema`) is
//!    what moves it to its node's end. `serde_json::Map::remove` is a
//!    `swap_remove` — it moves the *last* member into the hole — so the port
//!    spells the delete `shift_remove`, which is the element-wise delete
//!    Python's `del` is. Without it the object nodes would come out
//!    `{"type", "properties", …}` rather than pydantic's
//!    `{"properties", "required", "title", "type", "description", …}`.

use serde_json::{Map, Value};

// ---- the language tables (base.py:15, prompts/entity_extraction/base.py:18-27) ----

/// The strings one language supplies, the union of upstream's eight format
/// strings (`prompts/entity_extraction/base.py:19-26`) and two of the four
/// description registries (`entity_type_definition.py:16-17`, divergence 2 of
/// [`super::entity_type_definition`]).
#[derive(Debug)]
pub struct LanguageStrings {
    /// `SOURCE_DESCRIPTION[language]` (`:19`) — wraps a source description.
    pub source_description: &'static str,
    /// `REF_JSON_OBJECT_DEF[language]` (`:20`) — heads the `$defs` section.
    pub ref_json_object_def: &'static str,
    /// `OUTPUT_FORMAT[language]` (`:21`) — heads the field list.
    pub output_format: &'static str,
    /// `DISPLAY_ENTITY[language]` (`:22`) — one existing entity.
    pub display_entity: &'static str,
    /// `MARK_CURRENT_MSG[language]` (`:23`) — wraps the new content.
    pub mark_current_msg: &'static str,
    /// `MARK_HISTORY_MSG[language]` (`:24`) — wraps the history.
    pub mark_history_msg: &'static str,
    /// `RELATION_FORMAT[language]` (`:25`) — one relation type.
    pub relation_format: &'static str,
    /// `NO_RELATION_GIVEN[language]` (`:26`) — the empty relation list.
    pub no_relation_given: &'static str,
    /// `ENTITY_DEFINITION_DESCRIPTION[language]`
    /// (`entity_type_definition.py:43,49-56`) — the default entity type's
    /// description. `HumanEntity` and `AIEntity` re-declare this same
    /// registry, so all three types read this one string upstream and here.
    pub entity_definition_description: &'static str,
    /// `RELATION_DEFINITION_DESCRIPTION[language]`
    /// (`entity_type_definition.py:46`) — the default relation type's
    /// description. No caller builds a `RelationDef`, so nothing reads it yet.
    pub relation_definition_description: &'static str,
}

/// One registered language — the pair upstream's `REGISTERED_LANGUAGE`
/// membership and `MULTILINGUAL_DESCRIPTION` entry make up (divergence 2).
#[derive(Debug)]
pub struct LanguageTable {
    /// `LANGUAGE_CODE` (`cn.py:29`, `en.py:29`) — also the template-name suffix.
    pub code: &'static str,
    /// The language's format strings.
    pub strings: &'static LanguageStrings,
    /// `MULTILINGUAL_DESCRIPTION[language]` (`base.py:15`) — the description
    /// registry, keyed by the `{{[key]}}` placeholders the models carry.
    pub descriptions: &'static [(&'static str, &'static str)],
}

impl LanguageTable {
    /// `MULTILINGUAL_DESCRIPTION[language][key]` (`base.py:26,63,67`) — the
    /// description a model field's placeholder stands for.
    ///
    /// # Panics
    ///
    /// When the table carries no such key, as upstream's subscript raises.
    pub fn description(&self, key: &str) -> &'static str {
        self.descriptions
            .iter()
            .find(|(placeholder, _)| *placeholder == key)
            .map(|(_, text)| *text)
            .unwrap_or_else(|| panic!("language `{}` has no description for `{key}`", self.code))
    }

    /// [`description`](LanguageTable::description) without the panic.
    pub fn try_description(&self, key: &str) -> Option<&'static str> {
        self.descriptions
            .iter()
            .find(|(placeholder, _)| *placeholder == key)
            .map(|(_, text)| *text)
    }
}

// ---- JsonType / ArrayItem / ModelField / ModelSpec (MultilingualBaseModel, base.py:18) ----

/// The item type of a `list[...]` field (`extraction_models.py`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrayItem {
    /// `str`.
    Str,
    /// `int`.
    Int,
    /// A nested model.
    Object(&'static ModelSpec),
}

impl ArrayItem {
    /// The Python spelling `readable_schema` prints (`base.py:111`).
    pub fn python_name(self) -> &'static str {
        match self {
            ArrayItem::Str => "str",
            ArrayItem::Int => "int",
            ArrayItem::Object(spec) => spec.name,
        }
    }

    /// The `items` member pydantic emits for the element type.
    fn schema_ref(self) -> Value {
        match self {
            ArrayItem::Str => serde_json::json!({"type": "string"}),
            ArrayItem::Int => serde_json::json!({"type": "integer"}),
            ArrayItem::Object(spec) => {
                serde_json::json!({"$ref": format!("#/$defs/{}", spec.name)})
            }
        }
    }
}

/// A field's annotation (`extraction_models.py`'s twelve models use these six
/// shapes and no other).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonType {
    /// `str`.
    Str,
    /// `int`.
    Int,
    /// `bool`.
    Bool,
    /// A bare `dict` — `additionalProperties: true` and no `properties`.
    Dict,
    /// A nested model, referenced through `$defs`.
    Object(&'static ModelSpec),
    /// `list[...]`.
    Array(ArrayItem),
}

impl JsonType {
    /// `_to_json_types` (`base.py:105-113`) — `list[EntityDeclaration]`,
    /// `dict`, `str`.
    pub fn python_name(self) -> String {
        match self {
            JsonType::Str => "str".to_string(),
            JsonType::Int => "int".to_string(),
            JsonType::Bool => "bool".to_string(),
            JsonType::Dict => "dict".to_string(),
            JsonType::Object(spec) => spec.name.to_string(),
            JsonType::Array(item) => format!("list[{}]", item.python_name()),
        }
    }

    /// The JSON Schema `type` value, `None` where a `$ref` stands alone.
    fn json_type_name(self) -> &'static str {
        match self {
            JsonType::Str => "string",
            JsonType::Int => "integer",
            JsonType::Bool => "boolean",
            JsonType::Dict | JsonType::Object(_) => "object",
            JsonType::Array(_) => "array",
        }
    }

    /// The nested model this type carries, if any — a `$defs` member.
    fn object_spec(self) -> Option<&'static ModelSpec> {
        match self {
            JsonType::Object(spec) => Some(spec),
            JsonType::Array(ArrayItem::Object(spec)) => Some(spec),
            _ => None,
        }
    }
}

/// One declared field — a pydantic `(name, annotation, description)` triple.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelField {
    /// The field name, which is also the `required` entry and the title stem.
    pub name: &'static str,
    /// The field's annotation.
    pub json_type: JsonType,
    /// `Field(description="{{[key]}}")` — the multilingual placeholder, looked
    /// up in the language table wherever a human reads it.
    pub description: &'static str,
}

/// One LLM response model — a pydantic model class as data (divergence 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelSpec {
    /// `cls.__name__` — the schema title and the `response_format` name.
    pub name: &'static str,
    /// The class docstring, which pydantic reports as the schema's
    /// `description`. It is English prose in every model, so the multilingual
    /// replacement leaves it as it stands (as upstream's
    /// `lookup.get(doc, doc)` does).
    pub doc: &'static str,
    /// The fields, in declaration order.
    pub fields: &'static [ModelField],
}

impl ModelSpec {
    /// The `required` list — every ported field is required, as upstream's
    /// fields are (none of the twelve models declares a default).
    fn required(&self) -> Vec<Value> {
        self.fields
            .iter()
            .map(|field| Value::String(field.name.to_string()))
            .collect()
    }

    /// `properties` — one member per field.
    fn properties(&self, table: &LanguageTable) -> Map<String, Value> {
        let mut properties = Map::new();
        for field in self.fields {
            properties.insert(field.name.to_string(), field_property(field, table));
        }
        properties
    }

    /// The `$defs` member for a nested model, `null` where list order needs
    /// reserving before the node is built.
    fn object_node(&self, table: &LanguageTable, title: &str) -> Value {
        let mut node = Map::new();
        node.insert(
            "description".to_string(),
            Value::String(self.doc.to_string()),
        );
        node.insert(
            "properties".to_string(),
            Value::Object(self.properties(table)),
        );
        node.insert("required".to_string(), Value::Array(self.required()));
        node.insert("title".to_string(), Value::String(title.to_string()));
        node.insert("type".to_string(), Value::String("object".to_string()));
        Value::Object(node)
    }

    /// Every nested model, first-seen first, as pydantic hoists them.
    fn collect_definitions(&self, table: &LanguageTable, defs: &mut Map<String, Value>) {
        for field in self.fields {
            let Some(spec) = field.json_type.object_spec() else {
                continue;
            };
            if defs.contains_key(spec.name) {
                continue;
            }
            // Reserve the position, then fill it, so a definition is ordered by
            // where it was first referenced.
            defs.insert(spec.name.to_string(), Value::Null);
            defs.insert(spec.name.to_string(), spec.object_node(table, spec.name));
            spec.collect_definitions(table, defs);
        }
    }

    /// `multilingual_model_json_schema` (`base.py:23-45`) — the schema the LLM
    /// is constrained to, every description in `table`'s language, with the
    /// `strict` post-pass applied when asked for.
    pub fn json_schema(&self, table: &LanguageTable, strict: bool) -> Value {
        let mut root = Map::new();

        let mut defs = Map::new();
        self.collect_definitions(table, &mut defs);
        if !defs.is_empty() {
            root.insert("$defs".to_string(), Value::Object(defs));
        }
        root.insert(
            "description".to_string(),
            Value::String(self.doc.to_string()),
        );
        root.insert(
            "properties".to_string(),
            Value::Object(self.properties(table)),
        );
        root.insert("required".to_string(), Value::Array(self.required()));
        root.insert("title".to_string(), Value::String(self.name.to_string()));
        root.insert("type".to_string(), Value::String("object".to_string()));

        let mut schema = Value::Object(root);
        // `lookup.get(value, value)` (base.py:99) — a docstring that is no
        // registered key is left as it stands.
        replace_key_recursive(&mut schema, "description", "description", &|placeholder| {
            table
                .try_description(placeholder)
                .unwrap_or(placeholder)
                .to_string()
        });
        if strict {
            apply_strict(&mut schema);
        }
        schema
    }

    /// `readable_schema` (`base.py:47-69`) — the field list a prompt shows and
    /// the `$defs` models' `properties`, both stripped of pydantic's `title`
    /// and `required` and with `$ref`s flattened to their model names.
    pub fn readable_schema(&self, table: &LanguageTable) -> (String, Map<String, Value>) {
        let mut schema = self.json_schema(table, false);
        delete_key_recursive(&mut schema, "title");
        delete_key_recursive(&mut schema, "required");

        let refs = match schema.get("$defs") {
            Some(Value::Object(defs)) => defs.clone(),
            _ => Map::new(),
        };
        if !refs.is_empty() {
            replace_key_recursive(&mut schema, "$ref", "type", &|reference| {
                reference
                    .strip_prefix("#/$defs/")
                    .map(str::to_string)
                    .unwrap_or_else(|| reference.to_string())
            });
            schema.as_object_mut().expect("an object").remove("$defs");
        }

        let mut output_format = String::new();
        for field in self.fields {
            output_format.push_str(&format!(
                "{}: {}",
                field.name,
                field.json_type.python_name()
            ));
            if !field.description.is_empty() {
                output_format.push_str(&format!("  # {}\n", table.description(field.description)));
            }
        }

        let properties = refs
            .into_iter()
            .map(|(name, definition)| {
                let properties = definition
                    .get("properties")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(Map::new()));
                (name, properties)
            })
            .collect();

        (
            output_format
                .strip_suffix('\n')
                .unwrap_or(&output_format)
                .to_string(),
            properties,
        )
    }

    /// `response_format` (`base.py:71-81`) — the OpenAI structured-output
    /// envelope around the strict schema.
    pub fn response_format(&self, table: &LanguageTable) -> Value {
        serde_json::json!({
            "type": "json_schema",
            "json_schema": {
                "schema": self.json_schema(table, true),
                "name": self.name,
                "strict": false,
            },
        })
    }
}

// ---- the schema helpers (base.py:84-113) ----

/// `_to_json_types`'s `title` half — pydantic's default title for a field,
/// `field_name.replace("_", " ").title()`.
fn field_title(name: &str) -> String {
    name.replace('_', " ")
        .split(' ')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &characters.as_str().to_lowercase()
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// One field's schema member (divergence 1) — pydantic's members in
/// pydantic's alphabetical order.
fn field_property(field: &ModelField, table: &LanguageTable) -> Value {
    let mut property = Map::new();
    if field.json_type == JsonType::Dict {
        // A bare `dict` is an open object; `properties` is absent, so the
        // strict pass leaves it open.
        property.insert("additionalProperties".to_string(), Value::Bool(true));
    }
    if let JsonType::Object(spec) = field.json_type {
        // A nested model is nothing but its reference.
        property.insert(
            "$ref".to_string(),
            Value::String(format!("#/$defs/{}", spec.name)),
        );
        return Value::Object(property);
    }
    property.insert(
        "description".to_string(),
        Value::String(
            table
                .try_description(field.description)
                .unwrap_or(field.description)
                .to_string(),
        ),
    );
    if let JsonType::Array(item) = field.json_type {
        property.insert("items".to_string(), item.schema_ref());
    }
    property.insert("title".to_string(), Value::String(field_title(field.name)));
    property.insert(
        "type".to_string(),
        Value::String(field.json_type.json_type_name().to_string()),
    );
    Value::Object(property)
}

/// `_recursive_replace(..., to_key=None)` (`base.py:84-102`) — delete `key`
/// from every object node in the tree (divergence 3).
fn delete_key_recursive(value: &mut Value, key: &str) {
    visit_objects(value, &mut |node| {
        // `shift_remove`, not `remove`: the latter is a `swap_remove`, which
        // moves the last member into the hole (divergence 6).
        node.shift_remove(key);
    });
}

/// `_recursive_replace` (`base.py:84-102`) — move the value at `from_key` to
/// `to_key` through `lookup`, in every object node in the tree (divergence 3).
fn replace_key_recursive(
    value: &mut Value,
    from_key: &str,
    to_key: &str,
    lookup: &dyn Fn(&str) -> String,
) {
    visit_objects(value, &mut |node| {
        // The delete-then-re-add is what moves the member to its node's end
        // (`base.py:97-99`); `shift_remove` keeps that a plain delete
        // (divergence 6).
        if let Some(Value::String(found)) = node.shift_remove(from_key) {
            node.insert(to_key.to_string(), Value::String(lookup(&found)));
        }
    });
}

/// Every object node in the tree, parents before children — the node set
/// upstream's deque walk reaches (`base.py:92-101`).
fn visit_objects(value: &mut Value, visit: &mut dyn FnMut(&mut Map<String, Value>)) {
    match value {
        Value::Object(node) => {
            visit(node);
            for (_, child) in node.iter_mut() {
                visit_objects(child, visit);
            }
        }
        Value::Array(items) => {
            for item in items {
                visit_objects(item, visit);
            }
        }
        _ => {}
    }
}

/// `strict`'s BFS (`base.py:31-44`, divergence 4) — `additionalProperties:
/// false` and a `required` defaulted to every property, on each node that is
/// an object with a `properties` map.
fn apply_strict(value: &mut Value) {
    match value {
        Value::Object(node) => {
            let required_names = match (
                node.get("type").and_then(Value::as_str),
                node.get("properties"),
            ) {
                (Some("object"), Some(Value::Object(properties))) => {
                    Some(properties.keys().cloned().collect::<Vec<String>>())
                }
                _ => None,
            };
            if let Some(names) = required_names {
                // Appended, as upstream's assignment appends it.
                node.insert("additionalProperties".to_string(), Value::Bool(false));
                node.entry("required".to_string()).or_insert_with(|| {
                    Value::Array(names.into_iter().map(Value::String).collect())
                });
            }
            for (_, child) in node.iter_mut() {
                apply_strict(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                apply_strict(item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    static TEST_STRINGS: LanguageStrings = LanguageStrings {
        source_description: "\n<src>\n{source_description}\n</src>\n",
        ref_json_object_def: "Definition for relevant JSON objects",
        output_format: "Output Definition (Final Output NEEDS to be JSON)",
        display_entity: "{i}. {name}:\n{content}",
        mark_current_msg: "<current_messages>\n{content}\n</current_messages>\n",
        mark_history_msg: "<history_messages>\n{history}\n</history_messages>\n",
        relation_format: "{name} (<{lhs}>-[{name}]-<{rhs}>): {description}",
        no_relation_given: "None",
        entity_definition_description: ": Default entity type.",
        relation_definition_description: ": Default relation type.",
    };

    static TEST_DESCRIPTIONS: &[(&str, &str)] = &[
        ("{{[ent_def_name]}}", "Name of extracted entity"),
        ("{{[ent_def_type]}}", "Type ID of extracted entity"),
        ("{{[ent_ext_list]}}", "List of extracted entities"),
        ("{{[ent_attributes]}}", "Entity attributes"),
        (":", ":"),
    ];

    static TEST_TABLE: LanguageTable = LanguageTable {
        code: "test",
        strings: &TEST_STRINGS,
        descriptions: TEST_DESCRIPTIONS,
    };

    static INNER: ModelSpec = ModelSpec {
        name: "Inner",
        doc: "Entity Declaration",
        fields: &[
            ModelField {
                name: "name",
                json_type: JsonType::Str,
                description: "{{[ent_def_name]}}",
            },
            ModelField {
                name: "entity_type_id",
                json_type: JsonType::Int,
                description: "{{[ent_def_type]}}",
            },
        ],
    };

    static OUTER: ModelSpec = ModelSpec {
        name: "Outer",
        doc: "Output for entity declaration extraction",
        fields: &[
            ModelField {
                name: "extracted_entities",
                json_type: JsonType::Array(ArrayItem::Object(&INNER)),
                description: "{{[ent_ext_list]}}",
            },
            ModelField {
                name: "attributes",
                json_type: JsonType::Dict,
                description: "{{[ent_attributes]}}",
            },
        ],
    };

    #[test]
    fn a_field_title_is_pythons_str_title() {
        // pydantic's default title — `field_name.replace("_", " ").title()`.
        assert_eq!(field_title("entity_type_id"), "Entity Type Id");
        assert_eq!(field_title("duplicate_ids"), "Duplicate Ids");
        assert_eq!(field_title("name"), "Name");
    }

    #[test]
    fn a_json_type_prints_the_python_annotation() {
        // base.py:105-113 — `_to_json_types`.
        assert_eq!(JsonType::Str.python_name(), "str");
        assert_eq!(JsonType::Int.python_name(), "int");
        assert_eq!(JsonType::Bool.python_name(), "bool");
        assert_eq!(JsonType::Dict.python_name(), "dict");
        assert_eq!(JsonType::Array(ArrayItem::Int).python_name(), "list[int]");
        assert_eq!(
            JsonType::Array(ArrayItem::Object(&INNER)).python_name(),
            "list[Inner]"
        );
        assert_eq!(JsonType::Object(&INNER).python_name(), "Inner");
    }

    #[test]
    fn the_schema_is_pydantic_shaped() {
        // base.py:23-45 — the members pydantic's `model_json_schema` emits,
        // with the multilingual descriptions substituted in.
        assert_eq!(
            OUTER.json_schema(&TEST_TABLE, false),
            json!({
                "$defs": {
                    "Inner": {
                        "description": "Entity Declaration",
                        "properties": {
                            "name": {
                                "description": "Name of extracted entity",
                                "title": "Name",
                                "type": "string"
                            },
                            "entity_type_id": {
                                "description": "Type ID of extracted entity",
                                "title": "Entity Type Id",
                                "type": "integer"
                            }
                        },
                        "required": ["name", "entity_type_id"],
                        "title": "Inner",
                        "type": "object"
                    }
                },
                "description": "Output for entity declaration extraction",
                "properties": {
                    "extracted_entities": {
                        "description": "List of extracted entities",
                        "items": {"$ref": "#/$defs/Inner"},
                        "title": "Extracted Entities",
                        "type": "array"
                    },
                    "attributes": {
                        "additionalProperties": true,
                        "description": "Entity attributes",
                        "title": "Attributes",
                        "type": "object"
                    }
                },
                "required": ["extracted_entities", "attributes"],
                "title": "Outer",
                "type": "object"
            })
        );
    }

    #[test]
    fn a_strict_schema_closes_every_object_with_properties() {
        // base.py:31-44 — the root and the $defs entry gain
        // `additionalProperties: false`; the bare dict stays open.
        let schema = OUTER.json_schema(&TEST_TABLE, true);
        assert_eq!(schema["additionalProperties"], json!(false));
        assert_eq!(
            schema["$defs"]["Inner"]["additionalProperties"],
            json!(false)
        );
        assert_eq!(
            schema["properties"]["attributes"]["additionalProperties"],
            json!(true)
        );
        // `required` is already every property, so the default never fires.
        assert_eq!(
            schema["$defs"]["Inner"]["required"],
            json!(["name", "entity_type_id"])
        );
    }

    #[test]
    fn the_strict_schema_serializes_in_pydantics_member_order() {
        // The description pass moves `description` to its node's end
        // (base.py:97-99 deletes then re-adds) and the strict pass appends
        // `additionalProperties`; the payload the LLM sees is this byte for
        // byte, so the order is pinned here.
        assert_eq!(
            serde_json::to_string(&OUTER.json_schema(&TEST_TABLE, true)).expect("serialize"),
            concat!(
                r#"{"$defs":{"Inner":{"properties":{"name":{"title":"Name","type":"string","#,
                r#""description":"Name of extracted entity"},"entity_type_id":{"title":"Entity Type Id","#,
                r#""type":"integer","description":"Type ID of extracted entity"}},"#,
                r#""required":["name","entity_type_id"],"title":"Inner","type":"object","#,
                r#""description":"Entity Declaration","additionalProperties":false}},"#,
                r##""properties":{"extracted_entities":{"items":{"$ref":"#/$defs/Inner"},"##,
                r#""title":"Extracted Entities","type":"array","#,
                r#""description":"List of extracted entities"},"#,
                r#""attributes":{"additionalProperties":true,"title":"Attributes","type":"object","#,
                r#""description":"Entity attributes"}},"#,
                r#""required":["extracted_entities","attributes"],"title":"Outer","type":"object","#,
                r#""description":"Output for entity declaration extraction","#,
                r#""additionalProperties":false}"#
            )
        );
    }

    #[test]
    fn the_readable_schema_is_the_field_list_and_the_defs() {
        // base.py:47-69 — titles and requireds gone, `$ref`s flattened.
        let (output_format, references) = OUTER.readable_schema(&TEST_TABLE);
        assert_eq!(
            output_format,
            "extracted_entities: list[Inner]  # List of extracted entities\n\
             attributes: dict  # Entity attributes"
        );
        // The titles are gone from the definitions too: the replacement pass
        // runs over the whole tree before the definitions are read back.
        assert_eq!(
            references,
            json!({
                "Inner": {
                    "name": {
                        "type": "string",
                        "description": "Name of extracted entity"
                    },
                    "entity_type_id": {
                        "type": "integer",
                        "description": "Type ID of extracted entity"
                    }
                }
            })
            .as_object()
            .expect("object")
            .clone()
        );
    }

    #[test]
    fn a_field_without_a_description_has_no_comment() {
        // base.py:66 — the `# …` half is conditional.
        static PLAIN: ModelSpec = ModelSpec {
            name: "Plain",
            doc: "Plain",
            fields: &[ModelField {
                name: "value",
                json_type: JsonType::Str,
                description: "",
            }],
        };
        let (output_format, references) = PLAIN.readable_schema(&TEST_TABLE);
        assert_eq!(output_format, "value: str");
        assert!(references.is_empty());
    }

    #[test]
    fn the_response_format_wraps_the_strict_schema() {
        // base.py:71-81.
        let format = OUTER.response_format(&TEST_TABLE);
        assert_eq!(format["type"], json!("json_schema"));
        assert_eq!(format["json_schema"]["name"], json!("Outer"));
        assert_eq!(format["json_schema"]["strict"], json!(false));
        assert_eq!(
            format["json_schema"]["schema"],
            OUTER.json_schema(&TEST_TABLE, true)
        );
    }

    #[test]
    fn a_recursive_replace_reaches_every_node() {
        // base.py:84-102 — the walk descends through lists and objects.
        let mut value = json!({
            "title": "root",
            "items": [{"title": "inner"}, {"nested": {"title": "deep"}}],
        });
        delete_key_recursive(&mut value, "title");
        assert_eq!(value, json!({"items": [{}, {"nested": {}}]}));

        let mut value = json!({"$ref": "#/$defs/Inner", "items": [{"$ref": "#/$defs/X"}]});
        replace_key_recursive(&mut value, "$ref", "type", &|reference| {
            reference
                .strip_prefix("#/$defs/")
                .unwrap_or(reference)
                .to_string()
        });
        assert_eq!(value, json!({"type": "Inner", "items": [{"type": "X"}]}));
    }

    #[test]
    fn an_unknown_description_key_is_a_panic() {
        // base.py:26 — `MULTILINGUAL_DESCRIPTION[language]` subscripts.
        assert_eq!(
            TEST_TABLE.description("{{[ent_ext_list]}}"),
            "List of extracted entities"
        );
        assert_eq!(TEST_TABLE.try_description("{{[unknown]}}"), None);
    }

    #[test]
    #[should_panic(expected = "has no description for")]
    fn a_table_missing_a_key_reports_the_language() {
        TEST_TABLE.description("{{[unknown]}}");
    }
}
