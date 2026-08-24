//! Parser/decompressor registry (singleton).
//!
//! Mirrors Java `ParserRegistry` (singleton via double-checked locking). Rust
//! uses `OnceLock` for the singleton and interior mutability (`RwLock`) so
//! that `register*` calls are safe from any thread after the singleton is
//! initialized. `parse()` decompresses (if needed) then dispatches to the
//! first matching parser — same ordering and fallback semantics as Java.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::foundation::tool::service_api::parser::decompressor::{
    DeflateDecompressor, GzipDecompressor,
};
use crate::foundation::tool::service_api::parser::json_text::{
    JsonResponseParser, TextResponseParser,
};
use crate::foundation::tool::service_api::parser::traits::{
    BaseResponseDecompressor, BaseResponseParser,
};

/// Registry inner state. Parsers are held as `Box<dyn>` so concrete types can
/// be registered without the caller naming a generic parameter; decompressors
/// are keyed by lower-cased Content-Encoding token.
struct RegistryInner {
    parsers: Vec<Box<dyn BaseResponseParser>>,
    decompressors: HashMap<String, Box<dyn BaseResponseDecompressor>>,
}

impl RegistryInner {
    fn new() -> Self {
        let mut inner = RegistryInner {
            parsers: Vec::new(),
            decompressors: HashMap::new(),
        };
        inner.register_default_components();
        inner
    }

    fn register_default_components(&mut self) {
        // Order matters — first matching parser wins. JSON before Text so
        // `application/json` doesn't accidentally hit the text/xml fallback.
        self.parsers.push(Box::new(JsonResponseParser::new()));
        self.parsers.push(Box::new(TextResponseParser::new()));
        self.decompressors
            .insert("gzip".to_string(), Box::new(GzipDecompressor::new()));
        self.decompressors
            .insert("deflate".to_string(), Box::new(DeflateDecompressor::new()));
    }
}

/// Process-wide singleton registry. Mirrors Java's `ParserRegistry` class
/// (single instance, accessor `getInstance()`).
pub struct ParserRegistry {
    inner: RwLock<RegistryInner>,
}

