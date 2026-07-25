//! JSON and Text response parsers.
//!
//! Mirrors Java `JsonResponseParser` + `TextResponseParser`. Both extend the
//! `BaseResponseParser` trait and reuse its charset-aware `decode_bytes`
//! helper for the actual byte->string conversion.

use std::collections::HashMap;

use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::tool::service_api::parser::traits::BaseResponseParser;

/// JSON content-type set mirroring Java's `JSON_CONTENT_TYPES`. Membership
/// checks use lower-case exact match (Java's `Set.contains` was on the raw
/// header value; the registry lowercases headers before lookup, so this is
/// consistent).
const JSON_CONTENT_TYPES: &[&str] = &[
    "application/json",
    "text/json",
    "text/x-json",
    "application/javascript",
];

/// JSON response parser — mirrors Java `JsonResponseParser`.
///
/// Java delegates to Jackson's `ObjectMapper.readTree`; Rust uses
/// `serde_json::from_slice`. Java splits arrays vs objects (returning List
/// or Map); `serde_json::Value` already distinguishes `Value::Array` vs
/// `Value::Object`, so no extra branching is needed beyond a successful parse.
pub struct JsonResponseParser;

impl JsonResponseParser {
    pub fn new() -> Self {
        JsonResponseParser
    }
}

impl Default for JsonResponseParser {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseResponseParser for JsonResponseParser {
    fn can_parse(
        &self,
        content_type: &str,
        status_code: i32,
        headers: Option<&HashMap<String, String>>,
    ) -> bool {
        // Treat null content-type as empty (Java coerced null -> "").
        let ct = content_type.trim().to_ascii_lowercase();
        if JSON_CONTENT_TYPES.iter().any(|t| *t == ct) {
            return true;
        }
        if ct.contains("application/json") || ct.contains("text/json") {
            return true;
        }
        // Empty content-type + HTTP 200 + Accept header mentioning json
        // fallback (mirrors Java exactly).
        if ct.is_empty() && status_code == 200 {
            if let Some(h) = headers {
                let accept = h
                    .get("accept")
                    .or_else(|| h.get("Accept"))
                    .map(|v| v.to_ascii_lowercase())
                    .unwrap_or_default();
                if accept.contains("application/json") || accept.contains("json") {
                    return true;
                }
            }
        }
        false
    }

    fn parse(&self, data: &[u8], content_type: &str) -> Result<Value, BaseError> {
        if data.is_empty() {
            // Java returned `Map.of()` (empty object); emit empty JSON object.
            return Ok(Value::Object(serde_json::Map::new()));
        }
        let decoded = self.decode_bytes(data, content_type);
        serde_json::from_slice(decoded.as_bytes()).map_err(|e| {
            build_error(
                StatusCode::ToolRestfulApiResponseProcessError,
                format!("JSON parsing failed: {}", e),
            )
        })
    }
}

/// Text content-type set mirroring Java's `TEXT_CONTENT_TYPES`.
const TEXT_CONTENT_TYPES: &[&str] = &[
    "text/plain",
    "text/html",
    "text/xml",
    "text/css",
    "text/javascript",
    "text/csv",
    "application/xml",
    "application/xhtml+xml",
    "application/javascript",
    "application/x-www-form-urlencoded",
];

/// Text response parser — mirrors Java `TextResponseParser`.
///
/// Returns the decoded body as `Value::String`.
pub struct TextResponseParser;

impl TextResponseParser {
    pub fn new() -> Self {
        TextResponseParser
    }
}

impl Default for TextResponseParser {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseResponseParser for TextResponseParser {
    fn can_parse(
        &self,
        content_type: &str,
        status_code: i32,
        headers: Option<&HashMap<String, String>>,
    ) -> bool {
        let ct = content_type.trim().to_ascii_lowercase();
        if TEXT_CONTENT_TYPES.iter().any(|t| *t == ct) {
            return true;
        }
        if ct.starts_with("text/") {
            return true;
        }
        // XML-ish but not JSON (mirrors Java's `xml && !json` guard).
        if ct.contains("xml") && !ct.contains("json") {
            return true;
        }
        if ct.is_empty() && status_code == 200 {
            if let Some(h) = headers {
                let accept = h
                    .get("accept")
                    .or_else(|| h.get("Accept"))
                    .map(|v| v.to_ascii_lowercase())
                    .unwrap_or_default();
                if accept.contains("text/") || accept.contains("html") || accept.contains("xml") {
                    return true;
                }
            }
        }
        false
    }

