//! Query natives so the JVM can read barge / supersede state straight from the
//! rust core (`InFlightDelegationRegistry` / `SupersededHostTaskStore`), plus
//! write/query thin shells backing the JVM `DuplexDelegationSession` facade.
//!
//! The JVM delegation shell is fully sunk into the rust core; the JVM no longer
//! keeps a mirrored delegation ledger, so the Rust→JVM mirror hook
//! (`JniBargeMirrorBridge`) and its registration were removed. What is left:
//! - the read-query natives (barge / supersede) registered on `JniAgentSessionApi`;
//! - rust-backed thin shells for `DuplexDelegationSession` (pending upsert/clear,
//!   gated-tool park, live-open queries, test helpers).

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use openjiuwen_core::duplexagent::delegation::InFlightDelegationRegistry;
use openjiuwen_core::duplexagent::delegation::SupersededHostTaskStore;
use openjiuwen_core::duplexagent::DuplexDelegationSession;
use openjiuwen_core::session::AgentSessionApi;

use crate::helpers::{extract_jstring, new_jstring};
use crate::jni_agent_session::find_live_session;

const SESSION_CLASS: &str = "com/openjiuwen/jni/JniAgentSessionApi";

/// JString -> Option<String> (null / blank -> None).
fn optional_string(env: &mut JNIEnv, value: JString) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let text = extract_jstring(env, value);
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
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
/// Rust-backed thin shell for Java `DuplexDelegationSession.upsertPending`.
#[no_mangle]
pub extern "system" fn native_upsert_pending(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    remote_agent_id: JString,
    child_conversation_id: JString,
    a2a_task_id: JString,
    mcp_task_id: JString,
    pending_prompt: JString,
    remote_base_url: JString,
    async_mcp_in_flight: jboolean,
) {
    let session_id = extract_jstring(&mut env, session_id);
    if session_id.trim().is_empty() {
        return;
    }
    let sid = session_id.clone();
    let session =
        crate::jni_agent_session::runtime_spawn_join(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        return;
    };
    DuplexDelegationSession::upsert_pending(
        session.get_inner(),
        &extract_jstring(&mut env, remote_agent_id),
        optional_string(&mut env, child_conversation_id).as_deref(),
        optional_string(&mut env, a2a_task_id).as_deref(),
        optional_string(&mut env, mcp_task_id).as_deref(),
        optional_string(&mut env, pending_prompt).as_deref(),
        optional_string(&mut env, remote_base_url).as_deref(),
        async_mcp_in_flight != 0,
    );
}

/// Rust-backed thin shell for Java `DuplexDelegationSession.clearPending`.
#[no_mangle]
pub extern "system" fn native_clear_pending(mut env: JNIEnv, _class: JClass, session_id: JString) {
    let session_id = extract_jstring(&mut env, session_id);
    if session_id.trim().is_empty() {
        return;
    }
    let sid = session_id.clone();
    let session =
        crate::jni_agent_session::runtime_spawn_join(async move { find_live_session(&sid).await });
    if let Some(session) = session {
        DuplexDelegationSession::clear_pending(session.get_inner());
    }
}

/// Rust-backed thin shell for Java `DuplexDelegationSession.parkGatedTool`.
#[no_mangle]
pub extern "system" fn native_park_gated_tool(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
    tool_name: JString,
    arguments_json: JString,
    host_task_id: JString,
    original_user_query: JString,
) {
    let session_id = extract_jstring(&mut env, session_id);
    if session_id.trim().is_empty() {
        return;
    }
    let sid = session_id.clone();
    let session =
        crate::jni_agent_session::runtime_spawn_join(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        return;
    };
    DuplexDelegationSession::park_gated_tool(
        session.get_inner(),
        &extract_jstring(&mut env, call_id),
        &extract_jstring(&mut env, tool_name),
        optional_string(&mut env, arguments_json).as_deref(),
        optional_string(&mut env, host_task_id).as_deref(),
        optional_string(&mut env, original_user_query).as_deref(),
    );
}

