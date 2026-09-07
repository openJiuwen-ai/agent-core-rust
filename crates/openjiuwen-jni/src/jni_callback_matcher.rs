//! JNI wrapper: Java {@code JniTaskMatcher} → rust {@code TaskMatcher}.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use jni::objects::{GlobalRef, JObject, JString, JValue};
use jni::JNIEnv;
use serde_json::{json, Map, Value};

use openjiuwen_core::controller::task::Task;
use openjiuwen_core::duplexagent::matcher::match_context::MatchContext;
use openjiuwen_core::duplexagent::matcher::match_result::MatchResult;
use openjiuwen_core::duplexagent::matcher::task_matcher::TaskMatcher;
use openjiuwen_core::foundation::llm::tool_call::ToolCall;
use openjiuwen_core::session::agent_session::AgentSessionApi;

/// Holds a Java {@code JniTaskMatcher} GlobalRef and implements rust {@link TaskMatcher}.
pub struct JniCallbackMatcher {
    matcher_id: String,
    priority: i32,
    matcher_ref: Arc<GlobalRef>,
}

impl JniCallbackMatcher {
    pub fn new(matcher_id: String, priority: i32, matcher_ref: GlobalRef) -> Self {
        Self {
            matcher_id,
            priority,
            matcher_ref: Arc::new(matcher_ref),
        }
    }

    fn call_match(&self, query: &str, context_json: &str) -> String {
        Self::call_string_method(
            &self.matcher_ref,
            "match",
            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[query, context_json],
        )
    }

    fn call_build_tool_calls(
        &self,
        result_json: &str,
        context_json: &str,
        task_json: &str,
    ) -> String {
        Self::call_string_method(
            &self.matcher_ref,
            "buildToolCalls",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            &[result_json, context_json, task_json],
        )
    }

    fn call_string_method(
        matcher_ref: &GlobalRef,
        method: &str,
        sig: &str,
        args: &[&str],
    ) -> String {
        let vm_ptr = crate::JVM_RAW.load(Ordering::SeqCst);
        if vm_ptr.is_null() {
            return String::new();
        }
        let Ok(vm) = (unsafe { jni::JavaVM::from_raw(vm_ptr) }) else {
            return String::new();
        };
        let Ok(mut env) = vm.attach_current_thread_permanently() else {
            return String::new();
        };
        let mut owned = Vec::with_capacity(args.len());
        for a in args {
            match env.new_string(*a) {
                Ok(s) => owned.push(s),
                Err(_) => return String::new(),
            }
        }
        let jvalues: Vec<JValue> = owned.iter().map(|s| JValue::Object(s.as_ref())).collect();
        let result = env.call_method(matcher_ref.as_obj(), method, sig, &jvalues);
        match result {
            Ok(jv) => match jv.l() {
                Ok(obj) => {
                    let js = JString::from(obj);
                    env.get_string(&js).map(|s| s.into()).unwrap_or_default()
                }
                Err(_) => String::new(),
            },
            Err(e) => {
                log::error!("JniCallbackMatcher.{} failed: {}", method, e);
                let _ = env.exception_clear();
                String::new()
            }
        }
    }
}

fn context_to_json(context: &MatchContext) -> String {
    let mut map = Map::new();
    if let Some(sid) = context.session_id() {
        map.insert("sessionId".into(), Value::String(sid.to_string()));
    }
    map.insert(
        "historyQueries".into(),
        Value::Array(
            context
                .history_queries()
                .iter()
                .cloned()
                .map(Value::String)
                .collect(),
        ),
    );
    map.insert(
        "sessionUaAtomicityEnabled".into(),
        Value::Bool(context.is_session_ua_atomicity_enabled()),
    );
    Value::Object(map).to_string()
}

