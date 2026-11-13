//! TaskMatcher 的 C 回调适配；业务分支和工具执行仍由 Host 决定。
use std::ffi::c_void;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex, RwLock,
};

use openjiuwen_core::controller::Task;
use openjiuwen_core::duplexagent::matcher::{
    MatchContext, MatchResult, MatcherRegistry, MatcherRunner, TaskMatcher,
};
use openjiuwen_core::models::{BaseMessage, ToolCall};
use openjiuwen_core::session::AgentSessionApi;
use serde_json::{json, Value};

use crate::abi::*;

#[cfg(test)]
#[path = "matcher_tests.rs"]
mod tests;

/// TaskMatcher 回调表。必需 match_query/build_tool_calls；消息构造可使用默认实现。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenJiuwenTaskMatcherCallbacks {
    pub struct_size: u32,
    pub userdata: *mut c_void,
    pub match_query: Option<OpenJiuwenToolInvokeFn>,
    pub build_tool_calls: Option<OpenJiuwenToolInvokeFn>,
    pub build_assistant_message: Option<OpenJiuwenToolInvokeFn>,
    pub destroy: Option<OpenJiuwenUserdataDestroyFn>,
}

struct Registration {
    id: String,
    priority: i32,
    generation: u64,
    callbacks: OpenJiuwenTaskMatcherCallbacks,
    owned: AtomicBool,
}
// SAFETY: C 契约要求回调和 userdata 可跨线程并发使用。
unsafe impl Send for Registration {}
unsafe impl Sync for Registration {}
impl Drop for Registration {
    fn drop(&mut self) {
        if self.owned.load(Ordering::Acquire) {
            if let Some(destroy) = self.callbacks.destroy {
                unsafe { destroy(self.callbacks.userdata) };
            }
        }
    }
}

/// 注册表句柄。运行时获取不可变快照，移除不销毁尚在执行的回调。
pub struct OpenJiuwenMatcherRegistry {
    entries: RwLock<Vec<Arc<Registration>>>,
    next_generation: AtomicU64,
}

fn callback(
    reg: &Registration,
    function: OpenJiuwenToolInvokeFn,
    input: Value,
) -> Result<Value, String> {
    let bytes = serde_json::to_vec(&input).map_err(|e| e.to_string())?;
    let mut output = OpenJiuwenOwnedJson::default();
    let mut error = OpenJiuwenError::default();
    let status = unsafe {
        function(
            reg.callbacks.userdata,
            OpenJiuwenJsonView {
                data: bytes.as_ptr(),
                size: bytes.len(),
            },
            &mut output,
            &mut error,
        )
    };
    let message = unsafe {
        string_from_view(OpenJiuwenStringView {
            data: error.message.data,
            size: error.message.size,
        })
    }
    .unwrap_or_default();
    let data = unsafe { take_owned_json(&mut output) };
    unsafe { clear_error(&mut error) };
    if status != STATUS_OK {
        return Err(format!(
            "matcher {} callback failed ({status}): {message}",
            reg.id
        ));
    }
    serde_json::from_slice(&data)
        .map_err(|e| format!("matcher {} returned invalid JSON: {e}", reg.id))
}

fn result_json(result: &MatchResult) -> Value {
    json!({"matched":result.matched(), "matcher_id":result.matcher_id(), "priority":result.priority(),
        "task_type":result.task_type(), "params":result.params(), "preset_answer":result.preset_answer(),
        "complete_time_ms":result.complete_time_ms()})
}

fn parse_result(value: &Value, reg: &Registration) -> Result<MatchResult, String> {
    let matched = value
        .get("matched")
        .and_then(Value::as_bool)
        .ok_or("matched must be boolean")?;
    if !matched {
        return Ok(MatchResult::no_match(&reg.id, reg.priority));
    }
    if let Some(answer) = value.get("preset_answer").filter(|v| !v.is_null()) {
        return Ok(MatchResult::qa_matched(
            &reg.id,
            reg.priority,
            answer.clone(),
        ));
    }
    let task_type = value
        .get("task_type")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or("matched result requires task_type or preset_answer")?;
    let params = value
        .get("params")
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let params =
        serde_json::from_value(params).map_err(|e| format!("params must be an object: {e}"))?;
    Ok(MatchResult::matched_with(
        &reg.id,
        reg.priority,
        task_type,
        params,
    ))
}

fn context_json(context: &MatchContext) -> Value {
    json!({"session_id":context.session_id(),"history_messages":context.history_messages(),
        "history_queries":context.history_queries(),"extra":context.extra()})
}

