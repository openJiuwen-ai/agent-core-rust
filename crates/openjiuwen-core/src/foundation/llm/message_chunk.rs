use serde::{Deserialize, Serialize};

use crate::foundation::llm::tool_call::ToolCall;

/// Base streaming message chunk for accumulation via [`merge`](Self::merge).
///
/// Mirrors java `com.openjiuwen.core.foundation.llm.schema.BaseMessageChunk`
/// (extends `BaseMessage`). The rust type is a flat struct (no inheritance) —
/// fields match [`crate::foundation::llm::BaseMessage`] one-to-one so a
/// chunk can be built directly from any `BaseMessage` payload and accumulated
/// via `merge` into a final assistant/tool message.
///
/// Mirrors Python's `BaseMessageChunk` model.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BaseMessageChunk {
    pub role: String,
    #[serde(default)]
    pub content: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

impl BaseMessageChunk {
    /// Construct a base message chunk with the given role, content, name.
    /// Mirrors java `new BaseMessageChunk(role, content, name)`.
    pub fn new(role: &str, content: serde_json::Value, name: Option<String>) -> Self {
        Self {
            role: role.to_string(),
            content,
            name,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    /// Merge another chunk into this one (content concatenation).
    ///
    /// Mirrors java `BaseMessageChunk.merge(BaseMessageChunk)`. Content is
    /// merged via [`merge_content`] (string/array concat, else right wins);
    /// `name` falls back from `self` to `other` (java:
    /// `this.getName() != null ? this.getName() : other.getName()`). Other
    /// fields are inherited from `self` — the java impl only merges content
    /// and name because `BaseMessage` tool_calls / metadata merge live on
    /// the chunk subtypes that override `merge`.
    pub fn merge(&self, other: &BaseMessageChunk) -> Self {
        let combined_content = Self::merge_content(&self.content, &other.content);
        Self {
            role: self.role.clone(),
            content: combined_content,
            name: self.name.clone().or(other.name.clone()),
            tool_call_id: self.tool_call_id.clone(),
            tool_calls: self.tool_calls.clone(),
            reasoning_content: self.reasoning_content.clone(),
            metadata: self.metadata.clone(),
        }
    }

    /// Merge content fields based on type compatibility.
    ///
    /// Mirrors java `BaseMessageChunk.mergeContent(Object, Object)`:
    /// - both `String` → concatenate
    /// - both `Array` → concatenate
    /// - otherwise → `right` wins (covers the `right == null` case too)
    pub fn merge_content(left: &serde_json::Value, right: &serde_json::Value) -> serde_json::Value {
        if let (serde_json::Value::String(ls), serde_json::Value::String(rs)) = (left, right) {
            return serde_json::Value::String(format!("{}{}", ls, rs));
        }
        if let (serde_json::Value::Array(la), serde_json::Value::Array(ra)) = (left, right) {
            let mut merged = Vec::with_capacity(la.len() + ra.len());
            merged.extend(la.iter().cloned());
            merged.extend(ra.iter().cloned());
            return serde_json::Value::Array(merged);
        }
        right.clone()
    }
}

/// Streaming tool message chunk.
///
/// Mirrors java `com.openjiuwen.core.foundation.llm.schema.ToolMessageChunk`
/// (extends `ToolMessage`). `merge` concatenates content as strings (using
/// `orEmpty` semantics — `Null` becomes `""`) and lets the other chunk's
/// `tool_call_id` win when present (java:
/// `other.getToolCallId() != null ? other.getToolCallId() : this.getToolCallId()`).
///
/// Mirrors Python's `ToolMessageChunk` model.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolMessageChunk {
    pub role: String,
    #[serde(default)]
    pub content: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

impl ToolMessageChunk {
    /// Merge another tool message chunk into this one.
    ///
    /// Mirrors java `ToolMessageChunk.merge(ToolMessageChunk)`:
    /// - `content` = `orEmpty(self.content_as_string) + orEmpty(other.content_as_string)`
    /// - `tool_call_id` = `other.tool_call_id.or(self.tool_call_id)`
    /// - `role` = `"tool"` (java builder hard-codes this)
    pub fn merge(&self, other: &ToolMessageChunk) -> Self {
        let combined = format!(
            "{}{}",
            content_as_string_or_empty(&self.content),
            content_as_string_or_empty(&other.content)
        );
        Self {
            role: "tool".to_string(),
            content: serde_json::Value::String(combined),
            name: self.name.clone(),
            tool_call_id: other.tool_call_id.clone().or(self.tool_call_id.clone()),
            metadata: self.metadata.clone(),
        }
    }
}

/// `orEmpty` equivalent (java `ToolMessageChunk.orEmpty(String)`): returns
/// the content's string form or `""` when null / non-string. Mirrors the
/// java helper that null-guards the content-as-string call before concat.
fn content_as_string_or_empty(content: &serde_json::Value) -> String {
    match content {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_message_chunk_new_sets_named_fields() {
        let chunk = BaseMessageChunk::new(
            "assistant",
            serde_json::json!("hello"),
            Some("bot".to_string()),
        );
        assert_eq!(chunk.role, "assistant");
        assert_eq!(chunk.content, serde_json::json!("hello"));
        assert_eq!(chunk.name.as_deref(), Some("bot"));
        assert!(chunk.tool_call_id.is_none());
        assert!(chunk.tool_calls.is_none());
    }

    #[test]
    fn base_message_chunk_merge_string_content_concatenates() {
        let a = BaseMessageChunk::new("assistant", serde_json::json!("abc"), None);
        let b = BaseMessageChunk::new("assistant", serde_json::json!("def"), None);
        let merged = a.merge(&b);
        assert_eq!(merged.content, serde_json::json!("abcdef"));
    }

    #[test]
    fn base_message_chunk_merge_array_content_concatenates() {
        let a = BaseMessageChunk::new(
            "assistant",
            serde_json::json!([{"type":"text","text":"hi"}]),
            None,
        );
        let b = BaseMessageChunk::new(
            "assistant",
            serde_json::json!([{"type":"text","text":"!"}]),
            None,
        );
        let merged = a.merge(&b);
        assert_eq!(
            merged.content,
            serde_json::json!([
                {"type":"text","text":"hi"},
                {"type":"text","text":"!"}
            ])
        );
    }

    #[test]
    fn base_message_chunk_merge_name_falls_back_to_other() {
        // self.name is None -> other.name wins.
        let a = BaseMessageChunk::new("assistant", serde_json::json!("x"), None);
        let b = BaseMessageChunk::new("assistant", serde_json::json!("y"), Some("bot".to_string()));
        let merged = a.merge(&b);
        assert_eq!(merged.name.as_deref(), Some("bot"));
    }

    #[test]
    fn base_message_chunk_merge_name_self_wins_when_present() {
        // self.name is Some -> self wins (java: this.getName() != null ? this.getName() : other.getName())
        let a = BaseMessageChunk::new(
            "assistant",
            serde_json::json!("x"),
            Some("self-name".to_string()),
        );
        let b = BaseMessageChunk::new(
            "assistant",
            serde_json::json!("y"),
            Some("other-name".to_string()),
        );
        let merged = a.merge(&b);
        assert_eq!(merged.name.as_deref(), Some("self-name"));
    }

    #[test]
    fn tool_message_chunk_merge_content_concatenates_with_or_empty() {
        // both content present -> concat
        let a = ToolMessageChunk {
            role: "tool".to_string(),
            content: serde_json::json!("result-"),
            name: None,
            tool_call_id: Some("call_1".to_string()),
            metadata: None,
        };
        let b = ToolMessageChunk {
            role: "tool".to_string(),
            content: serde_json::json!("continued"),
            name: None,
            tool_call_id: Some("call_2".to_string()),
            metadata: None,
        };
        let merged = a.merge(&b);
        assert_eq!(merged.content, serde_json::json!("result-continued"));
        assert_eq!(merged.role, "tool");
    }

    #[test]
    fn tool_message_chunk_merge_content_null_becomes_empty() {
        // self content is Null -> "" + other
        let a = ToolMessageChunk {
            role: "tool".to_string(),
            content: serde_json::Value::Null,
            name: None,
            tool_call_id: Some("call_1".to_string()),
            metadata: None,
        };
        let b = ToolMessageChunk {
            role: "tool".to_string(),
            content: serde_json::json!("payload"),
            name: None,
            tool_call_id: None,
            metadata: None,
        };
        let merged = a.merge(&b);
        assert_eq!(merged.content, serde_json::json!("payload"));
    }

    #[test]
    fn tool_message_chunk_merge_tool_call_id_other_wins() {
        // other.tool_call_id present -> other wins
        let a = ToolMessageChunk {
            role: "tool".to_string(),
            content: serde_json::json!("x"),
            name: None,
            tool_call_id: Some("self".to_string()),
            metadata: None,
        };
        let b = ToolMessageChunk {
            role: "tool".to_string(),
            content: serde_json::json!("y"),
            name: None,
            tool_call_id: Some("other".to_string()),
            metadata: None,
        };
        let merged = a.merge(&b);
        assert_eq!(merged.tool_call_id.as_deref(), Some("other"));
    }

    #[test]
    fn tool_message_chunk_merge_tool_call_id_self_fallback_when_other_none() {
        // other.tool_call_id is None -> self wins
        let a = ToolMessageChunk {
            role: "tool".to_string(),
            content: serde_json::json!("x"),
            name: None,
            tool_call_id: Some("self".to_string()),
            metadata: None,
        };
        let b = ToolMessageChunk {
            role: "tool".to_string(),
            content: serde_json::json!("y"),
            name: None,
            tool_call_id: None,
            metadata: None,
        };
        let merged = a.merge(&b);
        assert_eq!(merged.tool_call_id.as_deref(), Some("self"));
    }

    #[test]
    fn base_message_chunk_serde_roundtrip() {
        let chunk = BaseMessageChunk {
            role: "assistant".to_string(),
            content: serde_json::json!("text"),
            name: Some("bot".to_string()),
            tool_call_id: Some("id1".to_string()),
            tool_calls: Some(vec![ToolCall::new("c1", "fn", "{}")]),
            reasoning_content: Some("thinking".to_string()),
            metadata: Some(serde_json::json!({"k":"v"})),
        };
        let json = serde_json::to_string(&chunk).unwrap();
        let back: BaseMessageChunk = serde_json::from_str(&json).unwrap();
        assert_eq!(chunk, back);
    }

    #[test]
    fn tool_message_chunk_serde_roundtrip() {
        let chunk = ToolMessageChunk {
            role: "tool".to_string(),
            content: serde_json::json!("result"),
            name: Some("tool_name".to_string()),
            tool_call_id: Some("call_1".to_string()),
            metadata: Some(serde_json::json!({"meta":1})),
        };
        let json = serde_json::to_string(&chunk).unwrap();
        let back: ToolMessageChunk = serde_json::from_str(&json).unwrap();
        assert_eq!(chunk, back);
    }
}
