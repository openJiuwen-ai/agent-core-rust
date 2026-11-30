//! JNI bridge for the in-memory checkpointer (`InMemoryCheckpointer`).
//!
//! The session-state store (`sessionId -> state JSON`) lives here in Rust
//! behind a registry handle (mirrors the `JniContextEngine` handle model).
//! The Java `InMemoryCheckpointer` is a thin delegator that serialises the
//! session's recoverable state (`State.getState()`) to JSON and calls
//! save/recover/release. No behavioural logic lives in Java (core rule).
//!
//! The checkpoint *deferral* logic (skip `postAgentExecute` while sibling
//! streams remain active) lives in the task-scoped `TaskScopedAgentSessionApi`,
//! not here - this store is a plain save/recover/release map.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::Value;

use crate::helpers::*;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniInMemoryCheckpointer";

/// Monotonic handle counter (no Date/random available in JNI host init).
static IMC_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Per-checkpointer store: session id -> serialized state.
type Store = HashMap<String, Value>;

lazy_static::lazy_static! {
    static ref IMC_REGISTRY: Arc<Mutex<HashMap<String, Arc<Mutex<Store>>>>> =
        Arc::new(Mutex::new(HashMap::new()));
}

fn lookup(handle: &str) -> Option<Arc<Mutex<Store>>> {
    IMC_REGISTRY.lock().unwrap().get(handle).cloned()
}

/// `nativeCreate() -> String handle`
#[no_mangle]
pub extern "system" fn imc_native_create(mut env: JNIEnv, _class: JClass) -> jstring {
    let handle = format!("imc_{}", IMC_COUNTER.fetch_add(1, Ordering::SeqCst));
    IMC_REGISTRY
        .lock()
        .unwrap()
        .insert(handle.clone(), Arc::new(Mutex::new(HashMap::new())));
    new_jstring(&mut env, &handle)
}

/// `nativeDispose(String handle)`
#[no_mangle]
pub extern "system" fn imc_native_dispose(mut env: JNIEnv, _class: JClass, handle: JString) {
    let h = extract_jstring(&mut env, handle);
    IMC_REGISTRY.lock().unwrap().remove(&h);
}

/// `nativeSave(String handle, String sessionId, String stateJson)`
#[no_mangle]
pub extern "system" fn imc_native_save(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    session_id: JString,
    state_json: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let sid = extract_jstring(&mut env, session_id);
    let sstr = extract_jstring(&mut env, state_json);
    if sid.is_empty() {
        return;
    }
    let store = match lookup(&h) {
        Some(s) => s,
        None => return,
    };
    let val: Value = if sstr.is_empty() || sstr == "null" {
        Value::Null
    } else {
        serde_json::from_str(&sstr).unwrap_or(Value::Null)
    };
    store.lock().unwrap().insert(sid, val);
}

/// `nativeRecover(String handle, String sessionId) -> String stateJson`
///
/// Returns the empty string when no state is stored (Java treats empty as
/// "no prior state" and skips `setState`).
#[no_mangle]
pub extern "system" fn imc_native_recover(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    session_id: JString,
) -> jstring {
    let h = extract_jstring(&mut env, handle);
    let sid = extract_jstring(&mut env, session_id);
    let store = match lookup(&h) {
        Some(s) => s,
        None => return new_jstring(&mut env, ""),
    };
    let val = store.lock().unwrap().get(&sid).cloned();
    match val {
        Some(v) if !v.is_null() => new_jstring(&mut env, &v.to_string()),
        _ => new_jstring(&mut env, ""),
    }
}

/// `nativeRelease(String handle, String sessionId)` - drop one session's state.
#[no_mangle]
pub extern "system" fn imc_native_release(
    mut env: JNIEnv,
    _class: JClass,
    handle: JString,
    session_id: JString,
) {
    let h = extract_jstring(&mut env, handle);
    let sid = extract_jstring(&mut env, session_id);
    if let Some(store) = lookup(&h) {
        store.lock().unwrap().remove(&sid);
    }
}

/// Register JniInMemoryCheckpointer native methods - called from JNI_OnLoad.
pub fn register_inmemory_checkpointer_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeCreate"),
            sig: jni::strings::JNIString::from("()Ljava/lang/String;"),
            fn_ptr: imc_native_create as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeDispose"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: imc_native_dispose as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeSave"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: imc_native_save as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRecover"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: imc_native_recover as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRelease"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: imc_native_release as *mut std::ffi::c_void,
        },
    ];

    env.register_native_methods(CLASS_PATH, &methods)
        .unwrap_or_else(|e| {
            log::error!(
                "Failed to register JniInMemoryCheckpointer native methods: {}",
                e
            )
        });
}