fn parse_context(value: Value) -> Result<MatchContext, String> {
    if !value.is_object() {
        return Err("context must be an object".into());
    }
    let session_id = value
        .get("session_id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or("context.session_id is required")?;
    let mut context = MatchContext::new(Arc::new(AgentSessionApi::with_id(Some(session_id))));
    if let Some(extra) = value.get("extra") {
        let extra = extra.as_object().ok_or("context.extra must be an object")?;
        for (key, item) in extra {
            context.put_extra(key, item.clone());
        }
    }
    if let Some(history) = value.get("history_messages") {
        let messages: Vec<BaseMessage> =
            serde_json::from_value(history.clone()).map_err(|e| e.to_string())?;
        for message in &messages {
            if message.role == "user" && !message.content.is_null() {
                context.add_history_query(message.content_str());
            }
        }
        context.set_history_messages(messages);
    }
    Ok(context)
}

fn parse_calls(value: Value) -> Result<Vec<ToolCall>, String> {
    let mut value = value;
    let calls = value.as_array_mut().ok_or("tool calls must be an array")?;
    for call in calls.iter_mut() {
        if let Some(arguments) = call.get_mut("arguments") {
            if arguments.is_object() {
                *arguments = Value::String(arguments.to_string());
            }
        }
    }
    let calls: Vec<ToolCall> = serde_json::from_value(value).map_err(|e| e.to_string())?;
    let mut ids = std::collections::HashSet::new();
    for call in &calls {
        let id = call
            .id
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .ok_or("tool call id is required")?;
        if !ids.insert(id) || call.name.trim().is_empty() || call.type_ != "function" {
            return Err("invalid or duplicate tool call".into());
        }
        let arguments: Value = serde_json::from_str(&call.arguments).map_err(|e| e.to_string())?;
        if !arguments.is_object() {
            return Err("tool arguments must be an object".into());
        }
    }
    Ok(calls)
}

struct CallbackMatcher {
    reg: Arc<Registration>,
    errors: Arc<Mutex<Vec<String>>>,
}
impl TaskMatcher for CallbackMatcher {
    fn get_matcher_id(&self) -> &str {
        &self.reg.id
    }
    fn get_priority(&self) -> i32 {
        self.reg.priority
    }
    fn match_query(&self, query: &str, context: &MatchContext) -> MatchResult {
        let result = callback(
            &self.reg,
            self.reg.callbacks.match_query.unwrap(),
            json!({"query":query,"context":context_json(context)}),
        )
        .and_then(|v| parse_result(&v, &self.reg));
        match result {
            Ok(result) => result,
            Err(error) => {
                self.errors.lock().unwrap().push(error);
                MatchResult::no_match(&self.reg.id, self.reg.priority)
            }
        }
    }
    fn build_tool_calls(&self, _: &MatchResult, _: &MatchContext, _: &Task) -> Vec<ToolCall> {
        // 工具构造通过独立的可返回错误入口执行；Runner 只调用 match_query。
        Vec::new()
    }
}

fn get_registration(
    registry: &OpenJiuwenMatcherRegistry,
    result: &Value,
) -> Result<Arc<Registration>, (i32, String)> {
    let id = result
        .get("matcher_id")
        .and_then(Value::as_str)
        .ok_or_else(|| crate::invalid("matcher_id is required"))?;
    let generation = result
        .get("registration_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| crate::invalid("registration_id from runner is required"))?;
    registry
        .entries
        .read()
        .map_err(|_| crate::invalid("registry lock poisoned"))?
        .iter()
        .find(|r| r.id == id && r.generation == generation)
        .cloned()
        .ok_or_else(|| {
            (
                STATUS_NOT_FOUND,
                "matcher removed or replaced since matching".into(),
            )
        })
}

/// 创建注册表；无网络、工具或模型调用。
/// # Safety
/// output 必须可写，error 必须为空或指向有效错误槽。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_matcher_registry_new(
    output: *mut *mut OpenJiuwenMatcherRegistry,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let output = output
            .as_mut()
            .ok_or_else(|| crate::invalid("output is null"))?;
        *output = Box::into_raw(Box::new(OpenJiuwenMatcherRegistry {
            entries: RwLock::new(Vec::new()),
            next_generation: AtomicU64::new(1),
        }));
        Ok(STATUS_OK)
    })
}

