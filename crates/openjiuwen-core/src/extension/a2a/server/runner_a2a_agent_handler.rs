//! Duplex ReAct agent handler for A2A — mirrors Java
//! `RunnerA2aAgentHandler.stream` + `OpenJiuwenA2aAgentExecutor.processStreaming`.

use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::StreamExt;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;
use tokio::time::{sleep_until, Instant};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::schema::deferred_a2a_handoff_settle as deferred_a2a_settle;
use crate::extension::a2a::agent_registry::get_duplex_react_agent;
use crate::extension::a2a::executor::AGENT_END_SETTLE_GRACE;
use crate::extension::a2a::server::{
    a2a_task_execution_registry, A2AError, A2aAgentHandler, A2aRequestContext, StreamResponse,
    TaskState,
};
use crate::extension::a2a::stream_mapper::{
    artifact_update, artifact_update_with_meta, llm_delta_text, map_controller_chunk, task_state,
};
use crate::extension::a2a::stream_settle::{
    attach_terminal_message, chunk_is_agent_end, complete_responses,
    extract_payload_text, is_terminal_task_response, settle_text_from_accumulated,
    with_deferred_a2a_task_id, A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS,
    A2A_ARTIFACT_STATUS_KEY, SUPERSEDED_HANDOFF_FALLBACK_OUTPUT,
};
use crate::session::session::create_agent_session;
use crate::session::stream::StreamMode;

/// Mirrors Java `RunnerA2aAgentHandler` — the default [`A2aAgentHandler`] that
/// delegates to the duplex registry drive chain (the rust twin of the Java
/// `Runner.runAgentStreaming` delegation).
pub struct RunnerA2aAgentHandler {
    agent_id: String,
    agent_name: String,
    agent_description: String,
}

impl RunnerA2aAgentHandler {
    /// Mirrors Java `RunnerA2aAgentHandler(String agentId)` (name defaults to
    /// the agent id, description to empty).
    pub fn new(agent_id: impl Into<String>) -> Self {
        let agent_id = agent_id.into();
        Self {
            agent_name: agent_id.clone(),
            agent_id,
            agent_description: String::new(),
        }
    }

    /// Mirrors Java `RunnerA2aAgentHandler(agentId, agentName, agentDescription)`
    /// with nulls mapped to `None` (name falls back to the agent id).
    pub fn new_with_card(
        agent_id: impl Into<String>,
        agent_name: Option<String>,
        agent_description: Option<String>,
    ) -> Self {
        let agent_id = agent_id.into();
        let agent_name = agent_name.unwrap_or_else(|| agent_id.clone());
        Self {
            agent_id,
            agent_name,
            agent_description: agent_description.unwrap_or_default(),
        }
    }
}

#[async_trait]
impl A2aAgentHandler for RunnerA2aAgentHandler {
    fn get_agent_name(&self) -> String {
        self.agent_name.clone()
    }

    fn get_agent_description(&self) -> String {
        self.agent_description.clone()
    }

    async fn invoke(&self, inputs: Value, context: &A2aRequestContext) -> Result<Value, BaseError> {
        // Java `Runner.runAgent` (blocking) has no rust twin — drive the same
        // duplex stream to completion and return the terminal text under
        // Java's non-map fallback key.
        let (tx, mut rx) = mpsc::channel(8);
        self.stream(inputs, context, tx).await?;
        let mut terminal = String::new();
        while let Some(Ok(resp)) = rx.recv().await {
            if let StreamResponse::Task(task) = resp {
                if let Some(msg) = task.status.message {
                    for part in msg.parts {
                        if let Some(text) = part.as_text() {
                            terminal.push_str(text);
                        }
                    }
                }
            }
        }
        Ok(json!({ "response": terminal }))
    }

    async fn stream(
        &self,
        inputs: Value,
        context: &A2aRequestContext,
        tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
    ) -> Result<(), BaseError> {
        let Some(arc) = get_duplex_react_agent(&self.agent_id) else {
            return Err(build_error(
                StatusCode::SysOperationError,
                format!("Agent {} not found in duplex registry", self.agent_id),
            ));
        };
        drive_duplex_react_agent(arc, inputs, &self.agent_id, context, tx).await
    }

