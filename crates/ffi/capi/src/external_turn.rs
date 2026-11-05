//! 请求级提示上下文与外部工具轮次提交；不承担业务路由或工具执行。
use crate::{abi::*, OpenJiuwenAgentStream, OpenJiuwenReactAgent};
use openjiuwen_core::models::BaseMessage;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

#[cfg(test)]
#[path = "external_turn_tests.rs"]
mod tests;

unsafe fn prepare<'a>(
    agent: *mut OpenJiuwenReactAgent,
    messages: OpenJiuwenJsonView,
    options: *const OpenJiuwenInvokeOptions,
) -> Result<(&'a OpenJiuwenReactAgent, Vec<Value>), (i32, String)> {
    if tokio::runtime::Handle::try_current().is_ok() {
        return Err(crate::invalid(
            "blocking API must be called from a Host worker",
        ));
    }
    let agent = agent
        .as_ref()
        .ok_or_else(|| crate::invalid("agent is null"))?;
    if let Some(options) = options.as_ref() {
        validate_struct_size(
            options.struct_size,
            std::mem::size_of::<OpenJiuwenInvokeOptions>(),
            "options",
        )
        .map_err(crate::invalid)?;
    }
    let value = json_from_view(messages).map_err(|e| (STATUS_INVALID_JSON, e))?;
    let messages: Vec<BaseMessage> =
        serde_json::from_value(value).map_err(|e| crate::invalid(format!("messages: {e}")))?;
    // 首版只允许完整 user/assistant few-shot 对，防止伪造 system 权限或未配对工具消息。
    if messages.len() % 2 != 0 {
        return Err(crate::invalid("few-shot must contain user/assistant pairs"));
    }
    for pair in messages.chunks_exact(2) {
        if pair[0].role != "user"
            || pair[1].role != "assistant"
            || pair.iter().any(|m| {
                !m.content.is_string()
                    || m.tool_calls.as_ref().is_some_and(|v| !v.is_empty())
                    || m.tool_call_id.is_some()
            })
        {
            return Err(crate::invalid(
                "few-shot only supports text user/assistant pairs",
            ));
        }
    }
    crate::prompt_hook::install_rail(agent, agent.prompt_hook_identity.load(Ordering::Relaxed))
        .map_err(|e| (STATUS_INTERNAL_ERROR, e))?;
    Ok((agent, messages.iter().map(|m| json!(m)).collect()))
}

/// 本轮各次模型调用注入 few-shot；不保存到会话，也不改变 query。
/// # Safety
/// agent/views/options/output/error 有效，回调不得重入同步调用。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_invoke_with_context(
    agent: *mut OpenJiuwenReactAgent,
    inputs: OpenJiuwenJsonView,
    options: *const OpenJiuwenInvokeOptions,
    messages: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        if output.is_null() {
            return Err(crate::invalid("output is null"));
        }
        let (agent, messages) = prepare(agent, messages, options)?;
        let value = crate::agent::invoke_with_context(agent, inputs, options.as_ref(), messages)
            .map_err(|e| {
                (
                    if e == "agent run cancelled" {
                        STATUS_CANCELLED
                    } else {
                        STATUS_INTERNAL_ERROR
                    },
                    e,
                )
            })?;
        write_json(output, &value).map_err(crate::invalid)?;
        Ok(STATUS_OK)
    })
}

/// 流式本轮上下文入口；poll/cancel/free 复用现有 AgentStream API。
/// # Safety
/// agent/views/options/output/error 有效，不与 agent_free 并发。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_stream_with_context(
    agent: *mut OpenJiuwenReactAgent,
    inputs: OpenJiuwenJsonView,
    options: *const OpenJiuwenInvokeOptions,
    messages: OpenJiuwenJsonView,
    output: *mut *mut OpenJiuwenAgentStream,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        let output = output
            .as_mut()
            .ok_or_else(|| crate::invalid("output is null"))?;
        let (agent, messages) = prepare(agent, messages, options)?;
        let stream = crate::agent::stream_with_context(agent, inputs, options.as_ref(), messages)
            .map_err(|e| (STATUS_INTERNAL_ERROR, e))?;
        *output = Box::into_raw(Box::new(stream));
        Ok(STATUS_OK)
    })
}

/// 提交完整外部工具轮次，JSON 为 {request_id,messages:[user,assistant(tool_calls),tool...,assistant]}。
/// 返回 {committed:true/false}；false 表示当前保留历史内相同轮次已存在。
/// # Safety
/// agent/session/turn/output/error 有效。Host 在执行设备工具之前负责请求去重和授权。
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_commit_external_turn(
    agent: *mut OpenJiuwenReactAgent,
    session_id: OpenJiuwenStringView,
    turn: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    crate::boundary(error, || {
        if output.is_null() {
            return Err(crate::invalid("output is null"));
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(crate::invalid(
                "blocking API must be called from a Host worker",
            ));
        }
        let agent = agent
            .as_ref()
            .ok_or_else(|| crate::invalid("agent is null"))?;
        let session_id = string_from_view(session_id).map_err(crate::invalid)?;
        if session_id.trim().is_empty() {
            return Err(crate::invalid("session_id is empty"));
        }
        let turn = json_from_view(turn).map_err(|e| (STATUS_INVALID_JSON, e))?;
        let request = turn
            .get("request_id")
            .and_then(Value::as_str)
            .ok_or_else(|| crate::invalid("request_id is required"))?;
        let messages: Vec<BaseMessage> = serde_json::from_value(
            turn.get("messages")
                .cloned()
                .ok_or_else(|| crate::invalid("messages is required"))?,
        )
        .map_err(|e| crate::invalid(e.to_string()))?;
        // 不等待活跃 Agent，避免工具或流回调重入时互相等待。
        let mut guard = agent
            .agent
            .try_lock()
            .map_err(|_| crate::invalid("agent is running"))?;
        let session =
            openjiuwen_core::session::create_agent_session(Some(&session_id), Some(&agent.id));
        let committed = agent
            .runtime
            .runtime
            .block_on(guard.commit_external_turn(&session, request, messages))
            .map_err(|e| (STATUS_INTERNAL_ERROR, e.message().to_owned()))?;
        write_json(output, &json!({"committed":committed})).map_err(crate::invalid)?;
        Ok(STATUS_OK)
    })
}
