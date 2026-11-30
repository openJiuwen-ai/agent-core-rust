use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Base identity/metadata card — serializable, transportable, no runtime state.
///
/// Cards define identity and metadata. Runtime behavior belongs in Config/Manager/Resource.
/// This separation enables Cards to cross process boundaries while Configs stay process-local.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BaseCard {
    /// Empty ids are omitted from the wire (freshly-listed MCP cards carry no
    /// id until `ToolMgr` registration) and a missing id deserializes to ""
    /// — both matching Java's behavior of leaving an absent key at its field
    /// default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
}

impl BaseCard {
    /// Create a card with an auto-generated id.
    ///
    /// The id is a 32-char hex UUID **without hyphens** (e.g.
    /// `"a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6"`), matching Java `BaseCard`'s
    /// default `UUID.randomUUID().toString().replace("-", "")`. Keeping the
    /// format aligned avoids dedup/match bugs when cards cross the JNI
    /// boundary (java strips hyphens; rust's default `Uuid::to_string`
    /// would keep them).
    pub fn new(name: &str, description: &str) -> Self {
        Self {
            id: Uuid::new_v4().simple().to_string(),
            name: name.to_string(),
            description: description.to_string(),
        }
    }

    pub fn with_id(id: &str, name: &str, description: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
        }
    }

    pub fn to_str(&self) -> String {
        format!("id={},name={}", self.id, self.name)
    }

    /// Tool-specific information; override in specialized card types.
    /// Mirrors Java `BaseCard.toolInfo()` (default null).
    pub fn tool_info(&self) -> Option<serde_json::Value> {
        None
    }

    /// Shallow copy of this card (mirrors Java `BaseCard.copy()`).
    /// Rust's derived `Clone` already provides this; `copy()` is kept for
    /// API parity with the Java surface.
    pub fn copy(&self) -> Self {
        self.clone()
    }
}

impl Default for BaseCard {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().simple().to_string(),
            name: String::new(),
            description: String::new(),
        }
    }
}

/// Parameter type enumeration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    String,
    Boolean,
    Integer,
    Number,
    Array,
    Object,
}

/// Parameter definition with nested structure support.
///
/// - `items` is ONLY used when type is Array
/// - `properties` is ONLY used when type is Object
/// - For other types, these fields must be None
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Param {
    pub name: String,
    pub description: String,
    pub param_type: ParamType,
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Box<Param>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<Vec<Box<Param>>>,
}

