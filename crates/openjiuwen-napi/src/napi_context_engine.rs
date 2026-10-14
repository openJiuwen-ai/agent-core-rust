//! ContextEngine NAPI surface (M4): `ContextEngine` + `ModelContext` bridge.
//!
//! Mirrors `crates/openjiuwen-jni/src/jni_context_engine.rs`, translated from
//! JNI to NAPI. ArkTS calls `ceCreate(configJson)` → engine-handle string
//! (`"ce_{n}"`), then `ceCreateContext`/`ceGetContext`/`ceSaveContexts` against
//! the handle. `ceCreateContext` returns a context KEY (`{sessionId}_
//! {contextId}`); the 12 `ceContext*` methods take that key. All runtime
//! methods are async; we drive them on `crate::TOKIO_RUNTIME` and block the
//! calling thread for a synchronous return.
//!
//! `ceSaveContexts` is a no-op: the Rust session checkpointer persists
//! context state on its own schedule (in-memory for now); an explicit
//! ArkTS-side save has no additional work. `tokenCounter`/processors config
//! cross as JSON; the ArkTS `TokenCounter` object can't cross to Rust, so it
//! is ignored (token stats degrade to 0 — matches Java `tokenCounter == null`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::context::ContextEngineConfig;
// `ContextEngine`/`ModelContext`/`BaseMessage`/`ToolInfo`/schema types are
// consumed only by the ohos-gated surface + the stats builder; host build
// compiles them out, so conditional allow.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::context::ModelContext;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::context::ContextEngine;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::context::ContextStats;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::models::BaseMessage;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::tools::ToolInfo;

// ============================================================
// Registry + pure-logic helpers (host-testable — no NAPI FFI)
// ============================================================

/// Monotonic engine-handle counter (no `Date`/random available at init).
/// Only referenced by the ohos-gated `ce_create_cb`; `allow(dead_code)` on
/// host where that surface is compiled out.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
static ENGINE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Context-entry record held in `CONTEXT_REGISTRY`.
#[derive(Clone)]
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) struct ContextEntry {
    /// Inner `tokio::sync::Mutex` (NOT std): `add_messages`/
    /// `get_context_window`/`compress_context` are `async` and the lock is
    /// held across the `.await` while they run (processors may call
    /// `Model::invoke`). A std mutex held across an `await` that yields
    /// would deadlock or panic. Mirrors the two-stage locking documented in
    /// `napi_registry_react.rs` (the agent registries use the same tokio-Mutex pattern).
    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    pub context: Arc<tokio::sync::Mutex<ModelContext>>,
    pub session_id: String,
    pub context_id: String,
}

lazy_static::lazy_static! {
    /// Engine registry: `"ce_{n}"` → `Arc<tokio::sync::Mutex<ContextEngine>>`.
    /// (tokio Mutex: `create_context` mutates the engine; the engine lock is
    /// held only briefly and not across `.await`, but tokio Mutex keeps it
    /// consistent with the context lock below + the crate convention.)
    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    static ref CONTEXT_ENGINE_REGISTRY: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<ContextEngine>>>>> =
        Arc::new(Mutex::new(HashMap::new()));

    /// Context registry: `"{sessionId}_{contextId}"` → `ContextEntry`.
    #[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
    static ref CONTEXT_REGISTRY: Arc<Mutex<HashMap<String, ContextEntry>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

/// Context registry key — matches Java's `contextPool` key shape
/// (`sessionId + "_" + processContextId(contextId)`). A null/empty id
/// collapses to `default_session_id` / `default_context_id`, mirroring
/// agent-core-java's `processContextId` so shared-buffer recognisers still
/// match. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn context_key(session_id: &str, context_id: &str) -> String {
    let sid = if session_id.is_empty() || session_id == "null" {
        "default_session_id"
    } else {
        session_id
    };
    let cid = if context_id.is_empty() || context_id == "null" {
        "default_context_id"
    } else {
        context_id
    };
    format!("{}_{}", sid, cid)
}

