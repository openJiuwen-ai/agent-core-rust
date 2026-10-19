//! Base traits for response parsers and decompressors.
//!
//! Mirrors Java `BaseResponseParser` + `BaseResponseDecompressor`. Java uses
//! abstract classes with protected helpers; Rust uses traits with default
//! method bodies. `decode_bytes` and `extract_charset_from_content_type` are
//! provided here as default implementations so concrete parsers (JSON/Text)
//! share the same charset-aware decoding path.

use std::collections::HashMap;

use serde_json::Value;

use crate::common::exception::BaseError;

/// Response parser — mirrors Java `BaseResponseParser`.
///
/// Java's `parse` returns `Object` (Map or List for JSON, String for text);
/// Rust returns `serde_json::Value` which is the framework's common dynamic
/// type (`Value::Object` / `Value::Array` / `Value::String`).
pub trait BaseResponseParser: Send + Sync {
    /// True if this parser can handle the response.
    ///
    /// Mirrors Java `canParse(contentType, statusCode, headers)`. `headers`
    /// keys are case-insensitive in HTTP; callers should normalize before
    /// lookup (the registry does this).
    fn can_parse(
        &self,
        content_type: &str,
        status_code: i32,
        headers: Option<&HashMap<String, String>>,
    ) -> bool;

    /// Parse the response bytes into a Value.
    ///
    /// Mirrors Java `parse(responseData, contentType)`. Empty input yields
    /// `Value::Null` (Java returned `Map.of()` / `""`; the framework collapses
    /// both to a null sentinel and consumers re-coerce at the call site).
    fn parse(&self, data: &[u8], content_type: &str) -> Result<Value, BaseError>;

    /// Decode bytes using the charset from Content-Type, defaulting to UTF-8.
    ///
    /// Mirrors Java `decodeBytes(data, contentType)`. Rust's `std` only natively
    /// handles UTF-8; non-UTF-8 charsets fall back to `String::from_utf8_lossy`,
    /// matching Java's `new String(data, UTF_8)` fallback when the named
    /// charset is unsupported.
    ///
    /// Implemented in terms of the module-level `extract_charset_from_content_type`
    /// helper rather than a self-method so the trait stays dyn-compatible
    /// (a `Self`-typed default method breaks `Box<dyn BaseResponseParser>`).
    fn decode_bytes(&self, data: &[u8], content_type: &str) -> String {
        decode_bytes_impl(data, content_type)
    }
}

/// Decode bytes using the charset declared in Content-Type, defaulting to
/// UTF-8. Module-level free function so the trait using it stays
/// dyn-compatible (no `Self`-typed default method).
pub fn decode_bytes_impl(data: &[u8], content_type: &str) -> String {
    if data.is_empty() {
        return String::new();
    }
    let charset = extract_charset_from_content_type(content_type);
    // Only UTF-8 is natively supported by rust std. Any other declared
    // charset (latin-1, etc.) is treated as "unsupported" and we fall
    // back to lossy UTF-8 — same observable behavior as Java's
    // UnsupportedEncodingException fallback.
    match charset.as_deref() {
        None | Some("utf-8") | Some("utf8") | Some("UTF-8") | Some("UTF8") => {
            String::from_utf8_lossy(data).into_owned()
        }
        // Non-UTF-8 declared charset: still lossy-UTF-8 decode (rust std
        // has no Charset API; this matches Java's fallback path).
        Some(_) => String::from_utf8_lossy(data).into_owned(),
    }
}

