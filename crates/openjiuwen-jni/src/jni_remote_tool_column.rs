//! JNI bridge: forward A2A host events into the SA tool column via the
//! OS-thread [`remote_tool_column_bridge`].

use jni::objects::{JClass, JString};
use jni::sys::jboolean;
use jni::JNIEnv;
use openjiuwen_core::duplexagent::stream::remote_tool_column_bridge;

const CLASS_PATH: &str = "com/openjiuwen/core/duplexagent/JniRemoteToolColumn";

pub fn register_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeHasEmitter"),
            sig: jni::strings::JNIString::from("()Z"),
            fn_ptr: native_has_emitter as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeForwardHostEvent"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: native_forward_host_event as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeFlushFinalOutput"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: native_flush_final_output as *mut std::ffi::c_void,
        },
    ];
    if let Ok(class) = env.find_class(CLASS_PATH) {
        if let Err(e) = env.register_native_methods(class, &methods) {
            log::error!("Failed to register JniRemoteToolColumn natives: {}", e);
        }
    } else {
        log::warn!("JniRemoteToolColumn class not found; tool-column bridge disabled");
    }
}

#[no_mangle]
pub extern "system" fn native_has_emitter(
    _env: JNIEnv,
    _class: JClass,
) -> jboolean {
    if remote_tool_column_bridge::has_emitter() {
        jni::sys::JNI_TRUE
    } else {
        jni::sys::JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn native_forward_host_event(
    mut env: JNIEnv,
    _class: JClass,
    event_json: JString,
    fallback_tool_name: JString,
) {
    let event_str: String = match env.get_string(&event_json) {
        Ok(s) => s.into(),
        Err(_) => return,
    };
    let tool_name: String = match env.get_string(&fallback_tool_name) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    let event: serde_json::Value = match serde_json::from_str(&event_str) {
        Ok(v) => v,
        Err(e) => {
            log::debug!("JniRemoteToolColumn.forward: bad event json: {}", e);
            return;
        }
    };
    remote_tool_column_bridge::forward_host_event(&event, &tool_name);
}

#[no_mangle]
pub extern "system" fn native_flush_final_output(
    mut env: JNIEnv,
    _class: JClass,
    result_json: JString,
    fallback_tool_name: JString,
) {
    let result_str: String = match env.get_string(&result_json) {
        Ok(s) => s.into(),
        Err(_) => return,
    };
    let tool_name: String = match env.get_string(&fallback_tool_name) {
        Ok(s) => s.into(),
        Err(_) => String::new(),
    };
    let result: serde_json::Value = match serde_json::from_str(&result_str) {
        Ok(v) => v,
        Err(_) => return,
    };
    remote_tool_column_bridge::flush_final_output(&result, &tool_name);
}
