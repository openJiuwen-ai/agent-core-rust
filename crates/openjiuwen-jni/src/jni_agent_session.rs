//! JNI bridge: forward Java rail `writeStream` / env / state / supersede into
//! the live Rust duplex session (scheduler-registered
//! `TaskScopedAgentSessionApi`).
//!
//! Registered via `JNI_OnLoad` (`register_agent_session_methods`):
//! `nativeWriteStreamBySessionId` / `nativeGetEnvBySessionId` /
//! `nativeGetStateBySessionId` / `nativeUpdateStateBySessionId` /
//! `nativeMarkSuperseded`. The legacy handle-based methods
//! (`nativeCreate` / `nativeDispose` / `nativeWriteStream` / `nativeGetInner` /
//! `nativeResetRunState` / `nativeStreamIterator` / `nativePreRun`) remain
//! unwired reserve.

use std::sync::Arc;

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::{Map, Value};

use openjiuwen_core::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore;
use openjiuwen_core::session::agent_session::{AgentSessionApi, TaskScopedAgentSessionApi};
use openjiuwen_core::session::stream::OutputSchema;

use crate::helpers::{extract_jstring, new_jstring};
use openjiuwen_core::extension::a2a::agent_registry::list_duplex_react_agents;

const CLASS_PATH: &str = "com/openjiuwen/jni/JniAgentSessionApi";

/// Avoid nested `Runtime::block_on` when called from a rail on a tokio worker
/// (`JniCallbackRail` uses `block_in_place` → Java → this native).
pub(crate) fn runtime_spawn_join<T: Send + 'static>(
    fut: impl std::future::Future<Output = T> + Send + 'static,
) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    crate::TOKIO_RUNTIME.spawn(async move {
        let _ = tx.send(fut.await);
    });
    match rx.recv() {
        Ok(v) => v,
        Err(_) => panic!("TOKIO_RUNTIME task exited without result (runtime_spawn_join)"),
    }
}

pub(crate) async fn find_live_session(session_id: &str) -> Option<Arc<TaskScopedAgentSessionApi>> {
    for agent in list_duplex_react_agents() {
        if let Some(session) = agent
            .controller()
            .task_scheduler()
            .get_session(session_id)
            .await
        {
            return Some(session);
        }
    }
    None
}

fn parse_output_schema(data_json: &str) -> Option<OutputSchema> {
    let value: Value = serde_json::from_str(data_json).ok()?;
    match value {
        Value::Object(map) => Some(OutputSchema::from_map(&map)),
        _ => None,
    }
}

#[no_mangle]
pub extern "system" fn native_write_stream_by_session_id(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    data_json: JString,
) {
    let session_id = extract_jstring(&mut env, session_id);
    let data_json = extract_jstring(&mut env, data_json);
    if session_id.trim().is_empty() || data_json.trim().is_empty() {
        return;
    }
    let Some(schema) = parse_output_schema(&data_json) else {
        log::warn!(
            "nativeWriteStreamBySessionId: failed to parse OutputSchema sessionId={}",
            session_id
        );
        return;
    };
    let sid = session_id.clone();
    let session = runtime_spawn_join(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        log::warn!(
            "nativeWriteStreamBySessionId: no live duplex session for sessionId={}",
            session_id
        );
        return;
    };
    // Rails (StreamNaviToolStatusRail) write llm_output with display_style; if the
    // live session never got an OUTPUT writer, write_stream_sync is a silent no-op
    // and SA never sees gray status / bold result segments.
    openjiuwen_core::duplexagent::stream::agent_stream_session_support::ensure_stream_modes(
        session.get_inner(),
        &[openjiuwen_core::session::stream::StreamMode::Output],
    );
    if let Err(e) = session.write_stream_sync(schema) {
        log::warn!(
            "nativeWriteStreamBySessionId: write_stream_sync failed sessionId={}: {}",
            session_id,
            e
        );
    } else {
        log::debug!(
            "nativeWriteStreamBySessionId: wrote frame sessionId={}",
            session_id
        );
    }
}

/// Look up env on the live duplex session (seeded e.g. with `deviceId` in
/// `stream_via_controller`). Strings return raw text; other JSON values are
/// serialized. Missing → null.
#[no_mangle]
pub extern "system" fn native_get_env_by_session_id(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    key: JString,
) -> jstring {
    let session_id = extract_jstring(&mut env, session_id);
    let key = extract_jstring(&mut env, key);
    if session_id.trim().is_empty() || key.trim().is_empty() {
        return std::ptr::null_mut();
    }
    let sid = session_id.clone();
    let session = runtime_spawn_join(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        log::debug!(
            "nativeGetEnvBySessionId: no live session sessionId={} key={}",
            session_id,
            key
        );
        return std::ptr::null_mut();
    };
    match session.get_inner().get_env(&key) {
        Some(Value::String(s)) => new_jstring(&mut env, &s),
        Some(v) => new_jstring(&mut env, &v.to_string()),
        None => std::ptr::null_mut(),
    }
}

