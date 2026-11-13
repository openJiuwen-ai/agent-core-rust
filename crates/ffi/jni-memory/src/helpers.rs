//! The two JNIEnv helpers the memory boundary actually uses
//! (`agent_memory::response`) — trimmed from `crates/ffi/jni/src/helpers.rs`;
//! nothing else in this crate touches a JNIEnv helper.

use jni::sys::jstring;
use jni::JNIEnv;

pub fn new_jstring(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn jni_ok_json(env: &mut JNIEnv, value: &serde_json::Value) -> jstring {
    let json = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    new_jstring(env, &json)
}

pub fn jni_error_json(env: &mut JNIEnv, message: &str, code: i32) -> jstring {
    let error = serde_json::json!({
        "code": code,
        "message": message,
        "result_type": "error",
    });
    jni_ok_json(env, &error)
}
