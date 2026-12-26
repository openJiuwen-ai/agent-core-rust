//! Rust A2A server executor (Stage B-1): bridges a2a-server-lf's `AgentExecutor`
//! trait to the Rust agent registries (controller, react, then BaseAgent), replacing the
//! Java `OpenJiuwenA2aAgentExecutor` + SDK server transport when the server is
//! started via `nativeServe`.
//!
//! `execute` spawns a background task on the tokio runtime that drives the
//! resolved Rust agent and feeds mapped `StreamResponse`s through an mpsc
//! channel. This avoids `block_on`-from-within-runtime panics (execute is
//! invoked from inside the axum handler, i.e. already on the runtime) and lets
//! the LF server pull events as a `BoxStream`.
//!
//! Settling rules mirror the Java `OpenJiuwenA2aAgentExecutor`:
//! - controller `task_interaction`  -> `ArtifactUpdate` + `Task(InputRequired)`
//! - controller `task_completion`   -> `ArtifactUpdate` + `Task(Completed)`
//! - controller `task_failed`       -> `Task(Failed)`
//! - controller `processing` / `all_tasks_processed` -> non-terminal `ArtifactUpdate`
//! - react terminal `answer` (`type_="answer"`) -> `ArtifactUpdate` + `Task(Completed)`
//! - react `result_type=input_required` -> `ArtifactUpdate` + `Task(InputRequired)`
//! - react `result_type=delegation_progress` -> non-terminal `ArtifactUpdate` only
//! - react `llm_output`/`llm_reasoning` -> non-terminal `ArtifactUpdate` (token deltas)
//! - react `error`                  -> `Task(Failed)`

#[cfg(test)]
use std::collections::HashMap;

use futures::stream::{self, BoxStream, StreamExt};
use serde_json::{Map, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::a2a::common::{a2a_json_trace_log, a2a_timing_log};
use crate::a2a::server::{
    a2a_task_execution_registry, server_message_convert_util, A2AError, A2aRequestContext,
    AgentExecutor, ExecutorContext, StreamResponse, Task, TaskState, TaskStatus,
};
use crate::a2a::stream_mapper::{
    artifact_update_with_meta, map_controller_chunk, map_react_schema, status_update, task_state,
};
use crate::a2a::stream_settle::{attach_terminal_message, is_terminal_task_response};
use crate::agents::{
    agent_registry::{self, RegisteredAgent},
    BaseAgent,
};
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::controller::schema::event::InputEvent;
use crate::session::session::create_agent_session;

/// A2A server executor backed by a Rust agent in the registry.
///
/// 依次查找 Controller、ReAct 专用实例和统一注册的 BaseAgent 工厂。
pub struct RustA2aExecutor {
    pub agent_id: String,
}

impl RustA2aExecutor {
    /// 绑定要提供服务的智能体 ID。每次请求开始时解析最新的注册项。
    pub fn new(agent_id: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
        }
    }
}