/// 注册或替换同名 matcher；仅成功时接管 userdata。
/// # Safety
/// 指针、views 有效；回调线程安全、不抛异常；释放后不得使用句柄。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_matcher_registry_register(
    registry: *mut OpenJiuwenMatcherRegistry,
    id: OpenJiuwenStringView,
    priority: i32,
    callbacks: *const OpenJiuwenTaskMatcherCallbacks,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let registry = registry
            .as_ref()
            .ok_or_else(|| crate::invalid("registry is null"))?;
        let cb = callbacks
            .as_ref()
            .ok_or_else(|| crate::invalid("callbacks is null"))?;
        validate_struct_size(
            cb.struct_size,
            std::mem::size_of::<OpenJiuwenTaskMatcherCallbacks>(),
            "callbacks",
        )
        .map_err(crate::invalid)?;
        if cb.match_query.is_none() || cb.build_tool_calls.is_none() {
            return Err(crate::invalid(
                "match_query and build_tool_calls are required",
            ));
        }
        let id = string_from_view(id).map_err(crate::invalid)?;
        if id.trim().is_empty() {
            return Err(crate::invalid("matcher id is empty"));
        }
        let reg = Arc::new(Registration {
            id: id.clone(),
            priority,
            generation: registry.next_generation.fetch_add(1, Ordering::Relaxed),
            callbacks: *cb,
            owned: AtomicBool::new(false),
        });
        let old = {
            let mut entries = registry
                .entries
                .write()
                .map_err(|_| crate::invalid("registry lock poisoned"))?;
            let old = entries
                .iter()
                .position(|r| r.id == id)
                .map(|i| entries.remove(i));
            reg.owned.store(true, Ordering::Release);
            entries.push(reg);
            entries.sort_by_key(|r| r.priority);
            old
        };
        drop(old);
        Ok(STATUS_OK)
    })
}

/// 按 id 移除 matcher；不存在时成功。
/// # Safety
/// registry/views/error 有效，不与 free 并发。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_matcher_registry_remove(
    registry: *mut OpenJiuwenMatcherRegistry,
    id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let registry = registry
            .as_ref()
            .ok_or_else(|| crate::invalid("registry is null"))?;
        let id = string_from_view(id).map_err(crate::invalid)?;
        let old = {
            let mut entries = registry
                .entries
                .write()
                .map_err(|_| crate::invalid("registry lock poisoned"))?;
            entries
                .iter()
                .position(|r| r.id == id)
                .map(|i| entries.remove(i))
        };
        drop(old);
        Ok(STATUS_OK)
    })
}

/// 清空注册项；在途快照继续持有回调。
/// # Safety
/// registry/error 有效，不与 free 并发。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_matcher_registry_clear(
    registry: *mut OpenJiuwenMatcherRegistry,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let registry = registry
            .as_ref()
            .ok_or_else(|| crate::invalid("registry is null"))?;
        let old = std::mem::take(
            &mut *registry
                .entries
                .write()
                .map_err(|_| crate::invalid("registry lock poisoned"))?,
        );
        drop(old);
        Ok(STATUS_OK)
    })
}

/// 返回按优先级排序的注册信息。
/// # Safety
/// registry/output/error 有效。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_matcher_registry_list(
    registry: *const OpenJiuwenMatcherRegistry,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let registry = registry
            .as_ref()
            .ok_or_else(|| crate::invalid("registry is null"))?;
        let entries = registry
            .entries
            .read()
            .map_err(|_| crate::invalid("registry lock poisoned"))?;
        let result: Vec<_> = entries
            .iter()
            .map(
                |r| json!({"matcher_id":r.id,"priority":r.priority,"registration_id":r.generation}),
            )
            .collect();
        write_json(output, &json!(result)).map_err(crate::invalid)?;
        Ok(STATUS_OK)
    })
}

/// 执行原生 MatcherRunner，只做匹配，不执行工具或 LLM。
/// # Safety
/// registry/views/output/error 有效。阻塞 API 不可在 Tokio 执行线程内调用。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_matcher_run_with_priority_wait(
    registry: *const OpenJiuwenMatcherRegistry,
    query: OpenJiuwenStringView,
    context: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        if output.is_null() {
            return Err(crate::invalid("output is null"));
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(crate::invalid(
                "matcher_run is a blocking API; call from a Host worker",
            ));
        }
        let registry = registry
            .as_ref()
            .ok_or_else(|| crate::invalid("registry is null"))?;
        let query = string_from_view(query).map_err(crate::invalid)?;
        if query.trim().is_empty() {
            return Err(crate::invalid("query is empty"));
        }
        let context = parse_context(json_from_view(context).map_err(crate::invalid)?)
            .map_err(crate::invalid)?;
        let snapshot = registry
            .entries
            .read()
            .map_err(|_| crate::invalid("registry lock poisoned"))?
            .clone();
        let errors = Arc::new(Mutex::new(Vec::new()));
        // 每轮重建原生 Registry 快照：保留原生注册排序/Runner 行为，错误槽按请求隔离。
        let native = MatcherRegistry::new();
        for reg in &snapshot {
            native.register_matcher(Arc::new(CallbackMatcher {
                reg: reg.clone(),
                errors: errors.clone(),
            }));
        }
        let result = crate::runtime::shared_runtime().block_on(
            MatcherRunner::new(native.get_matchers())
                .run_with_priority_wait(&query, &context, None),
        );
        let failures = errors.lock().unwrap().clone();
        if !failures.is_empty() {
            return Err((STATUS_CALLBACK_ERROR, failures.join("; ")));
        }
        let mut value = result
            .matched_result()
            .map(result_json)
            .unwrap_or_else(|| json!({"matched":false}));
        if let Some(result) = result.matched_result() {
            let reg = snapshot
                .iter()
                .find(|r| r.id == result.matcher_id())
                .unwrap();
            value["registration_id"] = json!(reg.generation);
        }
        write_json(output, &value).map_err(crate::invalid)?;
        Ok(STATUS_OK)
    })
}

