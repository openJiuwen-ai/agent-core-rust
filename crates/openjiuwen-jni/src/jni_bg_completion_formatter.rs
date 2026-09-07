//! Bridge Java `BackgroundCompletionQueryFormatter` (e.g. SystemAgent's
//! `【后台委派完成】` template) into Rust publish of synthetic U*.
//!
//! Demo installs the formatter on Java `ReactRuntimeConfig` only; Rust create
//! cannot serde it. After `nativeCreate`, Java calls
//! [`duplex_native_bind_java_host`] so format() can invoke the live host.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use jni::objects::{GlobalRef, JObject, JString, JValue};
use jni::sys::jstring;
use jni::JNIEnv;
use openjiuwen_core::duplexagent::schema::background_completion_query_formatter::{
    BackgroundCompletionQueryFormatter, DefaultBackgroundCompletionQueryFormatter,
};
use openjiuwen_core::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;

use crate::helpers::{extract_jstring, new_jstring};
use crate::JVM_RAW;
use std::sync::atomic::Ordering;

lazy_static::lazy_static! {
    static ref JAVA_DUPLEX_HOSTS: Mutex<HashMap<String, GlobalRef>> =
        Mutex::new(HashMap::new());
}

pub fn bind_java_host(agent_id: &str, host: GlobalRef) {
    if agent_id.trim().is_empty() {
        return;
    }
    JAVA_DUPLEX_HOSTS
        .lock()
        .expect("JAVA_DUPLEX_HOSTS poisoned")
        .insert(agent_id.to_string(), host);
}

pub fn unbind_java_host(agent_id: &str) {
    JAVA_DUPLEX_HOSTS
        .lock()
        .expect("JAVA_DUPLEX_HOSTS poisoned")
        .remove(agent_id);
}

pub(crate) fn get_java_host(agent_id: &str) -> Option<GlobalRef> {
    JAVA_DUPLEX_HOSTS
        .lock()
        .expect("JAVA_DUPLEX_HOSTS poisoned")
        .get(agent_id)
        .cloned()
}

/// Rust formatter that delegates to the bound Java host's runtimeConfig formatter.
pub struct JniHostBackgroundCompletionQueryFormatter {
    agent_id: String,
}

impl JniHostBackgroundCompletionQueryFormatter {
    pub fn new(agent_id: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
        }
    }

    pub fn arc(agent_id: impl Into<String>) -> Arc<dyn BackgroundCompletionQueryFormatter> {
        Arc::new(Self::new(agent_id))
    }
}

impl BackgroundCompletionQueryFormatter for JniHostBackgroundCompletionQueryFormatter {
    fn format(&self, payload: Option<&BackgroundDelegationCompletionPayload>) -> String {
        let Some(payload) = payload else {
            return String::new();
        };
        match call_java_format(&self.agent_id, payload) {
            Some(s) if !s.trim().is_empty() => s,
            _ => DefaultBackgroundCompletionQueryFormatter.format(Some(payload)),
        }
    }
}

fn call_java_format(
    agent_id: &str,
    payload: &BackgroundDelegationCompletionPayload,
) -> Option<String> {
    let host = get_java_host(agent_id)?;
    let payload_json = serde_json::to_string(&payload.to_map()).ok()?;

    let vm_ptr = JVM_RAW.load(Ordering::SeqCst);
    if vm_ptr.is_null() {
        return None;
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) }.ok()?;
    let mut env = vm.attach_current_thread_permanently().ok()?;

    let class = env
        .find_class("com/openjiuwen/jni/JniDuplexReActAgent")
        .ok()?;
    let payload_jstr = env.new_string(&payload_json).ok()?;
    let host_obj = host.as_obj();
    let ret = env
        .call_static_method(
            class,
            "formatBackgroundCompletionQuery",
            "(Ljava/lang/Object;Ljava/lang/String;)Ljava/lang/String;",
            &[
                JValue::Object(&host_obj),
                JValue::Object(&JObject::from(payload_jstr)),
            ],
        )
        .ok()?;
    let obj = ret.l().ok()?;
    if obj.is_null() {
        return None;
    }
    let jstr = JString::from(obj);
    let s: String = env.get_string(&jstr).ok()?.into();
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

/// `JniDuplexReActAgent.bindJavaHost(Object hostAgent)`.
#[no_mangle]
pub extern "system" fn duplex_native_bind_java_host(
    mut env: JNIEnv,
    obj: JObject,
    host_agent: JObject,
) {
    if host_agent.is_null() {
        return;
    }
    let agent_id = crate::duplex_react_agent::duplex_get_agent_id_from_obj(&mut env, &obj);
    if agent_id.trim().is_empty() {
        return;
    }
    match env.new_global_ref(&host_agent) {
        Ok(gref) => {
            bind_java_host(&agent_id, gref);
            log::info!(
                "duplex_native_bind_java_host: bound Java host for agent_id={}",
                agent_id
            );
        }
        Err(e) => log::warn!(
            "duplex_native_bind_java_host: GlobalRef failed agent_id={}: {}",
            agent_id,
            e
        ),
    }
}

/// Optional: expose bind for tests via jstring agent id (unused in prod).
#[allow(dead_code)]
pub extern "system" fn duplex_native_unbind_java_host_for_tests(
    mut env: JNIEnv,
    _class: jni::objects::JClass,
    agent_id: JString,
) -> jstring {
    let id = extract_jstring(&mut env, agent_id);
    unbind_java_host(&id);
    new_jstring(&mut env, "{\"unbound\":true}")
}