impl ParserRegistry {
    /// Get the singleton instance. First call constructs the registry with
    /// default components (JSON/Text parsers + gzip/deflate decompressors)
    /// registered. Subsequent calls return the same instance.
    pub fn instance() -> &'static ParserRegistry {
        static INSTANCE: OnceLock<ParserRegistry> = OnceLock::new();
        INSTANCE.get_or_init(|| ParserRegistry {
            inner: RwLock::new(RegistryInner::new()),
        })
    }

    /// Register an additional response parser (appended to the end of the
    /// ordered list). Mirrors Java `register(BaseResponseParser)`.
    pub fn register(&self, parser: Box<dyn BaseResponseParser>) {
        let mut inner = self.inner.write().unwrap();
        inner.parsers.push(parser);
    }

    /// Register a decompressor for the given Content-Encoding token. The
    /// token is lower-cased before storage (mirrors Java).
    pub fn register_decompressor(
        &self,
        encoding: &str,
        decompressor: Box<dyn BaseResponseDecompressor>,
    ) {
        let mut inner = self.inner.write().unwrap();
        inner
            .decompressors
            .insert(encoding.to_ascii_lowercase(), decompressor);
    }

    /// Parse the HTTP response: decompress (if needed) then delegate to the
    /// first parser whose `can_parse` matches the Content-Type.
    ///
    /// Mirrors Java `parse(responseHeaders, responseData, statusCode)`.
    /// Header keys are case-insensitive — this method normalizes to
    /// lower-case keys before lookup, matching Java's `LinkedHashMap`
    /// rebuild.
    pub fn parse(
        &self,
        response_headers: &HashMap<String, String>,
        response_data: &[u8],
        status_code: i32,
    ) -> Result<Value, BaseError> {
        // Normalize header keys to lower-case so HTTP case-insensitive
        // lookups behave the same as Java's lower-cased LinkedHashMap.
        let lower_headers: HashMap<String, String> = response_headers
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
            .collect();

        let content_type = lower_headers
            .get("content-type")
            .map(|s| s.as_str())
            .unwrap_or("text/plain");
        let content_encoding = lower_headers
            .get("content-encoding")
            .map(|s| s.as_str())
            .unwrap_or("");

        // 1. Decompression pass — if content-encoding is set, apply each
        // declared encoding in order (comma-separated, mirroring Java).
        let mut data: Vec<u8> = response_data.to_vec();
        if !content_encoding.is_empty() && !data.is_empty() {
            data = self.apply_decompression(&data, content_encoding);
        }

        // 2. Parser dispatch — first matching can_parse wins. The raw
        // (non-normalized) header map is passed to can_parse so parsers
        // that inspect case-varying keys (Accept) still see them; JSON/Text
        // parsers normalize internally.
        let inner = self.inner.read().unwrap();
        for parser in inner.parsers.iter() {
            if parser.can_parse(content_type, status_code, Some(response_headers)) {
                return parser.parse(&data, content_type);
            }
        }

        Err(build_error(
            StatusCode::ToolRestfulApiResponseProcessError,
            format!(
                "No response parser found for content-type: {}",
                content_type
            ),
        ))
    }

    fn apply_decompression(&self, data: &[u8], content_encoding: &str) -> Vec<u8> {
        let inner = self.inner.read().unwrap();
        let mut current: Vec<u8> = data.to_vec();
        // Split on ',' and process each declared encoding in order. Java
        // silently stops on first decompression failure (break).
        for encoding in content_encoding.split(',') {
            let enc = encoding.trim().to_ascii_lowercase();
            if let Some(decompressor) = inner.decompressors.get(&enc) {
                if decompressor.can_decompress(&enc) {
                    match decompressor.decompress(&current) {
                        Ok(out) => current = out,
                        Err(_e) => {
                            // Mirrors Java: log + break out of the loop so
                            // subsequent encodings are not applied to a
                            // partially-decompressed buffer.
                            log::error!("Decompression failed ({}): {}", enc, _e);
                            break;
                        }
                    }
                }
            }
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut e = GzEncoder::new(Vec::new(), Compression::default());
        e.write_all(bytes).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn instance_is_singleton() {
        let a = ParserRegistry::instance() as *const _;
        let b = ParserRegistry::instance() as *const _;
        assert_eq!(a as usize, b as usize);
    }

    #[test]
    fn parse_json_object_direct() {
        let reg = ParserRegistry::instance();
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        let body = br#"{"k":"v","n":42}"#;
        let v = reg.parse(&headers, body, 200).unwrap();
        match v {
            Value::Object(map) => {
                assert_eq!(map["k"], "v");
                assert_eq!(map["n"], 42);
            }
            _ => panic!("expected object, got {:?}", v),
        }
    }

    #[test]
    fn parse_json_array_direct() {
        let reg = ParserRegistry::instance();
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        let body = br#"[1,2,3]"#;
        let v = reg.parse(&headers, body, 200).unwrap();
        match v {
            Value::Array(arr) => assert_eq!(arr.len(), 3),
            _ => panic!("expected array, got {:?}", v),
        }
    }

    #[test]
    fn parse_text_plain() {
        let reg = ParserRegistry::instance();
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "text/plain".to_string());
        let body = b"hello world";
        let v = reg.parse(&headers, body, 200).unwrap();
        assert_eq!(v, Value::String("hello world".to_string()));
    }

    #[test]
    fn parse_default_content_type_is_text_plain() {
        // No Content-Type header -> default to text/plain (mirrors Java).
        let reg = ParserRegistry::instance();
        let headers = HashMap::new();
        let body = b"fallback";
        let v = reg.parse(&headers, body, 200).unwrap();
        assert_eq!(v, Value::String("fallback".to_string()));
    }

    #[test]
    fn parse_case_insensitive_headers() {
        let reg = ParserRegistry::instance();
        let mut headers = HashMap::new();
        // Mixed-case header keys must still route to the JSON parser.
        headers.insert("cOnTeNt-TyPe".to_string(), "application/json".to_string());
        let body = br#"{"ok":true}"#;
        let v = reg.parse(&headers, body, 200).unwrap();
        assert_eq!(v["ok"], true);
    }

    #[test]
    fn parse_gzipped_json_end_to_end() {
        // Full registry link: Content-Encoding=gzip -> decompress -> JSON parser.
        let reg = ParserRegistry::instance();
        let original = br#"{"msg":"gzipped"}"#;
        let compressed = gzip(original);
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        headers.insert("Content-Encoding".to_string(), "gzip".to_string());
        let v = reg.parse(&headers, &compressed, 200).unwrap();
        assert_eq!(v["msg"], "gzipped");
    }

    #[test]
    fn parse_unknown_content_type_errors() {
        let reg = ParserRegistry::instance();
        let mut headers = HashMap::new();
        headers.insert(
            "Content-Type".to_string(),
            "application/octet-stream".to_string(),
        );
        let res = reg.parse(&headers, b"binary", 200);
        assert!(res.is_err());
        let err = res.unwrap_err();
        assert_eq!(err.status(), StatusCode::ToolRestfulApiResponseProcessError);
    }

    #[test]
    fn parse_empty_body_json_returns_empty_object() {
        let reg = ParserRegistry::instance();
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        let v = reg.parse(&headers, &[], 200).unwrap();
        assert!(v.is_object());
        assert!(v.as_object().unwrap().is_empty());
    }
}