/// Look up global state on the live duplex session (e.g. `cms.deviceId`).
#[no_mangle]
pub extern "system" fn native_get_state_by_session_id(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    key: JString,
) -> jstring {
    let session_id = extract_jstring(&mut env, session_id);
    let key = extract_jstring(&mut env, key);
    if session_id.trim().is_empty() || key.trim().is_empty() {
        return std::ptr::null_mut();
    }
    let sid = session_id.clone();
    let session = runtime_spawn_join(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        return std::ptr::null_mut();
    };
    match session.get_inner().get_state(&key) {
        Some(Value::String(s)) => new_jstring(&mut env, &s),
        Some(v) => new_jstring(&mut env, &v.to_string()),
        None => std::ptr::null_mut(),
    }
}

/// Merge global state into the live duplex session (DemoA2aScopeRail writeback).
#[no_mangle]
pub extern "system" fn native_update_state_by_session_id(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    state_json: JString,
) {
    let session_id = extract_jstring(&mut env, session_id);
    let state_json = extract_jstring(&mut env, state_json);
    if session_id.trim().is_empty() || state_json.trim().is_empty() {
        return;
    }
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&state_json) else {
        log::warn!(
            "nativeUpdateStateBySessionId: invalid state JSON sessionId={}",
            session_id
        );
        return;
    };
    let data: std::collections::HashMap<String, Value> = map.into_iter().collect();
    let sid = session_id.clone();
    let session = runtime_spawn_join(async move { find_live_session(&sid).await });
    let Some(session) = session else {
        log::warn!(
            "nativeUpdateStateBySessionId: no live session sessionId={}",
            session_id
        );
        return;
    };
    session.get_inner().update_state(data);
}

#[no_mangle]
pub extern "system" fn native_mark_superseded(
    mut env: JNIEnv,
    _class: JClass,
    session_id: JString,
    host_task_id: JString,
    abandoned_call_id: JString,
) {
    let session_id = extract_jstring(&mut env, session_id);
    let host_task_id = extract_jstring(&mut env, host_task_id);
    let abandoned_call_id = extract_jstring(&mut env, abandoned_call_id);
    if session_id.trim().is_empty() {
        return;
    }
    let session = AgentSessionApi::with_id(Some(&session_id));
    let host = if host_task_id.trim().is_empty() {
        None
    } else {
        Some(host_task_id.as_str())
    };
    let abandoned = if abandoned_call_id.trim().is_empty() {
        None
    } else {
        Some(vec![abandoned_call_id])
    };
    SupersededHostTaskStore::mark(&session, host, abandoned.as_deref());
    log::info!(
        "[BARGE-ATTR] nativeMarkSuperseded sessionId={} hostTaskId={} callId={}",
        session_id,
        host.unwrap_or("-"),
        abandoned
            .as_ref()
            .and_then(|v| v.first())
            .map(|s| s.as_str())
            .unwrap_or("-"),
    );
}

/// Register the session-id writeStream / env-state / supersede bridges.
pub fn register_agent_session_methods(env: &mut JNIEnv) {
    let methods = [
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeWriteStreamBySessionId"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: native_write_stream_by_session_id as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGetEnvBySessionId"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: native_get_env_by_session_id as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeGetStateBySessionId"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ),
            fn_ptr: native_get_state_by_session_id as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeUpdateStateBySessionId"),
            sig: jni::strings::JNIString::from("(Ljava/lang/String;Ljava/lang/String;)V"),
            fn_ptr: native_update_state_by_session_id as *mut std::ffi::c_void,
        },
        jni::NativeMethod {
            name: jni::strings::JNIString::from("nativeMarkSuperseded"),
            sig: jni::strings::JNIString::from(
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            ),
            fn_ptr: native_mark_superseded as *mut std::ffi::c_void,
        },
    ];
    if let Ok(class) = env.find_class(CLASS_PATH) {
        if let Err(e) = env.register_native_methods(class, &methods) {
            log::error!(
                "Failed to register JniAgentSessionApi native methods: {}",
                e
            );
        }
    } else {
        log::warn!("JniAgentSessionApi class not found; writeStream-by-sessionId JNI disabled");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_llm_output_schema() {
        let json = r#"{"type":"llm_output","index":3,"payload":{"content":"poi","display_style":"result"}}"#;
        let schema = parse_output_schema(json).expect("parse");
        assert_eq!(schema.type_, "llm_output");
        assert_eq!(schema.index, 3);
        assert_eq!(
            schema.payload.get("content").and_then(|v| v.as_str()),
            Some("poi")
        );
        assert_eq!(
            schema.payload.get("display_style").and_then(|v| v.as_str()),
            Some("result")
        );
    }

    #[test]
    fn parse_rejects_non_object() {
        assert!(parse_output_schema("\"x\"").is_none());
    }

    #[test]
    fn from_map_empty_ok() {
        let map = Map::new();
        let schema = OutputSchema::from_map(&map);
        assert_eq!(schema.type_, "");
    }
}