/// Deserialize a nullable JSON arg. `"null"`/empty → `None`. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_json<T: serde::de::DeserializeOwned>(s: &str) -> Option<T> {
    if s.is_empty() || s == "null" {
        return None;
    }
    serde_json::from_str(s).ok()
}

/// Build a `ContextStats` snapshot from a `ModelContext`'s messages + tools.
/// Token tallies stay 0 (no token counter crossed from ArkTS). Factored out
/// of the ohos `ce_context_statistic_cb` so the count loop is host-testable
/// without a NAPI runtime. Mirrors jni `ce_context_statistic` (`jni_context_
/// engine.rs:398-414`).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn build_stats(ctx: &ModelContext) -> ContextStats {
    let mut stats = ContextStats::default();
    for m in ctx.get_messages() {
        stats.total_messages += 1;
        match m.role.as_str() {
            "system" => stats.system_messages += 1,
            "user" => stats.user_messages += 1,
            "assistant" => stats.assistant_messages += 1,
            "tool" => stats.tool_messages += 1,
            _ => {}
        }
    }
    stats.tools = ctx.get_tools().len() as i32;
    // Token tallies stay 0 (no token counter crossed from ArkTS).
    stats
}

/// Look up an engine `Arc` by handle. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn lookup_engine(handle: &str) -> Option<Arc<tokio::sync::Mutex<ContextEngine>>> {
    CONTEXT_ENGINE_REGISTRY.lock().unwrap().get(handle).cloned()
}

/// Look up a context entry by key. (Host-testable.)
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn lookup_context(handle: &str) -> Option<ContextEntry> {
    CONTEXT_REGISTRY.lock().unwrap().get(handle).cloned()
}

/// Clear both context-engine registries (env-teardown cleanup hook, 7.4).
/// Drops the stored engine `Arc<tokio::Mutex<ContextEngine>>` values AND the
/// `ContextEntry` records (which hold `Arc<tokio::Mutex<ModelContext>>` — the
/// context's message buffer + offload buffer are released on drop). Returns
/// the total count cleared (engines + contexts). Idempotent.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn clear_context_engine_registries() -> usize {
    let mut eng = CONTEXT_ENGINE_REGISTRY.lock().unwrap();
    let mut ctx = CONTEXT_REGISTRY.lock().unwrap();
    let n = eng.len() + ctx.len();
    eng.clear();
    ctx.clear();
    n
}

// ============================================================
// Host tests — pure logic (key collapse + JSON parse + stats)
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_key_collapses_null_and_empty() {
        assert_eq!(context_key("", ""), "default_session_id_default_context_id");
        assert_eq!(context_key("null", "null"), "default_session_id_default_context_id");
        assert_eq!(context_key("s1", "c1"), "s1_c1");
    }

    #[test]
    fn parse_json_handles_null_and_empty() {
        assert!(parse_json::<Vec<BaseMessage>>("").is_none());
        assert!(parse_json::<Vec<BaseMessage>>("null").is_none());
        assert!(parse_json::<Vec<BaseMessage>>("not json").is_none());
        assert!(parse_json::<Vec<BaseMessage>>("[]").is_some());
    }

    #[test]
    fn parse_json_reads_u32_option() {
        assert_eq!(parse_json::<u32>("5"), Some(5));
        assert_eq!(parse_json::<u32>("null"), None);
    }

    #[test]
    fn build_stats_counts_roles() {
        // Construct a ModelContext and set messages with mixed roles, then
        // verify build_stats tallies total + per-role counts. `ModelContext::
        // new(session_id, max_messages)` — the second arg is a u32 cap, not a
        // context id (there is no per-context id at the core level; the NAPI
        // layer tracks `context_id` itself in `ContextEntry`). Messages are
        // built as struct literals (BaseMessage's fields are all pub), the
        // same shape `schema.rs`'s own tests use.
        use openjiuwen_core::context::ModelContext;
        use openjiuwen_core::models::BaseMessage;
        use serde_json::Value;
        let mut ctx = ModelContext::new("test-sess", 100);
        fn msg(role: &str, content: &str) -> BaseMessage {
            BaseMessage {
                role: role.to_string(),
                content: Value::String(content.to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            }
        }
        let msgs = vec![
            msg("system", "sys"),
            msg("user", "hi"),
            msg("user", "again"),
            msg("assistant", "hello"),
            msg("tool", "result"),
        ];
        ctx.set_messages(msgs);
        let stats = build_stats(&ctx);
        assert_eq!(stats.total_messages, 5);
        assert_eq!(stats.system_messages, 1);
        assert_eq!(stats.user_messages, 2);
        assert_eq!(stats.assistant_messages, 1);
        assert_eq!(stats.tool_messages, 1);
        // Token tallies degrade to 0 (no token counter crossed).
        assert_eq!(stats.total_tokens, 0);
        assert_eq!(stats.system_message_tokens, 0);
    }
}

