//! Bridge Java `ReactRuntimeConfig` strategy objects into Rust: the demo
//! installs the in-flight synthetic TA formatter and session history loader on
//! the Java `ReactRuntimeConfig` only — rust `duplex_native_create` cannot
//! serde them, so these wrappers delegate to the bound Java host (same
//! `bindJavaHost` channel as `JniHostBackgroundCompletionQueryFormatter`).
//!
//! The wrappers are installed by `duplex_native_create` unconditionally; each
//! call resolves the live host via the bound GlobalRef and falls back to the
//! rust DEFAULT when the host / strategy object is absent (mirrors the BG
//! formatter bridge).

use std::sync::Arc;

use jni::objects::{JObject, JString, JValue};
use jni::JNIEnv;
use openjiuwen_core::context_engine::session_history_loader::SessionHistoryLoader;
use openjiuwen_core::duplexagent::schema::synthetic_ta_content::{
    DefaultInFlightPlaceholderFormatter, InFlightPlaceholderContent, InFlightPlaceholderFormatter,
};
use openjiuwen_core::foundation::llm::message::BaseMessage;

/// Rust in-flight placeholder formatter delegating to the bound Java host's
/// `ReactRuntimeConfig.getInFlightSyntheticTaFormatter()`.
pub struct JniInFlightPlaceholderFormatter {
    agent_id: String,
}

impl JniInFlightPlaceholderFormatter {
    pub fn new(agent_id: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
        }
    }

    pub fn arc(agent_id: impl Into<String>) -> Arc<dyn InFlightPlaceholderFormatter> {
        Arc::new(Self::new(agent_id))
    }
}

impl InFlightPlaceholderFormatter for JniInFlightPlaceholderFormatter {
    fn format(
        &self,
        tool_name: Option<&str>,
        user_query: Option<&str>,
    ) -> InFlightPlaceholderContent {
        match call_java_format_in_flight(&self.agent_id, tool_name, user_query) {
            Some(content) => content,
            None => DefaultInFlightPlaceholderFormatter.format(tool_name, user_query),
        }
    }
}

fn call_java_format_in_flight(
    agent_id: &str,
    tool_name: Option<&str>,
    user_query: Option<&str>,
) -> Option<InFlightPlaceholderContent> {
    let host = crate::jni_bg_completion_formatter::get_java_host(agent_id)?;
    let vm =
        unsafe { jni::JavaVM::from_raw(crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst)) }
            .ok()?;
    let mut env = vm.attach_current_thread_permanently().ok()?;
    let class = env
        .find_class("com/openjiuwen/jni/JniDuplexReActAgent")
        .ok()?;
    let tool_jstr = env.new_string(tool_name.unwrap_or("")).ok()?;
    let query_jstr = env.new_string(user_query.unwrap_or("")).ok()?;
    let host_obj = host.as_obj();
    let ret = env
        .call_static_method(
            class,
            "formatInFlightSyntheticTa",
            "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[
                JValue::Object(&host_obj),
                JValue::Object(&JObject::from(tool_jstr)),
                JValue::Object(&JObject::from(query_jstr)),
            ],
        )
        .ok()?;
    let obj = ret.l().ok()?;
    if obj.is_null() {
        return None;
    }
    let jstr = JString::from(obj);
    let json: String = env.get_string(&jstr).ok()?.into();
    if json.trim().is_empty() {
        return None;
    }
    serde_json::from_str::<InFlightPlaceholderContent>(&json).ok()
}

/// Rust session-history loader delegating to the bound Java host's
/// `ReactRuntimeConfig.getSessionHistoryLoader()`.
pub struct JniSessionHistoryLoader {
    agent_id: String,
}

impl JniSessionHistoryLoader {
    pub fn new(agent_id: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
        }
    }
}

impl SessionHistoryLoader for JniSessionHistoryLoader {
    fn load(&self, agent_id: &str, session_id: &str) -> Vec<BaseMessage> {
        call_java_load_history(&self.agent_id, agent_id, session_id).unwrap_or_default()
    }
}

fn call_java_load_history(
    host_agent_id: &str,
    agent_id: &str,
    session_id: &str,
) -> Option<Vec<BaseMessage>> {
    let host = crate::jni_bg_completion_formatter::get_java_host(host_agent_id)?;
    let vm =
        unsafe { jni::JavaVM::from_raw(crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst)) }
            .ok()?;
    let mut env = vm.attach_current_thread_permanently().ok()?;
    let class = env
        .find_class("com/openjiuwen/jni/JniDuplexReActAgent")
        .ok()?;
    let agent_jstr = env.new_string(agent_id).ok()?;
    let session_jstr = env.new_string(session_id).ok()?;
    let host_obj = host.as_obj();
    let ret = env
        .call_static_method(
            class,
            "loadSessionHistory",
            "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[
                JValue::Object(&host_obj),
                JValue::Object(&JObject::from(agent_jstr)),
                JValue::Object(&JObject::from(session_jstr)),
            ],
        )
        .ok()?;
    let obj = ret.l().ok()?;
    if obj.is_null() {
        return None;
    }
    let jstr = JString::from(obj);
    let json: String = env.get_string(&jstr).ok()?.into();
    if json.trim().is_empty() {
        return None;
    }
    serde_json::from_str::<Vec<BaseMessage>>(&json).ok()
}
