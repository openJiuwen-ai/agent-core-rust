//! JNI bridge for Rust `ContextEngine` + `ModelContext` (step 3d-5).
//!
//! Registers the `com/openjiuwen/jni/JniContextEngine` native methods. The Java
//! `ContextEngine` ctor builds an engine handle via `nativeCreate`; `createContext`/
//! `getContext`/`saveContexts` delegate here. The returned context handle backs a
//! Java `JniModelContext` whose 12 abstract `ModelContext` methods round-trip to
//! Rust `ModelContext` via the `nativeContext*` methods below.
//!
//! Registry-id model (mirrors the agent/runner bridges): `nativeCreate` returns a
//! process-unique engine id; Rust keeps `Arc<Mutex<ContextEngine>>` in
//! `CONTEXT_ENGINE_REGISTRY`. `nativeCreateContext` returns a context key
//! (`{sessionId}_{contextId}`); Rust keeps `Arc<Mutex<ModelContext>>` (+ the
//! session/context ids for the SessionId()/ContextId() accessors) in
//! `CONTEXT_REGISTRY`. All `nativeContext*` ops take that context key.
//!
//! `nativeSaveContexts` is a no-op: the Rust session checkpointer persists context
//! state on its own schedule (in-memory for now); an explicit Java-side save has no
//! additional work to do. `tokenCounter`/processors config cross as JSON; the Java
//! `TokenCounter` object itself can't cross to Rust, so it is ignored (token stats
//! degrade to 0 - matches Java `tokenCounter == null`).
//!
//! No behavioral logic lives in Java (core rule: Rust implements behavior, Java is
//! a thin delegation glue layer).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;
use serde_json::Value;

use openjiuwen_core::context::ModelContext;
use openjiuwen_core::context::ContextEngineConfig;
use openjiuwen_core::context::ContextEngine;
use openjiuwen_core::context::{ContextStats, ContextWindow, ProcessorSpec};
use openjiuwen_core::models::BaseMessage;
use openjiuwen_core::tools::ToolInfo;

use crate::helpers::*;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniContextEngine";

/// Monotonic engine-handle counter (no Date/random available in JNI host init).
static ENGINE_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct ContextEntry {
    pub context: Arc<Mutex<ModelContext>>,
    pub session_id: String,
    pub context_id: String,
}