// ============================================================
// OHOS-gated NAPI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_context_engine_surface {
#![allow(dead_code)]

use super::*;
use crate::{
    napi_get_cb_info, napi_get_value_bool, napi_get_value_int32, napi_status,
    napi_callback_info, napi_env, napi_value,
};
use crate::napi_helpers::{extract_string, napi_error_json, new_string};
use crate::TOKIO_RUNTIME;

// B-class boundary codes (spec §7): single home is `napi_error_codes`.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::napi_error_codes::{
    ERR_CONTEXT_NOT_FOUND, ERR_ENGINE_NOT_FOUND, ERR_INVALID_JSON, ERR_SERIALIZE,
};

/// Read up to `N` positional args from cb_info (same helper as sysop).
unsafe fn read_args(env: napi_env, info: napi_callback_info, argv: &mut [napi_value]) -> usize {
    let mut argc: usize = argv.len();
    let st = napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if st != napi_status::ok {
        return 0;
    }
    argc
}

/// Serialize a `serde_json::Value` to a JSON-string ArkTS value, or an error
/// JSON on serialize failure (code `120302`).
unsafe fn ok_or_serialize_err(env: napi_env, v: &serde_json::Value) -> napi_value {
    match serde_json::to_string(v) {
        Ok(s) => new_string(env, &s),
        Err(e) => napi_error_json(env, &format!("serialize: {}", e), ERR_SERIALIZE),
    }
}

// ------------------------------------------------------------
// Engine lifecycle: ceCreate / ceDispose
// ------------------------------------------------------------

/// `ceCreate(configJson) -> engine handle string "ce_{n}"`.
///
/// Empty/`"null"` config → `ContextEngineConfig::new()`. Mirrors jni
/// `ce_native_create` (`jni_context_engine.rs:101-127`).
pub unsafe extern "C" fn ce_create_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let cfg_str = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let config: ContextEngineConfig = if cfg_str.is_empty() || cfg_str == "null" {
        ContextEngineConfig::new()
    } else {
        serde_json::from_str(&cfg_str).unwrap_or_else(|e| {
            log::warn!("ceCreate: invalid config json, using default: {}", e);
            ContextEngineConfig::new()
        })
    };
    let engine = ContextEngine::new(config);
    let handle = format!(
        "ce_{}",
        ENGINE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    );
    CONTEXT_ENGINE_REGISTRY
        .lock()
        .unwrap()
        .insert(handle.clone(), Arc::new(tokio::sync::Mutex::new(engine)));
    new_string(env, &handle)
}

/// `ceDispose(handle) -> void`. Idempotent.
pub unsafe extern "C" fn ce_dispose_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let h = extract_string(env, argv[0]);
        let _ = CONTEXT_ENGINE_REGISTRY.lock().unwrap().remove(&h);
    }
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

// ------------------------------------------------------------
// Context lifecycle: ceCreateContext / ceGetContext / ceSaveContexts
// ------------------------------------------------------------

