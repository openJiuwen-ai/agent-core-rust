//! Utilities for extracting user query text from controller input events.
//! Mirrors Java `MatcherQueryUtils`.
//!
//! Java `extractQuery(Event)` polymorphically checks `instanceof InputEvent`;
//! Rust's `InputEvent` is a distinct struct (not an `Event` subtype), so the
//! entry point takes `&InputEvent` directly - matching how every Java caller
//! already holds an `InputEvent`.

use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::data_frame::DataFrame;
use crate::controller::schema::event::InputEvent;

pub struct MatcherQueryUtils {
    _private: (),
}

impl MatcherQueryUtils {
    /// Mirror Java `extractQuery`. Returns the single user query string, or an
    /// error when inputs contain files, multiple text frames, or no query.
    pub fn extract_query(input_event: &InputEvent) -> Result<String, BaseError> {
        let mut texts: Vec<String> = Vec::new();
        let mut has_files = false;
        let mut has_jsons = false;
        for frame in &input_event.input_data {
            match frame {
                DataFrame::Text { text } => texts.push(text.clone()),
                DataFrame::File { .. } => has_files = true,
                DataFrame::Json { .. } => has_jsons = true,
            }
        }
        if has_files {
            return Err(build_error(
                StatusCode::AgentControllerRuntimeError,
                "Inputs with files are not supported for matcher routing.",
            ));
        }
        if !texts.is_empty() {
            if texts.len() > 1 {
                return Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "Multiple text inputs are not supported for matcher routing.",
                ));
            }
            return Ok(texts.remove(0));
        }
        if has_jsons {
            return extract_query_from_json(&input_event.input_data);
        }
        Err(build_error(
            StatusCode::AgentControllerRuntimeError,
            "No text input found for matcher routing.",
        ))
    }
}

fn extract_query_from_json(frames: &[DataFrame]) -> Result<String, BaseError> {
    let mut query: Option<String> = None;
    for frame in frames {
        let DataFrame::Json { data } = frame else {
            continue;
        };
        let Some(obj) = data.as_object() else {
            continue;
        };
        let candidate = first_non_blank(&[obj.get("query"), obj.get("message"), obj.get("text")]);
        let Some(candidate) = candidate else {
            continue;
        };
        if let Some(existing) = &query {
            if existing != &candidate {
                return Err(build_error(
                    StatusCode::AgentControllerRuntimeError,
                    "Multiple text inputs are not supported for matcher routing.",
                ));
            }
        }
        query = Some(candidate);
    }
    match query {
        Some(q) if !q.trim().is_empty() => Ok(q),
        _ => Err(build_error(
            StatusCode::AgentControllerRuntimeError,
            "No query field found in json input for matcher routing.",
        )),
    }
}

/// Mirror Java `firstNonBlankString`: `String.valueOf` per candidate, skip
/// null/blank. For non-string JSON values, Rust uses `Value::to_string()` (the
/// closest analogue to `String.valueOf`). A JSON null maps to Java's map
/// `get(...) == null` and is skipped — it must NOT become the literal
/// string `"null"`.
fn first_non_blank(candidates: &[Option<&Value>]) -> Option<String> {
    for candidate in candidates.iter().flatten() {
        let text = match candidate {
            Value::String(s) => s.clone(),
            Value::Null => continue,
            other => other.to_string(),
        };
        if !text.trim().is_empty() {
            return Some(text);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::schema::event::{Event, EventType};
    use serde_json::json;

    fn input_text(s: &str) -> InputEvent {
        InputEvent::from_text(s)
    }

    fn input_json(value: serde_json::Value) -> InputEvent {
        InputEvent {
            base: Event::new(EventType::Input),
            input_data: vec![DataFrame::json(value)],
        }
    }

    #[test]
    fn extract_from_text() {
        assert_eq!(
            MatcherQueryUtils::extract_query(&input_text("hello")).unwrap(),
            "hello"
        );
    }

    #[test]
    fn extract_from_json_query_field() {
        let e = input_json(json!({"query": "hi"}));
        assert_eq!(MatcherQueryUtils::extract_query(&e).unwrap(), "hi");
    }

    #[test]
    fn extract_from_json_message_field() {
        let e = input_json(json!({"message": "yo"}));
        assert_eq!(MatcherQueryUtils::extract_query(&e).unwrap(), "yo");
    }

    #[test]
    fn file_input_rejected() {
        let mut e = input_text("x");
        e.input_data.push(DataFrame::file("a.txt", "text/plain"));
        assert!(MatcherQueryUtils::extract_query(&e).is_err());
    }

    #[test]
    fn multiple_text_rejected() {
        let mut e = input_text("a");
        e.input_data.push(DataFrame::text("b"));
        assert!(MatcherQueryUtils::extract_query(&e).is_err());
    }

    #[test]
    fn no_input_rejected() {
        let e = InputEvent {
            base: Event::new(EventType::Input),
            input_data: vec![],
        };
        assert!(MatcherQueryUtils::extract_query(&e).is_err());
    }

    #[test]
    fn json_without_query_rejected() {
        let e = input_json(json!({"foo": "bar"}));
        assert!(MatcherQueryUtils::extract_query(&e).is_err());
    }

    #[test]
    fn json_null_query_falls_through_like_java() {
        // Java `data.get("query")` returns null for an explicit JSON null and
        // `firstNonBlankString` skips it — "null" must not become the query.
        let e = input_json(json!({"query": null, "message": "hi"}));
        assert_eq!(MatcherQueryUtils::extract_query(&e).unwrap(), "hi");
        let e = input_json(json!({"query": null, "message": null, "text": "yo"}));
        assert_eq!(MatcherQueryUtils::extract_query(&e).unwrap(), "yo");
    }
}