impl AgentExecutor for RustA2aExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        // Per-request context — mirrors Java OpenJiuwenA2aAgentExecutor.buildRequestContext:
        // consolidates task id / session id (message contextId) / metadata / http headers
        // (flattened service_params) for the driver chain.
        let request_ctx = A2aRequestContext::from_executor_context(&ctx);
        let task_id: String = request_ctx.task_id().to_string();
        let context_id: String = request_ctx.session_id().to_string();
        // Guard against library-internal executor callers (sdk server tests) that
        // never touch a real session/context — mirror Java OpenJiuwenA2aAgentExecutor
        // only when a request message is actually present.
        let message = ctx.message.clone();
        let message_id = message
            .as_ref()
            .map(|m| m.message_id.clone())
            .unwrap_or_default();

        // Mirror Java OpenJiuwenA2aAgentExecutor → ServerMessageConvertUtil.messageToInputs:
        // full metadata (incl. deviceId) must reach the DA session / CmsFactScope.
        let inputs = message
            .as_ref()
            .map(|m| server_message_convert_util::message_to_inputs(m, &task_id, &context_id))
            .unwrap_or_else(|| Value::Object(Map::new()));

        // DA view of SA→DA: assembled message + inputs — mirrors Java executor
        // logAssembledSaToDa (A2A-MSG prefix consumed by the HTML A2A tab).
        if let Some(msg) = message.as_ref() {
            if let Some(wire) = server_message_convert_util::message_to_wire_map_with_fallback(
                msg,
                &task_id,
                &context_id,
            ) {
                a2a_json_trace_log::log_assembled_sa_to_da(
                    Some(&task_id),
                    Some(&context_id),
                    Some(&wire),
                    inputs.as_object(),
                );
            }
        }
        // Timing span for the executor surface — mirrors Java `serverSpan(taskId)`
        // + executor_start / executor_complete marks.
        let mut timing = a2a_timing_log::server_span(&task_id);
        let executor_started = inputs.as_object().map(|o| !o.is_empty()).unwrap_or(false);
        if executor_started {
            timing.mark_with(
                "executor_start",
                &a2a_timing_log::message_correlation(
                    Some(&task_id),
                    Some(&context_id),
                    if message_id.trim().is_empty() {
                        None
                    } else {
                        Some(&message_id)
                    },
                ),
            );
        }

        let agent_id = self.agent_id.clone();

        let (tx, rx) = mpsc::channel::<Result<StreamResponse, A2AError>>(64);
        // Emit Working as StatusUpdate so SA first_event matches the Java
        // emitter.startWork() shape (eventKind=status_update), not bare Task.
        let _ = tx.try_send(Ok(status_update(TaskState::Working, &task_id, &context_id)));
        // Mirror Java A2aTaskExecutionRegistry: taskId → worker, so `cancel`
        // can abort the drive (Java interrupts the worker thread).
        let worker_agent_id = agent_id.clone();
        let worker = RegisteredDrive::start(agent_id, inputs, request_ctx, tx.clone());
        let worker_task_id = task_id.clone();
        tokio::spawn(async move {
            let drive_result = worker.join().await;
            if matches!(&drive_result, Ok(Err(_)))
                || matches!(&drive_result, Err(e) if !e.is_cancelled())
            {
                let _ = tx
                    .send(Ok(task_state(TaskState::Failed, &task_id, &context_id)))
                    .await;
            }
            match drive_result {
                Err(join_err) if join_err.is_cancelled() => {
                    // Worker aborted by A2aTaskExecutionRegistry.cancel.
                    log::info!("RustA2aExecutor: taskId={} drive aborted", worker_task_id);
                }
                Err(join_err) => {
                    log::error!(
                        "RustA2aExecutor: agent {} drive join failed: {}",
                        worker_agent_id,
                        join_err
                    );
                    if executor_started {
                        timing.mark("executor_failed");
                    }
                }
                Ok(Err(e)) => {
                    log::error!(
                        "RustA2aExecutor: agent {} drive failed: {}",
                        worker_agent_id,
                        e.message()
                    );
                    if executor_started {
                        timing.mark("executor_failed");
                    }
                }
                Ok(Ok(())) => {
                    if executor_started {
                        timing.complete("executor_complete");
                    }
                }
            }
        });
        Box::pin(ReceiverStream::new(rx))
    }

    fn cancel(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        // Mirror Java A2aAgentHandler.cancel → A2aTaskExecutionRegistry.cancel:
        // abort the in-flight worker (Java interrupts its thread), then report
        // the task as Canceled.
        a2a_task_execution_registry::cancel(&ctx.task_id);
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Canceled,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(stream::once(async move { Ok(StreamResponse::Task(task)) }))
    }
}

/// HTTP 执行器和进程内处理器按任务 ID 取消。调用方提前退出也要释放对应的流和注册项。
pub(super) struct RegisteredDrive {
    task_id: String,
    registration: Option<std::sync::Arc<a2a_task_execution_registry::RegisteredExecution>>,
    worker: tokio::task::JoinHandle<Result<(), BaseError>>,
}

impl RegisteredDrive {
    pub(super) fn start(
        agent_id: String,
        inputs: Value,
        request: A2aRequestContext,
        tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
    ) -> Self {
        let task_id = request.task_id().to_owned();
        let worker =
            tokio::spawn(async move { drive_agent(&agent_id, inputs, &request, tx).await });
        let registration = a2a_task_execution_registry::register(&task_id, worker.abort_handle());
        Self {
            task_id,
            registration,
            worker,
        }
    }

    pub(super) async fn join(mut self) -> Result<Result<(), BaseError>, tokio::task::JoinError> {
        (&mut self.worker).await
    }
}

impl Drop for RegisteredDrive {
    fn drop(&mut self) {
        self.worker.abort();
        if let Some(registration) = &self.registration {
            a2a_task_execution_registry::unregister(&self.task_id, registration);
        }
    }
}

