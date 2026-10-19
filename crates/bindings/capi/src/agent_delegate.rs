//! Sub-agent delegate tools — legacy `ResourceManager::RegisterAgent` +
//! `Agent::AddAgents` parity.
//!
//! The original engine kept registered agent cards in a factory and
//! `AddAgents` attached the matching cards to the caller's agent resources
//! (the model then saw them as delegation targets). This port gives the
//! same observable behavior through the kernel's tool surface: each
//! registered agent card becomes a *delegate tool* (name = agent name,
//! description = card description). When the model calls it, the request is
//! forwarded to the host callback, which creates the C++ sub-agent via the
//! registered creator and runs its `Invoke`, returning the response.
//!
//! Dependency direction: the kernel only sees a regular `Tool`; the C++
//! creator and its lifecycle stay on the shim side.

use std::sync::Arc;

use async_trait::async_trait;

use openjiuwen_core::common::TagMatchStrategy;
use openjiuwen_core::common::exception::{build_error, BaseError, StatusCode};
use openjiuwen_core::runner::Runner;
use openjiuwen_core::tools::{with_tool_timeout, Tool, ToolCard, ToolSessionChannel};

use crate::abi::OpenJiuwenJsonCallFn;

struct AgentDelegateTool {
    card: ToolCard,
    execute_fn: OpenJiuwenJsonCallFn,
    userdata: *mut std::ffi::c_void,
}

// SAFETY: the host contract binds the callback + userdata for the process
// lifetime (same contract as the C tool callbacks).
unsafe impl Send for AgentDelegateTool {}
unsafe impl Sync for AgentDelegateTool {}

#[async_trait]
impl Tool for AgentDelegateTool {
    fn card(&self) -> &ToolCard {
        &self.card
    }

    async fn invoke_inner(&self, inputs: serde_json::Value) -> Result<serde_json::Value, BaseError> {
        let execute_fn = self.execute_fn;
        let userdata = crate::model_provider::SendUserData(self.userdata);
        let text = tokio::task::spawn_blocking(move || {
            crate::model_provider::call_host_blocking(execute_fn, userdata, &inputs)
        })
            .await
            .map_err(|error| build_error(StatusCode::Error, format!("host call join failed: {error}")))?
            .map_err(|message| {
                build_error(StatusCode::Error, format!("sub-agent delegation failed: {message}"))
            })?;
        // The host returns the sub-agent's response JSON; fall back to the
        // raw text when it is not a JSON object so nothing is lost.
        match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(value @ serde_json::Value::Object(_)) => Ok(value),
            _ => Ok(serde_json::Value::String(text)),
        }
    }

    /// Session-scoped delegation (check.md P6): the C++ trampoline runs the
    /// sub-agent's `Invoke` inside the channel bridge, so its stream events
    /// (partial content / interactions) are forwarded to the *parent*
    /// session, and a dropped parent run is observable through failed
    /// emits (the C++ side then cancels the sub-agent).
    async fn invoke_with_channel(
        &self,
        channel: &dyn ToolSessionChannel,
        inputs: serde_json::Value,
    ) -> Result<serde_json::Value, BaseError> {
        let execute_fn = self.execute_fn;
        let userdata = crate::model_provider::SendUserData(self.userdata);
        let text = with_tool_timeout(self.invoke_timeout(), self.card().name(), async move {
            crate::callback_tool::run_blocking_with_channel(channel, move || {
                crate::model_provider::call_host_blocking(execute_fn, userdata, &inputs).map_err(
                    |message| {
                        build_error(
                            StatusCode::Error,
                            format!("sub-agent delegation failed: {message}"),
                        )
                    },
                )
            })
            .await
        })
        .await?;
        match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(value @ serde_json::Value::Object(_)) => Ok(value),
            _ => Ok(serde_json::Value::String(text)),
        }
    }
}

