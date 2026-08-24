//! Multi-morphic values flowing through the KV store.
//!
//! Rust port of the un-typed `Object` payloads Java's `RedisStore` shuffles
//! between the host redis client and callers. Java leans on `instanceof`
//! (`byte[]`, `CharSequence`, `Optional`, `Map.Entry`, `Number`, `Boolean`,
//! collections, arrays) plus reflection (`hasValue`/`isPresent`/`getValue`)
//! to normalize whatever shape a redis client returns. Rust has no reflection
//! and no erased `Object`, so the polymorphism is made explicit here as a
//! tagged enum: [`RedisValue`].
//!
//! The enum is the boundary type for every `RedisClient` trait method. Host
//! adapters (Jedis/Lettuce via JNI, the in-process map-backed client, mock
//! clients in tests) all produce/consume `RedisValue`, and the store's
//! normalization logic (`normalize_value`, `as_boolean`, `as_delete_count`,
//! binary-vs-string preference) operates on it directly — no `dyn Any`, no
//! downcasting at call sites.

use std::collections::BTreeMap;

/// A single value held by the KV store.
///
/// `String` and `Bytes` are the two first-class redis payloads (text vs
/// binary). `Int`/`Long`/`Bool` cover the scalar returns of `exists`/
/// `delete`/`expire`/`setnx`, which Jedis/Lettuce report as numbers or
/// booleans depending on the binding. `List` and `Map` cover `mget` and
/// scan results, whose shape varies by client (array vs map).
#[derive(Debug, Clone, PartialEq)]
pub enum RedisValue {
    /// UTF-8 text payload (the common case).
    String(String),
    /// Raw bytes — preserved when a value carries a binary magic marker
    /// (Java serialization `0xAC 0xED`) or fails to round-trip as UTF-8.
    Bytes(Vec<u8>),
    /// A signed integer scalar.
    Int(i64),
    /// A 64-bit scalar (Jedis `exists`/`delete` return `long`).
    Long(i64),
    /// A boolean (Lettuce `setIfAbsent` returns `Boolean`).
    Bool(bool),
    /// An ordered list of values (`mget` results, multi-key scan returns).
    List(Vec<RedisValue>),
    /// A string-keyed map (some scan paths return a map keyed by name).
    Map(BTreeMap<String, RedisValue>),
    /// Explicit absent (a key that does not exist).
    Null,
}

impl RedisValue {
    /// The Java serialization stream magic bytes — `0xAC 0xED`. When a binary
    /// GET returns a payload starting with these, the Java port prefers the
    /// binary form over the UTF-8-decoded string form (a serialized object
    /// decodes to garbage text). Rust mirrors that heuristic.
    pub const JAVA_SER_MAGIC: [u8; 2] = [0xAC, 0xED];

    /// True when this value is `Null`.
    pub fn is_null(&self) -> bool {
        matches!(self, RedisValue::Null)
    }

    /// Borrow as a string slice, if this is a `String`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            RedisValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Borrow as a byte slice, if this is `Bytes` or a `String` (the latter's
    /// UTF-8 bytes). Used by binary-detection helpers that need to peek at
    /// the raw payload regardless of how the client returned it.
    pub fn as_bytes(&self) -> Option<Vec<u8>> {
        match self {
            RedisValue::Bytes(b) => Some(b.clone()),
            RedisValue::String(s) => Some(s.as_bytes().to_vec()),
            _ => None,
        }
    }

    /// Construct from a borrowed byte slice.
    pub fn from_bytes(b: &[u8]) -> Self {
        RedisValue::Bytes(b.to_vec())
    }

    /// Construct an owned `String` value.
    pub fn from_string(s: impl Into<String>) -> Self {
        RedisValue::String(s.into())
    }

    /// Coerce to a `bool` following the Java `asBoolean` rules:
    /// - `Null`/empty string → false
    /// - `Bool` → itself
    /// - `Int`/`Long` → `> 0`
    /// - `String` → false on "", "0", "false", "null" (case-insensitive);
    ///   true otherwise
    /// - everything else → true (mirrors Java's fallthrough `return true`)
    pub fn as_boolean(&self) -> bool {
        match self {
            RedisValue::Null => false,
            RedisValue::Bool(b) => *b,
            RedisValue::Int(i) | RedisValue::Long(i) => *i > 0,
            RedisValue::String(s) => {
                let t = s.trim();
                !t.is_empty()
                    && t != "0"
                    && !t.eq_ignore_ascii_case("false")
                    && !t.eq_ignore_ascii_case("null")
            }
            // Lists/Maps/Bytes are "present" → true, matching Java's
            // `return true` for any non-null non-boolean non-number non-charseq.
            _ => true,
        }
    }

    /// Coerce to a delete-count, following the Java `asDeleteCount` rules:
    /// - `Int`/`Long` → the number itself
    /// - `Bool` → `fallback` if true, `0` if false
    /// - otherwise → `as_boolean() ? fallback : 0`
    pub fn as_delete_count(&self, fallback: usize) -> usize {
        match self {
            RedisValue::Int(i) | RedisValue::Long(i) => (*i).max(0) as usize,
            RedisValue::Bool(b) => {
                if *b {
                    fallback
                } else {
                    0
                }
            }
            other => {
                if other.as_boolean() {
                    fallback
                } else {
                    0
                }
            }
        }
    }
}

