//! Bridge demo `McpAsyncTaskResultSink` (Java) into Rust duplex ability manager.
//!
//! Demo calls `DuplexReActAgent.setMcpAsyncTaskResultSink(AsyncResultRegistry)`.
//! That only set the Java ability manager before; Rust `publish_completion`
//! hard-coded `None`. This module holds a `GlobalRef` to the Java sink and
//! implements the Rust trait by calling
//! [`JniMcpAsyncTaskResultSinkBridge`].

use std::sync::Arc;

use jni::objects::{GlobalRef, JObject, JValue};
use jni::JNIEnv;
use openjiuwen_core::common::exception::BaseError;
use openjiuwen_core::duplexagent::async_tasks::api::mcp_async_task_result_sink::McpAsyncTaskResultSink;
use serde_json::Value;

use openjiuwen_core::extension::a2a::agent_registry::get_duplex_react_agent;

const BRIDGE_CLASS: &str = "com/openjiuwen/core/duplexagent/async/JniMcpAsyncTaskResultSinkBridge";

struct JniMcpAsyncTaskResultSink {
    sink_ref: GlobalRef,
}

impl McpAsyncTaskResultSink for JniMcpAsyncTaskResultSink {
    fn publish(&self, session_id: &str, data: Value) {
        let data_json = data.to_string();
        call_bridge("publish", &self.sink_ref, session_id, Some(&data_json));
    }

    fn publish_error(&self, session_id: &str, error: &BaseError) {
        call_bridge(
            "publishError",
            &self.sink_ref,
            session_id,
            Some(error.message()),
        );
    }

    fn close(&self, session_id: &str) {
        call_bridge("close", &self.sink_ref, session_id, None);
    }
}

fn call_bridge(method: &str, sink: &GlobalRef, session_id: &str, third: Option<&str>) {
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
    let Ok(j_session) = env.new_string(session_id) else {
        return;
    };
    let Ok(class) = env.find_class(BRIDGE_CLASS) else {
        log::warn!("[BARGE-ATTR] jni_sink bridge class missing");
        return;
    };
    let sink_obj = sink.as_obj();
    let result = if let Some(payload) = third {
        let Ok(j_third) = env.new_string(payload) else {
            return;
        };
        let sig = "(Lcom/openjiuwen/core/duplexagent/async/api/McpAsyncTaskResultSink;Ljava/lang/String;Ljava/lang/String;)V";
        env.call_static_method(
            class,
            method,
            sig,
            &[
                JValue::Object(&sink_obj),
                JValue::Object(&JObject::from(j_session)),
                JValue::Object(&JObject::from(j_third)),
            ],
        )
    } else {
        let sig = "(Lcom/openjiuwen/core/duplexagent/async/api/McpAsyncTaskResultSink;Ljava/lang/String;)V";
        env.call_static_method(
            class,
            method,
            sig,
            &[
                JValue::Object(&sink_obj),
                JValue::Object(&JObject::from(j_session)),
            ],
        )
    };
    if let Err(e) = result {
        let _ = env.exception_clear();
        log::warn!("[BARGE-ATTR] jni_sink {} failed: {}", method, e);
    }
}

/// Register `setMcpAsyncTaskResultSink` on [`JniDuplexReActAgent`].
pub fn register_mcp_async_sink_methods(env: &mut JNIEnv) {
    let methods = [jni::NativeMethod {
        name: jni::strings::JNIString::from("setMcpAsyncTaskResultSink"),
        sig: jni::strings::JNIString::from("(Ljava/lang/Object;)V"),
        fn_ptr: duplex_native_set_mcp_async_task_result_sink as *mut std::ffi::c_void,
    }];
    if let Err(e) = env.register_native_methods("com/openjiuwen/jni/JniDuplexReActAgent", &methods)
    {
        log::error!("Failed to register setMcpAsyncTaskResultSink native: {}", e);
    }
}

fn duplex_get_agent_id(env: &mut JNIEnv, obj: &JObject) -> String {
    crate::helpers::get_field_string(env, obj, "agentId")
}

#[no_mangle]
pub extern "system" fn duplex_native_set_mcp_async_task_result_sink(
    mut env: JNIEnv,
    obj: JObject,
    sink: JObject,
) {
    let agent_id = duplex_get_agent_id(&mut env, &obj);
    let Some(agent) = get_duplex_react_agent(&agent_id) else {
        log::warn!(
            "[BARGE-ATTR] setMcpAsyncTaskResultSink miss agentId={}",
            agent_id
        );
        return;
    };
    if sink.is_null() {
        agent.set_mcp_async_task_result_sink_shared(None);
        log::info!(
            "[BARGE-ATTR] setMcpAsyncTaskResultSink cleared agentId={}",
            agent_id
        );
        return;
    }
    let Ok(global) = env.new_global_ref(&sink) else {
        log::warn!(
            "[BARGE-ATTR] setMcpAsyncTaskResultSink GlobalRef failed agentId={}",
            agent_id
        );
        return;
    };
    let rust_sink: Arc<dyn McpAsyncTaskResultSink> =
        Arc::new(JniMcpAsyncTaskResultSink { sink_ref: global });
    agent.set_mcp_async_task_result_sink_shared(Some(rust_sink));
    log::info!(
        "[BARGE-ATTR] setMcpAsyncTaskResultSink installed agentId={}",
        agent_id
    );
}
