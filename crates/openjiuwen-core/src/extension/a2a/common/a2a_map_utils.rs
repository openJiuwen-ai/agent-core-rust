//! Loosely typed A2A map helpers — mirrors Java `A2aMapUtils`.

use serde_json::Value;

/// `A2aMapUtils.stringOrNull`: `value` → its string form, `None` if null.
pub(crate) fn string_or_none(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        _ => Some(value.to_string()),
    }
}

/// `A2aMapUtils.stringOrDefault`: value → its string form, or `default` when
/// the value is null/blank (`String.valueOf` + `isBlank` in Java; `None`
/// mirrors a missing map key).
pub(crate) fn string_or_default(value: Option<&Value>, default: &str) -> String {
    match value {
        None => default.to_string(),
        Some(Value::Null) => default.to_string(),
        Some(v) => {
            let text = string_or_none(v).unwrap_or_default();
            if text.trim().is_empty() {
                default.to_string()
            } else {
                text
            }
        }
    }
}

/// `A2aMapUtils.stringList`: the array items as strings (`String.valueOf`),
/// null items skipped; non-list / null / missing → empty list.
pub(crate) fn string_list(value: Option<&Value>) -> Vec<String> {
    match value.and_then(Value::as_array) {
        None => Vec::new(),
        Some(items) => items
            .iter()
            .filter(|item| !item.is_null())
            .map(|item| string_or_none(item).unwrap_or_default())
            .collect(),
    }
}

/// `A2aMapUtils.firstNonBlank`: first non-blank string in `values`.
pub(crate) fn first_non_blank(values: &[Option<String>]) -> Option<String> {
    for v in values {
        if let Some(s) = v {
            if !s.trim().is_empty() {
                return Some(s.clone());
            }
        }
    }
    None
}

/// Extract text from a single part node the way Java `A2aMapUtils` does.
fn text_of(node: &Option<&Value>) -> Option<String> {
    let value = (*node)?;
    if let Some(s) = value.as_str() {
        return if s.trim().is_empty() {
            None
        } else {
            Some(s.to_string())
        };
    }
    if let Some(obj) = value.as_object() {
        return first_non_blank(&[
            scalar_text(obj.get("text")),
            scalar_text(obj.get("content")),
            scalar_text(obj.get("value")),
        ]);
    }
    None
}

fn scalar_text(node: Option<&Value>) -> Option<String> {
    let v = node?;
    if v.is_object() || v.is_array() {
        return None;
    }
    let s = if let Some(s) = v.as_str() {
        s.to_string()
    } else {
        v.to_string()
    };
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

/// `A2aMapUtils.mapOrEmpty`: object value → cloned, else empty object.
pub(crate) fn map_or_empty(value: &Value) -> Value {
    match value {
        Value::Object(_) => value.clone(),
        _ => Value::Object(serde_json::Map::new()),
    }
}

/// Public alias exposed to JNI: host serializes a parts value and asks Rust to extract text.
pub fn extract_text_from_parts_pub(raw_parts: &Value) -> Option<String> {
    extract_text_from_parts(raw_parts)
}

/// `A2aMapUtils.extractTextFromParts`: extract text from a parts value.
pub(crate) fn extract_text_from_parts(raw_parts: &Value) -> Option<String> {
    if let Some(s) = raw_parts.as_str() {
        return if s.trim().is_empty() {
            None
        } else {
            Some(s.to_string())
        };
    }
    let parts = match raw_parts.as_array() {
        Some(arr) => arr,
        None => return None,
    };
    let mut buf = String::new();
    for part in parts {
        if let Some(text) = part.as_str() {
            if text.trim().is_empty() {
                continue;
            }
            if !buf.is_empty() {
                buf.push('\n');
            }
            buf.push_str(text);
            continue;
        }
        if let Some(obj) = part.as_object() {
            let candidate = first_non_blank(&[
                text_of(&obj.get("text")),
                text_of(&obj.get("TEXT")),
                text_of(&obj.get("content")),
            ]);
            if let Some(t) = candidate {
                if !buf.is_empty() {
                    buf.push('\n');
                }
                buf.push_str(&t);
            }
        }
    }
    if buf.trim().is_empty() {
        None
    } else {
        Some(buf)
    }
}

/// `A2aMapUtils.hasTextParts`.
pub(crate) fn has_text_parts(raw_parts: &Value) -> bool {
    extract_text_from_parts(raw_parts)
        .map(|t| !t.trim().is_empty())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extract_text_flat_text_part() {
        let parts = json!([{ "text": "hi" }]);
        assert_eq!(extract_text_from_parts(&parts).as_deref(), Some("hi"));
        assert!(has_text_parts(&parts));
    }

    #[test]
    fn extract_text_nested_text_part_is_unwrapped() {
        let parts = json!([{ "text": { "text": "hello" } }]);
        assert_eq!(extract_text_from_parts(&parts).as_deref(), Some("hello"));
    }

    #[test]
    fn extract_text_nested_content_used_when_no_text() {
        let parts = json!([{ "text": { "content": "from-content" } }]);
        assert_eq!(
            extract_text_from_parts(&parts).as_deref(),
            Some("from-content")
        );
    }

    #[test]
    fn extract_text_blank_nested_gives_none() {
        let parts = json!([{ "text": { "text": "", "content": "  " } }]);
        assert_eq!(extract_text_from_parts(&parts), None);
    }

    #[test]
    fn extract_text_joins_parts_with_newline() {
        let parts = json!([{ "text": "a" }, { "text": "b" }]);
        assert_eq!(extract_text_from_parts(&parts).as_deref(), Some("a\nb"));
    }

    #[test]
    fn string_or_default_value_forms_and_fallbacks() {
        assert_eq!(string_or_default(None, "d"), "d");
        assert_eq!(string_or_default(Some(&Value::Null), "d"), "d");
        assert_eq!(string_or_default(Some(&serde_json::json!("hi")), "d"), "hi");
        assert_eq!(string_or_default(Some(&serde_json::json!("  ")), "d"), "d");
        assert_eq!(string_or_default(Some(&serde_json::json!(42)), "d"), "42");
    }

    #[test]
    fn string_list_items_and_guards() {
        assert!(string_list(None).is_empty());
        assert!(string_list(Some(&serde_json::json!("not-a-list"))).is_empty());
        let list = string_list(Some(&serde_json::json!(["a", 2, null, true])));
        assert_eq!(
            list,
            vec!["a".to_string(), "2".to_string(), "true".to_string()]
        );
    }
}