lazy_static::lazy_static! {
    static ref CONTEXT_ENGINE_REGISTRY: Arc<Mutex<HashMap<String, Arc<Mutex<ContextEngine>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    static ref CONTEXT_REGISTRY: Arc<Mutex<HashMap<String, ContextEntry>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

/// Context registry key - matches Java's `contextPool` key shape
/// (`sessionId + "_" + processContextId(contextId)`). A null/empty id collapses
/// to `default_context_id`, mirroring agent-core-java's `processContextId` so
/// that `SessionSharedBufferLock.isSharedSessionBuffer(contextId)` recognises
/// the shared buffer.
fn context_key(session_id: &str, context_id: &str) -> String {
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

fn lookup_engine(handle: &str) -> Option<Arc<Mutex<ContextEngine>>> {
    CONTEXT_ENGINE_REGISTRY.lock().unwrap().get(handle).cloned()
}

pub fn lookup_context(handle: &str) -> Option<ContextEntry> {
    CONTEXT_REGISTRY.lock().unwrap().get(handle).cloned()
}

/// Deserialize a nullable JSON arg. `"null"`/empty -> None.
fn parse_json<T: serde::de::DeserializeOwned>(s: &str) -> Option<T> {
    if s.is_empty() || s == "null" {
        return None;
    }
    serde_json::from_str(s).ok()
}

// ---------------------------------------------------------------------------
// Engine lifecycle: nativeCreate / nativeDispose
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn ce_native_register_java_processor(
    mut env: JNIEnv,
    _class: JClass,
    processor_type: JString,
) {
    let processor_type = extract_jstring(&mut env, processor_type);
    if processor_type.is_empty() || processor_type == "null" {
        return;
    }
    crate::jni_java_context_processor::register_java_processor_factory(&processor_type);
}

#[no_mangle]
pub extern "system" fn ce_native_create(
    mut env: JNIEnv,
    _class: JClass,
    config_json: JString,
) -> jstring {
    let cfg_str = extract_jstring(&mut env, config_json);
    let config: ContextEngineConfig = if cfg_str.is_empty() || cfg_str == "null" {
        ContextEngineConfig::new()
    } else {
        match serde_json::from_str(&cfg_str) {
            Ok(c) => c,
            Err(e) => {
                log::warn!(
                    "ce_native_create: invalid config json, using default: {}",
                    e
                );
                ContextEngineConfig::new()
            }
        }
    };
    let engine = ContextEngine::new(config);
    let handle = format!("ce_{}", ENGINE_COUNTER.fetch_add(1, Ordering::SeqCst));
    CONTEXT_ENGINE_REGISTRY
        .lock()
        .unwrap()
        .insert(handle.clone(), Arc::new(Mutex::new(engine)));
    new_jstring(&mut env, &handle)
}

#[no_mangle]
pub extern "system" fn ce_native_dispose(mut env: JNIEnv, _class: JClass, handle: JString) {
    let h = extract_jstring(&mut env, handle);
    let _ = CONTEXT_ENGINE_REGISTRY.lock().unwrap().remove(&h);
}

// ---------------------------------------------------------------------------
// Context lifecycle: nativeCreateContext / nativeGetContext / nativeSaveContexts
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn ce_native_create_context(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    context_id: JString,
    session_id: JString,
    processors_json: JString,
    history_json: JString,
    _token_counter_json: JString,
) -> jstring {
    let handle = extract_jstring(&mut env, handle);
    let context_id = extract_jstring(&mut env, context_id);
    let session_id = extract_jstring(&mut env, session_id);
    let processors_str = extract_jstring(&mut env, processors_json);
    let history_str = extract_jstring(&mut env, history_json);

    let engine_arc = match lookup_engine(&handle) {
        Some(e) => e,
        None => {
            return jni_error_json(
                &mut env,
                &format!("createContext: unknown engine handle '{}'", handle),
                120300,
            )
        }
    };

    let specs: Vec<ProcessorSpec> = parse_json(&processors_str).unwrap_or_default();
    let history: Vec<BaseMessage> = parse_json(&history_str).unwrap_or_default();

    let ctx = {
        let mut engine = engine_arc.lock().unwrap();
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
        context: Arc::new(Mutex::new(ctx)),
        session_id: sid_clean,
        context_id: cid_clean,
    };
    CONTEXT_REGISTRY.lock().unwrap().insert(key.clone(), entry);
    new_jstring(&mut env, &key)
}

#[no_mangle]
pub extern "system" fn ce_native_get_context(
    mut env: JNIEnv,
    _class: JClass,
    _handle: JString,
    context_id: JString,
    session_id: JString,
) -> jstring {
    let context_id = extract_jstring(&mut env, context_id);
    let session_id = extract_jstring(&mut env, session_id);
    let key = context_key(&session_id, &context_id);
    if CONTEXT_REGISTRY.lock().unwrap().contains_key(&key) {
        new_jstring(&mut env, &key)
    } else {
        new_jstring(&mut env, "")
    }
}

#[no_mangle]
pub extern "system" fn ce_native_save_contexts(
    _env: JNIEnv,
    _class: JClass,
    _handle: JString,
    _session_id: JString,
    _context_ids_json: JString,
) {
    // No-op: the Rust session checkpointer persists context state on its own
    // schedule (in-memory for now). An explicit Java-side save has no extra work.
    log::debug!("ce_native_save_contexts: no-op (rust checkpointer owns persistence)");
}

// ---------------------------------------------------------------------------
// ModelContext ops (back JniModelContext's 12 abstract methods)
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn ce_context_size(mut env: JNIEnv, _class: JClass, handle: JString) -> jint {
    let h = extract_jstring(&mut env, handle);
    match lookup_context(&h) {
        Some(entry) => entry.context.lock().unwrap().get_messages().len() as jint,
        None => -1,
    }
}

#[no_mangle]
pub extern "system" fn ce_context_get_messages(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let entry = match lookup_context(&h) {
        Some(e) => e,
        None => {
            return jni_error_json(
                &mut env,
                &format!("getMessages: unknown context '{}'", h),
                120301,
            )
        }
    };
    let msgs = entry.context.lock().unwrap().get_messages().to_vec();
    match serde_json::to_value(&msgs) {
        Ok(v) => jni_ok_json(&mut env, &v),
        Err(e) => jni_error_json(&mut env, &format!("getMessages serialize: {}", e), 120302),
    }
}

#[no_mangle]
pub extern "system" fn ce_context_add_messages(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    messages_json: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let msgs_str = extract_jstring(&mut env, messages_json);
    let messages: Vec<BaseMessage> = match parse_json(&msgs_str) {
        Some(m) => m,
        None => return jni_error_json(&mut env, "addMessages: invalid messages json", 120303),
    };
    let entry = match lookup_context(&h) {
        Some(e) => e,
        None => {
            return jni_error_json(
                &mut env,
                &format!("addMessages: unknown context '{}'", h),
                120301,
            )
        }
    };
    let appended = {
        let mut ctx = entry.context.lock().unwrap();
        // `add_messages` is `async` (processors may call `Model::invoke`);
        // drive it on the crate `TOKIO_RUNTIME`.
        crate::TOKIO_RUNTIME.block_on(ctx.add_messages(messages))
    };
    match serde_json::to_value(&appended) {
        Ok(v) => jni_ok_json(&mut env, &v),
        Err(e) => jni_error_json(&mut env, &format!("addMessages serialize: {}", e), 120302),
    }
}

#[no_mangle]
pub extern "system" fn ce_context_set_messages(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    messages_json: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let msgs_str = extract_jstring(&mut env, messages_json);
    let messages: Vec<BaseMessage> = match parse_json(&msgs_str) {
        Some(m) => m,
        None => {
            log::warn!("ce_context_set_messages: invalid messages json for '{}'", h);
            return;
        }
    };
    match lookup_context(&h) {
        Some(entry) => entry.context.lock().unwrap().set_messages(messages),
        None => log::warn!("ce_context_set_messages: unknown context '{}'", h),
    }
}

#[no_mangle]
pub extern "system" fn ce_context_pop_messages(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    size: jint,
    with_history: jboolean,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let entry = match lookup_context(&h) {
        Some(e) => e,
        None => {
            return jni_error_json(
                &mut env,
                &format!("popMessages: unknown context '{}'", h),
                120301,
            )
        }
    };
    let n = if size < 0 { 0 } else { size as usize };
    // Delegate to `ModelContext::pop_messages`, which mirrors Java
    // `SessionModelContext.popMessages` -> `ContextMessageBuffer.popBack`:
    // pops the NEWEST `n` messages. The prior inline `msgs[..take]` popped the
    // OLDEST, which mismatched Java's popBack semantics (the `ModelContext`
    // javadoc saying "oldest" is misleading - the real impl is popBack). With
    // the method now in place, the bridge delegates rather than re-implementing.
    // `with_history` is a no-op distinction (Rust ModelContext holds a single
    // message store, no separate persistent-history buffer) but threaded for parity.
    let with_history = with_history != 0;
    let popped = {
        let mut ctx = entry.context.lock().unwrap();
        ctx.pop_messages(n, with_history)
    };
    match serde_json::to_value(&popped) {
        Ok(v) => jni_ok_json(&mut env, &v),
        Err(e) => jni_error_json(&mut env, &format!("popMessages serialize: {}", e), 120302),
    }
}

#[no_mangle]
pub extern "system" fn ce_context_clear_messages(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    _with_history: jboolean,
) {
    let h = extract_jstring(&mut env, handle);
    match lookup_context(&h) {
        Some(entry) => entry.context.lock().unwrap().clear_messages(),
        None => log::warn!("ce_context_clear_messages: unknown context '{}'", h),
    }
}

#[no_mangle]
pub extern "system" fn ce_context_session_id(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    match lookup_context(&h) {
        Some(entry) => new_jstring(&mut env, &entry.session_id),
        None => new_jstring(&mut env, ""),
    }
}

#[no_mangle]
pub extern "system" fn ce_context_context_id(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    match lookup_context(&h) {
        Some(entry) => new_jstring(&mut env, &entry.context_id),
        None => new_jstring(&mut env, ""),
    }
}

#[no_mangle]
pub extern "system" fn ce_context_statistic(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let entry = match lookup_context(&h) {
        Some(e) => e,
        None => {
            return jni_error_json(
                &mut env,
                &format!("statistic: unknown context '{}'", h),
                120301,
            )
        }
    };
    let ctx = entry.context.lock().unwrap();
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
    // Token tallies stay 0 (no token counter crossed from Java).
    match serde_json::to_value(&stats) {
        Ok(v) => jni_ok_json(&mut env, &v),
        Err(e) => jni_error_json(&mut env, &format!("statistic serialize: {}", e), 120302),
    }
}

#[no_mangle]
pub extern "system" fn ce_context_get_context_window(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    system_msgs_json: JString,
    tools_json: JString,
    window_size_json: JString,
    dialogue_round_json: JString,
    kwargs_json: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let entry = match lookup_context(&h) {
        Some(e) => e,
        None => {
            return jni_error_json(
                &mut env,
                &format!("getContextWindow: unknown context '{}'", h),
                120301,
            )
        }
    };
    let system_msgs: Vec<BaseMessage> =
        parse_json(&extract_jstring(&mut env, system_msgs_json)).unwrap_or_default();
    let tools: Vec<ToolInfo> =
        parse_json(&extract_jstring(&mut env, tools_json)).unwrap_or_default();
    let window_size: Option<u32> = parse_json(&extract_jstring(&mut env, window_size_json));
    let dialogue_round: Option<u32> = parse_json(&extract_jstring(&mut env, dialogue_round_json));
    let mut kwargs: HashMap<String, Value> =
        parse_json(&extract_jstring(&mut env, kwargs_json)).unwrap_or_default();

    let window: ContextWindow = {
        let mut ctx = entry.context.lock().unwrap();
        // get_context_window asserts window/round > 0 when Some; guard None-or-0
        // by passing through only strictly-positive values (None = use config default).
        let ws = window_size.filter(|&w| w > 0);
        let dr = dialogue_round.filter(|&r| r > 0);
        // `get_context_window` is `async` (processors may call `Model::invoke`);
        // drive it on the crate `TOKIO_RUNTIME` (Java callers are synchronous).
        crate::TOKIO_RUNTIME.block_on(ctx.get_context_window(
            system_msgs,
            tools,
            ws,
            dr,
            &mut kwargs,
        ))
    };
    match serde_json::to_value(&window) {
        Ok(v) => jni_ok_json(&mut env, &v),
        Err(e) => jni_error_json(
            &mut env,
            &format!("getContextWindow serialize: {}", e),
            120302,
        ),
    }
}

/// `nativeContextCompress(handle, processorTypesJson, kwargsJson) -> String`
///
/// Runs the compression-processor pipeline on the context (mirrors Java
/// `ModelContext.compressContext(List<String>, Map)`). `processorTypesJson`
/// is a JSON array of processor-type names to filter to (or `null`/`[]` for
/// all compression processors); `kwargsJson` is a JSON object forwarded to
/// each processor. Returns `"compressed"` or `"noop"` (Java's return shape)
/// inside the standard `{code,errMsg,data}` envelope.
#[no_mangle]
pub extern "system" fn ce_context_compress(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    processor_types_json: JString,
    kwargs_json: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let entry = match lookup_context(&h) {
        Some(e) => e,
        None => {
            return jni_error_json(
                &mut env,
                &format!("compressContext: unknown context '{}'", h),
                120301,
            )
        }
    };
    let processor_types: Option<Vec<String>> = {
        let s = extract_jstring(&mut env, processor_types_json);
        if s.is_empty() || s == "null" {
            None
        } else {
            serde_json::from_str::<Vec<String>>(&s)
                .ok()
                .filter(|v| !v.is_empty())
        }
    };
    let mut kwargs: HashMap<String, Value> =
        parse_json(&extract_jstring(&mut env, kwargs_json)).unwrap_or_default();

    let result = {
        let mut ctx = entry.context.lock().unwrap();
        // `compress_context` is `async` (compression processors call
        // `Model::invoke`); drive it on the crate `TOKIO_RUNTIME`.
        crate::TOKIO_RUNTIME.block_on(ctx.compress_context(processor_types.as_deref(), &mut kwargs))
    };
    jni_ok_json(&mut env, &Value::String(result))
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register JniContextEngine native methods - called from JNI_OnLoad.
pub fn register_context_engine_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ce_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRegisterJavaProcessor"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: ce_native_register_java_processor as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDispose"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: ce_native_dispose as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreateContext"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: ce_native_create_context as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGetContext"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ce_native_get_context as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSaveContexts"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: ce_native_save_contexts as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextSize"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)I"),
            fn_ptr: ce_context_size as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextGetMessages"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ce_context_get_messages as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextAddMessages"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ce_context_add_messages as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextSetMessages"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: ce_context_set_messages as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextPopMessages"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;IZ)Ljava/lang/String;"),
            fn_ptr: ce_context_pop_messages as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextClearMessages"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Z)V"),
            fn_ptr: ce_context_clear_messages as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextSessionId"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ce_context_session_id as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextContextId"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ce_context_context_id as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextStatistic"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)Ljava/lang/String;"),
            fn_ptr: ce_context_statistic as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextGetContextWindow"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: ce_context_get_context_window as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeContextCompress"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: ce_context_compress as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| {
            log::error!("Failed to register JniContextEngine native methods: {}", e)
        });
}
