//! The JNIEnv helpers the memory boundary actually uses
//! (`agent_memory::response`, `host_embedding::host_embed_call`) — trimmed from
//! `crates/ffi/jni/src/helpers.rs`; nothing else in this crate touches a
//! JNIEnv helper.

use jni::objects::JString;
use jni::sys::jstring;
use jni::JNIEnv;

use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};

pub fn new_jstring(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// Run `f` inside a JNI local reference frame on an already-attached `env`.
///
/// Every local reference `f` creates is released when the frame pops. Callers on
/// permanently attached threads (tokio workers, `spawn_blocking` threads) must use
/// this for Rust-initiated upcalls: without it those references accumulate until
/// ART's local reference table overflows (about 512 slots).
///
/// `f` must return owned Rust data, never a `JObject` (the frame frees it on pop).
/// `jni_error_status` classifies errors raised by the frame machinery itself;
/// business errors from `f` keep their own status.
pub fn run_in_local_frame<R>(
    env: &mut JNIEnv,
    jni_error_status: StatusCode,
    f: impl FnOnce(&mut JNIEnv) -> Result<R, BaseError>,
) -> Result<R, BaseError> {
    let frame_result: Result<R, FrameError> =
        env.with_local_frame(16, |env| f(env).map_err(FrameError::Core));
    match frame_result {
        Ok(value) => Ok(value),
        Err(FrameError::Core(error)) => Err(error),
        Err(FrameError::Jni(error)) => Err(build_error(
            jni_error_status,
            format!("jni local frame error: {error}"),
        )),
    }
}

/// Error type required by `JNIEnv::with_local_frame` (`E: From<jni::Error>`).
///
/// Carrying `BaseError` through preserves the business status code from `f`.
enum FrameError {
    Jni(jni::errors::Error),
    Core(BaseError),
}

impl From<jni::errors::Error> for FrameError {
    fn from(error: jni::errors::Error) -> Self {
        FrameError::Jni(error)
    }
}

impl From<BaseError> for FrameError {
    fn from(error: BaseError) -> Self {
        FrameError::Core(error)
    }
}

pub fn extract_jstring(env: &mut JNIEnv, js: JString) -> String {
    env.get_string(&js).map(|s| s.into()).unwrap_or_default()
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
