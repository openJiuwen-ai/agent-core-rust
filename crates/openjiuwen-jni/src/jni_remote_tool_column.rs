//! JNI bridge: forward A2A host events into the SA tool column via the
//! process-scoped [`remote_tool_column_bridge`], and install a live-push
//! handler that calls Java [`LiveToolColumnLivePush`].

use std::sync::Arc;

use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::jboolean;
use jni::JNIEnv;
use openjiuwen_core::duplexagent::stream::remote_tool_column_bridge;

const CLASS_PATH: &str = "com/openjiuwen/core/duplexagent/JniRemoteToolColumn";
const LIVE_PUSH_CLASS: &str = "com/openjiuwen/core/duplexagent/LiveToolColumnLivePush";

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
            name: jni::strings::JNIString::from("nativeForwardHostEventForCall"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: native_forward_host_event_for_call as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeFlushFinalOutput"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: native_flush_final_output as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeFlushFinalOutputForCall"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: native_flush_final_output_for_call as *mut std::ffi::c_void,
        },
    ];
    if let Ok(class) = env.find_class(CLASS_PATH) {
        if let Err(e) = env.register_native_methods(class, &methods) {
            log::error!("Failed to register JniRemoteToolColumn natives: {}", e);
        }
    } else {
        log::warn!("JniRemoteToolColumn class not found; tool-column bridge disabled");
    }
    install_live_push_handler();
}

fn install_live_push_handler() {
    remote_tool_column_bridge::set_live_push_handler(Some(Arc::new(
        |session_id, tool_call_id, tool_name, text, display_style| {
            call_java_live_push(session_id, tool_call_id, tool_name, text, display_style)
        },
    )));
}

fn call_java_live_push(
    session_id: &str,
    tool_call_id: &str,
    tool_name: &str,
    text: &str,
    display_style: Option<&str>,
) -> bool {
    let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
    if vm_ptr.is_null() {
        return false;
    }
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr) }) else {
        return false;
    };
    let Ok(mut env) = vm.attach_current_thread_permanently() else {
        return false;
    };
    let Ok(j_session) = env.new_string(session_id) else {
        return false;
    };
    let Ok(j_call) = env.new_string(tool_call_id) else {
        return false;
    };
    let Ok(j_name) = env.new_string(tool_name) else {
        return false;
    };
    let Ok(j_text) = env.new_string(text) else {
        return false;
    };
    let style = display_style.unwrap_or("");
    let Ok(j_style) = env.new_string(style) else {
        return false;
    };
    let Ok(class) = env.find_class(LIVE_PUSH_CLASS) else {
        return false;
    };
    match env.call_static_method(
        class,
        "push",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z",
        &[
            JValue::Object(&JObject::from(j_session)),
            JValue::Object(&JObject::from(j_call)),
            JValue::Object(&JObject::from(j_name)),
            JValue::Object(&JObject::from(j_text)),
            JValue::Object(&JObject::from(j_style)),
        ],
    ) {
        Ok(v) => v.z().unwrap_or(false),
        Err(_) => false,
    }
}

fn read_jstring(env: &mut JNIEnv, s: JString) -> String {
    env.get_string(&s).map(|v| v.into()).unwrap_or_default()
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
    let event_str = read_jstring(&mut env, event_json);
    let tool_name = read_jstring(&mut env, fallback_tool_name);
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
pub extern "system" fn native_forward_host_event_for_call(
    mut env: JNIEnv,
    _class: JClass,
    event_json: JString,
    fallback_tool_name: JString,
    tool_call_id: JString,
) {
    let event_str = read_jstring(&mut env, event_json);
    let tool_name = read_jstring(&mut env, fallback_tool_name);
    let call_id = read_jstring(&mut env, tool_call_id);
    let event: serde_json::Value = match serde_json::from_str(&event_str) {
        Ok(v) => v,
        Err(e) => {
            log::debug!("JniRemoteToolColumn.forwardForCall: bad event json: {}", e);
            return;
        }
    };
    remote_tool_column_bridge::forward_host_event_for_call(
        &event,
        &tool_name,
        Some(call_id.as_str()).filter(|s| !s.is_empty()),
    );
}

#[no_mangle]
pub extern "system" fn native_flush_final_output(
    mut env: JNIEnv,
    _class: JClass,
    result_json: JString,
    fallback_tool_name: JString,
) {
    let result_str = read_jstring(&mut env, result_json);
    let tool_name = read_jstring(&mut env, fallback_tool_name);
    let result: serde_json::Value = match serde_json::from_str(&result_str) {
        Ok(v) => v,
        Err(_) => return,
    };
    remote_tool_column_bridge::flush_final_output(&result, &tool_name);
}

#[no_mangle]
pub extern "system" fn native_flush_final_output_for_call(
    mut env: JNIEnv,
    _class: JClass,
    result_json: JString,
    fallback_tool_name: JString,
    tool_call_id: JString,
) {
    let result_str = read_jstring(&mut env, result_json);
    let tool_name = read_jstring(&mut env, fallback_tool_name);
    let call_id = read_jstring(&mut env, tool_call_id);
    let result: serde_json::Value = match serde_json::from_str(&result_str) {
        Ok(v) => v,
        Err(_) => return,
    };
    remote_tool_column_bridge::flush_final_output_for_call(
        &result,
        &tool_name,
        Some(call_id.as_str()).filter(|s| !s.is_empty()),
    );
}
