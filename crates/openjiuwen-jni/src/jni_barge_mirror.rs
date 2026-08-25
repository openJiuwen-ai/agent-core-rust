//! Register a Rust→JVM callback that mirrors barge placeholder commits into
//! the Java `InFlightDelegationRegistry` / `SupersededHostTaskStore`.

use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{jboolean, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use openjiuwen_core::duplexagent::delegation::{
    set_placeholder_mirror, set_rail_mirror, InFlightDelegationRegistry, SupersededHostTaskStore,
};
use openjiuwen_core::session::agent_session::AgentSessionApi;

use crate::helpers::extract_jstring;

const BRIDGE_CLASS: &str = "com/openjiuwen/core/duplexagent/delegation/JniBargeMirrorBridge";
const SESSION_CLASS: &str = "com/openjiuwen/jni/JniAgentSessionApi";

fn mirror_to_java(session_id: &str, call_id: &str, tool_name: &str, host_task_id: &str) {
    // Called from async RoutingEventHandler after context_engine is released.
    // Still use block_in_place so any accidental nested native (get/update
    // state) can progress on other workers instead of parking this one.
    if tokio::runtime::Handle::try_current().is_ok() {
        tokio::task::block_in_place(|| {
            mirror_to_java_inner(session_id, call_id, tool_name, host_task_id)
        });
    } else {
        mirror_to_java_inner(session_id, call_id, tool_name, host_task_id);
    }
}

fn mirror_to_java_inner(session_id: &str, call_id: &str, tool_name: &str, host_task_id: &str) {
    let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
    if vm_ptr.is_null() {
        return;
    }
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr) }) else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread_permanently() else {
        return;
    };
    let Ok(class) = env.find_class(BRIDGE_CLASS) else {
        let _ = env.exception_clear();
        log::warn!("[BARGE-ATTR] JniBargeMirrorBridge class missing");
        return;
    };
    let Ok(j_session) = env.new_string(session_id) else {
        return;
    };
    let Ok(j_call) = env.new_string(call_id) else {
        return;
    };
    let Ok(j_tool) = env.new_string(tool_name) else {
        return;
    };
    let Ok(j_host) = env.new_string(host_task_id) else {
        return;
    };
    let result = env.call_static_method(
        class,
        "onPlaceholderCommitted",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
        &[
            JValue::Object(&JObject::from(j_session)),
            JValue::Object(&JObject::from(j_call)),
            JValue::Object(&JObject::from(j_tool)),
            JValue::Object(&JObject::from(j_host)),
        ],
    );
    if let Err(e) = result {
        let _ = env.exception_clear();
        log::warn!(
            "[BARGE-ATTR] onPlaceholderCommitted failed callId={}: {}",
            call_id,
            e
        );
    }
}

#[no_mangle]
pub extern "system" fn native_had_placeholder(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) -> jboolean {
    let session_id = extract_jstring(&mut env, session_id);
    let call_id = extract_jstring(&mut env, call_id);
    if session_id.trim().is_empty() || call_id.trim().is_empty() {
        return JNI_FALSE;
    }
    let session = AgentSessionApi::with_id(Some(&session_id));
    if InFlightDelegationRegistry::had_placeholder(&session, &call_id) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn native_is_abandoned_call(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
) -> jboolean {
    let session_id = extract_jstring(&mut env, session_id);
    let call_id = extract_jstring(&mut env, call_id);
    if session_id.trim().is_empty() || call_id.trim().is_empty() {
        return JNI_FALSE;
    }
    let session = AgentSessionApi::with_id(Some(&session_id));
    if SupersededHostTaskStore::is_abandoned_call(&session, &call_id) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn native_is_host_superseded(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    host_task_id: JString,
) -> jboolean {
    let session_id = extract_jstring(&mut env, session_id);
    let host_task_id = extract_jstring(&mut env, host_task_id);
    if session_id.trim().is_empty() || host_task_id.trim().is_empty() {
        return JNI_FALSE;
    }
    let session = AgentSessionApi::with_id(Some(&session_id));
    if SupersededHostTaskStore::is_host_superseded(&session, &host_task_id) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

/// Mirror rust-side `RemoteAgentDelegationRail` writes to the JVM
/// (`JniBargeMirrorBridge.onDelegationMirror`). Keeps the JVM live store /
/// pending view current for JVM demo rails after the JVM rails are
/// unregistered.
fn rail_mirror_to_java(kind: &str, session_id: &str, call_id: &str, tool_name: &str, extra: &str) {
    if tokio::runtime::Handle::try_current().is_ok() {
        tokio::task::block_in_place(|| {
            rail_mirror_to_java_inner(kind, session_id, call_id, tool_name, extra)
        });
    } else {
        rail_mirror_to_java_inner(kind, session_id, call_id, tool_name, extra);
    }
}

fn rail_mirror_to_java_inner(
    kind: &str,
    session_id: &str,
    call_id: &str,
    tool_name: &str,
    extra: &str,
) {
    let vm_ptr = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
    if vm_ptr.is_null() {
        return;
    }
    let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr) }) else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread_permanently() else {
        return;
    };
    let Ok(class) = env.find_class(BRIDGE_CLASS) else {
        let _ = env.exception_clear();
        return;
    };
    let make = |s: &str| env.new_string(s).ok();
    let (Some(j_kind), Some(j_sid), Some(j_cid), Some(j_tool), Some(j_extra)) =
        (make(kind), make(session_id), make(call_id), make(tool_name), make(extra))
    else {
        return;
    };
    let result = env.call_static_method(
        class,
        "onDelegationMirror",
        "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
        &[
            JValue::Object(&JObject::from(j_kind)),
            JValue::Object(&JObject::from(j_sid)),
            JValue::Object(&JObject::from(j_cid)),
            JValue::Object(&JObject::from(j_tool)),
            JValue::Object(&JObject::from(j_extra)),
        ],
    );
    if let Err(e) = result {
        let _ = env.exception_clear();
        log::warn!("[RAIL-MIRROR] onDelegationMirror failed kind={}: {}", kind, e);
    }
}

/// Register barge mirror hook + query natives on [`JniAgentSessionApi`].
pub fn register_barge_mirror(env: &mut JNIEnv) {
    set_placeholder_mirror(Some(mirror_to_java));
    set_rail_mirror(Some(rail_mirror_to_java));

    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeHadPlaceholder"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: native_had_placeholder as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeIsAbandonedCall"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: native_is_abandoned_call as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeIsHostSuperseded"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: native_is_host_superseded as *mut std::ffi::c_void,
        },
    ];
    if let Ok(class) = env.find_class(SESSION_CLASS) {
        if let Err(e) = env.register_native_methods(class, &methods) {
            log::error!("Failed to register barge query natives: {}", e);
        }
    } else {
        log::warn!("JniAgentSessionApi class not found; barge query natives disabled");
    }
}
