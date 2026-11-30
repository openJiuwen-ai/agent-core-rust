//! Custom types — the port of
//! `openjiuwen/core/memory/graph/extraction/custom_types.py`.
//!
//! One alias: `JSONLike = Union[dict[str, Any], list[Any]]` (`:11`), the shape
//! a parsed LLM answer may take. `serde_json::Value` is that union and more
//! besides, which is why nothing in the port names the alias — the places that
//! would have used it ([`super::parse_response`]'s candidates, the assembled
//! prompt kwargs) already carry a [`Value`].

use serde_json::Value;

/// Python `JSONLike` (`custom_types.py:11`) — a JSON object or array.
pub type JsonLike = Value;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_like_holds_objects_and_arrays() {
        // custom_types.py:11 — `Union[dict[str, Any], list[Any]]`.
        let object: JsonLike = json!({"a": 1});
        let array: JsonLike = json!([1, 2]);
        assert!(object.is_object());
        assert!(array.is_array());
    }
}