/// `ceCreateContext(handle, contextId, sessionId, processorsJson,
/// historyJson, tokenCounterJson) -> context key string`.
///
/// Builds a `ModelContext` from the engine, sets processor specs + history,
/// and registers it under `context_key(session_id, context_id)`. Mirrors jni
/// `ce_native_create_context` (`jni_context_engine.rs:142-199`).
pub unsafe extern "C" fn ce_create_context_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 6] = [std::ptr::null_mut(); 6];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        return napi_error_json(
            env,
            "ceCreateContext requires (handle, contextId, sessionId)",
            ERR_ENGINE_NOT_FOUND,
        );
    }
    let handle = extract_string(env, argv[0]);
    let context_id = extract_string(env, argv[1]);
    let session_id = extract_string(env, argv[2]);
    let processors_str = if argc >= 4 { extract_string(env, argv[3]) } else { String::new() };
    let history_str = if argc >= 5 { extract_string(env, argv[4]) } else { String::new() };
    // tokenCounterJson (argv[5]) is ignored — the ArkTS TokenCounter object
    // can't cross to Rust (token stats degrade to 0).

    let Some(engine_arc) = lookup_engine(&handle) else {
        return napi_error_json(
            env,
            &format!("createContext: unknown engine handle '{}'", handle),
            ERR_ENGINE_NOT_FOUND,
        );
    };

    let specs: Vec<openjiuwen_core::context::ProcessorSpec> =
        parse_json(&processors_str).unwrap_or_default();
    let history: Vec<BaseMessage> = parse_json(&history_str).unwrap_or_default();

    let ctx = {
        let mut engine = engine_arc.blocking_lock();
        if !specs.is_empty() {
            engine.set_processor_specs(specs);
        }
        let mut c = engine.create_context(&session_id);
        if !history.is_empty() {
            c.set_messages(history);
        }
        c
    };

    let cid_clean = if context_id.is_empty() || context_id == "null" {
        "default_context_id".to_string()
    } else {
        context_id
    };
    let sid_clean = if session_id.is_empty() || session_id == "null" {
        "default_session_id".to_string()
    } else {
        session_id
    };
    let key = context_key(&sid_clean, &cid_clean);
    let entry = ContextEntry {
        context: Arc::new(tokio::sync::Mutex::new(ctx)),
        session_id: sid_clean,
        context_id: cid_clean,
    };
    CONTEXT_REGISTRY.lock().unwrap().insert(key.clone(), entry);
    new_string(env, &key)
}

/// `ceGetContext(handle, contextId, sessionId) -> context key | ""`.
pub unsafe extern "C" fn ce_get_context_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    let (context_id, session_id) = if argc >= 3 {
        (extract_string(env, argv[1]), extract_string(env, argv[2]))
    } else if argc >= 2 {
        (extract_string(env, argv[1]), String::new())
    } else {
        (String::new(), String::new())
    };
    let key = context_key(&session_id, &context_id);
    if CONTEXT_REGISTRY.lock().unwrap().contains_key(&key) {
        new_string(env, &key)
    } else {
        new_string(env, "")
    }
}

/// `ceSaveContexts(handle, sessionId, contextIdsJson) -> void` (no-op).
pub unsafe extern "C" fn ce_save_contexts_cb(env: napi_env, _info: napi_callback_info) -> napi_value {
    log::debug!("ceSaveContexts: no-op (rust checkpointer owns persistence)");
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

// ------------------------------------------------------------
// ModelContext ops — back JniModelContext's 12 abstract methods
// ------------------------------------------------------------

/// `ceContextSize(handle) -> i32`. Returns -1 on unknown context.
pub unsafe extern "C" fn ce_context_size_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let h = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let len = match lookup_context(&h) {
        Some(entry) => entry.context.blocking_lock().get_messages().len(),
        None => return {
            // -1 signals "unknown context" to ArkTS.
            let mut out: napi_value = std::ptr::null_mut();
            let _ = crate::napi_create_int64(env, -1, &mut out);
            out
        }
    };
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_int64(env, len as i64, &mut out);
    out
}

