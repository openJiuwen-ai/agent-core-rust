use serde::{Deserialize, Serialize};

/// DataFrame — unified data container for controller events and outputs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum DataFrame {
    Text {
        text: String,
    },
    File {
        name: String,
        mime_type: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        bytes: Option<Vec<u8>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        uri: Option<String>,
    },
    Json {
        data: serde_json::Value,
    },
}

impl DataFrame {
    pub fn text(text: &str) -> Self {
        Self::Text {
            text: text.to_string(),
        }
    }

    pub fn json(data: serde_json::Value) -> Self {
        Self::Json { data }
    }

    /// Mirrors java `FileDataFrame(name, mimeType)` 2-arg ctor
    /// (bytes=null, uri=null).
    pub fn file(name: &str, mime: &str) -> Self {
        Self::File {
            name: name.to_string(),
            mime_type: mime.to_string(),
            bytes: None,
            uri: None,
        }
    }

    /// File frame backed by in-memory bytes (mirrors java
    /// `FileDataFrame(name, mimeType, bytes, null)`).
    pub fn file_with_bytes(name: &str, mime: &str, bytes: Vec<u8>) -> Self {
        Self::File {
            name: name.to_string(),
            mime_type: mime.to_string(),
            bytes: Some(bytes),
            uri: None,
        }
    }

    /// File frame backed by a URI (mirrors java
    /// `FileDataFrame(name, mimeType, null, uri)`).
    pub fn file_with_uri(name: &str, mime: &str, uri: &str) -> Self {
        Self::File {
            name: name.to_string(),
            mime_type: mime.to_string(),
            bytes: None,
            uri: Some(uri.to_string()),
        }
    }

    /// Mirrors java `DataFrame.getType()` - returns one of
    /// `"text"`, `"file"`, `"json"`. Matches the serde tag value
    /// (`#[serde(tag = "type", rename_all = "lowercase")]`).
    pub fn type_name(&self) -> &'static str {
        match self {
            DataFrame::Text { .. } => "text",
            DataFrame::File { .. } => "file",
            DataFrame::Json { .. } => "json",
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            DataFrame::Text { text } => Some(text),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dataframe_text() {
        let df = DataFrame::text("hello");
        assert_eq!(df.as_text(), Some("hello"));
    }

    #[test]
    fn dataframe_json() {
        let df = DataFrame::json(serde_json::json!({"key": "val"}));
        assert!(df.as_text().is_none());
    }

    #[test]
    fn dataframe_serde_roundtrip() {
        let df = DataFrame::text("test");
        let json = serde_json::to_string(&df).unwrap();
        let back: DataFrame = serde_json::from_str(&json).unwrap();
        assert_eq!(df, back);
    }

    #[test]
    fn dataframe_type_name() {
        assert_eq!(DataFrame::text("x").type_name(), "text");
        assert_eq!(DataFrame::file("a.txt", "text/plain").type_name(), "file");
        assert_eq!(DataFrame::json(serde_json::json!({})).type_name(), "json");
    }

    #[test]
    fn dataframe_file_constructors() {
        // 2-arg ctor: no bytes, no uri (mirrors java FileDataFrame(name, mime))
        let f = DataFrame::file("a.txt", "text/plain");
        assert_eq!(f.type_name(), "file");
        let json = serde_json::to_string(&f).unwrap();
        assert!(json.contains("\"name\":\"a.txt\""));
        assert!(json.contains("\"mime_type\":\"text/plain\""));
        assert!(!json.contains("bytes"));
        assert!(!json.contains("uri"));

        // round-trips
        let back: DataFrame = serde_json::from_str(&json).unwrap();
        assert_eq!(f, back);

        // uri variant
        let fu = DataFrame::file_with_uri("b.png", "image/png", "file:///b.png");
        let j = serde_json::to_string(&fu).unwrap();
        assert!(j.contains("\"uri\":\"file:///b.png\""));
        assert!(!j.contains("bytes"));

        // bytes variant
        let fb = DataFrame::file_with_bytes("c.bin", "application/octet-stream", vec![1, 2, 3]);
        let j = serde_json::to_string(&fb).unwrap();
        assert!(j.contains("\"bytes\""));
        assert!(!j.contains("\"uri\""));
    }
}
