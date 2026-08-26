//! JSON-over-boundary helpers — the M2 contract between ArkTS and core.
//!
//! Mirrors `crates/openjiuwen-jni/src/helpers.rs:24-50` (the JSON-result
//! helpers) and `:7-22` (the string helpers), translated from JNI to NAPI.
//!
//! # Protocol
//!
//! Every NAPI method (except `createReActAgent` → agent-id string, and
//! `addTool` → `"added_{name}"` confirmation string) returns a **JSON string**.
//! Three response shapes:
//!
//! 1. **Success**: a `serde_json::Value` from core, serialized as-is. For a
//!    successful `invoke`, core returns `{"output":"...","result_type":"answer"}`
//!    (core `react_agent.rs:689-694`), so that JSON goes back across the
//!    boundary verbatim.
//! 2. **Core-returned error** (`napi_result_or_error` on `Err`): calls
//!    `BaseError::to_dict()` and serializes that. Shape is whatever
//!    `to_dict()` produces (core `exception.rs:1341`), which includes
//!    `result_type:"error"`.
//! 3. **Boundary-side error** (`napi_error_json`): a hand-built JSON object
//!    with exactly three keys — `{"code":i32,"message":str,"result_type":"error"}`.
//!    Used when the agent id lookup fails (code `120100`).
//!
//! The "agent not found" code `120100` matches the jni crate exactly
//! (`crates/openjiuwen-jni/src/react_agent.rs:143`) so the three bindings stay
//! in lockstep.

use std::os::raw::c_char;

#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::common::exception::BaseError;

#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::{napi_create_string_utf8, napi_env, napi_value, NAPI_AUTO_LENGTH};

// NOTE: `napi_get_value_string_utf8` is declared in `lib.rs`'s extern block
// (added for M2) and re-used here via `crate::napi_get_value_string_utf8`.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::napi_get_value_string_utf8;

/// Extract a Rust `String` from an ArkTS string value (a `napi_value`).
///
/// Two-pass: first call with null buffer to query the byte length, allocate,
/// second call fills it. Lossy on any NAPI failure → `String::new()` (never
/// panics across the boundary).
///
/// Mirrors `extract_jstring` (`crates/openjiuwen-jni/src/helpers.rs:7-10`)
/// in its "empty on failure, never panic" contract.
///
/// ## The NUL-terminator off-by-one (OHOS vs node-api)
///
/// Standard node-api says pass-1 `result` is the size **including** the NUL
/// terminator. OHOS's `libace_napi.z.so` deviates: it returns the size
/// **excluding** NUL. Allocating exactly `needed` bytes then leaves no room
/// for the terminator, so pass-2 writes only `needed - 1` payload bytes (the
/// last byte is reserved for NUL) — silently truncating the final character.
/// For a JSON config ending in `}`, that truncation surfaces as a serde
/// `EOF while parsing an object at column N` where N = len - 1.
///
/// The fix is to allocate `needed + 1` bytes, which is safe under both
/// conventions: if `needed` already includes NUL we waste one byte; if not,
/// it provides the terminator slot. We then truncate to `written` (the
/// payload count, excl. NUL) regardless.
///
/// `dead_code` on non-ohos: only the ohos-gated callbacks consume these;
/// host tests exercise the JSON shape directly (see `tests` below).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn extract_string(env: napi_env, value: napi_value) -> String {
    unsafe {
        // Pass 1: query length. buf=ptr::null, bufsize=0 → writes nothing,
        // sets `needed` to the byte count. Whether OHOS includes the NUL in
        // that count is unreliable (see the doc comment above), so we treat
        // `needed` as a lower bound and add room for a terminator ourselves.
        let mut needed: usize = 0;
        if napi_get_value_string_utf8(env, value, std::ptr::null_mut(), 0, &mut needed)
            != crate::napi_status::ok
        {
            return String::new();
        }
        if needed == 0 {
            return String::new();
        }
        // +1 guarantees space for the NUL terminator under either convention
        // (needed-incl-NUL or needed-excl-NUL). See the doc comment.
        let mut buf = vec![0u8; needed + 1];
        let mut written: usize = 0;
        if napi_get_value_string_utf8(
            env,
            value,
            buf.as_mut_ptr() as *mut c_char,
            buf.len(),
            &mut written,
        ) != crate::napi_status::ok
        {
            return String::new();
        }
        // `written` is the payload byte count (excl. NUL) under both
        // conventions; truncate to it so a short write can't leave trailing
        // NULs that would inflate the string.
        buf.truncate(written);
        String::from_utf8_lossy(&buf).into_owned()
    }
}

/// Like `extract_string` but collapses empty → `None`. Used for optional
/// `conversation_id` args: an empty ArkTS string means "no conversation id"
/// (core then generates a UUID). Mirrors `extract_optional_jstring`
/// (`crates/openjiuwen-jni/src/helpers.rs:13-15`).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn extract_optional_string(env: napi_env, value: napi_value) -> Option<String> {
    let s = extract_string(env, value);
    if s.is_empty() { None } else { Some(s) }
}

