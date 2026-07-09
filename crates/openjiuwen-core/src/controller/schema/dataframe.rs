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
        Self::Text { text: text.to_string() }
    }

    pub fn json(data: serde_json::Value) -> Self {
        Self::Json { data }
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
}