/// Rust-backed thin shell for Java `DuplexDelegationSession.hasLiveOpen`.
#[no_mangle]
pub extern "system" fn native_has_live_open(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    agent_id: JString,
) -> jboolean {
    let session_id = extract_jstring(&mut env, session_id);
    let agent_id = extract_jstring(&mut env, agent_id);
    if session_id.trim().is_empty() {
        return JNI_FALSE;
    }
    let sid = session_id.clone();
    let aid = agent_id.clone();
    let session =
        crate::jni_agent_session::runtime_spawn_join(async move { find_live_session(&sid).await });
    match session {
        Some(session) if DuplexDelegationSession::has_live_open(session.get_inner(), &aid) => {
            JNI_TRUE
        }
        _ => JNI_FALSE,
    }
}

/// Rust-backed thin shell for Java `DuplexDelegationSession.otherLiveRemoteAgentIds`.
#[no_mangle]
pub extern "system" fn native_other_live_remote_agent_ids(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    exclude_agent_id: JString,
) -> jstring {
    let session_id = extract_jstring(&mut env, session_id);
    if session_id.trim().is_empty() {
        return new_jstring(&mut env, "[]");
    }
    let sid = session_id.clone();
    let exclude = optional_string(&mut env, exclude_agent_id);
    let session =
        crate::jni_agent_session::runtime_spawn_join(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        return new_jstring(&mut env, "[]");
    };
    let ids = DuplexDelegationSession::other_live_remote_agent_ids(
        session.get_inner(),
        exclude.as_deref(),
    );
    new_jstring(
        &mut env,
        &serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string()),
    )
}

/// Rust-backed thin shell for Java `DuplexDelegationSession.registerLiveOpenForTests`.
#[no_mangle]
pub extern "system" fn native_register_live_open_for_tests(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    call_id: JString,
    tool_name: JString,
    user_query: JString,
    host_task_id: JString,
    ua_turn_seq: jint,
) {
    let session_id = extract_jstring(&mut env, session_id);
    if session_id.trim().is_empty() {
        return;
    }
    let sid = session_id.clone();
    let session =
        crate::jni_agent_session::runtime_spawn_join(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        return;
    };
    DuplexDelegationSession::register_live_open_for_tests(
        session.get_inner(),
        &extract_jstring(&mut env, call_id),
        &extract_jstring(&mut env, tool_name),
        optional_string(&mut env, user_query).as_deref(),
        optional_string(&mut env, host_task_id).as_deref(),
        ua_turn_seq,
    );
}

/// Rust-backed thin shell for Java `DuplexDelegationSession.handoffForceFinishResult`.
#[no_mangle]
pub extern "system" fn native_handoff_force_finish_result(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let map = DuplexDelegationSession::handoff_force_finish_result();
    new_jstring(
        &mut env,
        &serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_string()),
    )
}

/// Rust-backed thin shell for Java `DuplexDelegationSession.clearLiveOpenForTests`.
#[no_mangle]
pub extern "system" fn native_clear_live_open_for_tests(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
) {
    let session_id = extract_jstring(&mut env, session_id);
    DuplexDelegationSession::clear_live_open_for_tests(&session_id);
}

/// Register the barge/supersede query natives + rust-backed facade shells on
/// [`JniAgentSessionApi`].
pub fn register_barge_mirror(env: &mut JNIEnv) {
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
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeUpsertPending"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
            ),
            fn_ptr: native_upsert_pending as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeClearPending"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: native_clear_pending as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeParkGatedTool"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: native_park_gated_tool as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeHasLiveOpen"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)Z"),
            fn_ptr: native_has_live_open as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeOtherLiveRemoteAgentIds"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: native_other_live_remote_agent_ids as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeRegisterLiveOpenForTests"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)V",
            ),
            fn_ptr: native_register_live_open_for_tests as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeClearLiveOpenForTests"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;)V"),
            fn_ptr: native_clear_live_open_for_tests as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeHandoffForceFinishResult"),
            sig: jni::strings::JNIString::from("()Ljava/lang/String;"),
            fn_ptr: native_handoff_force_finish_result as *mut std::ffi::c_void,
        },
    ];
    if let Ok(class) = crate::helpers::find_class(env, SESSION_CLASS) {
        if let Err(e) = env.register_native_methods(class, &methods) {
            log::error!("Failed to register barge query natives: {}", e);
        }
    } else {
        log::warn!("JniAgentSessionApi class not found; barge query natives disabled");
    }
}