/// Extract charset from a Content-Type header value
/// (e.g. `text/html; charset=utf-8`). Mirrors the Java static helper.
///
/// Returns the raw charset token (e.g. `"utf-8"`), with surrounding
/// single/double quotes stripped. Case preserved (Java did the same);
/// callers comparing should lowercase first. Exposed as a free function
/// so the trait stays dyn-compatible.
pub fn extract_charset_from_content_type(content_type: &str) -> Option<String> {
    if content_type.is_empty() {
        return None;
    }
    let parts: Vec<&str> = content_type.split(';').collect();
    for part in parts.iter().skip(1) {
        let trimmed = part.trim();
        // Case-insensitive prefix check, but preserve the original case of
        // the charset value (mirrors Java, which only lowercased the
        // comparison key, not the returned token).
        if trimmed.len() >= "charset=".len()
            && trimmed[.."charset=".len()].eq_ignore_ascii_case("charset=")
        {
            let mut charset = trimmed["charset=".len()..].trim().to_string();
            // Strip a matching pair of surrounding quotes.
            let len = charset.len();
            if len >= 2 {
                let first = charset.chars().next().unwrap();
                let last = charset.chars().last().unwrap();
                if (first == '"' && last == '"') || (first == '\'' && last == '\'') {
                    charset = charset[1..len - 1].to_string();
                }
            }
            return Some(charset);
        }
    }
    None
}

/// Response decompressor — mirrors Java `BaseResponseDecompressor`.
///
/// Java throws `IOException`; Rust returns `Result<Vec<u8>, BaseError>`.
pub trait BaseResponseDecompressor: Send + Sync {
    /// True if this decompressor supports the given Content-Encoding value
    /// (e.g. `"gzip"`, `"deflate"`).
    fn can_decompress(&self, encoding: &str) -> bool;

    /// Decompress the bytes. Mirrors Java `decompress(responseData)`.
    fn decompress(&self, data: &[u8]) -> Result<Vec<u8>, BaseError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trivial parser used to exercise the trait's default `decode_bytes`
    /// + `extract_charset_from_content_type` helpers.
    struct DummyParser;

    impl BaseResponseParser for DummyParser {
        fn can_parse(
            &self,
            _content_type: &str,
            _status_code: i32,
            _headers: Option<&HashMap<String, String>>,
        ) -> bool {
            true
        }
        fn parse(&self, _data: &[u8], _content_type: &str) -> Result<Value, BaseError> {
            Ok(Value::Null)
        }
    }

    #[test]
    fn extract_charset_present() {
        assert_eq!(
            extract_charset_from_content_type("text/html; charset=utf-8"),
            Some("utf-8".to_string())
        );
        assert_eq!(
            extract_charset_from_content_type("application/json; charset=\"UTF-8\""),
            Some("UTF-8".to_string())
        );
        assert_eq!(
            extract_charset_from_content_type("text/plain; charset='latin1'"),
            Some("latin1".to_string())
        );
    }

    #[test]
    fn extract_charset_absent() {
        assert_eq!(extract_charset_from_content_type("application/json"), None);
        assert_eq!(extract_charset_from_content_type(""), None);
        // charset= must come after the first ';'-delimited segment.
        assert_eq!(
            extract_charset_from_content_type("charset=utf-8; application/json"),
            None
        );
    }

    #[test]
    fn decode_bytes_utf8_default() {
        let p = DummyParser;
        let data = "héllo, 世界".as_bytes();
        // No charset -> UTF-8 path.
        let s = p.decode_bytes(data, "application/json");
        assert_eq!(s, "héllo, 世界");
        // utf-8 explicit.
        let s = p.decode_bytes(data, "text/html; charset=utf-8");
        assert_eq!(s, "héllo, 世界");
    }

    #[test]
    fn decode_bytes_empty_is_empty_string() {
        let p = DummyParser;
        assert_eq!(p.decode_bytes(&[], "text/plain"), "");
    }

    #[test]
    fn decode_bytes_invalid_utf8_lossy() {
        let p = DummyParser;
        // 0xff is not valid UTF-8.
        let data = &[0xff, 0xfe, b'h'];
        let s = p.decode_bytes(data, "text/plain; charset=iso-8859-1");
        // Lossy path replaces invalid bytes with U+FFFD.
        assert!(s.contains('h'));
        assert!(s.contains('\u{FFFD}'));
    }
}