    fn parse(&self, data: &[u8], content_type: &str) -> Result<Value, BaseError> {
        if data.is_empty() {
            // Java returned "" for empty input.
            return Ok(Value::String(String::new()));
        }
        Ok(Value::String(self.decode_bytes(data, content_type)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_can_parse_exact_content_types() {
        let p = JsonResponseParser::new();
        for ct in [
            "application/json",
            "text/json",
            "text/x-json",
            "application/javascript",
        ] {
            assert!(p.can_parse(ct, 200, None), "should match {}", ct);
        }
    }

    #[test]
    fn json_can_parse_content_type_with_params() {
        let p = JsonResponseParser::new();
        assert!(p.can_parse("application/json; charset=utf-8", 200, None));
        assert!(p.can_parse("text/json; charset=iso-8859-1", 200, None));
    }

    #[test]
    fn json_can_parse_empty_with_accept_header() {
        let p = JsonResponseParser::new();
        let mut h = HashMap::new();
        h.insert("Accept".to_string(), "application/json".to_string());
        assert!(p.can_parse("", 200, Some(&h)));
        // Status != 200 -> no fallback.
        assert!(!p.can_parse("", 404, Some(&h)));
        // No Accept header -> no match.
        assert!(!p.can_parse("", 200, None));
    }

    #[test]
    fn json_does_not_match_text() {
        let p = JsonResponseParser::new();
        assert!(!p.can_parse("text/plain", 200, None));
        assert!(!p.can_parse("application/xml", 200, None));
    }

    #[test]
    fn json_parse_object() {
        let p = JsonResponseParser::new();
        let body = br#"{"name":"alice","age":30}"#;
        let v = p.parse(body, "application/json").unwrap();
        match v {
            Value::Object(map) => {
                assert_eq!(map["name"], "alice");
                assert_eq!(map["age"], 30);
            }
            _ => panic!("expected object, got {:?}", v),
        }
    }

    #[test]
    fn json_parse_array() {
        let p = JsonResponseParser::new();
        let body = br#"[1,2,3]"#;
        let v = p.parse(body, "application/json").unwrap();
        match v {
            Value::Array(arr) => assert_eq!(arr.len(), 3),
            _ => panic!("expected array, got {:?}", v),
        }
    }

    #[test]
    fn json_parse_empty_returns_empty_object() {
        let p = JsonResponseParser::new();
        let v = p.parse(&[], "application/json").unwrap();
        assert!(v.is_object());
        assert!(v.as_object().unwrap().is_empty());
    }

    #[test]
    fn json_parse_invalid_errors() {
        let p = JsonResponseParser::new();
        let res = p.parse(b"{not json", "application/json");
        assert!(res.is_err());
        let err = res.unwrap_err();
        assert_eq!(err.status(), StatusCode::ToolRestfulApiResponseProcessError);
    }

    #[test]
    fn text_can_parse_exact_content_types() {
        let p = TextResponseParser::new();
        for ct in [
            "text/plain",
            "text/html",
            "text/xml",
            "application/xml",
            "application/xhtml+xml",
            "application/x-www-form-urlencoded",
        ] {
            assert!(p.can_parse(ct, 200, None), "should match {}", ct);
        }
    }

    #[test]
    fn text_can_parse_unknown_text_subtype() {
        let p = TextResponseParser::new();
        assert!(p.can_parse("text/markdown", 200, None));
        assert!(p.can_parse("text/whatever", 200, None));
    }

    #[test]
    fn text_can_parse_xml_with_params() {
        let p = TextResponseParser::new();
        assert!(p.can_parse("application/xml; charset=utf-8", 200, None));
        assert!(p.can_parse("application/atom+xml", 200, None));
        // XML + JSON together -> not a text parser match.
        assert!(!p.can_parse("application/json+xml", 200, None));
    }

    #[test]
    fn text_matches_application_json_only_via_xml_guard() {
        // `application/json` contains neither "xml" nor a text/ prefix and is
        // not in the TEXT_CONTENT_TYPES set -> TextResponseParser declines.
        // (Note: `text/json` *does* start with "text/" and so matches the
        //  text/ prefix rule — same as Java — but JSON parser is registered
        //  first in ParserRegistry, so it wins in dispatch.)
        let p = TextResponseParser::new();
        assert!(!p.can_parse("application/json", 200, None));
    }

    #[test]
    fn text_parse_utf8() {
        let p = TextResponseParser::new();
        let body = "héllo, 世界".as_bytes();
        let v = p.parse(body, "text/plain; charset=utf-8").unwrap();
        assert_eq!(v, Value::String("héllo, 世界".to_string()));
    }

    #[test]
    fn text_parse_empty_returns_empty_string() {
        let p = TextResponseParser::new();
        let v = p.parse(&[], "text/plain").unwrap();
        assert_eq!(v, Value::String(String::new()));
    }
}