/// Register one delegate tool from a legacy agent card
/// (`{"name": string, "description": string, ...}`); the tool name equals
/// the agent name so `Agent::AddAgents` attaches it via the regular
/// `AddTools` path. Re-registering the same name replaces the tool.
pub fn register_agent_delegate(
    runtime: &crate::runtime::RuntimeInner,
    card: serde_json::Value,
    execute_fn: OpenJiuwenJsonCallFn,
    userdata: *mut std::ffi::c_void,
) -> Result<serde_json::Value, String> {
    let name = card
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| "agent delegate card requires a non-empty name".to_string())?
        .to_string();
    let description = card
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let input_params = card.get("input_params").cloned().unwrap_or_else(|| serde_json::json!({}));
    let tool_card = ToolCard::new(&name, &name, &description).with_params(input_params);

    let manager = Runner::resource_mgr();
    let remove_name = name.clone();
    let previous = runtime.runtime.block_on(async move {
        let previous = manager
            .write()
            .await
            .remove_tool(&remove_name, &[], TagMatchStrategy::All, true);
        manager
            .write()
            .await
            .add_tool(
                Arc::new(AgentDelegateTool {
                    card: tool_card,
                    execute_fn,
                    userdata,
                }),
                false,
            );
        previous
    });
    let _ = previous;
    Ok(serde_json::json!({ "name": name }))
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn echo_delegate(
        _userdata: *mut std::ffi::c_void,
        request: crate::abi::OpenJiuwenJsonView,
    ) -> crate::abi::OpenJiuwenStringView {
        let text = std::str::from_utf8(std::slice::from_raw_parts(request.data, request.size))
            .unwrap_or_default();
        let reply = serde_json::json!({ "reply": format!("delegated:{text}") });
        thread_local! {
            static BUFFER: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        }
        BUFFER.with(|cell| {
            *cell.borrow_mut() = reply.to_string();
            let stored = cell.borrow();
            crate::abi::OpenJiuwenStringView {
                data: stored.as_ptr(),
                size: stored.len(),
            }
        })
    }

    #[test]
    fn agent_delegate_registers_and_invokes() {
        let runtime = crate::runtime::RuntimeInner::new(
            None as Option<&crate::abi::OpenJiuwenRuntimeOptions>,
        )
        .expect("runtime creation failed");
        let summary = register_agent_delegate(
            &runtime,
            serde_json::json!({"name": "weather_agent", "description": "Answers weather questions"}),
            echo_delegate,
            std::ptr::null_mut(),
        )
        .unwrap();
        assert_eq!(summary["name"], "weather_agent");

        let manager = Runner::resource_mgr();
        // spawn_blocking needs a runtime — drive the tool from one.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let tool = runtime
            .block_on(async { manager.read().await.get_tool("weather_agent") })
            .expect("delegate tool registered");
        assert_eq!(tool.card().description(), "Answers weather questions");
        let result = runtime
            .block_on(tool.invoke(serde_json::json!({"query": "beijing"})))
            .expect("delegate invoke succeeds");
        assert_eq!(result["reply"], "delegated:{\"query\":\"beijing\"}");
    }

    #[test]
    fn agent_delegate_rejects_missing_name() {
        let runtime = crate::runtime::RuntimeInner::new(
            None as Option<&crate::abi::OpenJiuwenRuntimeOptions>,
        )
        .expect("runtime creation failed");
        let error = register_agent_delegate(
            &runtime,
            serde_json::json!({"description": "no name"}),
            echo_delegate,
            std::ptr::null_mut(),
        );
        assert!(error.is_err());
    }

    // ---- 会话通道转发（check.md P6） ----

    /// Records every chunk the session channel receives.
    struct RecordingChannel {
        session_id: String,
        chunks: std::sync::Mutex<Vec<(String, u32, serde_json::Value)>>,
    }

    #[async_trait]
    impl ToolSessionChannel for RecordingChannel {
        fn channel_session_id(&self) -> &str {
            &self.session_id
        }

        async fn emit_stream_chunk(
            &self,
            chunk_type: &str,
            index: u32,
            payload: serde_json::Value,
        ) -> Result<(), String> {
            self.chunks
                .lock()
                .unwrap()
                .push((chunk_type.to_string(), index, payload));
            Ok(())
        }
    }

    // Simulates the C++ AgentExecuteTrampoline: emits sub-agent stream
    // events through the capi tool-emit entry (which reads the TLS slot
    // installed by invoke_with_channel), then returns the response JSON.
    unsafe extern "C" fn streaming_delegate(
        _userdata: *mut std::ffi::c_void,
        request: crate::abi::OpenJiuwenJsonView,
    ) -> crate::abi::OpenJiuwenStringView {
        let text = std::str::from_utf8(std::slice::from_raw_parts(request.data, request.size))
            .unwrap_or_default();
        // 子 Agent 增量（llm_output）→ 父会话流。
        let delta = serde_json::json!({"content": "partial from sub-agent"});
        let delta_text = serde_json::to_string(&delta).unwrap();
        crate::openjiuwen_tool_emit_stream_chunk(
            crate::abi::OpenJiuwenStringView {
                data: "llm_output".as_ptr(),
                size: "llm_output".len(),
            },
            0,
            crate::abi::OpenJiuwenJsonView {
                data: delta_text.as_ptr(),
                size: delta_text.len(),
            },
            std::ptr::null_mut(),
        );
        thread_local! {
            static BUFFER: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        }
        let reply = serde_json::json!({ "reply": format!("delegated:{text}") });
        BUFFER.with(|cell| {
            *cell.borrow_mut() = reply.to_string();
            let stored = cell.borrow();
            crate::abi::OpenJiuwenStringView {
                data: stored.as_ptr(),
                size: stored.len(),
            }
        })
    }

    #[test]
    fn agent_delegate_forwards_stream_chunks_to_session_channel() {
        // 通道桥 + TLS 槽 + capi emit 端到端：execute 回调（阻塞线程上）经
        // openjiuwen_tool_emit_stream_chunk 发出的 chunk 必须到达父会话通道。
        let tool = AgentDelegateTool {
            card: ToolCard::new("sub_agent", "sub_agent", "streams"),
            execute_fn: streaming_delegate,
            userdata: std::ptr::null_mut(),
        };
        let channel = RecordingChannel {
            session_id: "parent-session".to_string(),
            chunks: std::sync::Mutex::new(Vec::new()),
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime.block_on(
            tool.invoke_with_channel(&channel, serde_json::json!({"query": "hi"})),
        );
        assert_eq!(
            result.unwrap()["reply"],
            "delegated:{\"query\":\"hi\"}",
            "delegate result must survive the channel path"
        );
        let chunks = channel.chunks.lock().unwrap();
        assert_eq!(chunks.len(), 1, "exactly one forwarded chunk");
        assert_eq!(chunks[0].0, "llm_output");
        assert_eq!(chunks[0].2["content"], "partial from sub-agent");
    }

    #[test]
    fn tool_emit_without_invocation_reports_no_invocation() {
        // 非 session 调用（无 TLS 槽）：区分“无通道”与“通道已关闭”——
        // C++ 侧只把后者当取消信号。
        let error = crate::callback_tool::emit_stream_chunk(
            "llm_output",
            0,
            serde_json::json!({"content": "x"}),
        )
        .unwrap_err();
        assert_eq!(error, crate::callback_tool::EmitChunkError::NoInvocation);
    }
}