    fn cancel(&self, task_id: &str) {
        // Java delegates to `A2aTaskExecutionRegistry.global().cancel(taskId)`
        // (taskId → worker-thread interrupt). Rust aborts the registered
        // drive task.
        let _ = a2a_task_execution_registry::cancel(task_id);
    }

    fn has_pending_deferred_handoff(&self, a2a_task_id: &str) -> bool {
        deferred_a2a_settle::has_pending(a2a_task_id)
    }

    async fn await_deferred_handoff(
        &self,
        a2a_task_id: &str,
        timeout: Duration,
    ) -> Option<Value> {
        deferred_a2a_settle::await_result(a2a_task_id, timeout).await
    }

    fn rearm_deferred_handoff(&self, a2a_task_id: &str) {
        // Java `rearmDeferredHandoff` → DeferredA2aHandoffSettle.register; the
        // returned receiver is dropped (`await_result` subscribes fresh).
        let _ = deferred_a2a_settle::register(a2a_task_id);
    }
}

pub(crate) async fn drive_duplex_react_agent(
    arc: std::sync::Arc<
        crate::duplexagent::duplex_react_agent::DuplexReActAgent,
    >,
    inputs: Value,
    agent_id: &str,
    request_ctx: &A2aRequestContext,
    tx: mpsc::Sender<Result<StreamResponse, A2AError>>,
) -> Result<(), BaseError> {
    let task_id = request_ctx.task_id();
    let context_id = request_ctx.session_id();
    if arc.runtime_config().is_llm_streaming() {
        log::info!(
            "RustA2aExecutor: duplex agent {} llm_streaming=true (mid-flight llm_output → artifacts)",
            agent_id
        );
    } else {
        log::warn!(
            "RustA2aExecutor: duplex agent {} llm_streaming=false — answer/POI artifacts will bunch at end",
            agent_id
        );
    }
    let inputs = with_deferred_a2a_task_id(inputs, task_id);
    if inputs
        .get("deviceId")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        log::info!(
            "RustA2aExecutor: duplex agent {} inputs carry deviceId (Context Hub scope)",
            agent_id
        );
    } else {
        log::warn!(
            "RustA2aExecutor: duplex agent {} inputs missing deviceId — Context Hub may fail-closed",
            agent_id
        );
    }
    log::info!(
        "RustA2aExecutor: duplex agent {} bind deferred a2aTaskId={}",
        agent_id,
        task_id
    );
    // Deliberately NO `register` here. Gold `RunnerA2aAgentHandler.handleStream`
    // only does `bindA2aTaskId` + `withDeferredA2aTaskId`; it never opens a settle
    // slot. A pending slot is a *promise* that something will later `complete()`
    // it, and java only makes that promise from the three paths that keep it:
    // `ReactLoop.publishStagingAsBackgroundCompletion` (a U*d really went out),
    // `InFlightLocalToolInterruptRail` (hadPlaceholder == true), and the MCP
    // async-task rails.
    //
    // Registering unconditionally broke `settle_duplex_stream_end`'s
    // `has_pending` guard: when a local tool finished *before* the barge scan
    // (hadPlaceholder == false → `[BARGE-REAL-T]` branch, which by design
    // publishes nothing), java takes `da skip await (no pending slot)` and
    // settles the A2A task immediately, so the POI list reaches SA at once.
    // Rust instead found the phantom slot, entered `da await begin`, and hung
    // the whole 600s timeout before falling back — the interrupted result never
    // made it back to the navi column, never arrived as a background delegation,
    // and its stale SA placeholder kept re-appearing in later
    // `needingPlaceholder` scans as a duplicate navi-agent box.
    let session = create_agent_session(Some(context_id), Some(agent_id));
    let mut stream = arc
        .stream_via_controller(inputs, &session, Some(vec![StreamMode::Output]))
        .await?;

    deferred_a2a_settle::bind_a2a_task_id(Some(task_id.to_string()), async {
        let mut answer = String::new();
        let mut sent_terminal = false;
        let mut agent_end_deadline: Option<Instant> = None;

        loop {
            let next = if let Some(deadline) = agent_end_deadline {
                tokio::select! {
                    biased;
                    chunk = stream.next() => chunk,
                    _ = sleep_until(deadline) => {
                        log::warn!(
                            "RustA2aExecutor: agent {} AGENT_END grace expired without task_completion; settling A2A taskId={}",
                            agent_id,
                            task_id
                        );
                        break;
                    }
                }
            } else {
                stream.next().await
            };

            let chunk = match next {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(e) => return Err(e),
            };

            if chunk.controller_payload.type_ == "llm_output" {
                if let Some(d) = llm_delta_text(&chunk.controller_payload) {
                    answer.push_str(&d);
                }
            }
            if chunk_is_agent_end(&chunk) {
                agent_end_deadline = Some(Instant::now() + AGENT_END_SETTLE_GRACE);
            }

            let mut mapped = map_controller_chunk(&chunk, task_id, context_id);
            // Gold `OpenJiuwenA2aAgentExecutor.processStreaming`: the settling
            // chunk's own `output`/`response` wins, and `accumulatedText` is the
            // fallback. Preferring the accumulator instead let a superseded
            // round's token stream overwrite the real settle body — the SA then
            // merged 「为您找到多个地点，选择第几个呢？…」 spliced with
            // 【da_planned_tools】/【da_tool_done】 noise into one artifact.
            let terminal_text = extract_payload_text(&chunk.controller_payload).or_else(|| {
                if answer.is_empty() {
                    None
                } else {
                    Some(answer.clone())
                }
            });
            attach_terminal_message(&mut mapped, terminal_text.as_deref(), task_id, context_id);
            if mapped.iter().any(is_terminal_task_response) {
                sent_terminal = true;
            }
            for resp in mapped {
                if tx.send(Ok(resp)).await.is_err() {
                    return Ok(()); // receiver dropped
                }
            }
            if sent_terminal {
                break;
            }
        }

        if !sent_terminal {
            settle_duplex_stream_end(&tx, task_id, context_id, &answer).await;
        }
        Ok(())
    })
    .await
}