impl Param {
    pub fn string(name: &str, description: &str, required: bool) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            param_type: ParamType::String,
            required,
            default: None,
            items: None,
            properties: None,
        }
    }

    pub fn boolean(name: &str, description: &str, required: bool) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            param_type: ParamType::Boolean,
            required,
            default: None,
            items: None,
            properties: None,
        }
    }

    pub fn integer(name: &str, description: &str, required: bool) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            param_type: ParamType::Integer,
            required,
            default: None,
            items: None,
            properties: None,
        }
    }

    pub fn number(name: &str, description: &str, required: bool) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            param_type: ParamType::Number,
            required,
            default: None,
            items: None,
            properties: None,
        }
    }

    pub fn array(name: &str, description: &str, required: bool, items: Param) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            param_type: ParamType::Array,
            required,
            default: None,
            items: Some(Box::new(items)),
            properties: None,
        }
    }

    pub fn object(name: &str, description: &str, required: bool, properties: Vec<Param>) -> Self {
        Self {
            name: name.to_string(),
            description: description.to_string(),
            param_type: ParamType::Object,
            required,
            default: None,
            items: None,
            properties: Some(properties.into_iter().map(Box::new).collect()),
        }
    }

    /// Validate that type-specific fields are used correctly.
    pub fn validate(&self) -> Result<(), String> {
        match self.param_type {
            ParamType::Array => {
                if self.items.is_none() {
                    return Err(format!(
                        "Param '{}': Array type requires 'items' field",
                        self.name
                    ));
                }
                if self.properties.is_some() {
                    return Err(format!(
                        "Param '{}': Array type should not have 'properties' field",
                        self.name
                    ));
                }
            }
            ParamType::Object => {
                if self.properties.is_none() {
                    return Err(format!(
                        "Param '{}': Object type requires 'properties' field",
                        self.name
                    ));
                }
                if self.items.is_some() {
                    return Err(format!(
                        "Param '{}': Object type should not have 'items' field",
                        self.name
                    ));
                }
            }
            _ => {
                if self.items.is_some() {
                    return Err(format!(
                        "Param '{}': {:?} type should not have 'items' field",
                        self.name, self.param_type
                    ));
                }
                if self.properties.is_some() {
                    return Err(format!(
                        "Param '{}': {:?} type should not have 'properties' field",
                        self.name, self.param_type
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_card_new_generates_uuid() {
        let card = BaseCard::new("test", "a test card");
        // Java BaseCard default id = UUID without hyphens (32 hex chars);
        // rust must match so cards cross the JNI boundary consistently.
        assert_eq!(
            card.id.len(),
            32,
            "id should be 32 hex chars (no hyphens): {}",
            card.id
        );
        assert!(
            !card.id.contains('-'),
            "id must not contain hyphens: {}",
            card.id
        );
        assert_eq!(card.name, "test");
        assert_eq!(card.description, "a test card");
    }

    #[test]
    fn base_card_default_generates_no_hyphen_uuid() {
        let card = BaseCard::default();
        assert_eq!(card.id.len(), 32);
        assert!(!card.id.contains('-'));
    }

    #[test]
    fn base_card_with_id_preserves_id() {
        let card = BaseCard::with_id("my-id", "n", "d");
        assert_eq!(card.id, "my-id");
    }

    #[test]
    fn base_card_to_str() {
        let card = BaseCard::with_id("abc", "hello", "");
        assert!(card.to_str().contains("abc"));
        assert!(card.to_str().contains("hello"));
    }

    #[test]
    fn base_card_tool_info_default_none() {
        // Java BaseCard.toolInfo() defaults to null; rust returns None.
        let card = BaseCard::with_id("abc", "hello", "");
        assert_eq!(card.tool_info(), None);
    }

    #[test]
    fn base_card_copy_preserves_fields() {
        let card = BaseCard::with_id("abc", "hello", "desc");
        let copied = card.copy();
        assert_eq!(copied.id, "abc");
        assert_eq!(copied.name, "hello");
        assert_eq!(copied.description, "desc");
    }

    #[test]
    fn base_card_serde_roundtrip() {
        let card = BaseCard::with_id("1", "name", "desc");
        let json = serde_json::to_string(&card).unwrap();
        let back: BaseCard = serde_json::from_str(&json).unwrap();
        assert_eq!(card, back);
    }

    #[test]
    fn param_string_factory() {
        let p = Param::string("q", "query", true);
        assert_eq!(p.param_type, ParamType::String);
        assert!(p.required);
        assert!(p.validate().is_ok());
    }

    #[test]
    fn param_array_requires_items() {
        let inner = Param::string("item", "an item", false);
        let p = Param::array("list", "a list", true, inner);
        assert_eq!(p.param_type, ParamType::Array);
        assert!(p.items.is_some());
        assert!(p.validate().is_ok());
    }

    #[test]
    fn param_array_without_items_fails() {
        let p = Param {
            name: "list".into(),
            description: "bad".into(),
            param_type: ParamType::Array,
            required: true,
            default: None,
            items: None,
            properties: None,
        };
        assert!(p.validate().is_err());
    }

    #[test]
    fn param_object_requires_properties() {
        let props = vec![Param::string("key", "a key", true)];
        let p = Param::object("obj", "an object", true, props);
        assert_eq!(p.param_type, ParamType::Object);
        assert!(p.properties.is_some());
        assert!(p.validate().is_ok());
    }

    #[test]
    fn param_string_with_items_fails() {
        let inner = Param::string("x", "x", false);
        let p = Param {
            name: "str".into(),
            description: "bad".into(),
            param_type: ParamType::String,
            required: true,
            default: None,
            items: Some(Box::new(inner)),
            properties: None,
        };
        assert!(p.validate().is_err());
    }
}
