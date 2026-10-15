//! Session NAPI surface (B09): the live-session bridges a host rail needs in
//! order to talk to a running duplex agent's session.
//!
//! Mirrors `crates/openjiuwen-jni/src/jni_agent_session.rs` — the five WIRED
//! natives (`nativeWriteStreamBySessionId` / `nativeGetEnvBySessionId` /
//! `nativeGetStateBySessionId` / `nativeUpdateStateBySessionId` /
//! `nativeMarkSuperseded`), translated from JNI to NAPI. jni's*handle-based*
//! reserve methods (`nativeCreate` / `nativeDispose` / `nativeGetInner` /
//! `nativeResetRunState` / `nativeStreamIterator` / `nativePreRun`) have no
//! bodies and no reachable constructor behind them, so they are deliberately
//! not ported (spec §11 C 类 — see the B09 row of 方案 §4.2).
//!
//! # Why sessions are addressed by id, never by handle
//!
//! A session is created by the task scheduler *during a run* — the host never
//! constructs one, and there is no reachable constructor that would register a
//! live session into the scheduler. So the boundary takes a `sessionId` (the
//! business id the host already passed to `duplexAgentInvoke` / `agentStream`)
//! and resolves it against the live duplex-agent registry on each call, exactly
//! as jni's `find_live_session` does.
//!
//! # Threading
//!
//! NAPI has no `AttachCurrentThread` equivalent, so the *only* caller of these
//! faces is the ArkTS main thread (a Rust-side rail cannot call back into
//! ArkTS synchronously). The one `.await` a call needs — resolving the live
//! session — touches a scheduler lock, never a host callback, so `block_on` on
//! the global runtime is deadlock-free; the write itself is the non-blocking
//! `write_stream_sync` (try_send). This is the same criterion B06's store faces
//! and B08's mem0 faces were justified by.
//!
//! # Env / state encoding
//!
//! jni returns a **raw string** for a string value and `to_string()` otherwise,
//! which makes a stored `"123"` indistinguishable from a stored `123`. The
//! napi face instead returns the value as a **JSON document** (`"123"` stays a
//! JSON string) and returns `"null"` when the key is absent — lossless, and
//! consistent with this FFI's "complex structures cross as JSON text" protocol
//! (spec §4). The host `JSON.parse`s the result.

use serde_json::Value;
use std::collections::HashMap;

// ============================================================
// Pure-logic helpers (host-testable — no NAPI FFI)
// ============================================================

/// Parse a boundary `dataJson` into the `OutputSchema` shape core's
/// `write_stream_sync` takes. Non-object JSON (including arrays and scalars) is
/// rejected — core's `OutputSchema::from_map` is infallible and would silently
/// produce an all-empty frame, which is the silent-no-op failure mode this
/// check exists to prevent. Mirrors jni `parse_output_schema`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_output_schema(data_json: &str) -> Option<openjiuwen_core::session::OutputSchema> {
    let value: Value = serde_json::from_str(data_json).ok()?;
    match value {
        Value::Object(map) => Some(openjiuwen_core::session::OutputSchema::from_map(&map)),
        _ => None,
    }
}

/// Encode a session env / state lookup for the boundary: the value as a JSON
/// document, `"null"` when the key is absent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn encode_lookup_value(value: Option<&Value>) -> String {
    match value {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    }
}