/// `ceGetMessages(handle) -> JSON string`.
pub unsafe extern "C" fn ce_context_get_messages_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let h = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let Some(entry) = lookup_context(&h) else {
        return napi_error_json(
            env,
            &format!("getMessages: unknown context '{}'", h),
            ERR_CONTEXT_NOT_FOUND,
        );
    };
    let msgs = entry.context.blocking_lock().get_messages().to_vec();
    let v = serde_json::to_value(&msgs).unwrap_or(serde_json::Value::Null);
    crate::napi_helpers::napi_ok_json(env, &v)
}

/// `ceAddMessages(handle, messagesJson) -> JSON string` (the appended msgs).
pub unsafe extern "C" fn ce_context_add_messages_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    let h = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let msgs_str = if argc >= 2 { extract_string(env, argv[1]) } else { String::new() };
    let messages: Vec<BaseMessage> = match parse_json(&msgs_str) {
        Some(m) => m,
        None => return napi_error_json(env, "addMessages: invalid messages json", ERR_INVALID_JSON),
    };
    let Some(entry) = lookup_context(&h) else {
        return napi_error_json(
            env,
            &format!("addMessages: unknown context '{}'", h),
            ERR_CONTEXT_NOT_FOUND,
        );
    };
    let appended = TOKIO_RUNTIME.block_on(async {
        let mut ctx = entry.context.lock().await;
        ctx.add_messages(messages).await
    });
    let v = serde_json::to_value(&appended).unwrap_or(serde_json::Value::Null);
    ok_or_serialize_err(env, &v)
}

/// `ceSetMessages(handle, messagesJson) -> void`.
pub unsafe extern "C" fn ce_context_set_messages_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    let h = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let msgs_str = if argc >= 2 { extract_string(env, argv[1]) } else { String::new() };
    let messages: Vec<BaseMessage> = match parse_json(&msgs_str) {
        Some(m) => m,
        None => {
            log::warn!("ceSetMessages: invalid messages json for '{}'", h);
            let mut undef: napi_value = std::ptr::null_mut();
            let _ = crate::napi_get_undefined(env, &mut undef);
            return undef;
        }
    };
    match lookup_context(&h) {
        Some(entry) => entry.context.blocking_lock().set_messages(messages),
        None => log::warn!("ceSetMessages: unknown context '{}'", h),
    }
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

/// `ceContextPopMessages(handle, size, withHistory) -> JSON string`.
pub unsafe extern "C" fn ce_context_pop_messages_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    let h = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let size = if argc >= 2 {
        let mut s: i32 = 0;
        if napi_get_value_int32(env, argv[1], &mut s) == napi_status::ok {
            s
        } else {
            0
        }
    } else {
        0
    };
    let with_history = if argc >= 3 {
        let mut b: bool = false;
        napi_get_value_bool(env, argv[2], &mut b) == napi_status::ok && b
    } else {
        false
    };
    let Some(entry) = lookup_context(&h) else {
        return napi_error_json(
            env,
            &format!("popMessages: unknown context '{}'", h),
            ERR_CONTEXT_NOT_FOUND,
        );
    };
    let n = if size < 0 { 0 } else { size as usize };
    let popped = {
        let mut ctx = entry.context.blocking_lock();
        ctx.pop_messages(n, with_history)
    };
    let v = serde_json::to_value(&popped).unwrap_or(serde_json::Value::Null);
    crate::napi_helpers::napi_ok_json(env, &v)
}

/// `ceClearMessages(handle, withHistory) -> void`.
pub unsafe extern "C" fn ce_context_clear_messages_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    let h = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    match lookup_context(&h) {
        Some(entry) => entry.context.blocking_lock().clear_messages(),
        None => log::warn!("ceClearMessages: unknown context '{}'", h),
    }
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

