//! Mirrors Java `com.openjiuwen.extensions.store.kv.RedisKvTextUtil`.
//!
//! Java's utility is a static text-helper for decoding Redis entries stored
//! as UTF-8 (e.g. JSON A2A task payloads): `decodeUtf8Text(Object raw)` maps
//! `byte[]` → UTF-8 string, `CharSequence`/other → `toString`.
//!
//! Rust has no erased `Object`; the multi-morphic payload is the
//! [`RedisValue`] enum (`value.rs`), and decoding to text is its
//! [`RedisValue::as_str`] method (mirrors Java's `raw instanceof byte[]` /
//! `CharSequence` dispatch). This file is the name-mirror of the Java
//! utility so the `extension/store/kv/` package layout stays 1:1; it
//! re-exports the canonical decode. Host callers in the A2A task store use
//! `RedisValue::as_str` directly (see `a2a/server/tasks/redis_a2a_task_store.rs`).

pub use super::value::RedisValue;

/// Decode a stored Redis payload to UTF-8 text (Java `decodeUtf8Text`).
///
/// Mirrors the Java dispatch:
/// - `byte[]` → UTF-8 decode (lossy, like `new String(bytes, UTF_8)`)
/// - `CharSequence` → as-is
/// - anything else → Java's `String.valueOf` fallback (numeric scalars here)
/// - `null` → `None`
///
/// The A2A task-store call sites carry JSON task payloads, which land as
/// `RedisValue::String` / `RedisValue::Bytes`.
pub fn decode_utf8_text(value: impl Into<RedisValue>) -> Option<String> {
    let value = value.into();
    match value {
        RedisValue::String(s) => Some(s),
        RedisValue::Bytes(b) => Some(String::from_utf8_lossy(&b).into_owned()),
        RedisValue::Int(i) => Some(i.to_string()),
        RedisValue::Long(l) => Some(l.to_string()),
        RedisValue::Bool(b) => Some(b.to_string()),
        RedisValue::Null => None,
        // Nested shapes have no Java `String.valueOf` text form a task store
        // would use; None keeps the contract empty rather than fabricating.
        RedisValue::List(_) | RedisValue::Map(_) => None,
    }
}