/// Java `withDeferredA2aTaskId` — stamp A2A task id onto duplex inputs.
/// After duplex stream ends without a terminal Task: await deferred U*d settle
/// (Java `tryCompleteFromDeferredHandoffSettle`), else synthesize COMPLETE
/// (`completeFromNonSettlingStreamEnd`).
///
/// Progress results rearm the pending slot and continue awaiting; only
/// answer/error/interrupted Complete, and input_required opens InputRequired.
pub(crate) async fn settle_duplex_stream_end(
    tx: &mpsc::Sender<Result<StreamResponse, A2AError>>,
    task_id: &str,
    context_id: &str,
    accumulated: &str,
) {
    if !deferred_a2a_settle::has_pending(task_id) {
        log::info!(
            "[DEFERRED-SETTLE] da skip await (no pending slot) taskId={} contextId={}",
            task_id,
            context_id
        );
    } else {
        let timeout =
            Duration::from_secs(deferred_a2a_settle::resolve_deferred_handoff_timeout_seconds());
        log::info!(
            "[DEFERRED-SETTLE] da await begin taskId={} contextId={} timeoutSec={}",
            task_id,
            context_id,
            timeout.as_secs()
        );
        while deferred_a2a_settle::has_pending(task_id) {
            log::info!(
                "[{}] Waiting up to {}s for deferred handoff settle",
                task_id,
                timeout.as_secs()
            );
            let Some(settled) = deferred_a2a_settle::await_result(task_id, timeout).await else {
                log::warn!(
                    "[DEFERRED-SETTLE] da await empty/timeout taskId={} contextId={}",
                    task_id,
                    context_id
                );
                break;
            };
            let result_type = settled.get("result_type").cloned().unwrap_or(Value::Null);
            let text = settled
                .get("output")
                .and_then(|v| v.as_str())
                .or_else(|| settled.get("response").and_then(|v| v.as_str()))
                .unwrap_or("");
            log::info!(
                "[DEFERRED-SETTLE] da await got taskId={} resultType={} outputLen={}",
                task_id,
                result_type,
                text.len()
            );
            if deferred_a2a_settle::is_delegation_progress_type(Some(&result_type)) {
                if !text.trim().is_empty() {
                    // Java `delegationProgressMetadata`: mark mid-flight progress
                    // with `status=7` (+ optional `stage` from `_meta.stage`),
                    // mirroring the DA→SA code the SA relies on.
                    let mut meta = HashMap::from([(
                        A2A_ARTIFACT_STATUS_KEY.to_string(),
                        Value::from(A2A_ARTIFACT_STATUS_DELEGATION_PROGRESS),
                    )]);
                    if let Some(stage) = settled
                        .get("_meta")
                        .and_then(|v| v.get("stage"))
                        .and_then(|v| v.as_str())
                    {
                        meta.insert("stage".to_string(), Value::String(stage.to_string()));
                    }
                    if tx
                        .send(Ok(artifact_update_with_meta(
                            text,
                            task_id,
                            context_id,
                            false,
                            Some(meta),
                        )))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                // Java `rearmDeferredHandoff` → register again and keep awaiting.
                deferred_a2a_settle::register(task_id);
                continue;
            }
            if is_deferred_input_required_type(&result_type) {
                // Mirrors Java `resolveInputRequiredPromptText`: the settle's
                // `_meta.message` wins (the handoff carries the original
                // input_required prompt there), then `output`/`response`,
                // then a generic fallback.
                let prompt = meta_message_of(&settled)
                    .or_else(|| {
                        let t = text.trim();
                        if t.is_empty() {
                            None
                        } else {
                            Some(t.to_string())
                        }
                    })
                    .unwrap_or_else(|| "请补充所需信息后继续".to_string());
                log::info!(
                    "[DEFERRED-SETTLE] da emit requiresInput taskId={} resultType={} promptLen={}",
                    task_id,
                    result_type,
                    prompt.len()
                );
                if !prompt.is_empty() {
                    if tx
                        .send(Ok(artifact_update(&prompt, task_id, context_id, false)))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                let _ = tx
                    .send(Ok(task_state(
                        TaskState::InputRequired,
                        task_id,
                        context_id,
                    )))
                    .await;
                return;
            }
            if !is_settling_complete_type(&result_type) {
                log::info!(
                    "[{}] Deferred handoff settle ignored non-terminal resultType={}",
                    task_id,
                    result_type
                );
                break;
            }
            let settle_body = if text.trim().is_empty() {
                SUPERSEDED_HANDOFF_FALLBACK_OUTPUT
            } else {
                text
            };
            log::info!(
                "[DEFERRED-SETTLE] da emit complete OK taskId={} contextId={} resultType={} outputLen={}",
                task_id,
                context_id,
                result_type,
                settle_body.len()
            );
            // Java `settleCompleteMetadata`: `settled.get("error")` selects the
            // DA→SA code — 8 (answer) vs 9 (error/cancelled). Without this the
            // error payload (deferred_a2a_handoff_settle::fail writes
            // {"error": true, ...}) would surface as a normal completion.
            let is_error = settled.get("error").and_then(|v| v.as_bool()).unwrap_or(false);
            for resp in complete_responses(settle_body, task_id, context_id, is_error) {
                if tx.send(Ok(resp)).await.is_err() {
                    return;
                }
            }
            return;
        }
    }

    let settle_text = settle_text_from_accumulated(accumulated);
    log::warn!(
        "[DEFERRED-SETTLE] da handoff-complete-fallback taskId={} contextId={} bodyLen={}",
        task_id,
        context_id,
        settle_text.len()
    );
    for resp in complete_responses(settle_text, task_id, context_id, false) {
        if tx.send(Ok(resp)).await.is_err() {
            return;
        }
    }
}

/// Mirrors Java `OpenJiuwenA2aAgentExecutor.isSettlingCompleteType`.
pub(crate) fn is_settling_complete_type(result_type: &Value) -> bool {
    result_type
        .as_str()
        .map(|s| {
            let n = s.trim();
            n.eq_ignore_ascii_case("answer")
                || n.eq_ignore_ascii_case("error")
                || n.eq_ignore_ascii_case("interrupted")
        })
        .unwrap_or(false)
}

/// Mirrors Java `OpenJiuwenA2aAgentExecutor.isInputRequiredType` (gated tools
/// included).
pub(crate) fn is_deferred_input_required_type(result_type: &Value) -> bool {
    result_type
        .as_str()
        .map(|s| {
            let n = s.trim();
            n.eq_ignore_ascii_case("input_required") || n.eq_ignore_ascii_case("tool_call_gated")
        })
        .unwrap_or(false)
}

/// Extract the settle payload's `_meta.message` (trimmed, non-blank) — mirrors
/// Java `resolveInputRequiredPromptText`'s `extractSettledMetaMessage`. The
/// deferred handoff carries the original input_required prompt under
/// `_meta.message`; it wins over `output`/`response` when choosing what to
/// present to the user.
fn meta_message_of(settled: &Value) -> Option<String> {
    let message = settled
        .get("_meta")
        .and_then(|v| v.get("message"))
        .and_then(|v| v.as_str())?;
    let trimmed = message.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// `_meta.message` (trimmed, non-blank) is extracted for the input_required
    /// prompt — mirrors Java `resolveInputRequiredPromptText` →
    /// `extractSettledMetaMessage`.
    #[test]
    fn meta_message_of_extracts_settled_meta_message() {
        let settled = serde_json::json!({
            "result_type": "input_required",
            "output": "fallback output",
            "_meta": {"message": "  请补充屏幕序号  "}
        });
        assert_eq!(
            meta_message_of(&settled).as_deref(),
            Some("请补充屏幕序号")
        );
    }

    #[test]
    fn meta_message_of_missing_or_blank_returns_none() {
        // No _meta, no message, or blank message → None (falls through to
        // output/response).
        assert!(meta_message_of(&serde_json::json!({"output": "x"})).is_none());
        assert!(meta_message_of(&serde_json::json!({"_meta": {}})).is_none());
        assert!(meta_message_of(&serde_json::json!({"_meta": {"message": "   "}})).is_none());
        assert!(meta_message_of(&serde_json::json!({"_meta": {"message": 123}})).is_none());
    }

    #[test]
    fn runner_handler_constructor_mirrors_java_defaults() {
        let h = RunnerA2aAgentHandler::new("navi");
        assert_eq!(h.get_agent_name(), "navi");
        assert_eq!(h.get_agent_description(), "");

        let h2 = RunnerA2aAgentHandler::new_with_card(
            "navi",
            Some("NaviAgent".to_string()),
            Some("desc".to_string()),
        );
        assert_eq!(h2.get_agent_name(), "NaviAgent");
        assert_eq!(h2.get_agent_description(), "desc");

        // Java null name/description → name falls back to the agent id.
        let h3 = RunnerA2aAgentHandler::new_with_card("navi", None, None);
        assert_eq!(h3.get_agent_name(), "navi");
        assert_eq!(h3.get_agent_description(), "");
    }

    #[tokio::test]
    async fn runner_handler_stream_errors_when_agent_not_registered() {
        let handler = RunnerA2aAgentHandler::new("no-such-agent");
        let (tx, _rx) = mpsc::channel(1);
        let ctx = A2aRequestContext::builder().task_id("t").session_id("c").build();
        let err = handler
            .stream(serde_json::json!({"query": "hi"}), &ctx, tx)
            .await
            .unwrap_err();
        assert!(
            err.message().contains("not found in duplex registry"),
            "got: {}",
            err.message()
        );
    }

    #[tokio::test]
    async fn runner_handler_invoke_errors_when_agent_not_registered() {
        let handler = RunnerA2aAgentHandler::new("no-such-agent");
        let ctx = A2aRequestContext::builder().task_id("t").session_id("c").build();
        let err = handler
            .invoke(serde_json::json!({"query": "hi"}), &ctx)
            .await
            .unwrap_err();
        assert!(
            err.message().contains("not found in duplex registry"),
            "got: {}",
            err.message()
        );
    }

    #[tokio::test]
    async fn runner_handler_deferred_handoff_trio_mirrors_java() {
        let handler = RunnerA2aAgentHandler::new("navi");
        let id = "handler-deferred-test";
        assert!(!handler.has_pending_deferred_handoff(id));

        let _rx = deferred_a2a_settle::register(id);
        assert!(handler.has_pending_deferred_handoff(id));

        // rearm keeps the slot alive (Java rearmDeferredHandoff → register).
        handler.rearm_deferred_handoff(id);
        assert!(handler.has_pending_deferred_handoff(id));

        deferred_a2a_settle::complete(id, Some(serde_json::json!({"output": "poi"})));
        let settled = handler
            .await_deferred_handoff(id, Duration::from_secs(1))
            .await;
        assert_eq!(
            settled
                .as_ref()
                .and_then(|v| v.get("output"))
                .and_then(|v| v.as_str()),
            Some("poi")
        );
        deferred_a2a_settle::clear_all();
    }
}