/// Normalize a raw value the way Java's `normalizeValue` does.
///
/// Java's `normalizeValue` unwraps `Optional`, unwraps `Map.Entry` to its
/// value, stringifies `CharSequence`, and probes `hasValue`/`isPresent` +
/// `getValue` via reflection. In Rust the `Optional`/`Entry`/reflection
/// shapes are already collapsed into `RedisValue` variants by the adapter,
/// so normalization here is: `Optional`-like absent → `Null`, and `Entry`-
/// like (caller passes a `Map` with one entry intending its value) → that
/// value. The reflection `getValue` path has no Rust analogue and is dropped
/// (adapters produce the final value directly).
///
/// This is `pub(crate)` because it is an internal consistency helper used by
/// `RedisStore`'s `get`/`mget`/`getByPrefix` normalization — host adapters
/// are expected to hand back already-normalized `RedisValue`s.
pub(crate) fn normalize_value(value: RedisValue) -> RedisValue {
    match value {
        // A single-entry map is treated as a Map.Entry → its value.
        RedisValue::Map(mut m) if m.len() == 1 => m
            .remove(&m.keys().next().unwrap().clone())
            .map(normalize_value)
            .unwrap_or(RedisValue::Null),
        other => other,
    }
}

/// Decide whether a binary GET result should be preferred over the string
/// GET result, mirroring Java's `preferBinaryOverString`:
/// - Java serialization magic (`0xAC 0xED`) at the head → prefer binary.
/// - No string form available → prefer binary.
/// - String form doesn't equal the UTF-8 decode of the bytes → prefer binary
///   (the string path mis-decoded a binary payload).
/// - Otherwise → prefer string.
pub(crate) fn prefer_binary_over_string(bytes: &[u8], text: Option<&str>) -> bool {
    if bytes.len() >= 2
        && bytes[0] == RedisValue::JAVA_SER_MAGIC[0]
        && bytes[1] == RedisValue::JAVA_SER_MAGIC[1]
    {
        return true;
    }
    match text {
        None => true,
        Some(t) => t.as_bytes() != bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_boolean_rules() {
        assert!(!RedisValue::Null.as_boolean());
        assert!(RedisValue::Bool(true).as_boolean());
        assert!(!RedisValue::Bool(false).as_boolean());
        assert!(RedisValue::Int(5).as_boolean());
        assert!(!RedisValue::Int(0).as_boolean());
        assert!(!RedisValue::Int(-3).as_boolean());
        assert!(RedisValue::Long(1).as_boolean());
        assert!(!RedisValue::String("".to_string()).as_boolean());
        assert!(!RedisValue::String("0".to_string()).as_boolean());
        assert!(!RedisValue::String("false".to_string()).as_boolean());
        assert!(!RedisValue::String("NULL".to_string()).as_boolean());
        assert!(RedisValue::String("ok".to_string()).as_boolean());
        // Present non-scalar → true.
        assert!(RedisValue::Bytes(vec![1, 2]).as_boolean());
        assert!(RedisValue::List(vec![RedisValue::Int(0)]).as_boolean());
    }

    #[test]
    fn as_delete_count_rules() {
        assert_eq!(RedisValue::Int(3).as_delete_count(10), 3);
        assert_eq!(RedisValue::Long(0).as_delete_count(10), 0);
        assert_eq!(RedisValue::Bool(true).as_delete_count(7), 7);
        assert_eq!(RedisValue::Bool(false).as_delete_count(7), 0);
        assert_eq!(
            RedisValue::String("truthy".to_string()).as_delete_count(9),
            9
        );
        assert_eq!(RedisValue::Null.as_delete_count(9), 0);
    }

    #[test]
    fn prefer_binary_for_java_ser_magic() {
        let bytes = [0xAC, 0xED, 0x00, 0x05];
        assert!(prefer_binary_over_string(&bytes, Some("garbage")));
    }

    #[test]
    fn prefer_binary_when_string_mis_decodes() {
        // Bytes that are NOT valid as the given string → prefer binary.
        let bytes = [0x00, 0xFF, 0x01];
        assert!(prefer_binary_over_string(&bytes, Some("different")));
    }

    #[test]
    fn prefer_string_when_round_trips() {
        let s = "hello";
        assert!(!prefer_binary_over_string(s.as_bytes(), Some(s)));
    }

    #[test]
    fn prefer_binary_when_no_string() {
        assert!(prefer_binary_over_string(&[1, 2, 3], None));
    }

    #[test]
    fn normalize_value_unwraps_single_entry_map() {
        let mut m = BTreeMap::new();
        m.insert("k".to_string(), RedisValue::String("v".to_string()));
        let n = normalize_value(RedisValue::Map(m));
        assert_eq!(n, RedisValue::String("v".to_string()));
    }

    #[test]
    fn normalize_value_passes_through_non_map() {
        assert_eq!(normalize_value(RedisValue::Int(42)), RedisValue::Int(42));
    }

    #[test]
    fn java_ser_magic_constant() {
        assert_eq!(RedisValue::JAVA_SER_MAGIC, [0xAC, 0xED]);
    }
}