fn match_result_from_json(raw: &str, fallback_id: &str, fallback_priority: i32) -> MatchResult {
    let parsed: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    let obj = match parsed.as_object() {
        Some(o) => o,
        None => return MatchResult::no_match(fallback_id, fallback_priority),
    };
    let matched = obj
        .get("matched")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let matcher_id = obj
        .get("matcherId")
        .or_else(|| obj.get("matcher_id"))
        .and_then(|v| v.as_str())
        .unwrap_or(fallback_id);
    let priority = obj
        .get("priority")
        .and_then(|v| v.as_i64())
        .map(|v| v as i32)
        .unwrap_or(fallback_priority);
    if !matched {
        return MatchResult::no_match(matcher_id, priority);
    }
    if let Some(preset) = obj.get("presetAnswer").or_else(|| obj.get("preset_answer")) {
        if !preset.is_null() {
            return MatchResult::qa_matched(matcher_id, priority, preset.clone());
        }
    }
    let task_type = obj
        .get("taskType")
        .or_else(|| obj.get("task_type"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let mut params = std::collections::HashMap::new();
    if let Some(Value::Object(p)) = obj.get("params") {
        for (k, v) in p {
            params.insert(k.clone(), v.clone());
        }
    }
    MatchResult::matched_with(matcher_id, priority, task_type, params)
}

fn tool_calls_from_json(raw: &str) -> Vec<ToolCall> {
    serde_json::from_str(raw).unwrap_or_default()
}

impl TaskMatcher for JniCallbackMatcher {
    fn get_priority(&self) -> i32 {
        self.priority
    }

    fn get_matcher_id(&self) -> &str {
        &self.matcher_id
    }

    fn match_query(&self, query: &str, context: &MatchContext) -> MatchResult {
        let context_json = context_to_json(context);
        let result_json = tokio::task::block_in_place(|| self.call_match(query, &context_json));
        match_result_from_json(&result_json, &self.matcher_id, self.priority)
    }

    fn build_tool_calls(
        &self,
        result: &MatchResult,
        context: &MatchContext,
        task: &Task,
    ) -> Vec<ToolCall> {
        let result_json = json!({
            "matched": result.matched(),
            "matcherId": result.matcher_id(),
            "priority": result.priority(),
            "taskType": result.task_type(),
            "params": result.params(),
            "presetAnswer": result.preset_answer(),
            "completeTimeMs": result.complete_time_ms(),
        })
        .to_string();
        let context_json = context_to_json(context);
        let task_json = serde_json::to_string(task).unwrap_or_else(|_| "{}".into());
        let calls_json = tokio::task::block_in_place(|| {
            self.call_build_tool_calls(&result_json, &context_json, &task_json)
        });
        tool_calls_from_json(&calls_json)
    }
}

/// Read matcher id / priority from a Java JniTaskMatcher instance.
pub fn read_matcher_identity(env: &mut JNIEnv, matcher: &JObject) -> Option<(String, i32)> {
    let id_obj = env
        .call_method(matcher, "getMatcherId", "()Ljava/lang/String;", &[])
        .ok()?
        .l()
        .ok()?;
    let js = JString::from(id_obj);
    let id: String = env.get_string(&js).map(|s| s.into()).unwrap_or_default();
    if id.is_empty() {
        return None;
    }
    let priority = env
        .call_method(matcher, "getPriority", "()I", &[])
        .ok()
        .and_then(|v| v.i().ok())
        .unwrap_or(0);
    Some((id, priority))
}

/// Unused helper kept for potential session-aware context building.
#[allow(dead_code)]
pub fn match_context_from_session_id(session_id: &str) -> MatchContext {
    let session = Arc::new(AgentSessionApi::with_id(Some(session_id)));
    MatchContext::new(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_qa_matched_camel_case() {
        let raw = r#"{"matched":true,"matcherId":"qa","priority":1,"taskType":"qa_direct","presetAnswer":"晴天"}"#;
        let r = match_result_from_json(raw, "fallback", 9);
        assert!(r.matched());
        assert_eq!(r.matcher_id(), "qa");
        assert_eq!(r.task_type(), Some("qa_direct"));
        assert_eq!(r.preset_answer(), Some(&serde_json::json!("晴天")));
    }

    #[test]
    fn parses_matched_with_params() {
        let raw = r#"{"matched":true,"matcherId":"car","priority":2,"taskType":"car_control","params":{"action":"open","target":"ac"}}"#;
        let r = match_result_from_json(raw, "fallback", 9);
        assert!(r.matched());
        assert_eq!(r.task_type(), Some("car_control"));
        assert_eq!(
            r.params().unwrap().get("action"),
            Some(&serde_json::json!("open"))
        );
    }

    #[test]
    fn parses_no_match_and_invalid() {
        let raw = r#"{"matched":false,"matcherId":"qa","priority":1}"#;
        let r = match_result_from_json(raw, "fallback", 9);
        assert!(!r.matched());
        assert_eq!(r.matcher_id(), "qa");

        let bad = match_result_from_json("not-json", "fb", 4);
        assert!(!bad.matched());
        assert_eq!(bad.matcher_id(), "fb");
        assert_eq!(bad.priority(), 4);
    }
}