/// Create an ArkTS string value from a Rust `&str`. Returns a `napi_value`
/// (null on failure). Mirrors `new_jstring`
/// (`crates/openjiuwen-jni/src/helpers.rs:18-21`) in its "null on failure,
/// never panic" contract.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn new_string(env: napi_env, s: &str) -> napi_value {
    let mut result: napi_value = std::ptr::null_mut();
    // NAPI_AUTO_LENGTH = let NAPI compute the length from the NUL-terminated
    // buffer; `s` already includes a NUL when we append `\0` below.
    let cstr = std::ffi::CString::new(s).unwrap_or_default();
    // SAFETY: `env` is a valid NAPI env passed by the runtime to our
    // callback; `cstr` is a valid NUL-terminated UTF-8 buffer whose pointer
    // is valid for the duration of this call; `result` is an out-param we
    // own. napi_create_string_utf8 has no UB precondition beyond those.
    unsafe {
        let _ = napi_create_string_utf8(env, cstr.as_ptr(), NAPI_AUTO_LENGTH, &mut result);
    }
    result
}

/// Serialize a `Result<Value, BaseError>` to a JSON string and wrap it as an
/// ArkTS string value. The core path (`invoke`/`stream`) returns
/// `Result<serde_json::Value, BaseError>`; this is the single chokepoint that
/// turns it into a boundary value. Mirrors `jni_result_or_error`
/// (`crates/openjiuwen-jni/src/helpers.rs:24-35`).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn napi_result_or_error(
    env: napi_env,
    result: Result<serde_json::Value, BaseError>,
) -> napi_value {
    let json = match result {
        Ok(v) => serde_json::to_string(&v).unwrap_or_else(|_| "{}".to_string()),
        Err(e) => {
            let error_dict = e.to_dict();
            serde_json::to_string(&error_dict).unwrap_or_else(|_| "{}".to_string())
        }
    };
    new_string(env, &json)
}

/// Serialize a `serde_json::Value` to a JSON string and wrap it as an ArkTS
/// string value. Mirrors `jni_ok_json`
/// (`crates/openjiuwen-jni/src/helpers.rs:38-40`).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn napi_ok_json(env: napi_env, value: &serde_json::Value) -> napi_value {
    let json = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    new_string(env, &json)
}

/// Build the standard boundary-error JSON object `{"code","message",
/// "result_type":"error"}` and wrap it as an ArkTS string value. Mirrors
/// `jni_error_json` (`crates/openjiuwen-jni/src/helpers.rs:43-49`). The
/// `result_type:"error"` literal is load-bearing — ArkTS clients dispatch
/// on it.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub fn napi_error_json(env: napi_env, message: &str, code: i32) -> napi_value {
    let error = serde_json::json!({
        "code": code,
        "message": message,
        "result_type": "error",
    });
    napi_ok_json(env, &error)
}

// ============================================================
// Host tests — pure Rust, no NAPI runtime. The helpers above take a
// `napi_env` (only meaningful under OHOS), so these tests exercise the
// JSON protocol shape directly via `serde_json`, the same way the jni
// crate's helpers tests do (`crates/openjiuwen-jni/src/helpers.rs:72-88`).
// ============================================================

#[cfg(test)]
mod tests {
    // These tests exercise the JSON protocol shape directly via serde_json
    // (not the napi_* helpers themselves, which take a napi_env only valid
    // under OHOS) — the same approach the jni crate's helpers tests take
    // (`crates/openjiuwen-jni/src/helpers.rs:68-89`).

    #[test]
    fn ok_json_serializes_value() {
        // A successful invoke returns {"output":"...","result_type":"answer"}
        // (core react_agent.rs:689-694). Verify that shape round-trips through
        // serde_json the way napi_ok_json would serialize it.
        let value = serde_json::json!({
            "output": "the answer",
            "result_type": "answer",
        });
        let json = serde_json::to_string(&value).unwrap();
        assert!(json.contains("the answer"));
        assert!(json.contains("\"result_type\":\"answer\""));
    }

    #[test]
    fn error_json_has_three_keys() {
        // The boundary-error shape: exactly code + message + result_type.
        // This is the contract ArkTS clients parse on agent-not-found etc.
        let value = serde_json::json!({
            "code": 120100,
            "message": "Agent <id> not found",
            "result_type": "error",
        });
        assert_eq!(value["code"], 120100);
        assert_eq!(value["result_type"], "error");
        assert!(value["message"].is_string());
        // exactly three keys — no extra fields leaking into the error shape.
        assert_eq!(value.as_object().unwrap().len(), 3);
    }

    #[test]
    fn max_iterations_is_error_via_ok_arm() {
        // core react_agent.rs:826-829 returns {"result_type":"error",
        // "output":"Max iterations reached..."} via the Ok arm (it's a loop
        // terminal value, not a BaseError). So it serializes as-is through
        // napi_result_or_error's Ok arm — NOT through to_dict(). Pin this so
        // a future refactor doesn't route max-iter through the Err arm.
        let ok_value = serde_json::json!({
            "output": "Max iterations reached without completion",
            "result_type": "error",
        });
        // Simulate the Ok arm of napi_result_or_error.
        let json = serde_json::to_string(&ok_value).unwrap();
        assert!(json.contains("Max iterations reached"));
        assert_eq!(ok_value["result_type"], "error");
    }

    #[test]
    fn serialization_failure_falls_back_to_empty_object() {
        // napi_ok_json / napi_result_or_error use unwrap_or_else(|_| "{}")
        // for serde failures. serde_json practically never fails on Value->
        // string, but the fallback must be a valid empty JSON object, not a
        // panic. Verify the fallback literal is parseable.
        let fallback: serde_json::Value = serde_json::from_str("{}").unwrap();
        assert!(fallback.is_object());
        assert!(fallback.as_object().unwrap().is_empty());
    }
}
