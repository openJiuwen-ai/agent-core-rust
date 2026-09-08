//! JNI bridge for the deferred-A2A settle timeout override.
//!
//! Java configures the timeout via the system property
//! `openjiuwen.a2a.deferred-handoff-timeout-seconds` (`-D…=…`); rust core has
//! no JVM property access and reads `OPENJIUWEN_A2A_DEFERRED_HANDOFF_TIMEOUT_SECONDS`
//! instead. The Java shell (`DuplexAsyncDelegationHandoff`) reads the property
//! once at class load and pushes it across via
//! [`nativeSetDeferredHandoffTimeoutSeconds`], so a `-D` override reaches the
//! rust settle path in JNI embeddings (mirrors the gated-tool release-timeout
//! dual-channel split; non-JVM deployments keep using the env var).

use jni::objects::JObject;
use jni::sys::jlong;
use jni::JNIEnv;

use openjiuwen_core::duplexagent::schema::deferred_a2a_handoff_settle;

const CLASS_PATH: &str = "com/openjiuwen/core/duplexagent/DuplexAsyncDelegationHandoff";

fn native_set_deferred_handoff_timeout_seconds(_env: &mut JNIEnv, _obj: JObject, seconds: jlong) {
    if seconds > 0 {
        deferred_a2a_handoff_settle::set_deferred_handoff_timeout_override(seconds as u64);
    }
}

/// Register native methods on `JNI_OnLoad`.
pub fn register_deferred_a2a_settle_methods(env: &mut JNIEnv) {
    let methods = [jni::NativeMethod {
        name: jni::strings::JNIString::from("nativeSetDeferredHandoffTimeoutSeconds"),
        sig: jni::strings::JNIString::from("(J)V"),
        fn_ptr: native_set_deferred_handoff_timeout_seconds as *mut std::ffi::c_void,
    }];
    let _ = env.register_native_methods(CLASS_PATH, &methods);
}
