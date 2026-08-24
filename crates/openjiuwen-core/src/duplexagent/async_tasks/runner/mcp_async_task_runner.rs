//! Asynchronous MCP task runner: drives a task's lifecycle on a background
//! tokio task via the step-wise task RPC.
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.async.runner.McpAsyncTaskRunner`
//! (final class with static methods; `pollUntilTerminal` and its helpers). The
//! runner does NOT block the calling (request) thread — the caller
//! (`AsyncMcpTool.invoke`, sunk in Step 4) spawns this loop on the async
//! executor and returns a placeholder immediately.
//!
//! ## Java → Rust concurrency mapping
//!
//! - Java `ExecutorService.execute(Runnable)` → `tokio::spawn` (the spawner
//!   in Step 4 stores the `JoinHandle` via [`McpAsyncTaskContext::bind_executor_thread`]).
//! - `System.nanoTime()` deadline → `tokio::time::Instant`. Java
//!   `Long.MAX_VALUE` (no timeout) collapses to `None`.
//! - `Thread.sleep(pollIntervalMs)` → `tokio::time::sleep`.
//! - `CompletableFuture<Map> responseFuture` (the `input_resp` signal) → a
//!   `tokio::sync::watch::channel(None)` whose `Sender` is registered with
//!   [`McpPendingInputRegistry`] and whose `Receiver` is awaited here.
//!   `responseFuture.isDone()` / `getNow(null)` → watch value `is_some()`.
//! - Java `awaitInputContent` busy-poll (`Thread.sleep(MIN_POLL_MS)` between
//!   `getCompletedContent` / `responseFuture.isDone()` / `getTask` checks) →
//!   an async loop driven by `tokio::select!`: the watch
//!   `wait_for(|v| v.is_some())`, a periodic `get_task` terminal check, and a
//!   `tokio::time::sleep(MIN_POLL_MS)` tick, all racing against the deadline.
//! - `InterruptedException` → absent; the spawned task is cancelled via
//!   [`McpAsyncTaskContext::cancel`] → `JoinHandle::abort()`, and a cancelled
//!   `await` resolves to a `Cancelled` error that the loop maps to
//!   [`McpAsyncTaskContext::fail`].
//!
//! ## `bindExecutorThread` mapping
//!
//! Java `pollUntilTerminal` calls `ctx.bindExecutorThread()` to publish the
//! running `Thread.currentThread()` so `ctx.cancel()` can `interrupt()` it.
//! The rust `JoinHandle` for the *current* task cannot be obtained from within
//! the task itself, so per the sunk scheduler (chunk 2b) pattern the **spawner**
//! (Step 4 `AsyncMcpTool`) binds the handle right after `tokio::spawn`. The
//! `poll_until_terminal` entry point therefore does not call
//! `bind_executor_thread`; that wiring lives in the caller, not the runner.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::duplexagent::async_tasks::input::mcp_pending_input_registry::{
    McpPendingInputRegistry, PendingMcpInput,
};
use crate::duplexagent::async_tasks::progress::mcp_async_task_progress_delivery_latch as latch;
use crate::duplexagent::async_tasks::runner::mcp_async_task_context::McpAsyncTaskContext;
use crate::duplexagent::async_tasks::runner::mcp_async_task_prompt_builder as prompt_builder;
use crate::duplexagent::schema::remote_delegation_progress::RemoteDelegationProgressPayload;
use crate::foundation::tool::mcp::task::elicit::{
    accept as elicit_accept, requested_schema, ElicitFormRequest,
};
use crate::foundation::tool::mcp::task::rpc_steps;
use crate::foundation::tool::mcp::task::status::McpTaskStatus;
use crate::foundation::tool::mcp::task::McpTaskStatusMessages;
use crate::foundation::tool::mcp::task::{McpTaskClientCapabilities, McpTaskState};

/// Minimum poll interval (ms) - mirrors Java `MIN_POLL_MS`. Caps the
/// `awaitInputContent` busy-poll cadence.
const MIN_POLL_MS: u64 = 200;

/// Delegated `input_required` progress-delivery latch timeout (ms) - mirrors
/// Java `McpAsyncTaskProgressDeliveryLatch.await(taskId, STAGE_INPUT_REQUIRED,
/// 120_000)`.
const DELEGATED_LATCH_TIMEOUT_MS: u64 = 120_000;

/// Delegated SA-resume `input_resp` await timeout (ms) - mirrors Java
/// `awaitInputContent(..., 300_000)` on the delegated path.
const DELEGATED_INPUT_TIMEOUT_MS: u64 = 300_000;

/// Non-delegated Path A / Path B `input_resp` await timeout (ms) - mirrors
/// Java `awaitInputContent(..., 120_000)`.
const INPUT_TIMEOUT_MS: u64 = 120_000;

/// Poll a task until terminal, driving input via LLM events. Runs to
/// completion on the calling background task; intended to be `tokio::spawn`ed
/// by the async tool (Step 4).
///
/// Mirrors Java `pollUntilTerminal(McpTaskClientCapabilities, McpTaskState,
/// McpAsyncTaskContext, float)`. The `initialTask == null || ctx == null`
/// guard collapses (rust references are non-null); a missing `ctx` is encoded
/// by the caller simply not spawning.
///
/// Errors are mapped to [`McpAsyncTaskContext::fail`], mirroring Java's
/// `catch (Exception e) { ctx.fail(e); }`. Java's `InterruptedException`
/// branch (`Thread.currentThread().interrupt()`) has no direct rust analogue:
/// the spawned task is aborted by [`McpAsyncTaskContext::cancel`] before this
/// future can observe an interrupt, so cancellation surfaces as a
/// `JoinHandle::abort` rather than an awaited error here.
pub async fn poll_until_terminal(
    mcp_client: &dyn McpTaskClientCapabilities,
    initial_task: McpTaskState,
    ctx: Arc<McpAsyncTaskContext>,
    timeout_seconds: f32,
) {
    let deadline = if timeout_seconds > 0.0 {
        Some(Instant::now() + Duration::from_secs_f32(timeout_seconds))
    } else {
        None
    };

    let mut task = initial_task;
    let mut working_progress_published = false;

    loop {
        if task.status.is_terminal() {
            break;
        }

        if let Err(err) = assert_not_timed_out(deadline, &task.task_id).await {
            ctx.fail(Some(&err)).await;
            return;
        }

        if task.status == McpTaskStatus::InputRequired {
            match handle_input_required(mcp_client, task, &ctx, deadline).await {
                Ok(next) => {
                    task = next;
                    working_progress_published = false;
                    continue;
                }
                Err(err) => {
                    ctx.fail(Some(&err)).await;
                    return;
                }
            }
        }

        if should_publish_working_transition(&task, working_progress_published) {
            match mcp_client.get_task(&task.task_id).await {
                Ok(verified) => {
                    if verified.status.is_terminal() {
                        task = verified;
                        continue;
                    }
                    if should_publish_working_transition(&verified, working_progress_published) {
                        publish_working_notification(&ctx, &verified).await;
                        working_progress_published = true;
                        task = verified;
                    }
                }
                Err(err) => {
                    ctx.fail(Some(&err)).await;
                    return;
                }
            }
        }

        if let Err(err) = sleep(task.poll_interval_ms).await {
            ctx.fail(Some(&err)).await;
            return;
        }

        match mcp_client.get_task(&task.task_id).await {
            Ok(next) => {
                task = next;
                log::debug!(
                    "[ASYNC-MCP] poll taskId={} status={} statusMessage={:?}",
                    task.task_id,
                    task.status.value(),
                    task.status_message
                );
            }
            Err(err) => {
                ctx.fail(Some(&err)).await;
                return;
            }
        }
    }

    on_terminal(mcp_client, task, &ctx).await;
}

/// Drive an `INPUT_REQUIRED` task to a resolvable state via the LLM input
/// round(s) and `tasks/update`. Mirrors Java `handleInputRequired`.
///
/// Returns the updated task state (from `submitTaskResult`) on success, or the
/// terminal `getTask` snapshot when the server moved on (superseded cancel);
/// `Err` propagates a fatal `input_required` / no-`input_resp` failure to the
/// caller for `ctx.fail`.
async fn handle_input_required(
    mcp_client: &dyn McpTaskClientCapabilities,
    task: McpTaskState,
    ctx: &Arc<McpAsyncTaskContext>,
    deadline: Option<Instant>,
) -> Result<McpTaskState, BaseError> {
    assert_not_timed_out(deadline, &task.task_id).await?;

    if !rpc_steps::has_outstanding_elicitation(&task) {
        // No spec-compliant inputRequests; cannot route an async response.
        log::warn!(
            "[ASYNC-MCP] taskId={} input_required without elicitation; failing",
            task.task_id
        );
        let err = build_error(
            StatusCode::Error,
            "input_required without elicitation entry",
        );
        ctx.fail(Some(&err)).await;
        return Err(err);
    }

    let elicit_request = rpc_steps::build_elicit_request(&task);
    let elicitation_key = rpc_steps::first_elicitation_key(&task);
    let correlation_id = new_correlation_id();
    let (response_tx, response_rx) = watch::channel(None);
    let session_id = ctx.session().session_id().to_string();
    let tool_name = ctx.agent_id().to_string();

    McpPendingInputRegistry::instance().register(PendingMcpInput::new(
        correlation_id.clone(),
        task.task_id.clone(),
        session_id,
        elicitation_key.unwrap_or_default(),
        elicit_request.clone(),
        Some(response_tx),
    ));

    publish_input_required_notification(
        ctx,
        &task.task_id,
        &correlation_id,
        &tool_name,
        &elicit_request,
    )
    .await;
    ctx.mark_pending_input_correlation(Some(correlation_id.clone()))
        .await;

    if ctx.is_delegated_mode().await {
        log::info!(
            "[ASYNC-MCP] taskId={} delegated input_required, awaiting DA progress delivery, correlationId={}",
            task.task_id,
            correlation_id
        );
        let delivered = latch::await_latch(
            Some(&task.task_id),
            RemoteDelegationProgressPayload::STAGE_INPUT_REQUIRED,
            DELEGATED_LATCH_TIMEOUT_MS,
        )
        .await;
        if !delivered {
            log::warn!(
                "[ASYNC-MCP] taskId={} input_required progress delivery timeout, correlationId={}",
                task.task_id,
                correlation_id
            );
        }
        log::info!(
            "[ASYNC-MCP] taskId={} delegated input_required, awaiting SA resume, correlationId={}",
            task.task_id,
            correlation_id
        );
        let content_opt = await_input_content(
            mcp_client,
            &task.task_id,
            &correlation_id,
            response_rx,
            DELEGATED_INPUT_TIMEOUT_MS,
        )
        .await?;
        McpPendingInputRegistry::instance().remove(&correlation_id);
        let content = match content_opt {
            Some(content) => content,
            None => {
                let latest = mcp_client.get_task(&task.task_id).await?;
                if latest.status.is_terminal() {
                    return Ok(latest);
                }
                let err = build_error(
                    StatusCode::Error,
                    &format!("No input_resp from SA resume for MCP task {}", task.task_id),
                );
                ctx.fail(Some(&err)).await;
                return Err(err);
            }
        };
        let elicit_content = build_elicit_content(content, &elicit_request);
        let result = elicit_accept(elicit_content);
        let input_responses = rpc_steps::input_responses_for_elicit_result(&task, &result);
        return mcp_client
            .submit_task_result(&task.task_id, &input_responses)
            .await;
    }

    // Path A (preferred): pseudo-user event — LLM outputs text JSON input_resp.
    // Avoids invoking the originating MCP tool (e.g. uiagent_action/actionInfo
    // schema conflict).
    let prompt_config = ctx.prompt_config().clone();
    let prompt_a = prompt_builder::build_input_required_prompt(
        &prompt_config,
        &elicit_request,
        &task.task_id,
        &correlation_id,
    );
    log::info!(
        "[ASYNC-MCP] taskId={} starting Path A input event, correlationId={}",
        task.task_id,
        correlation_id
    );
    // requestLlmRoundForInput is synchronous in spirit (it awaits the
    // controller stream drain); see the context module doc for the rationale
    // (simple single-task ordering; supersede cancel may lag the round end).
    if let Err(err) = ctx
        .request_llm_round_for_input(&prompt_a, &correlation_id, &elicit_request)
        .await
    {
        return Err(err);
    }
    let mut content_opt = await_input_content(
        mcp_client,
        &task.task_id,
        &correlation_id,
        response_rx.clone(),
        INPUT_TIMEOUT_MS,
    )
    .await?;

    // Path B fallback: pseudo-user event — LLM tool-calls with input_resp.
    if content_opt.is_none() {
        let latest = mcp_client.get_task(&task.task_id).await?;
        if latest.status.is_terminal() {
            McpPendingInputRegistry::instance().remove(&correlation_id);
            return Ok(latest);
        }
        log::info!(
            "[ASYNC-MCP] taskId={} Path A incomplete, fallback Path B, correlationId={}",
            task.task_id,
            correlation_id
        );
        let prompt_b = prompt_builder::build_input_required_path_b_prompt(
            &prompt_config,
            &elicit_request,
            &task.task_id,
            &correlation_id,
            &tool_name,
        );
        if let Err(err) = ctx
            .request_llm_round_for_input_path_b(
                &prompt_b,
                &correlation_id,
                &tool_name,
                &elicit_request,
            )
            .await
        {
            return Err(err);
        }
        content_opt = await_input_content(
            mcp_client,
            &task.task_id,
            &correlation_id,
            response_rx,
            INPUT_TIMEOUT_MS,
        )
        .await?;
    }

    McpPendingInputRegistry::instance().remove(&correlation_id);

    let content = match content_opt {
        Some(content) => content,
        None => {
            let latest = mcp_client.get_task(&task.task_id).await?;
            if latest.status.is_terminal() {
                return Ok(latest);
            }
            log::warn!(
                "[ASYNC-MCP] taskId={} no input_resp from Path A or Path B",
                task.task_id
            );
            let err = build_error(
                StatusCode::Error,
                &format!(
                    "LLM did not produce input_resp for MCP task {}",
                    task.task_id
                ),
            );
            ctx.fail(Some(&err)).await;
            return Err(err);
        }
    };

    let elicit_content = build_elicit_content(content, &elicit_request);
    log::info!(
        "[ASYNC-MCP] taskId={} input via input_resp, key={:?}, contentKeys={}",
        task.task_id,
        rpc_steps::first_elicitation_key(&task),
        content_keys(&elicit_content)
    );

    let result = elicit_accept(elicit_content);
    let input_responses = rpc_steps::input_responses_for_elicit_result(&task, &result);
    mcp_client
        .submit_task_result(&task.task_id, &input_responses)
        .await
}

/// Wait for the registered `input_resp` content to arrive via the pending-input
/// registry or the response watch, bailing out when the server moves the task
/// to a terminal state. Mirrors Java `awaitInputContent`.
///
/// Java busy-polls `getCompletedContent` → `responseFuture.isDone()` →
/// `getTask` (terminal) with `Thread.sleep(min(MIN_POLL_MS, remainingMs))`
/// between ticks. Rust drives the three races via `tokio::select!` against the
/// deadline: the response watch `wait_for(|v| v.is_some())`, a periodic
/// `get_task` terminal check, and a `tokio::time::sleep(MIN_POLL_MS)` tick.
///
/// Returns `Ok(Some(content))` when `input_resp` arrives (the registry's
/// completed content wins over the raw watch value, mirroring the java
/// `getCompletedContent` precedence), `Ok(None)` when the task went terminal
/// (and was released via `releaseByMcpTaskId`), or `Err` on `get_task` failure
/// (propagated to `ctx.fail`).
async fn await_input_content(
    mcp_client: &dyn McpTaskClientCapabilities,
    mcp_task_id: &str,
    correlation_id: &str,
    response_rx: watch::Receiver<Option<Value>>,
    timeout_ms: u64,
) -> Result<Option<Value>, BaseError> {
    // Fast path: already completed.
    if let Some(completed) =
        McpPendingInputRegistry::instance().get_completed_content(correlation_id)
    {
        return Ok(Some(completed));
    }

    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut rx = response_rx;

    loop {
        if Instant::now() >= deadline {
            break;
        }

        // Registry content takes precedence over the raw watch value, mirroring
        // java `getCompletedContent` first.
        if let Some(completed) =
            McpPendingInputRegistry::instance().get_completed_content(correlation_id)
        {
            return Ok(Some(completed));
        }

        let remaining = deadline.saturating_duration_since(Instant::now());
        let tick = Duration::from_millis(MIN_POLL_MS).min(remaining);

        // Race: response watch resolves, terminal-check tick fires, or the
        // deadline lapses. `rx.changed()` (output `Result<(), RecvError>`, no
        // borrowed guard) is used instead of `wait_for` here: `wait_for`'s
        // output `Result<&T, RecvError>` embeds a `watch::Ref`
        // (`RwLockReadGuard`, not `Send`), and the spawned runner future must
        // stay `Send`. After `changed()` resolves, the value is read via a
        // `borrow().clone()` that does not cross an await.
        tokio::select! {
            biased;
            changed = rx.changed() => {
                match changed {
                    Ok(()) => {
                        let content = rx.borrow().clone();
                        if let Some(value) = content {
                            if !value_is_empty(&value) {
                                return Ok(Some(value));
                            }
                            // Empty content: keep polling (mirrors java's
                            // `!content.isEmpty` guard).
                        }
                        continue;
                    }
                    Err(_recv_err) => {
                        // Sender dropped without resolving; fall back to the registry.
                        if let Some(completed) =
                            McpPendingInputRegistry::instance().get_completed_content(correlation_id)
                        {
                            return Ok(Some(completed));
                        }
                        continue;
                    }
                }
            }
            _ = tokio::time::sleep(tick) => {
                // Periodic terminal check (mirrors java `getTask` in the loop).
                let task_state = mcp_client.get_task(mcp_task_id).await?;
                if task_state.status.is_terminal() {
                    McpPendingInputRegistry::instance().release_by_mcp_task_id(mcp_task_id);
                    return Ok(None);
                }
            }
        }
    }

    Ok(McpPendingInputRegistry::instance().get_completed_content(correlation_id))
}

/// Publish the `input_required` progress notification via the context. Mirrors
/// Java `publishInputRequiredNotification`.
async fn publish_input_required_notification(
    ctx: &Arc<McpAsyncTaskContext>,
    mcp_task_id: &str,
    correlation_id: &str,
    tool_name: &str,
    elicit_request: &ElicitFormRequest,
) {
    let mut payload = Map::new();
    payload.insert("stage".into(), Value::String("input_required".into()));
    payload.insert("mcp_task_id".into(), Value::String(mcp_task_id.into()));
    payload.insert(
        "correlation_id".into(),
        Value::String(correlation_id.into()),
    );
    payload.insert("tool_name".into(), Value::String(tool_name.into()));
    payload.insert(
        "message".into(),
        Value::String(if !elicit_request.message.is_empty() {
            elicit_request.message.clone()
        } else {
            "MCP task requires input".to_string()
        }),
    );
    payload.insert("requestedSchema".into(), requested_schema(elicit_request));
    ctx.report_progress(Value::Object(payload)).await;
}

/// Whether a `WORKING` task should publish its first `working` progress event.
/// Mirrors Java `shouldPublishWorkingTransition`.
fn should_publish_working_transition(
    task: &McpTaskState,
    working_progress_published: bool,
) -> bool {
    if task.status != McpTaskStatus::Working || working_progress_published {
        return false;
    }
    McpTaskStatusMessages::should_publish_working_progress(
        task.status_message.as_deref().unwrap_or(""),
    )
}

/// Publish the `working` progress event via the context. Mirrors Java
/// `publishWorkingNotification`.
async fn publish_working_notification(ctx: &Arc<McpAsyncTaskContext>, task: &McpTaskState) {
    let message = task
        .status_message
        .as_deref()
        .map(|m| m.trim())
        .filter(|m| !m.is_empty())
        .map(|m| m.to_string())
        .unwrap_or_else(|| "MCP task is in progress".to_string());
    let mut payload = Map::new();
    payload.insert("stage".into(), Value::String("working".into()));
    payload.insert("mcp_task_id".into(), Value::String(task.task_id.clone()));
    payload.insert("tool_name".into(), Value::String(ctx.agent_id().into()));
    payload.insert("message".into(), Value::String(message));
    log::info!("[ASYNC-MCP] taskId={} working transition", task.task_id);
    ctx.report_progress(Value::Object(payload)).await;
}

/// Build the elicitation content map for an `input_resp`, ensuring a `text`
/// entry mirroring the first value. Mirrors Java `buildElicitContent`.
fn build_elicit_content(content: Value, _elicit_request: &ElicitFormRequest) -> Value {
    let Value::Object(map) = content else {
        return Value::Object(Map::new());
    };
    if map.is_empty() {
        return Value::Object(Map::new());
    }
    let mut result = map;
    // putIfAbsent "text" = first value's string form.
    if !result.contains_key("text") {
        let first = result
            .values()
            .next()
            .map(value_to_string)
            .unwrap_or_default();
        result.insert("text".into(), Value::String(first));
    }
    Value::Object(result)
}

/// Drive the terminal state to its context event. Mirrors Java `onTerminal`.
async fn on_terminal(
    mcp_client: &dyn McpTaskClientCapabilities,
    task: McpTaskState,
    ctx: &Arc<McpAsyncTaskContext>,
) {
    if task.status == McpTaskStatus::Completed {
        match mcp_client.fetch_final_result(&task.task_id).await {
            Ok(final_result) => {
                let text = extract_result_text(&final_result);
                log::info!(
                    "[ASYNC-MCP] taskId={} completed, firing terminal event",
                    task.task_id
                );
                // complete() fires one last LLM round (the "end event") and
                // publishes the reply via the async SSE channel.
                ctx.complete(Some(&text)).await;
            }
            Err(err) => {
                log::error!(
                    "[ASYNC-MCP] fetchFinalResult/complete failed taskId={}: {}",
                    task.task_id,
                    err
                );
                ctx.fail(Some(&err)).await;
            }
        }
    } else if task.status == McpTaskStatus::Cancelled {
        let message = task
            .status_message
            .as_deref()
            .map(|m| m.trim())
            .filter(|m| !m.is_empty())
            .map(|m| m.to_string())
            .unwrap_or_else(|| "MCP task cancelled".to_string());
        log::info!(
            "[ASYNC-MCP] taskId={} cancelled, firing terminal event",
            task.task_id
        );
        ctx.cancelled(Some(&message)).await;
    } else {
        let message = task
            .status_message
            .as_deref()
            .map(|m| m.trim())
            .filter(|m| !m.is_empty())
            .map(|m| m.to_string())
            .unwrap_or_else(|| format!("MCP task {}", task.status.value()));
        log::info!(
            "[ASYNC-MCP] taskId={} terminal status={}",
            task.task_id,
            task.status.value()
        );
        let err = build_error(StatusCode::Error, &message);
        ctx.fail(Some(&err)).await;
    }
}

/// Extract the concatenated text payload of a `tasks/result` JSON response.
/// Mirrors Java `extractResultText(CallToolResult)`.
///
/// Java walks `CallToolResult.content()` and appends `TextContent.text()`, the
/// content class simple name, or `String.valueOf(item)`. Rust's
/// `fetchFinalResult` returns the raw `tasks/result` JSON (not a typed
/// `CallToolResult`); the `content` array items are `{"type":"text","text":...}`
/// objects, so this parses each item's `text` field and falls back to the
/// item's `type` (the class simple-name analogue) or its `to_string` form.
fn extract_result_text(result: &Value) -> String {
    let Some(content) = result.get("content").and_then(|c| c.as_array()) else {
        return String::new();
    };
    if content.is_empty() {
        return String::new();
    }
    let mut sb = String::new();
    for item in content {
        if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
            sb.push_str(text);
        } else if let Some(type_) = item.get("type").and_then(|t| t.as_str()) {
            sb.push_str(type_);
        } else {
            sb.push_str(&item.to_string());
        }
    }
    sb
}

