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
use openjiuwen_core::context::SessionHistoryLoader;
use openjiuwen_core::duplexagent::schema::{
    DefaultInFlightPlaceholderFormatter, InFlightPlaceholderContent, InFlightPlaceholderFormatter,
};
use openjiuwen_core::models::BaseMessage;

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
    let json = call_host(
        agent_id,
        "formatInFlightSyntheticTa",
        tool_name.unwrap_or_default(),
        user_query.unwrap_or_default(),
    )?;
    serde_json::from_str(&json).ok()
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
    let json = call_host(host_agent_id, "loadSessionHistory", agent_id, session_id)?;
    serde_json::from_str(&json).ok()
}

fn call_host(host_id: &str, method: &str, first: &str, second: &str) -> Option<String> {
    let host = crate::jni_bg_completion_formatter::get_java_host(host_id)?;
    let raw = crate::JVM_RAW.load(std::sync::atomic::Ordering::SeqCst);
    if raw.is_null() {
        return None;
    }
    // SAFETY: JVM_RAW 来自 JNI_OnLoad，调用期间持有宿主的全局引用。
    let vm = unsafe { jni::JavaVM::from_raw(raw) }.ok()?;
    let mut env = vm.attach_current_thread_as_daemon().ok()?;
    let result: jni::errors::Result<Option<String>> = env.with_local_frame(16, |env| {
        let class = crate::helpers::find_class(env, "com/openjiuwen/jni/JniDuplexReActAgent")?;
        let first = JObject::from(env.new_string(first)?);
        let second = JObject::from(env.new_string(second)?);
        let result = env
            .call_static_method(
                class,
                method,
                "(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                &[
                    JValue::Object(host.as_obj()),
                    JValue::Object(&first),
                    JValue::Object(&second),
                ],
            )?
            .l()?;
        if result.is_null() {
            return Ok(None);
        }
        let json: String = env.get_string(&JString::from(result))?.into();
        Ok((!json.trim().is_empty()).then_some(json))
    });
    match result {
        Ok(value) => value,
        Err(e) => {
            // 此处已按契约回退默认值，不能把 Java 异常留给同一线程上的下一次回调。
            let _ = env.exception_clear();
            log::warn!("Duplex host strategy {method} failed: {e}");
            None
        }
    }
}