/// 调用获胜 matcher 的 build_tool_calls；arguments 对象会规范化为 Rust 的 JSON 字符串。
/// # Safety
/// 所有指针/views 有效；回调不得抛异常或重入等待自身。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_matcher_build_tool_calls(
    registry: *const OpenJiuwenMatcherRegistry,
    result: OpenJiuwenJsonView,
    context: OpenJiuwenJsonView,
    task: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        if output.is_null() {
            return Err(crate::invalid("output is null"));
        }
        let registry = registry
            .as_ref()
            .ok_or_else(|| crate::invalid("registry is null"))?;
        let result = json_from_view(result).map_err(crate::invalid)?;
        let reg = get_registration(registry, &result)?;
        let matched = parse_result(&result, &reg).map_err(crate::invalid)?;
        if !matched.matched() {
            return Err(crate::invalid("result did not match"));
        }
        let context = parse_context(json_from_view(context).map_err(crate::invalid)?)
            .map_err(crate::invalid)?;
        let task = json_from_view(task).map_err(crate::invalid)?;
        for key in ["task_id", "session_id", "task_type"] {
            if task
                .get(key)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .is_none()
            {
                return Err(crate::invalid(format!("task.{key} is required")));
            }
        }
        if task["session_id"].as_str() != context.session_id()
            || task["task_type"].as_str() != matched.task_type()
        {
            return Err(crate::invalid("task/context/result mismatch"));
        }
        let value = callback(
            &reg,
            reg.callbacks.build_tool_calls.unwrap(),
            json!({"result":result_json(&matched),"context":context_json(&context),"task":task}),
        )
        .map_err(|e| (STATUS_CALLBACK_ERROR, e))?;
        let calls = parse_calls(value).map_err(|e| (STATUS_CALLBACK_ERROR, e))?;
        write_json(output, &json!(calls)).map_err(crate::invalid)?;
        Ok(STATUS_OK)
    })
}

/// 构造 assistant 消息；未注册回调时调用原生 TaskMatcher 默认实现。
/// # Safety
/// 所有指针/views 有效。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_matcher_build_assistant_message(
    registry: *const OpenJiuwenMatcherRegistry,
    result: OpenJiuwenJsonView,
    calls: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        if output.is_null() {
            return Err(crate::invalid("output is null"));
        }
        let registry = registry
            .as_ref()
            .ok_or_else(|| crate::invalid("registry is null"))?;
        let result = json_from_view(result).map_err(crate::invalid)?;
        let reg = get_registration(registry, &result)?;
        let matched = parse_result(&result, &reg).map_err(crate::invalid)?;
        if !matched.matched() {
            return Err(crate::invalid("result did not match"));
        }
        let calls =
            parse_calls(json_from_view(calls).map_err(crate::invalid)?).map_err(crate::invalid)?;
        let message = if let Some(function) = reg.callbacks.build_assistant_message {
            let value = callback(
                &reg,
                function,
                json!({"result":result_json(&matched),"tool_calls":calls}),
            )
            .map_err(|e| (STATUS_CALLBACK_ERROR, e))?;
            let message: BaseMessage = serde_json::from_value(value)
                .map_err(|e| (STATUS_CALLBACK_ERROR, e.to_string()))?;
            if message.role != "assistant"
                || message.tool_calls.as_deref().unwrap_or_default() != calls.as_slice()
            {
                return Err((
                    STATUS_CALLBACK_ERROR,
                    "assistant role/tool_calls mismatch".into(),
                ));
            }
            message
        } else {
            CallbackMatcher {
                reg,
                errors: Arc::new(Mutex::new(Vec::new())),
            }
            .build_assistant_message(&calls, &matched)
        };
        write_json(output, &json!(message)).map_err(crate::invalid)?;
        Ok(STATUS_OK)
    })
}

/// 释放注册表；执行中的快照在最后一个回调结束后释放 userdata。
/// # Safety
/// registry 必须为空或唯一有效句柄；不得与该句柄上的 API 调用并发。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_matcher_registry_free(
    registry: *mut OpenJiuwenMatcherRegistry,
) {
    if !registry.is_null() {
        drop(Box::from_raw(registry));
    }
}