/// `ceContextSessionId(handle) -> string`.
pub unsafe extern "C" fn ce_context_session_id_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let h = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    match lookup_context(&h) {
        Some(entry) => new_string(env, &entry.session_id),
        None => new_string(env, ""),
    }
}

/// `ceContextContextId(handle) -> string`.
pub unsafe extern "C" fn ce_context_context_id_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let h = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    match lookup_context(&h) {
        Some(entry) => new_string(env, &entry.context_id),
        None => new_string(env, ""),
    }
}

/// `ceContextStatistic(handle) -> JSON string` (a `ContextStats` snapshot).
pub unsafe extern "C" fn ce_context_statistic_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    let h = if argc >= 1 { extract_string(env, argv[0]) } else { String::new() };
    let Some(entry) = lookup_context(&h) else {
        return napi_error_json(
            env,
            &format!("statistic: unknown context '{}'", h),
            ERR_CONTEXT_NOT_FOUND,
        );
    };
    let stats = {
        let ctx = entry.context.blocking_lock();
        build_stats(&ctx)
    };
    let v = serde_json::to_value(&stats).unwrap_or(serde_json::Value::Null);
    crate::napi_helpers::napi_ok_json(env, &v)
}

/// `ceGetContextWindow(handle, systemMsgsJson, toolsJson, windowSizeJson,
/// dialogueRoundJson, kwargsJson) -> JSON string`.
pub unsafe extern "C" fn ce_context_get_context_window_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 6] = [std::ptr::null_mut(); 6];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "getContextWindow requires (handle)",
            ERR_CONTEXT_NOT_FOUND,
        );
    }
    let h = extract_string(env, argv[0]);
    let Some(entry) = lookup_context(&h) else {
        return napi_error_json(
            env,
            &format!("getContextWindow: unknown context '{}'", h),
            ERR_CONTEXT_NOT_FOUND,
        );
    };
    let system_msgs: Vec<BaseMessage> = if argc >= 2 {
        parse_json(&extract_string(env, argv[1])).unwrap_or_default()
    } else {
        vec![]
    };
    let tools: Vec<ToolInfo> = if argc >= 3 {
        parse_json(&extract_string(env, argv[2])).unwrap_or_default()
    } else {
        vec![]
    };
    let window_size: Option<u32> = if argc >= 4 { parse_json(&extract_string(env, argv[3])) } else { None };
    let dialogue_round: Option<u32> = if argc >= 5 { parse_json(&extract_string(env, argv[4])) } else { None };
    let mut kwargs: HashMap<String, serde_json::Value> = if argc >= 6 {
        parse_json(&extract_string(env, argv[5])).unwrap_or_default()
    } else {
        HashMap::new()
    };

    let window: openjiuwen_core::context::ContextWindow = TOKIO_RUNTIME.block_on(async {
        let mut ctx = entry.context.lock().await;
        // get_context_window asserts window/round > 0 when Some; pass through
        // only strictly-positive values (None = use config default).
        let ws = window_size.filter(|&w| w > 0);
        let dr = dialogue_round.filter(|&r| r > 0);
        ctx.get_context_window(system_msgs, tools, ws, dr, &mut kwargs).await
    });
    let v = serde_json::to_value(&window).unwrap_or(serde_json::Value::Null);
    ok_or_serialize_err(env, &v)
}