/// Parse a boundary `stateJson` into the `HashMap` core's `update_state` takes.
/// A non-object, or an empty object, yields `None` (nothing to merge — the
/// caller reports a payload error rather than a silent no-op).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn state_map_from_json(raw: &str) -> Option<HashMap<String, Value>> {
    let Value::Object(map) = serde_json::from_str::<Value>(raw).ok()? else {
        return None;
    };
    if map.is_empty() {
        return None;
    }
    Some(map.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_output_schema_object() {
        let schema = parse_output_schema(
            r#"{"type":"llm_output","index":3,"payload":{"content":"poi","display_style":"result"}}"#,
        )
        .expect("object parses");
        assert_eq!(schema.type_, "llm_output");
        assert_eq!(schema.index, 3);
        assert_eq!(
            schema.payload.get("content").and_then(|v| v.as_str()),
            Some("poi")
        );
    }

    #[test]
    fn rejects_non_object_output_schema() {
        assert!(parse_output_schema("\"x\"").is_none());
        assert!(parse_output_schema("[1,2]").is_none());
        assert!(parse_output_schema("{oops").is_none());
    }

    #[test]
    fn encodes_lookup_value_as_json() {
        // A stored string stays a JSON string (jni's raw-text form would make
        // `"123"` indistinguishable from `123`).
        assert_eq!(encode_lookup_value(Some(&serde_json::json!("123"))), "\"123\"");
        assert_eq!(encode_lookup_value(Some(&serde_json::json!(123))), "123");
        assert_eq!(
            encode_lookup_value(Some(&serde_json::json!({"a":1}))),
            "{\"a\":1}"
        );
        assert_eq!(encode_lookup_value(None), "null");
    }

    #[test]
    fn state_map_requires_a_non_empty_object() {
        let map = state_map_from_json(r#"{"cms.deviceId":"d1"}"#).expect("object");
        assert_eq!(map.get("cms.deviceId"), Some(&serde_json::json!("d1")));
        assert!(state_map_from_json("{}").is_none());
        assert!(state_map_from_json("[1]").is_none());
        assert!(state_map_from_json("nope").is_none());
    }
}

// ============================================================
// OHOS-gated FFI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_session_surface {
#![allow(dead_code)]

use super::*;

use std::sync::Arc;

use openjiuwen_core::duplexagent::agent_registry::list_duplex_react_agents;
use openjiuwen_core::duplexagent::delegation::SupersededHostTaskStore;
use openjiuwen_core::duplexagent::stream::agent_stream_session_support::ensure_stream_modes;
use openjiuwen_core::session::{AgentSessionApi, StreamMode, TaskScopedAgentSessionApi};

use crate::napi_helpers::{
    extract_optional_string, extract_string, napi_error_json, napi_ok_json, napi_result_or_error,
    new_string,
};
use crate::napi_error_codes::{ERR_SESSION_HANDLE, ERR_SESSION_PAYLOAD};
use crate::{napi_env, napi_status, napi_value};
use crate::TOKIO_RUNTIME;

// ------------------------------------------------------------
// 参数 / 返回值小工具（与 B02–B08 同形）
// ------------------------------------------------------------

unsafe fn read_args(
    env: napi_env,
    info: crate::napi_callback_info,
    argv: &mut [napi_value],
) -> usize {
    let mut argc: usize = argv.len();
    if crate::napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    ) != napi_status::ok
    {
        return 0;
    }
    argc
}

unsafe fn undefined(env: napi_env) -> napi_value {
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut out);
    out
}

fn ok_payload() -> Value {
    serde_json::json!({"result_type": "ok"})
}

unsafe fn ok_ack(env: napi_env) -> napi_value {
    napi_ok_json(env, &ok_payload())
}

/// Standard payload error (missing / unusable argument).
unsafe fn payload_error(env: napi_env, message: &str) -> napi_value {
    napi_error_json(env, message, ERR_SESSION_PAYLOAD)
}

/// Standard "no live session for this id" error.
unsafe fn no_live_session(env: napi_env, session_id: &str) -> napi_value {
    napi_error_json(
        env,
        &format!("no live duplex session for sessionId={session_id}"),
        ERR_SESSION_HANDLE,
    )
}

// ------------------------------------------------------------
// Live-session resolution
// ------------------------------------------------------------

/// Resolve `session_id` against the live duplex-agent registry. Verbatim from
/// jni `find_live_session` (`jni_agent_session.rs:44-56`) — every item on the
/// path is reachable from outside the crate.
async fn find_live_session(session_id: &str) -> Option<Arc<TaskScopedAgentSessionApi>> {
    for agent in list_duplex_react_agents() {
        if let Some(session) = agent
            .controller()
            .task_scheduler()
            .get_session(session_id)
            .await
        {
            return Some(session);
        }
    }
    None
}

// ============================================================
// 会话面（5）
// ============================================================

/// `sessionWriteStream(sessionId, dataJson) -> okJson`.
///
/// Writes one `OutputSchema` frame into the live session's output writer.
/// `ensure_stream_modes(.., Output)` is called first because a live session that
/// never got an OUTPUT writer makes `write_stream_sync` a **silent no-op**
/// (rails would then never see gray status / bold result segments) — mirrors
/// jni `native_write_stream_by_session_id`.
pub unsafe extern "C" fn session_write_stream_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(env, "sessionWriteStream requires (sessionId, dataJson)");
    }
    let session_id = extract_string(env, argv[0]);
    let data_json = extract_string(env, argv[1]);
    if session_id.trim().is_empty() {
        return payload_error(env, "sessionWriteStream requires a non-empty sessionId");
    }
    let Some(schema) = parse_output_schema(&data_json) else {
        return payload_error(
            env,
            "sessionWriteStream: dataJson must be a JSON object (an OutputSchema)",
        );
    };

    let sid = session_id.clone();
    let session = TOKIO_RUNTIME.block_on(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        return no_live_session(env, &session_id);
    };
    ensure_stream_modes(session.get_inner(), &[StreamMode::Output]);
    // The write itself is a try_send (non-blocking) — no host callback can be
    // awaited here, so the sync form is safe on the ArkTS main thread.
    napi_result_or_error(env, session.write_stream_sync(schema).map(|_| ok_payload()))
}

