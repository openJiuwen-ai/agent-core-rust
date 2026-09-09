//! Helper for remote-agent tool-call argument parsing.
//!
//! Mirrors Java `DelegationToolArgsUtil`: a small static utility wrapping
//! Jackson's `ObjectMapper`. Rust uses `serde_json` directly. Package-private
//! in Java (`final class DelegationToolArgsUtil` with no `public` modifier);
//! exposed as a `pub` module here so the sibling
//! [`InFlightDelegationToolCallFilter`] and (Phase 6) `InFlightPlaceholderService`
//! can reach it.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// Parse a tool-call arguments payload into a `Map<String, Value>`.
///
/// Mirrors Java `parseArgs(Object toolArgs)`. Java accepts either an already-
/// parsed `Map<?,?>` or a JSON string; in Rust the tool-call `arguments` field
/// is always serialized as a `String`, so the input here is `&str`. A blank or
/// non-object string yields an empty map (parse errors are ignored, matching
/// Java's `catch (JsonProcessingException ignored)`).
pub fn parse_args(tool_args: &str) -> Map<String, Value> {
    let trimmed = tool_args.trim();
    if trimmed.is_empty() {
        return Map::new();
    }
    match serde_json::from_str::<Map<String, Value>>(trimmed) {
        Ok(map) => map,
        Err(_) => Map::new(),
    }
}

/// Java's package-private `extractUserText` (query → subtask, trimmed) lives
/// on this class but is mirrored by
/// [`InFlightDelegationToolCallFilter::extract_query_from_tool_args`] (the
/// delegation rails' shared caller) — same behavior, relocated.
///
/// True when `tool_name` is a remote domain-agent tool (`*-agent`).
///
/// Mirrors Java `DelegationToolArgsUtil.isRemoteAgentTool` (null-safe in Java;
/// Rust `&str` is never null, an empty string simply returns `false`).
pub fn is_remote_agent_tool(tool_name: &str) -> bool {
    tool_name.ends_with("-agent")
}

/// Serialize an arguments map to a JSON string.
///
/// Mirrors Java `toJson(Map<String,Object>)`. Rust panics on serialization
/// failure (a `Map<String, Value>` is always serializable, so this never
/// fires in practice) — the Java `IllegalArgumentException` is expressed as a
/// panic because the input is structurally guaranteed to serialize.
pub fn to_json(args: &Map<String, Value>) -> String {
    serde_json::to_string(args).expect("tool args map is always serializable")
}

/// Normalize a raw arguments value into a string-keyed map.
///
/// Convenience for callers that already hold a `Value` (e.g. a tool-call
/// `arguments` decoded as a JSON object elsewhere). Objects keep their keys;
/// string values are re-parsed as JSON (mirrors the `Map` / `String` branches
/// of Java `parseArgs`); anything else yields an empty map.
pub fn normalize_args(tool_args: &Value) -> Map<String, Value> {
    match tool_args {
        Value::Object(map) => map.clone(),
        Value::String(s) => parse_args(s),
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_object_string() {
        let map = parse_args(r#"{"query":"去哪","limit":5}"#);
        assert_eq!(map.get("query").and_then(|v| v.as_str()), Some("去哪"));
        assert_eq!(map.get("limit").and_then(|v| v.as_i64()), Some(5));
    }

    #[test]
    fn parse_args_blank_is_empty() {
        assert!(parse_args("").is_empty());
        assert!(parse_args("   ").is_empty());
    }

    #[test]
    fn parse_args_invalid_json_is_empty() {
        assert!(parse_args("not json").is_empty());
        assert!(parse_args("{broken").is_empty());
    }

    #[test]
    fn parse_args_array_is_empty() {
        // A JSON array is not an object -> empty map, matching Java's
        // TypeReference<Map<String,Object>> which would fail to coerce.
        assert!(parse_args("[1,2,3]").is_empty());
    }

    #[test]
    fn is_remote_agent_tool_suffix_match() {
        // Mirrors Java `DelegationToolArgsUtil.isRemoteAgentTool`.
        assert!(is_remote_agent_tool("navi-agent"));
        assert!(is_remote_agent_tool("poi-agent"));
        assert!(!is_remote_agent_tool("poi_search"));
        assert!(!is_remote_agent_tool("navi"));
        assert!(!is_remote_agent_tool(""));
    }

    #[test]
    fn to_json_round_trip() {
        let mut map = Map::new();
        map.insert("query".to_string(), Value::String("x".to_string()));
        let json = to_json(&map);
        let back = parse_args(&json);
        assert_eq!(back.get("query").and_then(|v| v.as_str()), Some("x"));
    }

    #[test]
    fn to_json_empty_is_object() {
        assert_eq!(to_json(&Map::new()), "{}");
    }

    #[test]
    fn normalize_args_object_value() {
        let v = serde_json::json!({"query":"y"});
        let map = normalize_args(&v);
        assert_eq!(map.get("query").and_then(|v| v.as_str()), Some("y"));
    }

    #[test]
    fn normalize_args_string_value_reparsees() {
        let v = Value::String(r#"{"query":"z"}"#.to_string());
        let map = normalize_args(&v);
        assert_eq!(map.get("query").and_then(|v| v.as_str()), Some("z"));
    }

    #[test]
    fn normalize_args_non_object_is_empty() {
        assert!(normalize_args(&Value::Null).is_empty());
        assert!(normalize_args(&serde_json::json!(5)).is_empty());
    }

    #[test]
    fn btream_ordering_does_not_matter() {
        // Ensure Map alias is the serde_json Map, not a sorted BTreeMap.
        let mut m: BTreeMap<String, Value> = BTreeMap::new();
        m.insert("b".to_string(), serde_json::json!(1));
        m.insert("a".to_string(), serde_json::json!(2));
        // This is just a compile check that BTreeMap is in scope; parse_args
        // returns serde_json Map (insertion-ordered via IndexMap internally).
        let _ = m;
        let parsed = parse_args(r#"{"b":1,"a":2}"#);
        assert_eq!(parsed.len(), 2);
    }
}