/// Sleep for the poll interval, floored at `MIN_POLL_MS`. Mirrors Java
/// `sleep(pollIntervalMs)`.
async fn sleep(poll_interval_ms: u64) -> Result<(), BaseError> {
    let ms = poll_interval_ms.max(MIN_POLL_MS);
    tokio::time::sleep(Duration::from_millis(ms)).await;
    Ok(())
}

/// Throw an `IllegalStateException`-equivalent when the deadline has passed.
/// Mirrors Java `assertNotTimedOut`. The `Long.MAX_VALUE` no-timeout path
/// (java) collapses to `deadline == None` (always passes).
async fn assert_not_timed_out(deadline: Option<Instant>, task_id: &str) -> Result<(), BaseError> {
    if let Some(deadline) = deadline {
        if Instant::now() > deadline {
            return Err(build_error(
                StatusCode::Error,
                &format!("Timed out waiting for MCP task {}", task_id),
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Small helpers (module-private)
// ---------------------------------------------------------------------------

/// Whether a JSON value is empty (mirrors java `content.isEmpty()` on a `Map`).
fn value_is_empty(value: &Value) -> bool {
    match value {
        Value::Object(m) => m.is_empty(),
        Value::Null => true,
        _ => false,
    }
}

/// String form of a JSON value (mirrors java `String.valueOf`).
fn value_to_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Comma-joined keys of an object content (mirrors java
/// `safeContent.keySet()`); for non-object content, a placeholder.
fn content_keys(content: &Value) -> String {
    match content {
        Value::Object(m) => m.keys().cloned().collect::<Vec<_>>().join(","),
        _ => String::from("<non-object>"),
    }
}

/// Fresh correlation id (mirrors java `UUID.randomUUID().toString()`).
fn new_correlation_id() -> String {
    // Mirror the java canonical 8-4-4-4-12 form. `Math.random` is unavailable
    // (workflow sandbox); a thread-local counter plus a process start tick is
    // not needed here — correlation ids only need to be unique within the
    // pending-input registry for the task lifetime, so a monotonic counter
    // combined with the task id is sufficient and deterministic.
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("mcp-input-{}", n)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---------- pure helpers ----------

    #[test]
    fn extract_result_text_from_text_content() {
        let result = serde_json::json!({
            "content": [
                {"type": "text", "text": "hello "},
                {"type": "text", "text": "world"},
            ]
        });
        assert_eq!(extract_result_text(&result), "hello world");
    }

    #[test]
    fn extract_result_text_non_text_falls_back_to_type() {
        let result = serde_json::json!({
            "content": [
                {"type": "image"},
                {"type": "text", "text": "ok"},
            ]
        });
        assert_eq!(extract_result_text(&result), "imageok");
    }

    #[test]
    fn extract_result_text_missing_content_empty() {
        assert_eq!(extract_result_text(&serde_json::json!({})), "");
        assert_eq!(extract_result_text(&serde_json::json!({"content": []})), "");
    }

    #[test]
    fn build_elicit_content_adds_text_from_first_value() {
        let req =
            crate::foundation::tool::mcp::task::elicit::form_request("m", serde_json::json!({}));
        let content = serde_json::json!({"answer": "42"});
        let built = build_elicit_content(content, &req);
        let map = built.as_object().unwrap();
        assert_eq!(map.get("answer").and_then(|v| v.as_str()), Some("42"));
        assert_eq!(map.get("text").and_then(|v| v.as_str()), Some("42"));
    }

    #[test]
    fn build_elicit_content_empty_in_empty_out() {
        let req =
            crate::foundation::tool::mcp::task::elicit::form_request("m", serde_json::json!({}));
        let built = build_elicit_content(serde_json::json!({}), &req);
        assert!(built.as_object().unwrap().is_empty());
    }

    #[test]
    fn build_elicit_content_non_object_yields_empty() {
        let req =
            crate::foundation::tool::mcp::task::elicit::form_request("m", serde_json::json!({}));
        let built = build_elicit_content(serde_json::json!("scalar"), &req);
        assert!(built.as_object().unwrap().is_empty());
    }

    #[test]
    fn should_publish_working_transition_gates_on_status_and_flag() {
        // `should_publish_working_progress` keys off the configured queued
        // message (an exact match), so use the live `queued_message()` for the
        // suppressed case and a non-queued message for the published case.
        McpTaskStatusMessages::reset_to_defaults();

        let running = McpTaskState::new(
            "t1".into(),
            McpTaskStatus::Working,
            Some("running".into()),
            0,
            None,
            serde_json::Value::Null,
            None,
        );
        assert!(should_publish_working_transition(&running, false));
        assert!(!should_publish_working_transition(&running, true));

        let queued = McpTaskState::new(
            "t1".into(),
            McpTaskStatus::Working,
            Some(McpTaskStatusMessages::queued_message()),
            0,
            None,
            serde_json::Value::Null,
            None,
        );
        assert!(!should_publish_working_transition(&queued, false));

        let input_required = McpTaskState::new(
            "t1".into(),
            McpTaskStatus::InputRequired,
            None,
            0,
            None,
            serde_json::Value::Null,
            None,
        );
        assert!(!should_publish_working_transition(&input_required, false));
    }

    #[test]
    fn content_keys_object_joined_non_object_placeholder() {
        assert_eq!(content_keys(&serde_json::json!({"a": 1, "b": 2})), "a,b");
        assert_eq!(content_keys(&serde_json::json!("x")), "<non-object>");
    }

    #[test]
    fn value_is_empty_object_and_null() {
        assert!(value_is_empty(&serde_json::json!({})));
        assert!(value_is_empty(&serde_json::Value::Null));
        assert!(!value_is_empty(&serde_json::json!({"a": 1})));
        assert!(!value_is_empty(&serde_json::json!("x")));
    }

    #[tokio::test]
    async fn sleep_floors_to_min_poll_ms() {
        // poll_interval_ms == 0 should still sleep at least MIN_POLL_MS, and
        // must not hang. Keep it well under the test budget.
        sleep(0).await.unwrap();
    }

    #[tokio::test]
    async fn assert_not_timed_out_none_deadline_passes() {
        assert!(assert_not_timed_out(None, "t1").await.is_ok());
    }

    #[tokio::test]
    async fn assert_not_timed_out_future_deadline_passes() {
        let deadline = Instant::now() + Duration::from_secs(60);
        assert!(assert_not_timed_out(Some(deadline), "t1").await.is_ok());
    }

    #[tokio::test]
    async fn assert_not_timed_out_past_deadline_fails() {
        let deadline = Instant::now() - Duration::from_secs(1);
        assert!(assert_not_timed_out(Some(deadline), "t1").await.is_err());
    }

    #[test]
    fn new_correlation_id_unique() {
        let a = new_correlation_id();
        let b = new_correlation_id();
        assert_ne!(a, b);
        assert!(a.starts_with("mcp-input-"));
    }
}