/// `sessionGetEnv(sessionId, key) -> valueJson`.
///
/// Reads a session env entry (e.g. `deviceId`, seeded by the host before the
/// run). Returns the value as a JSON document; `"null"` when the key is unset.
/// Mirrors jni `native_get_env_by_session_id` (with the JSON encoding noted in
/// the module header).
pub unsafe extern "C" fn session_get_env_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(env, "sessionGetEnv requires (sessionId, key)");
    }
    let session_id = extract_string(env, argv[0]);
    let key = extract_string(env, argv[1]);
    if session_id.trim().is_empty() || key.trim().is_empty() {
        return payload_error(env, "sessionGetEnv requires a non-empty sessionId and key");
    }

    let sid = session_id.clone();
    let session = TOKIO_RUNTIME.block_on(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        return no_live_session(env, &session_id);
    };
    let value = session.get_inner().get_env(&key);
    new_string(env, &encode_lookup_value(value.as_ref()))
}

/// `sessionGetState(sessionId, key) -> valueJson`.
///
/// Reads a global state entry (e.g. `cms.deviceId`) off the live session.
/// Mirrors jni `native_get_state_by_session_id` (JSON encoding as above).
pub unsafe extern "C" fn session_get_state_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(env, "sessionGetState requires (sessionId, key)");
    }
    let session_id = extract_string(env, argv[0]);
    let key = extract_string(env, argv[1]);
    if session_id.trim().is_empty() || key.trim().is_empty() {
        return payload_error(env, "sessionGetState requires a non-empty sessionId and key");
    }

    let sid = session_id.clone();
    let session = TOKIO_RUNTIME.block_on(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        return no_live_session(env, &session_id);
    };
    let value = session.get_inner().get_state(&key);
    new_string(env, &encode_lookup_value(value.as_ref()))
}

/// `sessionUpdateState(sessionId, stateJson) -> okJson`.
///
/// Merges a JSON object into the live session's global state (the scope-rail
/// write-back path). Mirrors jni `native_update_state_by_session_id`.
pub unsafe extern "C" fn session_update_state_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return payload_error(env, "sessionUpdateState requires (sessionId, stateJson)");
    }
    let session_id = extract_string(env, argv[0]);
    let state_json = extract_string(env, argv[1]);
    if session_id.trim().is_empty() {
        return payload_error(env, "sessionUpdateState requires a non-empty sessionId");
    }
    let Some(map) = state_map_from_json(&state_json) else {
        return payload_error(
            env,
            "sessionUpdateState: stateJson must be a non-empty JSON object",
        );
    };

    let sid = session_id.clone();
    let session = TOKIO_RUNTIME.block_on(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        return no_live_session(env, &session_id);
    };
    session.get_inner().update_state(map);
    ok_ack(env)
}

/// `sessionMarkSuperseded(sessionId, hostTaskId?, abandonedCallId?) -> void`.
///
/// Records the barge-in supersede attribute for `sessionId` — the host task id
/// that superseded the turn, and the model call id that was abandoned. Both are
/// optional (blank ⇒ omitted). Mirrors jni `native_mark_superseded`, including
/// the fact that it works on an id-carrying `AgentSessionApi` rather than a
/// *live* session, so it never fails and needs no boundary error code.
pub unsafe extern "C" fn session_mark_superseded_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return undefined(env);
    }
    let session_id = extract_string(env, argv[0]);
    if session_id.trim().is_empty() {
        return undefined(env);
    }
    let host_task_id = if argc >= 2 {
        extract_optional_string(env, argv[1]).filter(|s| !s.is_empty())
    } else {
        None
    };
    let abandoned_call_id = if argc >= 3 {
        extract_optional_string(env, argv[2]).filter(|s| !s.is_empty())
    } else {
        None
    };

    let session = AgentSessionApi::with_id(Some(&session_id));
    let abandoned = abandoned_call_id.as_ref().map(|c| vec![c.clone()]);
    SupersededHostTaskStore::mark(&session, host_task_id.as_deref(), abandoned.as_deref());
    undefined(env)
}
} // end mod napi_session_surface (ohos-gated)

/// Build the session property descriptors so `module_init` can register them.
/// Only meaningful under OHOS (the callbacks reference NAPI symbols).
#[cfg(target_env = "ohos")]
pub fn session_property_descriptors() -> Vec<crate::napi_property_descriptor> {
    use std::os::raw::c_char;
    macro_rules! method {
        ($name_lit:literal, $cb:expr) => {
            crate::napi_property_descriptor {
                utf8name: concat!($name_lit, "\0").as_ptr() as *const c_char,
                name: std::ptr::null_mut(),
                method: Some($cb),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0,
                data: std::ptr::null_mut(),
            }
        };
    }
    vec![
        method!(
            "sessionWriteStream",
            napi_session_surface::session_write_stream_cb
        ),
        method!("sessionGetEnv", napi_session_surface::session_get_env_cb),
        method!(
            "sessionGetState",
            napi_session_surface::session_get_state_cb
        ),
        method!(
            "sessionUpdateState",
            napi_session_surface::session_update_state_cb
        ),
        method!(
            "sessionMarkSuperseded",
            napi_session_surface::session_mark_superseded_cb
        ),
    ]
}
