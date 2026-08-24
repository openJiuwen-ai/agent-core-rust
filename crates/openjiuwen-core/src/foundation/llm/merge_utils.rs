//! Streaming-merge helpers (mirrors java `MergeUtils`).
//!
//! Java exposes three entry points: `mergeParserContent`, `mergeMaps`, and
//! `mergeObjects` (JavaBeans-introspection field-by-field merge). The rust
//! port implements the first two; `mergeObjects` relies on java reflection
//! over POJO getters/setters and has no idiomatic rust equivalent — callers
//! that need per-field merge on a typed struct implement `merge` directly on
//! the chunk type (see [`crate::foundation::llm::message_chunk`]).
//!
//! The merge contract matches the java doc:
//! - `right` is `Null` → return `left`
//! - `left` is `Null` → return `right`
//! - both `String` → concatenate
//! - both `Array` → concatenate
//! - both `Object` → recursive [`merge_maps`]
//! - otherwise → `right` wins (keep latest)

/// Intelligently merge two `parser_content` JSON values.
///
/// Mirrors java `MergeUtils.mergeParserContent(Object, Object)`. See the
/// [module docs](self) for the merge contract.
pub fn merge_parser_content(
    left: &serde_json::Value,
    right: &serde_json::Value,
) -> serde_json::Value {
    // right is Null → keep left
    if right.is_null() {
        return left.clone();
    }
    // left is Null → keep right
    if left.is_null() {
        return right.clone();
    }

    // String concatenation
    if let (serde_json::Value::String(ls), serde_json::Value::String(rs)) = (left, right) {
        return serde_json::Value::String(format!("{}{}", ls, rs));
    }

    // Array concatenation
    if let (serde_json::Value::Array(la), serde_json::Value::Array(ra)) = (left, right) {
        let mut merged = Vec::with_capacity(la.len() + ra.len());
        merged.extend(la.iter().cloned());
        merged.extend(ra.iter().cloned());
        return serde_json::Value::Array(merged);
    }

    // Object recursive merge
    if let (serde_json::Value::Object(lm), serde_json::Value::Object(rm)) = (left, right) {
        return merge_maps(lm, rm);
    }

    // Otherwise keep the latest value
    right.clone()
}

/// Recursively merge two JSON maps.
///
/// Mirrors java `MergeUtils.mergeMaps(Map<String,Object>, Map<String,Object>)`.
/// For each key in `right`:
/// - if absent in `left` → `right_val` wins;
/// - if present in `left` → recursively [`merge_parser_content`] on the pair
///   (string concat / array concat / nested map merge / else right wins).
///
/// Returns a new `serde_json::Value::Object` (does not mutate the inputs).
pub fn merge_maps(
    left: &serde_json::Map<String, serde_json::Value>,
    right: &serde_json::Map<String, serde_json::Value>,
) -> serde_json::Value {
    // Start with a clone of left (java: `new LinkedHashMap<>(left)`).
    let mut result = left.clone();

    for (key, right_val) in right {
        if let Some(left_val) = result.get(key) {
            // Recursively merge per type rules.
            let merged = merge_parser_content(left_val, right_val);
            result.insert(key.clone(), merged);
        } else {
            // right wins for new keys.
            result.insert(key.clone(), right_val.clone());
        }
    }

    serde_json::Value::Object(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn string_concat() {
        let left = json!("abc");
        let right = json!("def");
        assert_eq!(merge_parser_content(&left, &right), json!("abcdef"));
    }

    #[test]
    fn array_concat() {
        let left = json!([1, 2]);
        let right = json!([3, 4]);
        assert_eq!(merge_parser_content(&left, &right), json!([1, 2, 3, 4]));
    }

    #[test]
    fn object_recursive_merge() {
        let left = json!({"a": "x", "b": {"n": "1"}});
        let right = json!({"b": {"n": "2"}, "c": "y"});
        // nested "b" -> merge_maps -> "n" string concat "1" + "2" = "12"
        assert_eq!(
            merge_parser_content(&left, &right),
            json!({"a": "x", "b": {"n": "12"}, "c": "y"})
        );
    }

    #[test]
    fn right_null_returns_left() {
        let left = json!({"a": 1});
        let right = serde_json::Value::Null;
        assert_eq!(merge_parser_content(&left, &right), left);
    }

    #[test]
    fn left_null_returns_right() {
        let left = serde_json::Value::Null;
        let right = json!({"a": 1});
        assert_eq!(merge_parser_content(&left, &right), right);
    }

    #[test]
    fn mixed_types_right_wins() {
        // String + Number -> right wins
        let left = json!("s");
        let right = json!(42);
        assert_eq!(merge_parser_content(&left, &right), json!(42));
        // Number + Bool -> right wins
        let left = json!(42);
        let right = json!(true);
        assert_eq!(merge_parser_content(&left, &right), json!(true));
    }

    #[test]
    fn merge_maps_empty_maps() {
        let empty = serde_json::Map::new();
        let left = serde_json::Map::new();
        // both empty -> {}
        assert_eq!(merge_maps(&left, &empty), json!({}));
        // right non-empty, left empty -> right wins
        let mut right = serde_json::Map::new();
        right.insert("k".to_string(), json!("v"));
        assert_eq!(merge_maps(&left, &right), json!({"k": "v"}));
    }

    #[test]
    fn merge_maps_nested_object_merge() {
        // left.b and right.b are both objects -> recursive merge: "n" string concat.
        let left: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(r#"{"a":"x","b":{"n":"1","keep":"L"}}"#).unwrap();
        let right: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(r#"{"b":{"n":"2","new":"R"}}"#).unwrap();
        let merged = merge_maps(&left, &right);
        assert_eq!(merged, json!({"a":"x","b":{"n":"12","keep":"L","new":"R"}}));
    }

    #[test]
    fn merge_maps_key_not_in_left_right_wins() {
        let left: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(r#"{"a":1}"#).unwrap();
        let right: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(r#"{"b":2}"#).unwrap();
        let merged = merge_maps(&left, &right);
        // key "b" not in left -> right_val wins.
        assert_eq!(merged, json!({"a":1,"b":2}));
    }

    #[test]
    fn merge_parser_content_arrays_within_objects_concat() {
        // nested arrays concat (not right-wins) inside object merge.
        let left = json!({"items": [1]});
        let right = json!({"items": [2, 3]});
        assert_eq!(
            merge_parser_content(&left, &right),
            json!({"items": [1, 2, 3]})
        );
    }
}