async fn drive_agent(
    agent_id: &str,
    inputs: Value,
    request_ctx: &A2aRequestContext,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) -> Result<(), BaseError> {
    let task_id = request_ctx.task_id();
    let context_id = request_ctx.session_id();
    let query = inputs
        .get("query")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let agent = agent_registry::resolve(agent_id).await;
    if let Some(RegisteredAgent::Controller(arc)) = agent {
        let agent = arc.lock().await;
        let session = create_agent_session(None, Some(agent_id));
        let input_event = if query.is_empty() {
            InputEvent::from_json(serde_json::Value::Object(serde_json::Map::new()))
        } else {
            InputEvent::from_text(&query)
        };
        let (chunks, _session) = agent.controller().stream(input_event, session).await?;
        for chunk in chunks {
            for resp in map_controller_chunk(&chunk, task_id, context_id) {
                if tx.send(Ok(resp)).await.is_err() {
                    return Ok(()); // receiver dropped (client cancelled / stream ended)
                }
            }
        }
        return Ok(());
    }

    // React-agent registry (token streaming; no input-required).
    if let Some(RegisteredAgent::ReAct(arc)) = agent {
        let mut session = create_agent_session(None, Some(agent_id));
        let rx = session.take_stream_rx().unwrap_or_else(|| {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });
        let q = query;
        let arc_clone = arc.clone();
        let agent_task = tokio::spawn(async move {
            let mut agent = arc_clone.lock().await;
            let _ = agent.react_loop_stream(&mut session, &q).await;
        });
        let mut s = ReceiverStream::new(rx);
        // Accumulated llm_output deltas. The react loop's streamed answer
        // omits `output` (core `streaming_completion_payload`: no duplicate
        // replay), so the terminal artifact would carry no text — and the
        // caller's merge resolves the envelope to the LAST token delta,
        // truncating the answer to a fragment. Emit the accumulated text as
        // a full-text terminal artifact before the Completed state goes out.
        let mut delta_text = String::new();
        while let Some(schema) = s.next().await {
            if schema.type_ == "llm_output" {
                if let Some(t) = schema.payload.get("content").and_then(Value::as_str) {
                    delta_text.push_str(t);
                }
            }
            if schema.type_ == "answer"
                && !schema
                    .payload
                    .get("output")
                    .and_then(Value::as_str)
                    .map(|t| !t.trim().is_empty())
                    .unwrap_or(false)
                && !delta_text.trim().is_empty()
            {
                let full = artifact_update_with_meta(&delta_text, task_id, context_id, true, None);
                if tx.send(Ok(full)).await.is_err() {
                    break;
                }
            }
            for resp in map_react_schema(&schema, task_id, context_id) {
                if tx.send(Ok(resp)).await.is_err() {
                    break;
                }
            }
        }
        let _ = agent_task.await;
        return Ok(());
    }

    if let Some(RegisteredAgent::Base(agent)) = agent {
        return drive_base_agent(agent, inputs, request_ctx, tx).await;
    }

    Err(build_error(
        StatusCode::SysOperationError,
        format!("Agent {} not found in any registry", agent_id),
    ))
}

async fn drive_base_agent(
    agent: Box<dyn BaseAgent>,
    inputs: Value,
    request: &A2aRequestContext,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) -> Result<(), BaseError> {
    let task_id = request.task_id();
    let context_id = request.session_id();
    let session_id = [context_id, task_id]
        .into_iter()
        .find(|id| !id.trim().is_empty());
    let session = create_agent_session(session_id, Some(agent.card().id()));
    let mut stream = agent.stream(inputs, Some(session));
    let mut deltas = String::new();
    loop {
        // 接收端断开时立即丢弃本轮的流，不能等到下一个模型输出才取消。
        let next = tokio::select! {
            biased;
            _ = tx.closed() => return Ok(()),
            next = stream.next() => next,
        };
        let Some(mut schema) = next else {
            let _ = tx
                .send(Ok(task_state(TaskState::Failed, task_id, context_id)))
                .await;
            return Ok(());
        };
        if schema.type_ == "llm_output" {
            if let Some(text) = schema.payload.get("content").and_then(Value::as_str) {
                deltas.push_str(text);
            }
        }
        let mut responses = match schema.type_.as_str() {
            "cancelled" => vec![task_state(TaskState::Canceled, task_id, context_id)],
            "answer" => {
                if !deltas.is_empty()
                    && schema
                        .payload
                        .get("output")
                        .and_then(Value::as_str)
                        .is_none_or(str::is_empty)
                {
                    schema.payload["output"] = Value::String(deltas.clone());
                }
                let mut mapped = map_react_schema(&schema, task_id, context_id);
                // 最后一帧提供完整答案。覆盖已发送的增量，避免客户端重复拼接。
                if !deltas.is_empty() {
                    for response in &mut mapped {
                        if let StreamResponse::ArtifactUpdate(event) = response {
                            event.append = Some(false);
                        }
                    }
                }
                mapped
            }
            _ => map_react_schema(&schema, task_id, context_id),
        };
        let terminal = responses.iter().any(is_terminal_task_response);
        if terminal {
            let text = schema.payload.get("output").and_then(Value::as_str);
            attach_terminal_message(&mut responses, text, task_id, context_id);
        }
        for response in responses {
            if tx.send(Ok(response)).await.is_err() {
                return Ok(());
            }
        }
        if terminal {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::a2a::server::{Message, Part, Role};
    #[test]
    fn message_to_agent_inputs_copies_metadata_device_id() {
        let mut meta = HashMap::new();
        meta.insert("deviceId".to_string(), serde_json::json!("demo-device-001"));
        meta.insert("query".to_string(), serde_json::json!("导航去陆家嘴"));
        let mut message = Message::new(Role::User, vec![Part::text("导航去陆家嘴")]);
        message.context_id = Some("ctx-1".to_string());
        message.task_id = Some("task-1".to_string());
        message.metadata = Some(meta);

        let inputs = server_message_convert_util::message_to_inputs(
            &message,
            "task-fallback",
            "ctx-fallback",
        );
        assert_eq!(
            inputs.get("deviceId").and_then(|v| v.as_str()),
            Some("demo-device-001")
        );
        assert_eq!(
            inputs.get("query").and_then(|v| v.as_str()),
            Some("导航去陆家嘴")
        );
        assert_eq!(
            inputs.get("conversation_id").and_then(|v| v.as_str()),
            Some("ctx-1")
        );
    }
}