/// `ceContextCompress(handle, processorTypesJson, kwargsJson) -> JSON string`
/// (`"compressed"` / `"noop"` inside the standard envelope).
pub unsafe extern "C" fn ce_context_compress_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return napi_error_json(
            env,
            "compressContext requires (handle)",
            ERR_CONTEXT_NOT_FOUND,
        );
    }
    let h = extract_string(env, argv[0]);
    let Some(entry) = lookup_context(&h) else {
        return napi_error_json(
            env,
            &format!("compressContext: unknown context '{}'", h),
            ERR_CONTEXT_NOT_FOUND,
        );
    };
    let processor_types: Option<Vec<String>> = if argc >= 2 {
        parse_json(&extract_string(env, argv[1]))
    } else {
        None
    };
    let mut kwargs: HashMap<String, serde_json::Value> = if argc >= 3 {
        parse_json(&extract_string(env, argv[2])).unwrap_or_default()
    } else {
        HashMap::new()
    };

    let result: String = TOKIO_RUNTIME.block_on(async {
        let mut ctx = entry.context.lock().await;
        let pt_ref = processor_types.as_deref();
        ctx.compress_context(pt_ref, &mut kwargs).await
    });
    let v = serde_json::to_value(&result).unwrap_or(serde_json::Value::Null);
    crate::napi_helpers::napi_ok_json(env, &v)
}

/// `contextHasProcessor(processorType) -> 1|0`.
///
/// Whether a `ContextProcessor` is registered under `processorType` in the
/// process-wide factory table (core `context::has_processor`). Not
/// handle-scoped — the registry is global, mirroring `register_processor`'s
/// install point. Returns `1`/`0` (the int-bool convention).
pub unsafe extern "C" fn context_has_processor_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return crate::napi_helpers::napi_error_json(
            env,
            "contextHasProcessor requires (processorType)",
            ERR_CONTEXT_NOT_FOUND,
        );
    }
    let processor_type = extract_string(env, argv[0]);
    let present = openjiuwen_core::context::has_processor(&processor_type);
    let mut out: napi_value = std::ptr::null_mut();
    let _ = crate::napi_create_int64(env, if present { 1 } else { 0 }, &mut out);
    out
}
} // end mod napi_context_engine_surface (ohos-gated)

/// Build the context-engine property descriptors so `module_init` can register
/// them. Only meaningful under OHOS.
#[cfg(target_env = "ohos")]
pub fn context_engine_property_descriptors() -> Vec<crate::napi_property_descriptor> {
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
        // B01: `ce*` (= context engine 首字母缩写) → 双层前缀（spec §3 + §2-3）：
        // 引擎句柄层 `contextEngine*`（2 个），上下文对象层 `context*`（14 个）。
        method!("contextEngineCreate", napi_context_engine_surface::ce_create_cb),
        method!("contextEngineDispose", napi_context_engine_surface::ce_dispose_cb),
        method!("contextCreate", napi_context_engine_surface::ce_create_context_cb),
        method!("contextGet", napi_context_engine_surface::ce_get_context_cb),
        method!("contextSave", napi_context_engine_surface::ce_save_contexts_cb),
        method!("contextSize", napi_context_engine_surface::ce_context_size_cb),
        method!("contextGetMessages", napi_context_engine_surface::ce_context_get_messages_cb),
        method!("contextAddMessages", napi_context_engine_surface::ce_context_add_messages_cb),
        method!("contextSetMessages", napi_context_engine_surface::ce_context_set_messages_cb),
        method!("contextPopMessages", napi_context_engine_surface::ce_context_pop_messages_cb),
        method!("contextClearMessages", napi_context_engine_surface::ce_context_clear_messages_cb),
        method!("contextSessionId", napi_context_engine_surface::ce_context_session_id_cb),
        method!("contextId", napi_context_engine_surface::ce_context_context_id_cb),
        method!("contextStatistic", napi_context_engine_surface::ce_context_statistic_cb),
        method!("contextGetWindow", napi_context_engine_surface::ce_context_get_context_window_cb),
        method!("contextCompress", napi_context_engine_surface::ce_context_compress_cb),
        // B10 补面: 进程级处理器表的只读查询（core `has_processor`）。注册面
        // （`register_processor`）需要宿主传入 Rust 闭包工厂 —— NAPI 无法传递，
        // 记为 C 类（规范 §11）。
        method!("contextHasProcessor", napi_context_engine_surface::context_has_processor_cb),
    ]
}
