use serde::{Deserialize, Serialize};

/// Markdown element type constants (mirrors java `MarkdownElementType`).
///
/// The java class is a `final class` with `public static final String`
/// fields; rust mirrors it as a unit struct with associated `&'static str`
/// consts. Used as the `type` field of [`MarkdownElement`] (see
/// [`MarkdownElement::type_`]) — matches the java `MarkdownElement.type`
/// field's value domain.
pub struct MarkdownElementType;

impl MarkdownElementType {
    pub const HEADER: &'static str = "header";
    pub const CODE_BLOCK: &'static str = "code_block";
    pub const INLINE_CODE: &'static str = "inline_code";
    pub const LINK: &'static str = "link";
    pub const IMAGE: &'static str = "image";
    pub const TABLE: &'static str = "table";
    pub const LIST: &'static str = "list";
    pub const TEXT: &'static str = "text";
}

/// Structured representation of Markdown content
/// (mirrors java `MarkdownContent`).
///
/// Carries the raw source plus an ordered `elements` list and per-category
/// lists (`headers`, `code_blocks`, `links`, `images`, `tables`, `lists`)
/// populated by the parser. The per-category lists use `serde_json::Value`
/// (java `Map<String,Object>`) for the structured ones and `Vec<String>` for
/// the plain-text ones (`tables`, `lists`) to match the java POJO field
/// types exactly.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownContent {
    #[serde(default)]
    pub raw_content: String,
    #[serde(default)]
    pub elements: Vec<MarkdownElement>,
    #[serde(default)]
    pub headers: Vec<serde_json::Value>,
    #[serde(default)]
    pub code_blocks: Vec<serde_json::Value>,
    #[serde(default)]
    pub links: Vec<serde_json::Value>,
    #[serde(default)]
    pub images: Vec<serde_json::Value>,
    #[serde(default)]
    pub tables: Vec<String>,
    #[serde(default)]
    pub lists: Vec<String>,
}

impl MarkdownContent {
    /// Construct with raw content (java `MarkdownContent(String rawContent)`).
    /// `raw_content` defaults to `""` when the input is `None` (the java
    /// constructor null-guards: `rawContent != null ? rawContent : ""`).
    pub fn new(raw_content: &str) -> Self {
        Self {
            raw_content: raw_content.to_string(),
            elements: Vec::new(),
            headers: Vec::new(),
            code_blocks: Vec::new(),
            links: Vec::new(),
            images: Vec::new(),
            tables: Vec::new(),
            lists: Vec::new(),
        }
    }
}

/// Single Markdown element with positional metadata
/// (mirrors java `MarkdownElement`).
///
/// `type_` serializes as `"type"` (java field is `type`); `content` carries
/// the structured payload (e.g. `{"level":2,"title":"Hi"}` for headers).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownElement {
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(default)]
    pub content: serde_json::Value,
    #[serde(default)]
    pub start_pos: usize,
    #[serde(default)]
    pub end_pos: usize,
    #[serde(default)]
    pub raw: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_element_type_constants_match_java() {
        // Parity with java MarkdownElementType string constants.
        assert_eq!(MarkdownElementType::HEADER, "header");
        assert_eq!(MarkdownElementType::CODE_BLOCK, "code_block");
        assert_eq!(MarkdownElementType::INLINE_CODE, "inline_code");
        assert_eq!(MarkdownElementType::LINK, "link");
        assert_eq!(MarkdownElementType::IMAGE, "image");
        assert_eq!(MarkdownElementType::TABLE, "table");
        assert_eq!(MarkdownElementType::LIST, "list");
        assert_eq!(MarkdownElementType::TEXT, "text");
    }

    #[test]
    fn markdown_content_serde_roundtrip() {
        let mc = MarkdownContent {
            raw_content: "# Title\n".to_string(),
            elements: vec![MarkdownElement {
                type_: MarkdownElementType::HEADER.to_string(),
                content: serde_json::json!({"level":1,"title":"Title"}),
                start_pos: 0,
                end_pos: 7,
                raw: "# Title".to_string(),
            }],
            headers: vec![serde_json::json!({"level":1,"title":"Title","raw":"# Title"})],
            code_blocks: vec![],
            links: vec![],
            images: vec![],
            tables: vec![],
            lists: vec![],
        };
        let json = serde_json::to_string(&mc).unwrap();
        let back: MarkdownContent = serde_json::from_str(&json).unwrap();
        assert_eq!(mc, back);
    }

    #[test]
    fn markdown_element_serde_roundtrip_and_type_rename() {
        let el = MarkdownElement {
            type_: MarkdownElementType::CODE_BLOCK.to_string(),
            content: serde_json::json!({"language":"rust","code":"let x = 1;"}),
            start_pos: 0,
            end_pos: 30,
            raw: "```rust\nlet x = 1;\n```".to_string(),
        };
        let json = serde_json::to_string(&el).unwrap();
        // field is renamed to `type` on the wire (java field name parity).
        assert!(json.contains("\"type\":\"code_block\""), "{}", json);
        assert!(json.contains("\"startPos\""), "{}", json);
        assert!(json.contains("\"endPos\""), "{}", json);
        let back: MarkdownElement = serde_json::from_str(&json).unwrap();
        assert_eq!(el, back);
    }

    #[test]
    fn markdown_content_default_all_empty() {
        let mc = MarkdownContent::default();
        assert_eq!(mc.raw_content, "");
        assert!(mc.elements.is_empty());
        assert!(mc.headers.is_empty());
        assert!(mc.code_blocks.is_empty());
        assert!(mc.links.is_empty());
        assert!(mc.images.is_empty());
        assert!(mc.tables.is_empty());
        assert!(mc.lists.is_empty());
    }

    #[test]
    fn markdown_content_serde_default_from_empty_object_matches_default() {
        let from_empty: MarkdownContent = serde_json::from_str("{}").unwrap();
        assert_eq!(from_empty, MarkdownContent::default());
    }

    #[test]
    fn markdown_content_new_carries_raw_content() {
        let mc = MarkdownContent::new("# Hi");
        assert_eq!(mc.raw_content, "# Hi");
        // new() produces empty collection fields.
        assert!(mc.elements.is_empty());
    }

    #[test]
    fn markdown_element_default_type_is_empty_string() {
        // Default::default() leaves type_ as "" (java @NoArgsConstructor).
        let el = MarkdownElement::default();
        assert_eq!(el.type_, "");
        assert_eq!(el.content, serde_json::Value::Null);
        assert_eq!(el.start_pos, 0);
        assert_eq!(el.end_pos, 0);
        assert_eq!(el.raw, "");
    }
}
